use cemp_schedule::enforce_json_nesting_depth;
use rmcp::{
    model::ClientJsonRpcMessage,
    service::{RoleServer, RxJsonRpcMessage, TxJsonRpcMessage},
    transport::Transport,
};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader, Stdin, Stdout};
use tokio::sync::Mutex;

/// Maximum raw JSON-RPC message byte size accepted over stdio transport (16 MiB).
pub const MAX_MCP_JSONRPC_LINE_BYTES: usize = 16 * 1024 * 1024;
/// Maximum JSON nesting depth accepted over stdio transport before DOM parsing.
pub const MAX_MCP_JSONRPC_DEPTH: usize = 64;

/// Stdio transport for `cemp-mcp` that enforces newline-delimited JSON-RPC
/// framing on stdout, routes all diagnostics to stderr, tolerates blank lines
/// and UTF-8 BOMs, and reports malformed messages with JSON-RPC errors instead
/// of silently dropping the connection.
pub struct CempStdioTransport<R, W> {
    reader: BufReader<R>,
    writer: Arc<Mutex<W>>,
    pending_call_names: Arc<Mutex<HashMap<String, String>>>,
    line_buf: Vec<u8>,
}

impl CempStdioTransport<Stdin, Stdout> {
    /// Create a transport bound to process `stdin` and `stdout`.
    pub fn stdio() -> Self {
        Self::new(tokio::io::stdin(), tokio::io::stdout())
    }
}

impl<R, W> CempStdioTransport<R, W>
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    /// Create a transport from arbitrary async reader/writer halves.
    pub fn new(reader: R, writer: W) -> Self {
        Self {
            reader: BufReader::new(reader),
            writer: Arc::new(Mutex::new(writer)),
            pending_call_names: Arc::new(Mutex::new(HashMap::new())),
            line_buf: Vec::with_capacity(4096),
        }
    }

    async fn write_json_rpc_error(writer: &Arc<Mutex<W>>, id: Value, code: i32, message: &str) {
        let payload = serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {
                "code": code,
                "message": message,
            }
        });
        if let Ok(mut bytes) = serde_json::to_vec(&payload) {
            bytes.push(b'\n');
            let mut guard = writer.lock().await;
            let _ = guard.write_all(&bytes).await;
            let _ = guard.flush().await;
        }
    }
}

impl<R, W> Transport<RoleServer> for CempStdioTransport<R, W>
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    type Error = std::io::Error;

    fn send(
        &mut self,
        item: TxJsonRpcMessage<RoleServer>,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send + 'static {
        let writer = self.writer.clone();
        let pending_calls = self.pending_call_names.clone();
        async move {
            let mut value = serde_json::to_value(&item)
                .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
            {
                let mut map = pending_calls.lock().await;
                crate::structured_output::enrich_outgoing_jsonrpc_value(&mut value, &map);
                if let Some(id_key) = value
                    .get("id")
                    .and_then(crate::structured_output::jsonrpc_id_key)
                {
                    map.remove(&id_key);
                }
            }
            let mut bytes = serde_json::to_vec(&value)
                .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
            bytes.push(b'\n');
            let mut guard = writer.lock().await;
            guard.write_all(&bytes).await?;
            guard.flush().await?;
            Ok(())
        }
    }

    async fn receive(&mut self) -> Option<RxJsonRpcMessage<RoleServer>> {
        loop {
            self.line_buf.clear();
            match self.reader.read_until(b'\n', &mut self.line_buf).await {
                Ok(0) => return None,
                Ok(_) => {
                    let line = trim_line_bytes(&self.line_buf);
                    if line.is_empty() {
                        continue;
                    }
                    if line.len() > MAX_MCP_JSONRPC_LINE_BYTES {
                        eprintln!(
                            "[cemp-mcp] Oversized JSON-RPC frame on stdin ({} > {} bytes)",
                            line.len(),
                            MAX_MCP_JSONRPC_LINE_BYTES
                        );
                        Self::write_json_rpc_error(
                            &self.writer,
                            Value::Null,
                            -32600,
                            &format!(
                                "Invalid Request: frame exceeds maximum allowed size of {} bytes",
                                MAX_MCP_JSONRPC_LINE_BYTES
                            ),
                        )
                        .await;
                        continue;
                    }

                    let line_str = match std::str::from_utf8(line) {
                        Ok(s) => s,
                        Err(err) => {
                            eprintln!("[cemp-mcp] Invalid UTF-8 on stdin (skipping line): {err}");
                            Self::write_json_rpc_error(
                                &self.writer,
                                Value::Null,
                                -32700,
                                &format!("Parse error: invalid UTF-8: {err}"),
                            )
                            .await;
                            continue;
                        }
                    };

                    if let Err(err) = enforce_json_nesting_depth(line_str, MAX_MCP_JSONRPC_DEPTH) {
                        eprintln!("[cemp-mcp] Excessive JSON nesting depth on stdin: {err}");
                        Self::write_json_rpc_error(
                            &self.writer,
                            Value::Null,
                            -32600,
                            &format!("Invalid Request: {err}"),
                        )
                        .await;
                        continue;
                    }

                    let mut value: Value = match serde_json::from_str(line_str) {
                        Ok(v) => v,
                        Err(err) => {
                            eprintln!("[cemp-mcp] Malformed JSON-RPC message on stdin: {err}");
                            Self::write_json_rpc_error(
                                &self.writer,
                                Value::Null,
                                -32700,
                                &format!("Parse error: {err}"),
                            )
                            .await;
                            continue;
                        }
                    };

                    sanitize_initialize_experimental(&mut value);

                    match serde_json::from_value::<ClientJsonRpcMessage>(value.clone()) {
                        Ok(msg) => {
                            let extracted =
                                crate::structured_output::extract_call_tool_names(&value);
                            if !extracted.is_empty() {
                                let mut map = self.pending_call_names.lock().await;
                                map.extend(extracted);
                            }
                            return Some(msg);
                        }
                        Err(err) => {
                            if is_notification_without_id(&value) {
                                eprintln!("[cemp-mcp] Ignoring unsupported notification: {err}");
                                continue;
                            }

                            let id = sanitize_json_rpc_id(value.get("id"));
                            eprintln!("[cemp-mcp] Invalid MCP JSON-RPC message (id={id}): {err}");
                            Self::write_json_rpc_error(
                                &self.writer,
                                id,
                                -32600,
                                &format!("Invalid Request: {err}"),
                            )
                            .await;
                        }
                    }
                }
                Err(err) => {
                    eprintln!("[cemp-mcp] Stdio read error: {err}");
                    return None;
                }
            }
        }
    }

    async fn close(&mut self) -> Result<(), Self::Error> {
        let mut guard = self.writer.lock().await;
        guard.flush().await
    }
}

fn trim_line_bytes(raw: &[u8]) -> &[u8] {
    let mut s = raw;
    if let Some(stripped) = s.strip_suffix(b"\n") {
        s = stripped;
    }
    if let Some(stripped) = s.strip_suffix(b"\r") {
        s = stripped;
    }
    if let Some(stripped) = s.strip_prefix(b"\xEF\xBB\xBF") {
        s = stripped;
    }
    while let Some((&first, rest)) = s.split_first() {
        if first.is_ascii_whitespace() {
            s = rest;
        } else {
            break;
        }
    }
    while let Some((&last, rest)) = s.split_last() {
        if last.is_ascii_whitespace() {
            s = rest;
        } else {
            break;
        }
    }
    s
}

fn sanitize_json_rpc_id(id: Option<&Value>) -> Value {
    match id {
        Some(Value::String(s)) => Value::String(s.clone()),
        Some(Value::Number(n)) => Value::Number(n.clone()),
        _ => Value::Null,
    }
}

fn is_notification_without_id(value: &Value) -> bool {
    value.get("id").is_none()
        && value
            .get("method")
            .and_then(Value::as_str)
            .is_some_and(|m| m.starts_with("notifications/"))
}

/// `rmcp 0.3` models `ClientCapabilities.experimental` as `BTreeMap<String, JsonObject>`.
/// Clients that send non-object experimental capability values (e.g. `true`) would
/// otherwise fail deserialization of `initialize` and trigger `ConnectionClosed`.
fn sanitize_initialize_experimental(value: &mut Value) {
    let is_init = value.get("method").and_then(Value::as_str) == Some("initialize");
    if !is_init {
        return;
    }
    let Some(experimental) = value
        .get_mut("params")
        .and_then(Value::as_object_mut)
        .and_then(|p| p.get_mut("capabilities"))
        .and_then(Value::as_object_mut)
        .and_then(|c| c.get_mut("experimental"))
        .and_then(Value::as_object_mut)
    else {
        return;
    };

    for (_key, entry) in experimental.iter_mut() {
        if !entry.is_object() {
            let mut wrapped = Map::new();
            wrapped.insert("value".to_string(), entry.clone());
            *entry = Value::Object(wrapped);
        }
    }
}
