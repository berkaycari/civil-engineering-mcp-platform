use cemp_mcp::{
    catalog, desktop_introspection,
    http_transport::{
        generate_http_token, run_http_server, HttpTransportConfig, DEFAULT_HTTP_HOST,
        ENV_HTTP_TOKEN,
    },
    resolve_profiles_arg, resolve_workspace_dir,
    stdio_transport::CempStdioTransport,
    tools, CempServer,
};
use rmcp::ServiceExt;
use std::env;
use std::path::PathBuf;

fn arg_value(args: &[String], flag: &str) -> Option<String> {
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        if arg == flag {
            return args.get(i + 1).cloned();
        }
        if let Some(val) = arg.strip_prefix(&format!("{flag}=")) {
            return Some(val.to_string());
        }
        i += 1;
    }
    None
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().collect();

    if args.contains(&"--version".to_string()) || args.contains(&"-V".to_string()) {
        println!("cemp-mcp {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    let workspace = resolve_workspace_dir(&args)?;

    // Quick CLI test flag support for diagnostics & desktop introspection
    if args.contains(&"--system-info".to_string()) {
        let report = tools::handle_system_info(&workspace);
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }

    let initial_profiles = match resolve_profiles_arg(&args)? {
        Some(profiles) => profiles,
        None => catalog::resolve_initial_profiles_from_env()?,
    };

    if args.contains(&"--catalog-json".to_string()) {
        let snapshot = desktop_introspection::build_catalog_snapshot(&workspace, &initial_profiles);
        println!("{}", serde_json::to_string_pretty(&snapshot)?);
        return Ok(());
    }

    if args.contains(&"--integrations-json".to_string()) {
        let report = desktop_introspection::build_integrations_report(&workspace).await;
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }

    let transport_mode = arg_value(&args, "--transport")
        .unwrap_or_else(|| "stdio".to_string())
        .to_ascii_lowercase();

    let active_names: Vec<&str> = initial_profiles.iter().map(|p| p.as_str()).collect();

    match transport_mode.as_str() {
        "http" | "streamable-http" | "streamable_http" => {
            let host = arg_value(&args, "--host").unwrap_or_else(|| DEFAULT_HTTP_HOST.to_string());
            let port: u16 = match arg_value(&args, "--port") {
                Some(raw) => raw
                    .parse::<u16>()
                    .map_err(|e| format!("Invalid --port '{raw}': {e}"))?,
                None => 0,
            };
            let allow_non_loopback = args.contains(&"--allow-non-loopback".to_string());
            let exit_on_stdin_eof = args.contains(&"--exit-on-stdin-eof".to_string());
            let ready_file = arg_value(&args, "--ready-file").map(PathBuf::from);
            let auth_token = match env::var(ENV_HTTP_TOKEN) {
                Ok(val) if !val.trim().is_empty() => val.trim().to_string(),
                _ => {
                    if args.contains(&"--generate-token".to_string()) {
                        generate_http_token()
                    } else {
                        return Err(format!(
                            "HTTP transport requires {ENV_HTTP_TOKEN} environment variable (or --generate-token)"
                        )
                        .into());
                    }
                }
            };

            eprintln!(
                "[cemp-mcp] Initializing CEMP MCP Streamable HTTP server (version {}) with workspace: {}, profiles: [{}]",
                env!("CARGO_PKG_VERSION"),
                workspace.display(),
                active_names.join(", ")
            );

            run_http_server(HttpTransportConfig {
                host,
                port,
                workspace,
                initial_profiles,
                auth_token,
                allow_non_loopback,
                exit_on_stdin_eof,
                ready_file,
            })
            .await?;
        }
        "stdio" => {
            // Diagnostic messages are written to stderr, preserving stdout for MCP JSON-RPC
            eprintln!(
                "[cemp-mcp] Initializing CEMP MCP server (version {}) with workspace: {}, profiles: [{}]",
                env!("CARGO_PKG_VERSION"),
                workspace.display(),
                active_names.join(", ")
            );

            let transport = CempStdioTransport::stdio();
            let server =
                CempServer::with_profiles(workspace, initial_profiles).with_stdio_tool_stats();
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
        }
        other => {
            return Err(
                format!("Unsupported --transport '{other}'; expected 'stdio' or 'http'").into(),
            );
        }
    }

    Ok(())
}
