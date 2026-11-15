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
    #[cfg(debug_assertions)]
    cemp_project::security::set_test_approval_signing_key(Some(vec![0x42u8; 32]))
        .expect("configure test signing key");
    #[cfg(not(debug_assertions))]
    std::env::set_var(
        cemp_project::security::ENV_PLATFORM_APPROVAL_KEY,
        "cemp_test_approval_secret_key_32_bytes_long!",
    );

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
    assert!(tool_names.contains(&"cemp_dxf_quantity_preview".to_string()));
    assert!(tool_names.contains(&"cemp_dxf_quantity_apply".to_string()));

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

    // 8. End-to-end JSON-RPC call to cemp_dxf_quantity_preview and cemp_dxf_quantity_apply
    let fixture = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/cemp-dxf/tests/fixtures/minimal_line_mm.dxf");
    fs::copy(&fixture, test_dir.join("plan.dxf"))?;

    let preview_args = serde_json::json!({
        "input_file": "plan.dxf",
        "output_file": "takeoff_schedule.xlsx",
        "worksheet": "Quantities",
        "selected_layers": ["GRID_LINES"],
        "recipes": [
            {
                "layer": "GRID_LINES",
                "operation": {
                    "type": "direct_geometry",
                    "measurement": "length"
                }
            }
        ],
        "expected_totals": [
            {
                "quantity_type": "length",
                "value": 4.0,
                "unit": "m"
            }
        ]
    });
    let preview_call = client
        .call_tool(CallToolRequestParam {
            name: "cemp_dxf_quantity_preview".into(),
            arguments: Some(preview_args.as_object().unwrap().clone()),
        })
        .await?;
    assert_eq!(preview_call.is_error, Some(false));
    let preview_json: serde_json::Value =
        serde_json::from_str(&preview_call.content[0].as_text().unwrap().text)?;
    let preview_token = preview_json["preview_token"]
        .as_str()
        .expect("preview_token must be returned")
        .to_string();
    assert!(preview_token.starts_with("cemp.ptok.v1."));
    assert_eq!(preview_json["can_apply"], serde_json::Value::Bool(true));
    assert!(!test_dir.join("takeoff_schedule.xlsx").exists());

    // Apply without approval over MCP protocol must return is_error=true
    let unapproved_apply_args = serde_json::json!({
        "input_file": "plan.dxf",
        "output_file": "takeoff_schedule.xlsx",
        "worksheet": "Quantities",
        "selected_layers": ["GRID_LINES"],
        "recipes": [
            {
                "layer": "GRID_LINES",
                "operation": {
                    "type": "direct_geometry",
                    "measurement": "length"
                }
            }
        ],
        "expected_totals": [
            {
                "quantity_type": "length",
                "value": 4.0,
                "unit": "m"
            }
        ],
        "preview_token": preview_token,
        "approved": false
    });
    let unapproved_call = client
        .call_tool(CallToolRequestParam {
            name: "cemp_dxf_quantity_apply".into(),
            arguments: Some(unapproved_apply_args.as_object().unwrap().clone()),
        })
        .await?;
    assert_eq!(unapproved_call.is_error, Some(true));
    assert!(!test_dir.join("takeoff_schedule.xlsx").exists());

    // Apply with explicit approval over MCP protocol must succeed and register ScheduleXlsx
    let approved_apply_args = serde_json::json!({
        "input_file": "plan.dxf",
        "output_file": "takeoff_schedule.xlsx",
        "worksheet": "Quantities",
        "selected_layers": ["GRID_LINES"],
        "recipes": [
            {
                "layer": "GRID_LINES",
                "operation": {
                    "type": "direct_geometry",
                    "measurement": "length"
                }
            }
        ],
        "expected_totals": [
            {
                "quantity_type": "length",
                "value": 4.0,
                "unit": "m"
            }
        ],
        "preview_token": preview_token,
        "approved": true
    });
    let approved_call = client
        .call_tool(CallToolRequestParam {
            name: "cemp_dxf_quantity_apply".into(),
            arguments: Some(approved_apply_args.as_object().unwrap().clone()),
        })
        .await?;
    assert_eq!(approved_call.is_error, Some(false));
    let apply_json: serde_json::Value =
        serde_json::from_str(&approved_call.content[0].as_text().unwrap().text)?;
    assert_eq!(apply_json["committed"], serde_json::Value::Bool(true));
    assert_eq!(
        apply_json["readback_verified"],
        serde_json::Value::Bool(true)
    );
    assert_eq!(
        apply_json["quantity_report_readback_verified"],
        serde_json::Value::Bool(true)
    );
    assert_eq!(
        apply_json["manifest_registered"],
        serde_json::Value::Bool(true)
    );
    assert!(test_dir.join("takeoff_schedule.xlsx").exists());

    // Verify manifest after apply
    let verify_after = client
        .call_tool(CallToolRequestParam {
            name: "cemp_manifest_verify".into(),
            arguments: None,
        })
        .await?;
    assert_eq!(verify_after.is_error, Some(false));
    let verify_after_text = verify_after.content[0].as_text().unwrap();
    assert!(verify_after_text.text.contains("\"is_all_valid\": true"));
    assert!(verify_after_text.text.contains("takeoff_schedule.xlsx"));

    // Closing the client transport should let the server finish its waiting loop.
    let _client_quit_reason = client.cancel().await?;
    server_handle.await??;
    let _ = fs::remove_dir_all(&test_dir);
    Ok(())
}
