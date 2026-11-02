use cemp_mcp::CempServer;
use rmcp::{
    model::{CallToolRequestParam, ClientInfo},
    ClientHandler, ServiceExt,
};
use std::fs;

#[derive(Debug, Clone, Default)]
struct TestClientHandler;

impl ClientHandler for TestClientHandler {
    fn get_info(&self) -> ClientInfo {
        ClientInfo::default()
    }
}

#[tokio::test]
async fn test_full_mcp_protocol_lifecycle_and_tools(
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let test_dir = std::env::temp_dir().join(format!("cemp_mcp_proto_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&test_dir)?;

    // Create an in-memory duplex transport pair for genuine JSON-RPC protocol exchange
    let (server_transport, client_transport) = tokio::io::duplex(8192);

    let server = CempServer::new(test_dir.clone());
    let server_handle = tokio::spawn(async move {
        let service = server.serve(server_transport).await?;
        service.waiting().await?;
        Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
    });

    let client_handler = TestClientHandler;
    let client = client_handler.serve(client_transport).await?;

    // 1. Handshake & Server Info
    let server_info = client
        .peer_info()
        .expect("Peer info must be present after handshake");
    assert!(server_info.instructions.as_ref().unwrap().contains("CEMP"));
    assert!(server_info.capabilities.tools.is_some());

    // 2. tools/list verification
    let tools_list = client.list_tools(None).await?;
    let tool_names: Vec<String> = tools_list
        .tools
        .iter()
        .map(|t| t.name.to_string())
        .collect();
    assert!(tool_names.contains(&"cemp_system_info".to_string()));
    assert!(tool_names.contains(&"cemp_project_init".to_string()));
    assert!(tool_names.contains(&"cemp_manifest_verify".to_string()));

    // 3. Call cemp_system_info tool
    let sys_call = client
        .call_tool(CallToolRequestParam {
            name: "cemp_system_info".into(),
            arguments: None,
        })
        .await?;
    assert_eq!(sys_call.is_error, Some(false));
    let sys_text = sys_call.content[0].as_text().unwrap();
    assert!(sys_text.text.contains("\"os\":"));
    assert!(sys_text.text.contains("\"cemp_version\":"));

    // 4. Call cemp_project_init tool with valid parameters
    let init_args = serde_json::json!({
        "project_name": "Suspension Bridge 2026",
        "unit_preset": "SI_MM_N"
    });
    let init_call = client
        .call_tool(CallToolRequestParam {
            name: "cemp_project_init".into(),
            arguments: Some(init_args.as_object().unwrap().clone()),
        })
        .await?;
    assert_eq!(init_call.is_error, Some(false));
    let init_text = init_call.content[0].as_text().unwrap();
    assert!(init_text.text.contains("Suspension Bridge 2026"));
    assert!(test_dir.join("cemp_project.json").exists());
    assert!(test_dir.join("manifest.json").exists());

    // 5. Call cemp_manifest_verify tool
    let verify_call = client
        .call_tool(CallToolRequestParam {
            name: "cemp_manifest_verify".into(),
            arguments: None,
        })
        .await?;
    assert_eq!(verify_call.is_error, Some(false));
    let verify_text = verify_call.content[0].as_text().unwrap();
    assert!(verify_text.text.contains("\"is_all_valid\": true"));

    // 6. Test invalid unit preset error response
    let invalid_preset_args = serde_json::json!({
        "project_name": "Invalid Test",
        "unit_preset": "UNKNOWN_PRESET_XYZ"
    });
    let invalid_call = client
        .call_tool(CallToolRequestParam {
            name: "cemp_project_init".into(),
            arguments: Some(invalid_preset_args.as_object().unwrap().clone()),
        })
        .await?;
    assert_eq!(invalid_call.is_error, Some(true));
    let err_text = invalid_call.content[0].as_text().unwrap();
    assert!(err_text.text.contains("Unit preset validation failed"));

    // 7. Test overwrite rejection error response
    let overwrite_args = serde_json::json!({
        "project_name": "Second Bridge Attempt",
        "unit_preset": "SI_MM_N"
    });
    let overwrite_call = client
        .call_tool(CallToolRequestParam {
            name: "cemp_project_init".into(),
            arguments: Some(overwrite_args.as_object().unwrap().clone()),
        })
        .await?;
    assert_eq!(overwrite_call.is_error, Some(true));
    let ow_err_text = overwrite_call.content[0].as_text().unwrap();
    assert!(ow_err_text.text.contains("already exists at path"));

    // Closing the client transport should let the server finish its waiting loop.
    let _client_quit_reason = client.cancel().await?;
    server_handle.await??;
    let _ = fs::remove_dir_all(&test_dir);
    Ok(())
}
