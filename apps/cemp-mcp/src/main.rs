use cemp_mcp::{resolve_workspace_dir, stdio_transport::CempStdioTransport, tools, CempServer};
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
        "[cemp-mcp] Initializing CEMP MCP server (version {}) with workspace: {}",
        env!("CARGO_PKG_VERSION"),
        workspace.display()
    );

    let transport = CempStdioTransport::stdio();
    let server = CempServer::new(workspace);
    let service = server.serve(transport).await?;
    let ct = service.cancellation_token();
    let mut wait_handle = tokio::spawn(async move { service.waiting().await });

    tokio::select! {
        res = &mut wait_handle => {
            res??;
        }
        sig = tokio::signal::ctrl_c() => {
            if let Err(err) = sig {
                eprintln!("[cemp-mcp] Failed to listen for Ctrl+C: {err}");
            } else {
                eprintln!("[cemp-mcp] Shutdown signal received; stopping server.");
            }
            ct.cancel();
            let _ = wait_handle.await;
        }
    }

    Ok(())
}
