use cemp_mcp::{resolve_workspace_dir, tools, CempServer};
use rmcp::ServiceExt;
use std::env;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().collect();
    let workspace = resolve_workspace_dir(&args)?;

    // Quick CLI test flag support for diagnostics
    if args.contains(&"--system-info".to_string()) {
        let report = tools::handle_system_info(&workspace);
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }

    // Diagnostic messages are written to stderr, preserving stdout for MCP JSON-RPC
    eprintln!(
        "[cemp-mcp] Initializing CEMP MCP server (version 0.1.0) with workspace: {}",
        workspace.display()
    );

    let transport = (tokio::io::stdin(), tokio::io::stdout());
    let server = CempServer::new(workspace);
    let service = server.serve(transport).await?;
    service.waiting().await?;

    Ok(())
}
