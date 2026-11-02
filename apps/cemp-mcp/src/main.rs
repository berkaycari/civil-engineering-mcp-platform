use rmcp::{
    handler::server::{router::tool::ToolRouter, tool::Parameters},
    model::{CallToolResult, Content, ServerCapabilities, ServerInfo},
    tool, tool_handler, tool_router, ErrorData as McpError, ServerHandler, ServiceExt,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::env;
use std::future::Future;
use std::path::PathBuf;

mod tools;

#[derive(Clone)]
pub struct CempServer {
    workspace: PathBuf,
    tool_router: ToolRouter<Self>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ProjectInitParams {
    /// Engineering project name (e.g., 'Portal Frame Warehouse')
    pub project_name: String,
    /// Preferred unit system: 'SI_MM_N' (default) or 'SI_M_KN'
    pub unit_preset: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ManifestVerifyParams {
    /// Relative path to manifest file (defaults to 'manifest.json')
    pub manifest_file: Option<String>,
}

#[tool_router(router = tool_router)]
impl CempServer {
    pub fn new(workspace: PathBuf) -> Self {
        Self {
            workspace,
            tool_router: Self::tool_router(),
        }
    }

    #[tool(
        name = "cemp_system_info",
        description = "Inspect host environment, toolchain, installed engineering software (AutoCAD, SAP2000), and CEMP capabilities."
    )]
    async fn cemp_system_info(&self) -> Result<CallToolResult, McpError> {
        let report = tools::handle_system_info(&self.workspace);
        let text = serde_json::to_string_pretty(&report).unwrap_or_default();
        Ok(CallToolResult::success(vec![Content::text(text)]))
    }

    #[tool(
        name = "cemp_project_init",
        description = "Initialize a new civil/structural project definition with deterministic canonical ID, revision 1, and initial manifest."
    )]
    async fn cemp_project_init(
        &self,
        params: Parameters<ProjectInitParams>,
    ) -> Result<CallToolResult, McpError> {
        let p = params.0;
        match tools::handle_project_init(&self.workspace, &p.project_name, p.unit_preset.as_deref())
        {
            Ok(res) => {
                let text = serde_json::to_string_pretty(&res).unwrap_or_default();
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(err) => Ok(CallToolResult::error(vec![Content::text(format!(
                "Project init failed: {err}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_manifest_verify",
        description = "Verify SHA-256 integrity and stale status of all generated project artifacts (DXF, XLSX, SDB) against manifest."
    )]
    async fn cemp_manifest_verify(
        &self,
        params: Parameters<ManifestVerifyParams>,
    ) -> Result<CallToolResult, McpError> {
        let p = params.0;
        match tools::handle_manifest_verify(&self.workspace, p.manifest_file.as_deref()) {
            Ok(report) => {
                let text = serde_json::to_string_pretty(&report).unwrap_or_default();
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(err) => Ok(CallToolResult::error(vec![Content::text(format!(
                "Manifest verification failed: {err}"
            ))])),
        }
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for CempServer {
    fn get_info(&self) -> ServerInfo {
        ServerInfo {
            instructions: Some(
                "CEMP (Civil Engineering MCP Platform) - Deterministic civil & structural automation server."
                    .into(),
            ),
            capabilities: ServerCapabilities::builder().enable_tools().build(),
            ..Default::default()
        }
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().collect();
    let current_dir = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));

    // Quick CLI test flag support for diagnostics
    if args.contains(&"--system-info".to_string()) {
        let report = tools::handle_system_info(&current_dir);
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }

    let transport = (tokio::io::stdin(), tokio::io::stdout());
    let server = CempServer::new(current_dir);
    let service = server.serve(transport).await?;
    service.waiting().await?;

    Ok(())
}
