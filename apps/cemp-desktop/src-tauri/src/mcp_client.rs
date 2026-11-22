//! Typed Streamable HTTP MCP client used by CEMP Desktop to verify server health,
//! perform real MCP `initialize`, fetch live `tools/list`, and execute safe `tools/call`.

use cemp_mcp::http_transport::HttpHealthResponse;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpHttpToolDefinition {
    pub name: String,
    pub description: Option<String>,
    #[serde(rename = "inputSchema")]
    pub input_schema: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpHandshakeSummary {
    pub protocol_version: String,
    pub server_name: String,
    pub server_version: String,
    pub session_id: String,
    pub tool_count: usize,
}

pub struct McpHttpClient {
    http: reqwest::Client,
}

impl McpHttpClient {
    pub fn new(timeout: Duration) -> Result<Self, String> {
        let http = reqwest::Client::builder()
            .timeout(timeout)
            .no_proxy()
            .build()
            .map_err(|e| format!("Failed to construct HTTP client: {e}"))?;
        Ok(Self { http })
    }

    pub async fn fetch_health(
        &self,
        health_url: &str,
        bearer_token: &str,
    ) -> Result<HttpHealthResponse, String> {
        let resp = self
            .http
            .get(health_url)
            .bearer_auth(bearer_token)
            .send()
            .await
            .map_err(|e| format!("Health request failed: {e}"))?;

        if !resp.status().is_success() {
            return Err(format!("Health endpoint returned HTTP {}", resp.status()));
        }
        resp.json::<HttpHealthResponse>()
            .await
            .map_err(|e| format!("Invalid health JSON response: {e}"))
    }

    /// Performs a real MCP Streamable HTTP `initialize`, `notifications/initialized`,
    /// `tools/list`, and closes the temporary verification session cleanly.
    pub async fn verify_handshake_and_list_tools(
        &self,
        endpoint: &str,
        bearer_token: &str,
    ) -> Result<(McpHandshakeSummary, Vec<McpHttpToolDefinition>), String> {
        let init_payload = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": {
                    "name": "cemp-desktop-verifier",
                    "version": env!("CARGO_PKG_VERSION")
                }
            }
        });

        let init_resp = self
            .http
            .post(endpoint)
            .bearer_auth(bearer_token)
            .header("Accept", "application/json, text/event-stream")
            .header("Content-Type", "application/json")
            .json(&init_payload)
            .send()
            .await
            .map_err(|e| format!("MCP initialize request failed: {e}"))?;

        if !init_resp.status().is_success() {
            return Err(format!(
                "MCP initialize returned HTTP {}",
                init_resp.status()
            ));
        }

        let session_id = init_resp
            .headers()
            .get("mcp-session-id")
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| "MCP initialize response missing Mcp-Session-Id header".to_string())?
            .to_string();

        let init_text = init_resp
            .text()
            .await
            .map_err(|e| format!("Read MCP initialize body failed: {e}"))?;
        let init_json = parse_mcp_http_payload(&init_text)?;
        if let Some(err) = init_json.get("error") {
            return Err(format!("MCP initialize returned JSON-RPC error: {err}"));
        }

        let protocol_version = init_json["result"]["protocolVersion"]
            .as_str()
            .unwrap_or("unknown")
            .to_string();
        let server_name = init_json["result"]["serverInfo"]["name"]
            .as_str()
            .unwrap_or("cemp-mcp")
            .to_string();
        let server_version = init_json["result"]["serverInfo"]["version"]
            .as_str()
            .unwrap_or("unknown")
            .to_string();

        // Send notifications/initialized
        let notif_resp = self
            .http
            .post(endpoint)
            .bearer_auth(bearer_token)
            .header("Mcp-Session-Id", &session_id)
            .header("Accept", "application/json, text/event-stream")
            .header("Content-Type", "application/json")
            .json(&json!({
                "jsonrpc": "2.0",
                "method": "notifications/initialized"
            }))
            .send()
            .await
            .map_err(|e| format!("MCP notifications/initialized failed: {e}"))?;
        if !notif_resp.status().is_success() {
            let _ = self
                .close_session(endpoint, bearer_token, &session_id)
                .await;
            return Err(format!(
                "MCP notifications/initialized returned HTTP {}",
                notif_resp.status()
            ));
        }

        // Request tools/list
        let list_resp = self
            .http
            .post(endpoint)
            .bearer_auth(bearer_token)
            .header("Mcp-Session-Id", &session_id)
            .header("Accept", "application/json, text/event-stream")
            .header("Content-Type", "application/json")
            .json(&json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/list"
            }))
            .send()
            .await
            .map_err(|e| format!("MCP tools/list failed: {e}"))?;

        if !list_resp.status().is_success() {
            let _ = self
                .close_session(endpoint, bearer_token, &session_id)
                .await;
            return Err(format!(
                "MCP tools/list returned HTTP {}",
                list_resp.status()
            ));
        }

        let list_text = list_resp
            .text()
            .await
            .map_err(|e| format!("Read MCP tools/list body failed: {e}"))?;
        let list_json = parse_mcp_http_payload(&list_text)?;

        // Always close the temporary verification session cleanly
        let _ = self
            .close_session(endpoint, bearer_token, &session_id)
            .await;

        if let Some(err) = list_json.get("error") {
            return Err(format!("MCP tools/list returned JSON-RPC error: {err}"));
        }

        let tools_arr = list_json["result"]["tools"]
            .as_array()
            .ok_or_else(|| "MCP tools/list missing result.tools array".to_string())?;
        let mut parsed_tools = Vec::with_capacity(tools_arr.len());
        for t in tools_arr {
            let def: McpHttpToolDefinition = serde_json::from_value(t.clone())
                .map_err(|e| format!("Invalid tool schema item in tools/list: {e}"))?;
            parsed_tools.push(def);
        }

        let summary = McpHandshakeSummary {
            protocol_version,
            server_name,
            server_version,
            session_id,
            tool_count: parsed_tools.len(),
        };
        Ok((summary, parsed_tools))
    }

    async fn close_session(
        &self,
        endpoint: &str,
        bearer_token: &str,
        session_id: &str,
    ) -> Result<(), String> {
        let _ = self
            .http
            .delete(endpoint)
            .bearer_auth(bearer_token)
            .header("Mcp-Session-Id", session_id)
            .send()
            .await;
        Ok(())
    }
}

pub fn parse_mcp_http_payload(raw: &str) -> Result<Value, String> {
    let trimmed = raw.trim();
    if trimmed.starts_with('{') {
        return serde_json::from_str(trimmed)
            .map_err(|e| format!("Failed to parse JSON-RPC response: {e}"));
    }
    for line in trimmed.lines() {
        let line_t = line.trim();
        if let Some(data) = line_t.strip_prefix("data:") {
            let payload = data.trim();
            if !payload.is_empty() {
                return serde_json::from_str(payload)
                    .map_err(|e| format!("Failed to parse SSE JSON-RPC data payload: {e}"));
            }
        }
    }
    Err("Empty or unrecognized MCP HTTP response payload".to_string())
}
