//! Desktop-managed local Streamable HTTP MCP transport and security middleware.
//!
//! Binds strictly to loopback (`127.0.0.1` by default), validates `Host` (DNS rebinding
//! protection) and `Origin` headers, enforces constant-time Bearer token authentication,
//! and serves official MCP Streamable HTTP (`rmcp::transport::streamable_http_server`).

use crate::CempServer;
use axum::{
    body::{to_bytes, Body, Bytes},
    extract::{Request, State},
    http::{header, HeaderValue, Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{any, get},
    Json, Router,
};
use cemp_adapter_api::McpProfile;
use futures::Stream;
use rmcp::model::ClientJsonRpcMessage;
use rmcp::transport::common::{http_header::HEADER_SESSION_ID, server_side_http::ServerSseMessage};
use rmcp::transport::streamable_http_server::{
    session::local::{LocalSessionManager, LocalSessionManagerError},
    session::SessionManager,
    StreamableHttpServerConfig, StreamableHttpService,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashMap},
    convert::Infallible,
    net::{IpAddr, SocketAddr},
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, RwLock,
    },
    time::Duration,
};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tower_service::Service;

/// Environment variable supplying the per-launch HTTP bearer token.
pub const ENV_HTTP_TOKEN: &str = "CEMP_MCP_HTTP_TOKEN";

/// Default bind host (loopback IPv4 only).
pub const DEFAULT_HTTP_HOST: &str = "127.0.0.1";

#[derive(Debug, Clone)]
pub struct HttpTransportConfig {
    pub host: String,
    pub port: u16,
    pub workspace: PathBuf,
    pub initial_profiles: BTreeSet<McpProfile>,
    pub auth_token: String,
    pub allow_non_loopback: bool,
    pub exit_on_stdin_eof: bool,
    pub ready_file: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttributedSessionInfo {
    pub session_id: String,
    #[serde(default)]
    pub client_name: Option<String>,
    #[serde(default)]
    pub client_version: Option<String>,
    pub connected_at: String,
    pub last_seen_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HttpHealthResponse {
    pub status: String,
    pub service: String,
    pub version: String,
    pub transport: String,
    pub endpoint: String,
    pub workspace: String,
    pub active_profiles: Vec<McpProfile>,
    pub total_tool_count: usize,
    pub active_tool_count: usize,
    pub active_sessions: usize,
    #[serde(default)]
    pub session_attributions: Vec<AttributedSessionInfo>,
    #[serde(default)]
    pub total_tool_calls: u64,
    #[serde(default)]
    pub tool_call_counts: Vec<crate::ToolCallCount>,
    pub pid: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HttpReadinessInfo {
    pub endpoint: String,
    pub health_url: String,
    pub host: String,
    pub port: u16,
    pub pid: u32,
    pub auth_required: bool,
}

/// Session manager wrapper around `LocalSessionManager` that tracks live MCP HTTP sessions
/// along with self-reported `clientInfo` metadata from `initialize`.
#[derive(Debug, Default)]
pub struct TrackingSessionManager {
    inner: LocalSessionManager,
    active_sessions: AtomicUsize,
    sessions: RwLock<HashMap<String, AttributedSessionInfo>>,
}

impl TrackingSessionManager {
    pub fn active_count(&self) -> usize {
        self.active_sessions.load(Ordering::Acquire)
    }

    pub fn active_sessions_snapshot(&self) -> Vec<AttributedSessionInfo> {
        let Ok(guard) = self.sessions.read() else {
            return Vec::new();
        };
        let mut items: Vec<AttributedSessionInfo> = guard.values().cloned().collect();
        items.sort_by(|a, b| a.connected_at.cmp(&b.connected_at));
        items
    }

    fn now_iso() -> String {
        chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
    }
}

impl SessionManager for TrackingSessionManager {
    type Error = LocalSessionManagerError;
    type Transport = <LocalSessionManager as SessionManager>::Transport;

    async fn create_session(
        &self,
    ) -> Result<
        (
            rmcp::transport::streamable_http_server::SessionId,
            Self::Transport,
        ),
        Self::Error,
    > {
        let (id, transport) = self.inner.create_session().await?;
        self.active_sessions.fetch_add(1, Ordering::AcqRel);
        if let Ok(mut guard) = self.sessions.write() {
            // Bounded capacity guard against unbounded session growth
            if guard.len() >= 256 {
                if let Some(oldest_key) = guard
                    .iter()
                    .min_by(|a, b| a.1.last_seen_at.cmp(&b.1.last_seen_at))
                    .map(|(k, _)| k.clone())
                {
                    guard.remove(&oldest_key);
                }
            }
            let now = Self::now_iso();
            guard.insert(
                id.to_string(),
                AttributedSessionInfo {
                    session_id: id.to_string(),
                    client_name: None,
                    client_version: None,
                    connected_at: now.clone(),
                    last_seen_at: now,
                },
            );
        }
        Ok((id, transport))
    }

    async fn initialize_session(
        &self,
        id: &rmcp::transport::streamable_http_server::SessionId,
        message: ClientJsonRpcMessage,
    ) -> Result<rmcp::model::ServerJsonRpcMessage, Self::Error> {
        let msg_val = serde_json::to_value(&message).ok();
        let client_name = msg_val
            .as_ref()
            .and_then(|v| v.pointer("/params/clientInfo/name"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().take(128).collect::<String>());
        let client_version = msg_val
            .as_ref()
            .and_then(|v| v.pointer("/params/clientInfo/version"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().take(64).collect::<String>());

        let resp = self.inner.initialize_session(id, message).await?;
        if let Ok(mut guard) = self.sessions.write() {
            let now = Self::now_iso();
            let entry = guard
                .entry(id.to_string())
                .or_insert_with(|| AttributedSessionInfo {
                    session_id: id.to_string(),
                    client_name: None,
                    client_version: None,
                    connected_at: now.clone(),
                    last_seen_at: now.clone(),
                });
            if client_name.is_some() {
                entry.client_name = client_name;
            }
            if client_version.is_some() {
                entry.client_version = client_version;
            }
            entry.last_seen_at = now;
        }
        Ok(resp)
    }

    async fn close_session(
        &self,
        id: &rmcp::transport::streamable_http_server::SessionId,
    ) -> Result<(), Self::Error> {
        let existed = self.inner.has_session(id).await.unwrap_or(false);
        self.inner.close_session(id).await?;
        if let Ok(mut guard) = self.sessions.write() {
            guard.remove(&id.to_string());
        }
        if existed {
            let mut cur = self.active_sessions.load(Ordering::Acquire);
            while cur > 0 {
                match self.active_sessions.compare_exchange_weak(
                    cur,
                    cur - 1,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                ) {
                    Ok(_) => break,
                    Err(actual) => cur = actual,
                }
            }
        }
        Ok(())
    }

    async fn has_session(
        &self,
        id: &rmcp::transport::streamable_http_server::SessionId,
    ) -> Result<bool, Self::Error> {
        self.inner.has_session(id).await
    }

    async fn create_stream(
        &self,
        id: &rmcp::transport::streamable_http_server::SessionId,
        message: ClientJsonRpcMessage,
    ) -> Result<impl Stream<Item = ServerSseMessage> + Send + 'static, Self::Error> {
        if let Ok(mut guard) = self.sessions.write() {
            if let Some(entry) = guard.get_mut(&id.to_string()) {
                entry.last_seen_at = Self::now_iso();
            }
        }
        self.inner.create_stream(id, message).await
    }

    async fn create_standalone_stream(
        &self,
        id: &rmcp::transport::streamable_http_server::SessionId,
    ) -> Result<impl Stream<Item = ServerSseMessage> + Send + 'static, Self::Error> {
        self.inner.create_standalone_stream(id).await
    }

    async fn resume(
        &self,
        id: &rmcp::transport::streamable_http_server::SessionId,
        last_event_id: String,
    ) -> Result<impl Stream<Item = ServerSseMessage> + Send + 'static, Self::Error> {
        self.inner.resume(id, last_event_id).await
    }

    async fn accept_message(
        &self,
        id: &rmcp::transport::streamable_http_server::SessionId,
        message: ClientJsonRpcMessage,
    ) -> Result<(), Self::Error> {
        if let Ok(mut guard) = self.sessions.write() {
            if let Some(entry) = guard.get_mut(&id.to_string()) {
                entry.last_seen_at = Self::now_iso();
            }
        }
        self.inner.accept_message(id, message).await
    }
}

#[derive(Clone)]
struct HttpAppState {
    expected_token: Arc<String>,
    bound_port: u16,
    endpoint: String,
    shared_server: CempServer,
    session_manager: Arc<TrackingSessionManager>,
}

/// Generates a 256-bit cryptographically random hex token (64 lowercase hex characters).
pub fn generate_http_token() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

/// Constant-time byte-slice equality check to prevent timing side channels on bearer tokens.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Validates that the HTTP `Host` header refers strictly to loopback (DNS rebinding defense).
pub fn is_valid_loopback_host(host_header: &str, expected_port: u16) -> bool {
    let trimmed = host_header.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return false;
    }

    let allowed_exact = [
        "127.0.0.1".to_string(),
        format!("127.0.0.1:{expected_port}"),
        "localhost".to_string(),
        format!("localhost:{expected_port}"),
        "[::1]".to_string(),
        format!("[::1]:{expected_port}"),
    ];
    allowed_exact.iter().any(|allowed| allowed == &trimmed)
}

/// Validates an optional `Origin` header, rejecting untrusted browser origins.
pub fn is_allowed_origin(origin_header: &str) -> bool {
    let trimmed = origin_header.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return false;
    }
    if matches!(
        trimmed.as_str(),
        "tauri://localhost" | "http://tauri.localhost" | "https://tauri.localhost"
    ) {
        return true;
    }
    let Some(rest) = trimmed.strip_prefix("http://") else {
        return false;
    };
    if rest.contains('/') || rest.contains('@') {
        return false;
    }
    if let Some(after) = rest.strip_prefix("[::1]") {
        return after.is_empty() || (after.starts_with(':') && after[1..].parse::<u16>().is_ok());
    }
    let (host, port_opt) = match rest.split_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (rest, None),
    };
    if !matches!(host, "127.0.0.1" | "localhost") {
        return false;
    }
    match port_opt {
        None => true,
        Some(p) => p.parse::<u16>().is_ok(),
    }
}

async fn security_middleware(
    State(state): State<HttpAppState>,
    request: Request,
    next: Next,
) -> Response {
    // 1. Validate Host header (DNS rebinding protection)
    let host_ok = request
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|h| is_valid_loopback_host(h, state.bound_port));
    if !host_ok {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({
                "error": "forbidden_host",
                "message": "Host header rejected by DNS rebinding protection"
            })),
        )
            .into_response();
    }

    // 2. Validate Origin header when present
    if let Some(origin) = request.headers().get(header::ORIGIN) {
        let origin_ok = origin.to_str().ok().is_some_and(is_allowed_origin);
        if !origin_ok {
            return (
                StatusCode::FORBIDDEN,
                Json(serde_json::json!({
                    "error": "forbidden_origin",
                    "message": "Origin header rejected by local MCP security policy"
                })),
            )
                .into_response();
        }
    }

    // 3. Validate Bearer token in constant time (never log token)
    let auth_ok = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .is_some_and(|tok| constant_time_eq(tok.as_bytes(), state.expected_token.as_bytes()));

    if !auth_ok {
        let mut resp = (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({
                "error": "unauthorized",
                "message": "Valid Bearer token required"
            })),
        )
            .into_response();
        resp.headers_mut().insert(
            header::WWW_AUTHENTICATE,
            HeaderValue::from_static("Bearer realm=\"cemp-mcp\""),
        );
        return resp;
    }

    next.run(request).await
}

async fn health_handler(State(state): State<HttpAppState>) -> Json<HttpHealthResponse> {
    let active_profiles: Vec<McpProfile> =
        state.shared_server.active_profiles().into_iter().collect();
    let total_tool_count = state.shared_server.catalog().len();
    let active_tool_count = state.shared_server.list_active_tools().len();
    let (total_tool_calls, tool_call_counts) = state.shared_server.tool_call_stats.snapshot();
    Json(HttpHealthResponse {
        status: "ok".to_string(),
        service: "cemp-mcp".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        transport: "streamable_http".to_string(),
        endpoint: state.endpoint.clone(),
        workspace: state.shared_server.workspace.to_string_lossy().to_string(),
        active_profiles,
        total_tool_count,
        active_tool_count,
        active_sessions: state.session_manager.active_count(),
        session_attributions: state.session_manager.active_sessions_snapshot(),
        total_tool_calls,
        tool_call_counts,
        pid: std::process::id(),
    })
}

pub struct BoundHttpServer {
    pub readiness: HttpReadinessInfo,
    pub shared_server: CempServer,
    pub session_manager: Arc<TrackingSessionManager>,
    listener: TcpListener,
    app: Router,
}

impl BoundHttpServer {
    /// Validates bind address, binds the TCP listener, and builds the secured Axum router.
    pub async fn bind(config: HttpTransportConfig) -> Result<Self, String> {
        let ip: IpAddr = config
            .host
            .parse()
            .map_err(|e| format!("Invalid HTTP bind host '{}': {e}", config.host))?;
        if !config.allow_non_loopback && !ip.is_loopback() {
            return Err(format!(
                "Refusing to bind CEMP MCP HTTP server to non-loopback address '{}'",
                config.host
            ));
        }
        if config.auth_token.trim().len() < 16 {
            return Err("HTTP bearer token must be at least 16 characters".to_string());
        }

        let bind_addr = SocketAddr::new(ip, config.port);
        let listener = TcpListener::bind(bind_addr)
            .await
            .map_err(|e| format!("Failed to bind HTTP listener on {bind_addr}: {e}"))?;
        let local_addr = listener
            .local_addr()
            .map_err(|e| format!("Failed to query bound socket address: {e}"))?;
        let bound_port = local_addr.port();

        let host_label = match local_addr.ip() {
            IpAddr::V6(_) => format!("[{}]", local_addr.ip()),
            IpAddr::V4(v4) => v4.to_string(),
        };
        let base_url = format!("http://{host_label}:{bound_port}");
        let endpoint = format!("{base_url}/mcp");
        let health_url = format!("{base_url}/health");

        let shared_server = CempServer::with_profiles(config.workspace, config.initial_profiles);
        let session_manager = Arc::new(TrackingSessionManager::default());

        let factory_server = shared_server.clone();
        let mut mcp_service = StreamableHttpService::new(
            move || Ok(factory_server.fork_session()),
            session_manager.clone(),
            StreamableHttpServerConfig {
                sse_keep_alive: Some(Duration::from_secs(15)),
                stateful_mode: true,
            },
        );

        let app_state = HttpAppState {
            expected_token: Arc::new(config.auth_token),
            bound_port,
            endpoint: endpoint.clone(),
            shared_server: shared_server.clone(),
            session_manager: session_manager.clone(),
        };

        let request_sessions = session_manager.clone();
        let mcp_handler = any(move |req: Request| async move {
            let is_post = req.method() == Method::POST;
            let is_delete = req.method() == Method::DELETE;
            if is_delete {
                if let Some(session_id) = req
                    .headers()
                    .get(HEADER_SESSION_ID)
                    .and_then(|value| value.to_str().ok())
                {
                    // rmcp accepts DELETE even when the session no longer exists.
                    match request_sessions
                        .has_session(&session_id.to_owned().into())
                        .await
                    {
                        Ok(false) => return expired_session_response(),
                        Ok(true) => {}
                        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
                    }
                }
            }
            let (parts, body) = req.into_parts();
            let req_bytes = match to_bytes(body, 16 * 1024 * 1024).await {
                Ok(bytes) => bytes,
                Err(error) => return body_error(error, false),
            };
            let pending_calls = if is_post {
                serde_json::from_slice::<serde_json::Value>(&req_bytes)
                    .map(|v| crate::structured_output::extract_call_tool_names(&v))
                    .unwrap_or_default()
            } else {
                std::collections::HashMap::new()
            };
            let rebuilt = Request::from_parts(parts, Body::from(req_bytes));
            let resp = mcp_service.call(rebuilt).await.into_response();
            if resp.status() == StatusCode::UNAUTHORIZED {
                return map_rmcp_session_error(resp).await;
            }
            if !is_post && !is_delete {
                return resp;
            }
            enrich_mcp_response(resp, &pending_calls).await
        });

        let app = Router::new()
            .route("/health", get(health_handler))
            .route("/mcp", mcp_handler)
            .with_state(app_state.clone())
            .layer(middleware::from_fn_with_state(
                app_state,
                security_middleware,
            ));

        let readiness = HttpReadinessInfo {
            endpoint,
            health_url,
            host: host_label,
            port: bound_port,
            pid: std::process::id(),
            auth_required: true,
        };

        if let Some(ready_path) = config.ready_file {
            if let Some(parent) = ready_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let tmp = ready_path.with_extension("json.tmp");
            let json = serde_json::to_string_pretty(&readiness)
                .map_err(|e| format!("Failed to serialize readiness file: {e}"))?;
            std::fs::write(&tmp, json)
                .map_err(|e| format!("Failed to write readiness file: {e}"))?;
            std::fs::rename(&tmp, &ready_path)
                .map_err(|e| format!("Failed to commit readiness file: {e}"))?;
        }

        Ok(Self {
            readiness,
            shared_server,
            session_manager,
            listener,
            app,
        })
    }

    /// Runs the HTTP server until `shutdown_rx` signals `true`.
    pub async fn serve_until(
        self,
        mut shutdown_rx: watch::Receiver<bool>,
    ) -> Result<(), std::io::Error> {
        let server = self.shared_server;
        let res = axum::serve(self.listener, self.app)
            .with_graceful_shutdown(async move {
                while !*shutdown_rx.borrow() {
                    if shutdown_rx.changed().await.is_err() {
                        break;
                    }
                }
            })
            .await;
        server
            .shutdown_workers("streamable http server shutdown")
            .await;
        res
    }
}

/// Runs the Streamable HTTP server CLI entrypoint with Ctrl+C and optional stdin-EOF shutdown.
pub async fn run_http_server(
    config: HttpTransportConfig,
) -> Result<(), Box<dyn std::error::Error>> {
    let exit_on_stdin_eof = config.exit_on_stdin_eof;
    let bound = BoundHttpServer::bind(config)
        .await
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;

    let ready_json = serde_json::to_string(&bound.readiness)?;
    eprintln!("[cemp-mcp] STREAMABLE_HTTP_READY {ready_json}");

    let (shutdown_tx, shutdown_rx) = watch::channel(false);

    if exit_on_stdin_eof {
        let tx = shutdown_tx.clone();
        tokio::spawn(async move {
            use tokio::io::AsyncReadExt;
            let mut stdin = tokio::io::stdin();
            let mut buf = [0u8; 64];
            loop {
                match stdin.read(&mut buf).await {
                    Ok(0) | Err(_) => {
                        eprintln!(
                            "[cemp-mcp] Stdin EOF received; initiating graceful HTTP shutdown."
                        );
                        let _ = tx.send(true);
                        break;
                    }
                    Ok(_) => {}
                }
            }
        });
    }

    let tx_sig = shutdown_tx.clone();
    tokio::spawn(async move {
        if let Ok(()) = tokio::signal::ctrl_c().await {
            eprintln!("[cemp-mcp] Shutdown signal received; stopping HTTP server.");
            let _ = tx_sig.send(true);
        }
    });

    bound.serve_until(shutdown_rx).await?;
    Ok(())
}

fn expired_session_response() -> Response {
    (StatusCode::NOT_FOUND, "MCP session not found").into_response()
}

async fn map_rmcp_session_error(response: Response) -> Response {
    // rmcp 0.3 reports unknown sessions as 401. MCP clients use 404 to
    // reinitialize. Bearer failures return before reaching this handler.
    let (parts, body) = response.into_parts();
    match to_bytes(body, 1024).await {
        Ok(bytes) if bytes.as_ref() == b"Unauthorized: Session not found" => {
            expired_session_response()
        }
        Ok(bytes) => Response::from_parts(parts, Body::from(bytes)),
        Err(error) => body_error(error, true),
    }
}

fn body_error(error: axum::Error, outgoing: bool) -> Response {
    use std::error::Error;
    let oversized = error
        .source()
        .is_some_and(|cause| cause.is::<http_body_util::LengthLimitError>());
    let (status, code) = match (outgoing, oversized) {
        (true, true) => (StatusCode::BAD_GATEWAY, "response_too_large"),
        (true, false) => (StatusCode::BAD_GATEWAY, "response_interrupted"),
        (false, true) => (StatusCode::PAYLOAD_TOO_LARGE, "request_too_large"),
        (false, false) => (StatusCode::BAD_REQUEST, "request_interrupted"),
    };
    (
        status,
        axum::Json(serde_json::json!({
            "error": code, "retryable": false, "reconcile_before_retry": outgoing
        })),
    )
        .into_response()
}

async fn enrich_mcp_response(
    resp: Response,
    pending_calls: &std::collections::HashMap<String, String>,
) -> Response {
    let content_type = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    let (mut parts, body) = resp.into_parts();
    // The rewritten body needs fresh framing. Hyper encodes the outgoing stream
    // for the negotiated HTTP version without inheriting upstream framing headers.
    parts.headers.remove(header::TRANSFER_ENCODING);
    parts.headers.remove(header::CONTENT_LENGTH);
    let bytes = match to_bytes(body, 32 * 1024 * 1024).await {
        Ok(bytes) => bytes,
        Err(error) => return body_error(error, true),
    };

    let enriched_bytes = if content_type.contains("application/json") {
        if let Ok(mut json_val) = serde_json::from_slice::<serde_json::Value>(&bytes) {
            crate::structured_output::enrich_outgoing_jsonrpc_value(&mut json_val, pending_calls);
            serde_json::to_vec(&json_val).unwrap_or_else(|_| bytes.to_vec())
        } else {
            bytes.to_vec()
        }
    } else if content_type.contains("text/event-stream") {
        let text = String::from_utf8_lossy(&bytes);
        let mut out = String::with_capacity(text.len() + 256);
        for line in text.split_inclusive('\n') {
            let trimmed = line.trim_end_matches(['\r', '\n']);
            if let Some(payload) = trimmed.strip_prefix("data:") {
                let json_str = payload.trim();
                if let Ok(mut json_val) = serde_json::from_str::<serde_json::Value>(json_str) {
                    crate::structured_output::enrich_outgoing_jsonrpc_value(
                        &mut json_val,
                        pending_calls,
                    );
                    if let Ok(reencoded) = serde_json::to_string(&json_val) {
                        out.push_str("data: ");
                        out.push_str(&reencoded);
                        if line.ends_with("\r\n") {
                            out.push_str("\r\n");
                        } else if line.ends_with('\n') {
                            out.push('\n');
                        }
                        continue;
                    }
                }
            }
            out.push_str(line);
        }
        out.into_bytes()
    } else {
        bytes.to_vec()
    };

    let chunk = Ok::<_, Infallible>(Bytes::from(enriched_bytes));
    let body = Body::from_stream(futures::stream::once(std::future::ready(chunk)));
    Response::from_parts(parts, body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    #[tokio::test]
    async fn failed_bodies_never_become_empty_successes() {
        let err = to_bytes(Body::from("oversized"), 2).await.unwrap_err();
        assert_eq!(
            body_error(err, false).status(),
            StatusCode::PAYLOAD_TOO_LARGE
        );
        let body = Body::from_stream(futures::stream::once(async {
            Err::<Bytes, _>(std::io::Error::other("private worker details"))
        }));
        let resp = enrich_mcp_response(Response::new(body), &Default::default()).await;
        assert_eq!(resp.status(), StatusCode::BAD_GATEWAY);
        let data = to_bytes(resp.into_body(), 1024).await.unwrap();
        let json: Value = serde_json::from_slice(&data).unwrap();
        assert_eq!(json["reconcile_before_retry"], true);
        assert!(!String::from_utf8_lossy(&data).contains("private"));
    }

    #[tokio::test]
    async fn secured_router_recovers_an_expired_session_and_counts_one_call() {
        let workspace = tempfile::tempdir().unwrap();
        let token = generate_http_token();
        let bound = BoundHttpServer::bind(HttpTransportConfig {
            host: DEFAULT_HTTP_HOST.to_owned(),
            port: 0,
            workspace: workspace.path().to_owned(),
            initial_profiles: BTreeSet::from([McpProfile::Core]),
            auth_token: token.clone(),
            allow_non_loopback: false,
            exit_on_stdin_eof: false,
            ready_file: None,
        })
        .await
        .unwrap();
        let request = |uri: &str, auth: Option<&str>| {
            let mut builder = http::Request::builder()
                .uri(uri)
                .header(header::HOST, format!("127.0.0.1:{}", bound.readiness.port));
            if let Some(auth) = auth {
                builder = builder.header(header::AUTHORIZATION, format!("Bearer {auth}"));
            }
            builder
        };
        let health = |auth: Option<&str>| {
            bound
                .app
                .clone()
                .call(request("/health", auth).body(Body::empty()).unwrap())
        };
        for auth in [None, Some("invalid-test-token")] {
            assert_eq!(
                health(auth).await.unwrap().status(),
                StatusCode::UNAUTHORIZED
            );
        }
        async fn health_data(response: Response) -> HttpHealthResponse {
            assert_eq!(response.status(), StatusCode::OK);
            let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
            serde_json::from_slice(&bytes).unwrap()
        }
        async fn rpc_data(response: Response) -> Value {
            assert_eq!(response.status(), StatusCode::OK);
            let (parts, body) = response.into_parts();
            assert!(!parts.headers.contains_key(header::TRANSFER_ENCODING));
            let bytes = to_bytes(body, 1024 * 1024).await.unwrap();
            assert!(!parts.headers.contains_key(header::CONTENT_LENGTH));
            let text = std::str::from_utf8(&bytes).unwrap();
            let payload = text
                .lines()
                .find_map(|line| line.strip_prefix("data:"))
                .unwrap_or(text);
            serde_json::from_str(payload).unwrap()
        }

        let before = health_data(health(Some(&token)).await.unwrap()).await;
        assert_eq!(before.total_tool_calls, 0);
        assert!(before.tool_call_counts.is_empty());
        let post = |message: Value, session: Option<&HeaderValue>| {
            let mut builder = request("/mcp", Some(&token))
                .method(Method::POST)
                .header(header::ACCEPT, "application/json, text/event-stream")
                .header(header::CONTENT_TYPE, "application/json");
            if let Some(session) = session {
                builder = builder
                    .header("Mcp-Session-Id", session)
                    .header("MCP-Protocol-Version", "2025-03-26");
            }
            bound
                .app
                .clone()
                .call(builder.body(Body::from(message.to_string())).unwrap())
        };
        let initialize_request = || {
            json!({
                "jsonrpc": "2.0", "id": 1, "method": "initialize",
                "params": {
                    "protocolVersion": "2025-03-26", "capabilities": {},
                    "clientInfo": {"name": "secured-router-regression", "version": "1"}
                }
            })
        };
        let original = post(initialize_request(), None).await.unwrap();
        let expired = original.headers()[HEADER_SESSION_ID].clone();
        rpc_data(original).await;
        let session_request = |method: Method, auth: Option<&str>| {
            request("/mcp", auth)
                .method(method)
                .header(HEADER_SESSION_ID, &expired)
                .header(header::ACCEPT, "text/event-stream")
                .body(Body::empty())
                .unwrap()
        };
        assert_eq!(
            bound
                .app
                .clone()
                .call(session_request(Method::DELETE, Some(&token)))
                .await
                .unwrap()
                .status(),
            StatusCode::ACCEPTED
        );
        for (method, auth, expected) in [
            (Method::GET, Some(&*token), StatusCode::NOT_FOUND),
            (Method::DELETE, Some(&*token), StatusCode::NOT_FOUND),
            (Method::GET, None, StatusCode::UNAUTHORIZED),
            (Method::GET, Some("wrong"), StatusCode::UNAUTHORIZED),
        ] {
            let response = bound
                .app
                .clone()
                .call(session_request(method, auth))
                .await
                .unwrap();
            assert_eq!(response.status(), expected);
            if expected == StatusCode::UNAUTHORIZED {
                assert!(response.headers().contains_key(header::WWW_AUTHENTICATE));
            }
        }
        let system_info = || {
            json!({
                "jsonrpc": "2.0", "id": 3, "method": "tools/call",
                "params": {"name": "cemp_system_info", "arguments": {}}
            })
        };
        assert_eq!(
            post(system_info(), Some(&expired)).await.unwrap().status(),
            StatusCode::NOT_FOUND
        );
        let rejected = health_data(health(Some(&token)).await.unwrap()).await;
        assert_eq!(rejected.total_tool_calls, 0);
        assert!(rejected.tool_call_counts.is_empty());
        let initialize = post(initialize_request(), None).await.unwrap();
        let session = initialize.headers()["mcp-session-id"].clone();
        assert_ne!(session, expired);
        assert_eq!(
            rpc_data(initialize).await["result"]["protocolVersion"],
            "2025-03-26"
        );
        let notified = post(
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
            Some(&session),
        )
        .await
        .unwrap();
        assert_eq!(notified.status(), StatusCode::ACCEPTED);
        let listed = post(
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
            Some(&session),
        )
        .await
        .unwrap();
        assert!(rpc_data(listed).await["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|tool| tool["name"] == "cemp_system_info"));
        let called = post(system_info(), Some(&session)).await.unwrap();
        assert_eq!(rpc_data(called).await["result"]["isError"], false);
        let after = health_data(health(Some(&token)).await.unwrap()).await;
        assert_eq!(before.pid, after.pid);
        assert_eq!(after.total_tool_calls, 1);
        assert_eq!(
            after.tool_call_counts,
            [crate::ToolCallCount {
                tool_name: "cemp_system_info".into(),
                count: 1
            }]
        );
    }
}
