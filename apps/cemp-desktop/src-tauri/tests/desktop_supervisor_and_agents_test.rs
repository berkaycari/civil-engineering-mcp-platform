use cemp_desktop_lib::agents::{
    self, antigravity, create_config_backup, read_existing_json_object, restore_backup,
    AgentClientId,
};
use cemp_desktop_lib::state::{
    load_or_init_settings, redact_secrets, validate_settings, AgentScope, DesktopLogStore,
    DesktopPaths, DesktopSettings,
};
use cemp_desktop_lib::supervisor::{ServerLifecycleState, ServerSupervisor};
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use tempfile::TempDir;

fn test_paths(root: &TempDir) -> DesktopPaths {
    let base = root.path().to_path_buf();
    let cfg = base.join("config");
    let data = base.join("data");
    let logs = data.join("logs");
    let backups = data.join("backups");
    fs::create_dir_all(&cfg).unwrap();
    fs::create_dir_all(&logs).unwrap();
    fs::create_dir_all(&backups).unwrap();
    DesktopPaths {
        config_dir: cfg.clone(),
        data_dir: data,
        log_dir: logs,
        settings_file: cfg.join("settings.json"),
        token_file: cfg.join("mcp-http-token.secret"),
        approval_key_file: cfg.join("approval-signing-key.secret"),
        backups_dir: backups,
        resource_dir: None,
    }
}

fn live_server_test_paths(root: &TempDir) -> DesktopPaths {
    static BINARY: OnceLock<PathBuf> = OnceLock::new();
    let binary = BINARY.get_or_init(|| {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let repo_root = manifest_dir.ancestors().nth(3).unwrap();
        let target = repo_root.join("target");
        let status = std::process::Command::new("cargo")
            .args([
                "build",
                "--locked",
                "-p",
                "cemp-mcp",
                "--bin",
                "cemp-mcp",
                "--target-dir",
            ])
            .arg(&target)
            .current_dir(repo_root)
            .status()
            .expect("build cemp-mcp binary");
        assert!(status.success(), "cargo build cemp-mcp must succeed");
        target
            .join("debug")
            .join(format!("cemp-mcp{}", std::env::consts::EXE_SUFFIX))
    });

    let mut paths = test_paths(root);
    assert!(binary.is_file(), "MCP test binary must exist");
    paths.resource_dir = Some(binary.parent().unwrap().to_owned());
    paths
}

#[test]
fn secret_redaction_strips_tokens_and_keys() {
    let token = "0123456789abcdef0123456789abcdef";
    let input = format!(
        "Authorization: Bearer {token} failed on CEMP_RFEM_API_KEY=supersecret99 and CEMP_APPROVAL_KEY=approvalsecretkey12345678901234567890"
    );
    let redacted = redact_secrets(&input, &[token]);
    assert!(!redacted.contains(token));
    assert!(!redacted.contains("supersecret99"));
    assert!(!redacted.contains("approvalsecretkey12345678901234567890"));
    assert!(redacted.contains("[REDACTED]"));
}

#[test]
fn settings_validation_rejects_relative_workspace_and_privileged_port() {
    let mut s = DesktopSettings {
        workspace_path: "relative/path".to_string(),
        ..Default::default()
    };
    assert!(validate_settings(&s).is_err());

    let tmp = TempDir::new().unwrap();
    s.workspace_path = tmp.path().to_string_lossy().to_string();
    s.auto_port = false;
    s.http_port = 80;
    assert!(validate_settings(&s).is_err());

    s.http_port = 43120;
    let valid = validate_settings(&s).unwrap();
    assert!(PathBuf::from(&valid.workspace_path).is_dir());
}

#[tokio::test]
async fn new_desktop_session_counts_only_new_stdio_calls_with_http_stopped() {
    let root = TempDir::new().unwrap();
    let paths = test_paths(&root);
    let logs = DesktopLogStore::new(&paths.log_dir);
    let file = paths.config_dir.join("stdio-tool-counts.json");
    fs::write(&file, br#"{"cemp_system_info":9,"cemp_project_list":3}"#).unwrap();
    let supervisor = ServerSupervisor::new(
        paths.clone(),
        logs.clone(),
        &DesktopSettings::default(),
        Arc::new(|_| {}),
        Arc::new(|_| {}),
    );
    assert!(supervisor.status().await.stdio_tool_call_counts.is_empty());
    fs::write(&file, br#"{"cemp_system_info":10,"cemp_project_list":3}"#).unwrap();
    for _ in 0..2 {
        let snapshot = supervisor.status().await;
        assert_eq!(snapshot.state, ServerLifecycleState::Stopped);
        assert_eq!(snapshot.total_tool_calls, 0);
        assert!(snapshot.tool_call_counts.is_empty());
        assert_eq!(
            snapshot.stdio_tool_call_counts,
            [cemp_mcp::ToolCallCount {
                tool_name: "cemp_system_info".into(),
                count: 1
            }]
        );
    }
    let next_session = ServerSupervisor::new(
        paths,
        logs,
        &DesktopSettings::default(),
        Arc::new(|_| {}),
        Arc::new(|_| {}),
    );
    assert!(next_session
        .status()
        .await
        .stdio_tool_call_counts
        .is_empty());
    assert_eq!(
        fs::read(&file).unwrap(),
        br#"{"cemp_system_info":10,"cemp_project_list":3}"#,
    );
}

#[tokio::test]
async fn real_server_supervisor_lifecycle_start_verify_restart_stop_and_antigravity_flow() {
    let root = TempDir::new().unwrap();
    let workspace = root.path().join("eng-workspace");
    fs::create_dir_all(&workspace).unwrap();

    let paths = live_server_test_paths(&root);
    let logs = DesktopLogStore::new(&paths.log_dir);
    let settings = DesktopSettings {
        workspace_path: workspace.to_string_lossy().to_string(),
        profiles: vec!["core".to_owned()],
        auto_port: true,
        ..Default::default()
    };
    let settings = validate_settings(&settings).unwrap();

    let supervisor = ServerSupervisor::new(
        paths.clone(),
        logs.clone(),
        &settings,
        Arc::new(|_| {}),
        Arc::new(|_| {}),
    );

    assert_eq!(
        supervisor.status().await.state,
        ServerLifecycleState::Stopped
    );

    // 1. Start server -> verifies /health + MCP initialize + tools/list before RUNNING
    let running = supervisor.start(&settings).await.expect("start server");
    assert_eq!(running.state, ServerLifecycleState::Running);
    let has_env_approval_key = ["CEMP_APPROVAL_KEY", "CEMP_RFEM_APPROVAL_KEY"]
        .iter()
        .any(|k| std::env::var(k).is_ok_and(|v| v.trim().len() >= 32));
    if !has_env_approval_key {
        let approval_key = fs::read_to_string(&paths.approval_key_file)
            .expect("approval_signing_key file created on server start");
        assert!(
            approval_key.trim().len() >= 32,
            "approval signing key must be >= 32 bytes"
        );
    }
    let endpoint = running.endpoint.clone().expect("endpoint");
    assert!(endpoint.starts_with("http://127.0.0.1:"));
    assert!(endpoint.ends_with("/mcp"));
    assert!(running.pid.is_some());
    assert_eq!(running.active_profiles, settings.profiles);
    assert!(
        running.verified_tool_count.unwrap_or(0) >= 5
            && running.verified_tool_count.unwrap_or(0) < 40,
        "focused core startup should expose compact core toolset, got {:?}",
        running.verified_tool_count
    );

    // 2. Duplicate start must be rejected
    let dup_err = supervisor
        .start(&settings)
        .await
        .expect_err("duplicate start rejected");
    assert!(dup_err.contains("already running"));

    // 3. Antigravity workspace config merge preserves unrelated entries, creates backup, validates, and disconnects cleanly
    let agy_ws_cfg = antigravity::antigravity_workspace_config_path(&workspace);
    fs::create_dir_all(agy_ws_cfg.parent().unwrap()).unwrap();
    let pre_existing = json!({
        "mcpServers": {
            "existing-unrelated": {
                "command": "node",
                "args": ["server.js"]
            }
        }
    });
    fs::write(
        &agy_ws_cfg,
        serde_json::to_string_pretty(&pre_existing).unwrap(),
    )
    .unwrap();

    // Unauthorized connect must be rejected
    let token = supervisor.auth_token().await.unwrap();
    let baseline = supervisor.status().await;
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(5))
        .build()
        .unwrap();
    let post = |payload: Value| {
        client
            .post(&endpoint)
            .bearer_auth(&token)
            .header("Accept", "application/json, text/event-stream")
            .json(&payload)
    };
    let init = post(json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {
            "protocolVersion": "2025-03-26", "capabilities": {},
            "clientInfo": {"name": "desktop-counter-test", "version": "1"}
        }
    }))
    .send()
    .await
    .unwrap()
    .error_for_status()
    .unwrap();
    let session = init.headers()["mcp-session-id"]
        .to_str()
        .unwrap()
        .to_owned();
    cemp_desktop_lib::mcp_client::parse_mcp_http_payload(&init.text().await.unwrap()).unwrap();
    let session_post = |payload| post(payload).header("Mcp-Session-Id", &session);
    let notification =
        session_post(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
            .send()
            .await
            .unwrap();
    assert_eq!(notification.status(), reqwest::StatusCode::ACCEPTED);
    let listed = session_post(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    let tools = cemp_desktop_lib::mcp_client::parse_mcp_http_payload(&listed).unwrap();
    assert!(tools["result"]["tools"].is_array());
    let called = session_post(json!({
        "jsonrpc": "2.0", "id": 3, "method": "tools/call",
        "params": {"name": "cemp_system_info", "arguments": {}}
    }))
    .send()
    .await
    .unwrap()
    .text()
    .await
    .unwrap();
    let result = cemp_desktop_lib::mcp_client::parse_mcp_http_payload(&called).unwrap();
    assert_eq!(result["result"]["isError"], false);
    let telemetry = supervisor.status().await;
    assert_eq!(telemetry.pid, baseline.pid);
    assert_eq!(telemetry.total_tool_calls, baseline.total_tool_calls + 1);
    assert_eq!(
        telemetry.tool_call_counts,
        [cemp_mcp::ToolCallCount {
            tool_name: "cemp_system_info".into(),
            count: 1
        }]
    );
    assert!(telemetry.stdio_tool_call_counts.is_empty());
    client
        .delete(&endpoint)
        .bearer_auth(&token)
        .header("Mcp-Session-Id", &session)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();

    let unauth_res = agents::connect_client(
        &agents::ConnectAgentRequest {
            client_id: AgentClientId::Antigravity,
            scope: AgentScope::Workspace,
            workspace_path: settings.workspace_path.clone(),
            server_name: Some("cemp".to_string()),
            authorized: false,
            overwrite_existing: false,
            prefer_codex_http: false,
            config_path_override: None,
        },
        &paths,
        &settings,
        &running,
        &token,
        &logs,
    );
    assert!(unauth_res.is_err());

    // Authorized connect merges cemp entry safely
    let conn = agents::connect_client(
        &agents::ConnectAgentRequest {
            client_id: AgentClientId::Antigravity,
            scope: AgentScope::Workspace,
            workspace_path: settings.workspace_path.clone(),
            server_name: Some("cemp".to_string()),
            authorized: true,
            overwrite_existing: false,
            prefer_codex_http: false,
            config_path_override: None,
        },
        &paths,
        &settings,
        &running,
        &token,
        &logs,
    )
    .expect("connect antigravity");
    assert_eq!(conn.action_taken, "installed");

    let merged = read_existing_json_object(&agy_ws_cfg).unwrap();
    let servers = merged["mcpServers"].as_object().unwrap();
    assert!(servers.contains_key("existing-unrelated"));
    assert_eq!(
        servers["cemp"]["serverUrl"],
        Value::String(endpoint.clone())
    );
    assert_eq!(
        servers["cemp"]["headers"]["Authorization"],
        Value::String(format!("Bearer {token}"))
    );

    // Duplicate connect without overwrite_existing must reject rather than creating duplicates
    let dup_agent = agents::connect_client(
        &agents::ConnectAgentRequest {
            client_id: AgentClientId::Antigravity,
            scope: AgentScope::Workspace,
            workspace_path: settings.workspace_path.clone(),
            server_name: Some("cemp".to_string()),
            authorized: true,
            overwrite_existing: false,
            prefer_codex_http: false,
            config_path_override: None,
        },
        &paths,
        &settings,
        &running,
        &token,
        &logs,
    );
    assert!(dup_agent.is_err());
    assert!(dup_agent.err().unwrap().contains("CONFLICT"));

    // Validate configuration report
    let validation = agents::validate_client_config(
        AgentClientId::Antigravity,
        AgentScope::Workspace,
        &workspace,
        "cemp",
        &running,
    );
    assert!(validation.valid_json);
    assert!(validation.has_cemp_entry);
    assert!(validation.entry_matches_server);
    assert_eq!(validation.unrelated_entries, vec!["existing-unrelated"]);

    // Disconnect removes only CEMP entry and preserves unrelated entries
    let disconn = agents::disconnect_client(
        &agents::DisconnectAgentRequest {
            client_id: AgentClientId::Antigravity,
            scope: AgentScope::Workspace,
            workspace_path: settings.workspace_path.clone(),
            server_name: Some("cemp".to_string()),
            authorized: true,
            config_path_override: None,
        },
        &paths,
        &settings,
        &running,
        &logs,
    )
    .expect("disconnect antigravity");
    assert_eq!(disconn.action_taken, "disconnected");
    let after_disc = read_existing_json_object(&agy_ws_cfg).unwrap();
    let after_servers = after_disc["mcpServers"].as_object().unwrap();
    assert!(!after_servers.contains_key("cemp"));
    assert!(after_servers.contains_key("existing-unrelated"));

    // Restore backup brings back the pre-disconnect state
    let restored = restore_backup(&disconn.backup.backup_id, &paths.backups_dir, &logs)
        .expect("restore backup");
    assert_eq!(restored.backup_id, disconn.backup.backup_id);
    let after_restore = read_existing_json_object(&agy_ws_cfg).unwrap();
    assert!(after_restore["mcpServers"]
        .as_object()
        .unwrap()
        .contains_key("cemp"));

    // Verify token never appeared in desktop logs
    for entry in logs.list() {
        assert!(!entry.message.contains(&token));
        if let Some(d) = entry.details {
            assert!(!d.contains(&token));
        }
    }

    // 4. Restart server cleanly replaces PID without duplicate processes
    let restarted = supervisor.restart(&settings).await.expect("restart server");
    assert_eq!(restarted.state, ServerLifecycleState::Running);
    assert_ne!(restarted.pid, running.pid);

    // 5. Stop server cleanly transitions to STOPPED
    let stopped = supervisor.stop().await.expect("stop server");
    assert_eq!(stopped.state, ServerLifecycleState::Stopped);
    assert!(stopped.pid.is_none());

    // 6. Backup helper sanity check for non-existent target
    let missing = root.path().join("nonexistent-config.json");
    let bak = create_config_backup(AgentClientId::Cursor, &missing, &paths.backups_dir).unwrap();
    assert!(!bak.existed_before);
}

#[test]
fn packaged_binary_discovery_prefers_resource_dir_without_dev_tools() {
    let root = TempDir::new().unwrap();
    let res_dir = root.path().join("resources");
    let staged_bin_dir = res_dir.join("staged").join("bin");
    fs::create_dir_all(&staged_bin_dir).unwrap();
    let exe_name = if cfg!(windows) {
        "cemp-mcp.exe"
    } else {
        "cemp-mcp"
    };
    let fake_bin = staged_bin_dir.join(exe_name);
    fs::write(&fake_bin, b"binary-placeholder").unwrap();

    let mut paths = test_paths(&root);
    paths.resource_dir = Some(res_dir);

    let resolved = cemp_desktop_lib::supervisor::resolve_cemp_mcp_binary(&paths)
        .expect("resolve packaged binary");
    assert_eq!(resolved.path, fake_bin);
    assert_eq!(resolved.source, "packaged:staged/bin");
}

#[test]
fn cursor_and_vscode_merge_preserve_unrelated_and_disconnect() {
    let root = TempDir::new().unwrap();
    let workspace = root.path().join("ws");
    fs::create_dir_all(&workspace).unwrap();
    let paths = test_paths(&root);
    let logs = DesktopLogStore::new(&paths.log_dir);
    let settings = DesktopSettings {
        workspace_path: workspace.to_string_lossy().to_string(),
        ..Default::default()
    };
    let settings = validate_settings(&settings).unwrap();

    let status = cemp_desktop_lib::supervisor::ServerStatusSnapshot {
        state: ServerLifecycleState::Running,
        transport: "streamable_http".to_string(),
        endpoint: Some("http://127.0.0.1:44444/mcp".to_string()),
        health_url: Some("http://127.0.0.1:44444/health".to_string()),
        pid: Some(9999),
        cemp_version: "0.1.0".to_string(),
        binary_path: None,
        binary_source: "test".to_string(),
        workspace_path: settings.workspace_path.clone(),
        active_profiles: settings.profiles.clone(),
        uptime_seconds: Some(1),
        started_at: None,
        last_message: None,
        last_error: None,
        connected_sessions: 0,
        active_sessions: Vec::new(),
        total_tool_calls: 0,
        tool_call_counts: Vec::new(),
        stdio_tool_call_counts: Vec::new(),
        verified_tool_count: Some(88),
        protocol_version: Some("2025-03-26".to_string()),
    };

    // Pre-populate .cursor/mcp.json and .vscode/mcp.json
    let cursor_cfg = workspace.join(".cursor").join("mcp.json");
    fs::create_dir_all(cursor_cfg.parent().unwrap()).unwrap();
    fs::write(
        &cursor_cfg,
        r#"{"mcpServers":{"other":{"command":"echo"}}}"#,
    )
    .unwrap();

    let vscode_cfg = workspace.join(".vscode").join("mcp.json");
    fs::create_dir_all(vscode_cfg.parent().unwrap()).unwrap();
    fs::write(
        &vscode_cfg,
        r#"{"servers":{"other-vsc":{"type":"stdio","command":"echo"}}}"#,
    )
    .unwrap();

    let token = "abcdef0123456789abcdef0123456789";

    agents::connect_client(
        &agents::ConnectAgentRequest {
            client_id: AgentClientId::Cursor,
            scope: AgentScope::Workspace,
            workspace_path: settings.workspace_path.clone(),
            server_name: Some("cemp".to_string()),
            authorized: true,
            overwrite_existing: false,
            prefer_codex_http: false,
            config_path_override: None,
        },
        &paths,
        &settings,
        &status,
        token,
        &logs,
    )
    .expect("connect cursor");
    let c_obj = read_existing_json_object(&cursor_cfg).unwrap();
    assert!(c_obj["mcpServers"]["other"].is_object());
    assert_eq!(
        c_obj["mcpServers"]["cemp"]["url"],
        "http://127.0.0.1:44444/mcp"
    );

    agents::connect_client(
        &agents::ConnectAgentRequest {
            client_id: AgentClientId::Vscode,
            scope: AgentScope::Workspace,
            workspace_path: settings.workspace_path.clone(),
            server_name: Some("cemp".to_string()),
            authorized: true,
            overwrite_existing: false,
            prefer_codex_http: false,
            config_path_override: None,
        },
        &paths,
        &settings,
        &status,
        token,
        &logs,
    )
    .expect("connect vscode");
    let v_obj = read_existing_json_object(&vscode_cfg).unwrap();
    assert!(v_obj["servers"]["other-vsc"].is_object());
    assert_eq!(v_obj["servers"]["cemp"]["type"], "http");
    assert_eq!(
        v_obj["servers"]["cemp"]["url"],
        "http://127.0.0.1:44444/mcp"
    );

    agents::disconnect_client(
        &agents::DisconnectAgentRequest {
            client_id: AgentClientId::Vscode,
            scope: AgentScope::Workspace,
            workspace_path: settings.workspace_path.clone(),
            server_name: Some("cemp".to_string()),
            authorized: true,
            config_path_override: None,
        },
        &paths,
        &settings,
        &status,
        &logs,
    )
    .expect("disconnect vscode");
    let v_after = read_existing_json_object(&vscode_cfg).unwrap();
    assert!(!v_after["servers"].as_object().unwrap().contains_key("cemp"));
    assert!(v_after["servers"]["other-vsc"].is_object());
}

#[tokio::test]
async fn unexpected_server_exit_is_detected_and_reported_as_failed() {
    let root = TempDir::new().unwrap();
    let workspace = root.path().join("crash-ws");
    fs::create_dir_all(&workspace).unwrap();

    let paths = live_server_test_paths(&root);
    let logs = DesktopLogStore::new(&paths.log_dir);
    let settings = DesktopSettings {
        workspace_path: workspace.to_string_lossy().to_string(),
        auto_port: true,
        ..Default::default()
    };
    let settings = validate_settings(&settings).unwrap();

    let supervisor =
        ServerSupervisor::new(paths, logs, &settings, Arc::new(|_| {}), Arc::new(|_| {}));

    let running = supervisor.start(&settings).await.expect("start server");
    let pid = running.pid.expect("running pid");

    // Simulate unexpected external termination of the managed server process
    #[cfg(windows)]
    {
        use windows_sys::Win32::{
            Foundation::CloseHandle,
            System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE},
        };

        // SAFETY: The PID is from the running test supervisor. The handle is
        // checked before use and closed after requesting process termination.
        unsafe {
            let handle = OpenProcess(PROCESS_TERMINATE, 0, pid);
            assert!(
                !handle.is_null(),
                "open managed test process: {}",
                std::io::Error::last_os_error()
            );
            let terminated = TerminateProcess(handle, 1);
            let error = std::io::Error::last_os_error();
            CloseHandle(handle);
            assert_ne!(terminated, 0, "terminate managed test process: {error}");
        }
    }
    #[cfg(unix)]
    {
        let status = std::process::Command::new("kill")
            .args(["-9", &pid.to_string()])
            .status()
            .expect("signal managed test process");
        assert!(status.success());
    }

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let st = supervisor.status().await;
        if st.state == ServerLifecycleState::Failed {
            assert!(st.pid.is_none());
            assert!(st.last_error.is_some());
            break;
        }
        if std::time::Instant::now() >= deadline {
            panic!(
                "Supervisor did not detect unexpected exit; state={:?}",
                st.state
            );
        }
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    }
}

#[test]
fn legacy_settings_migrates_to_stable_port_43120() {
    let root = TempDir::new().unwrap();
    let ws = root.path().join("ws");
    fs::create_dir_all(&ws).unwrap();
    let cfg_file = root.path().join("settings.json");

    let legacy = serde_json::json!({
        "workspace_path": ws.to_string_lossy(),
        "profiles": ["core", "cad"],
        "transport_mode": "streamable_http",
        "auto_port": true,
        "http_port": 51234,
        "theme": "dark",
        "language": "en",
        "autostart": false,
        "default_agent_scope": "global",
        "agent_server_name": "cemp"
    });
    fs::write(&cfg_file, serde_json::to_string_pretty(&legacy).unwrap()).unwrap();

    let migrated = load_or_init_settings(&cfg_file);
    assert!(!migrated.auto_port);
    assert_eq!(migrated.http_port, 43120);
    assert_eq!(migrated.settings_version, 2);
    assert_eq!(migrated.profiles, vec!["core", "cad"]);

    let on_disk: DesktopSettings =
        serde_json::from_str(&fs::read_to_string(&cfg_file).unwrap()).unwrap();
    assert!(!on_disk.auto_port);
    assert_eq!(on_disk.http_port, 43120);
    assert_eq!(on_disk.settings_version, 2);
}

#[test]
fn legacy_all_profiles_gain_blender_once() {
    let root = TempDir::new().unwrap();
    let mut settings = DesktopSettings {
        settings_version: 1,
        workspace_path: root.path().join("ws").to_string_lossy().into_owned(),
        ..Default::default()
    };
    let cfg_file = root.path().join("settings.json");
    settings.profiles.retain(|profile| profile != "blender");
    fs::write(&cfg_file, serde_json::to_string(&settings).unwrap()).unwrap();

    let mut migrated = load_or_init_settings(&cfg_file);
    assert_eq!(migrated.profiles, DesktopSettings::default().profiles);
    assert_eq!(migrated.settings_version, 2);

    migrated.profiles.retain(|profile| profile != "blender");
    fs::write(&cfg_file, serde_json::to_string(&migrated).unwrap()).unwrap();
    assert_eq!(load_or_init_settings(&cfg_file).profiles, migrated.profiles);
}

#[test]
fn cli_agents_merge_preserve_unrelated_and_disconnect() {
    let root = TempDir::new().unwrap();
    let workspace = root.path().join("ws-cli");
    fs::create_dir_all(&workspace).unwrap();
    let paths = test_paths(&root);
    let logs = DesktopLogStore::new(&paths.log_dir);
    let settings = DesktopSettings {
        workspace_path: workspace.to_string_lossy().to_string(),
        ..Default::default()
    };
    let server_status = cemp_desktop_lib::supervisor::ServerStatusSnapshot {
        state: ServerLifecycleState::Running,
        transport: "streamable_http".to_string(),
        endpoint: Some("http://127.0.0.1:43120/mcp".to_string()),
        health_url: Some("http://127.0.0.1:43120/health".to_string()),
        pid: Some(777),
        cemp_version: "0.1.0".to_string(),
        binary_path: None,
        binary_source: "test".to_string(),
        workspace_path: settings.workspace_path.clone(),
        active_profiles: vec!["core".to_string()],
        uptime_seconds: Some(1),
        started_at: None,
        last_message: None,
        last_error: None,
        connected_sessions: 0,
        active_sessions: Vec::new(),
        total_tool_calls: 0,
        tool_call_counts: Vec::new(),
        stdio_tool_call_counts: Vec::new(),
        verified_tool_count: Some(88),
        protocol_version: None,
    };

    // Exercise repair of a nested headers table alongside a separately launched CEMP server.
    let codex_cfg = workspace.join(".codex").join("config.toml");
    fs::create_dir_all(codex_cfg.parent().unwrap()).unwrap();
    fs::write(
        &codex_cfg,
        r#"model = "o3"

[mcp_servers.other]
url = "http://localhost:9999/mcp"

[mcp_servers.cemp]
url = "http://localhost:8888/mcp"
disabled_tools = ["cemp_sap2000_analysis_run"]
[mcp_servers.cemp.http_headers]
authorization = "Bearer old-token"
X-Client = "agent-test"

[mcp_servers.cemp_local]
command = "cemp-mcp"
args = ["--transport", "stdio"]
"#,
    )
    .unwrap();

    for client_id in [
        AgentClientId::ClaudeCode,
        AgentClientId::OpenaiCodex,
        AgentClientId::GeminiCli,
        AgentClientId::Opencode,
    ] {
        let res = agents::connect_client(
            &agents::ConnectAgentRequest {
                client_id,
                scope: AgentScope::Workspace,
                workspace_path: settings.workspace_path.clone(),
                server_name: Some("cemp".to_string()),
                authorized: true,
                overwrite_existing: true,
                prefer_codex_http: false,
                config_path_override: None,
            },
            &paths,
            &settings,
            &server_status,
            "tok-cli",
            &logs,
        )
        .expect("connect cli agent");
        assert!(res.client.configured);
        if client_id == AgentClientId::OpenaiCodex {
            assert!(res.client.status_detail.contains("'cemp_local' stdio"));
            assert_eq!(res.client.unrelated_server_count, 2);
            let raw = fs::read_to_string(&codex_cfg).unwrap();
            assert!(!raw.contains("old-token"));
            assert!(raw.contains("Bearer tok-cli"));
            assert!(raw.contains("agent-test"));
            assert!(raw.contains("disabled_tools"));
            let switch = agents::ConnectAgentRequest {
                client_id,
                scope: AgentScope::Workspace,
                workspace_path: settings.workspace_path.clone(),
                server_name: Some("cemp".into()),
                authorized: true,
                overwrite_existing: true,
                prefer_codex_http: true,
                config_path_override: None,
            };
            let mut live = server_status.clone();
            live.connected_sessions = 1;
            live.active_sessions = vec![cemp_mcp::http_transport::AttributedSessionInfo {
                session_id: "test".into(),
                client_name: Some("gemini-cli".into()),
                client_version: None,
                connected_at: String::new(),
                last_seen_at: String::new(),
            }];
            let warning =
                agents::connect_client(&switch, &paths, &settings, &live, "tok-cli", &logs)
                    .expect_err("Gemini session cannot verify the Codex connection");
            assert!(warning.contains("No verified Codex HTTP session"));
            assert_eq!(std::fs::read_to_string(&codex_cfg).unwrap(), raw);
            live.active_sessions[0].client_name = Some("codex-mcp-client".into());

            let mut wrong_endpoint = raw.parse::<toml_edit::DocumentMut>().unwrap();
            wrong_endpoint["mcp_servers"]["cemp"]["url"] =
                toml_edit::value("http://127.0.0.1:9/mcp");
            let mismatched_config = wrong_endpoint.to_string();
            fs::write(&codex_cfg, &mismatched_config).unwrap();
            let warning =
                agents::connect_client(&switch, &paths, &settings, &live, "tok-cli", &logs)
                    .expect_err("the Codex entry points to a different endpoint");
            assert!(warning.contains("selected Codex configuration"));
            assert_eq!(fs::read_to_string(&codex_cfg).unwrap(), mismatched_config);
            fs::write(&codex_cfg, &raw).unwrap();

            let updated =
                agents::connect_client(&switch, &paths, &settings, &live, "tok-cli", &logs)
                    .unwrap();
            assert!(!updated.client.status_detail.contains("'cemp_local' stdio"));
            let after = std::fs::read_to_string(&codex_cfg).unwrap();
            let doc = after.parse::<toml_edit::DocumentMut>().unwrap();
            assert_eq!(
                doc["mcp_servers"]["cemp_local"]["enabled"].as_bool(),
                Some(false)
            );
            assert_eq!(
                doc["mcp_servers"]["cemp_local"]["command"].as_str(),
                Some("cemp-mcp")
            );
            assert!(after.contains("disabled_tools"));
        }

        let val = agents::validate_client_config(
            client_id,
            AgentScope::Workspace,
            &workspace,
            "cemp",
            &server_status,
        );
        assert!(val.has_cemp_entry);
        assert!(val.entry_matches_server);

        let disc = agents::disconnect_client(
            &agents::DisconnectAgentRequest {
                client_id,
                scope: AgentScope::Workspace,
                workspace_path: settings.workspace_path.clone(),
                server_name: Some("cemp".to_string()),
                authorized: true,
                config_path_override: None,
            },
            &paths,
            &settings,
            &server_status,
            &logs,
        )
        .expect("disconnect cli agent");
        assert!(!disc.client.configured);
    }

    let codex_after = fs::read_to_string(&codex_cfg).unwrap();
    assert!(codex_after.contains("[mcp_servers.other]"));
    assert!(codex_after.contains("[mcp_servers.cemp_local]"));
    assert!(!codex_after.contains("[mcp_servers.cemp]"));
    assert!(!codex_after.contains("[mcp_servers.cemp.http_headers]"));
}

#[test]
fn custom_config_path_override_connects_inspects_and_disconnects() {
    let root = TempDir::new().unwrap();
    let workspace = root.path().join("ws");
    fs::create_dir_all(&workspace).unwrap();
    let custom_codex_cfg = root.path().join("custom-codex").join("my-config.toml");

    let paths = test_paths(&root);
    let logs = DesktopLogStore::new(&paths.log_dir);
    let mut settings = DesktopSettings {
        workspace_path: workspace.to_string_lossy().to_string(),
        ..Default::default()
    };

    let server_status = cemp_desktop_lib::supervisor::ServerStatusSnapshot {
        state: ServerLifecycleState::Running,
        transport: "streamable_http".to_string(),
        endpoint: Some("http://127.0.0.1:43120/mcp".to_string()),
        health_url: Some("http://127.0.0.1:43120/health".to_string()),
        pid: Some(1234),
        cemp_version: "0.1.2".to_string(),
        binary_path: None,
        binary_source: "test".to_string(),
        workspace_path: settings.workspace_path.clone(),
        active_profiles: vec!["core".to_string()],
        uptime_seconds: Some(5),
        started_at: None,
        last_message: None,
        last_error: None,
        connected_sessions: 0,
        active_sessions: Vec::new(),
        total_tool_calls: 0,
        tool_call_counts: Vec::new(),
        stdio_tool_call_counts: Vec::new(),
        verified_tool_count: Some(10),
        protocol_version: None,
    };

    // Reject relative or directory overrides
    assert!(agents::validate_config_path_override(Some("relative/config.toml")).is_err());
    assert!(
        agents::validate_config_path_override(Some(workspace.to_string_lossy().as_ref())).is_err()
    );

    let conn = agents::connect_client(
        &agents::ConnectAgentRequest {
            client_id: AgentClientId::OpenaiCodex,
            scope: AgentScope::Global,
            workspace_path: settings.workspace_path.clone(),
            server_name: Some("cemp".to_string()),
            authorized: true,
            overwrite_existing: false,
            prefer_codex_http: false,
            config_path_override: Some(custom_codex_cfg.to_string_lossy().to_string()),
        },
        &paths,
        &settings,
        &server_status,
        "tok-custom",
        &logs,
    )
    .expect("connect with custom path");
    assert!(custom_codex_cfg.is_file());
    assert!(conn.client.configured);
    assert_eq!(
        conn.client.active_config_path.as_deref(),
        Some(custom_codex_cfg.to_string_lossy().as_ref())
    );
    assert!(conn.client.example_global_config_path.is_some());

    // Persisted override in settings makes detect_all_clients see it
    settings.agent_config_paths.insert(
        cemp_desktop_lib::state::agent_config_override_key("openai_codex", AgentScope::Global),
        custom_codex_cfg.to_string_lossy().to_string(),
    );
    let detected = agents::detect_all_clients(&paths, &settings, &server_status);
    let codex_info = detected
        .iter()
        .find(|c| c.id == AgentClientId::OpenaiCodex)
        .unwrap();
    assert!(codex_info.configured);
    assert!(codex_info.installed);

    let disc = agents::disconnect_client(
        &agents::DisconnectAgentRequest {
            client_id: AgentClientId::OpenaiCodex,
            scope: AgentScope::Global,
            workspace_path: settings.workspace_path.clone(),
            server_name: Some("cemp".to_string()),
            authorized: true,
            config_path_override: None,
        },
        &paths,
        &settings,
        &server_status,
        &logs,
    )
    .expect("disconnect via saved override");
    assert!(!disc.client.configured);
}

#[tokio::test]
async fn desktop_settings_default_enables_all_and_preserves_saved_profiles() {
    let root = TempDir::new().unwrap();
    let paths = test_paths(&root);
    let mut cfg = load_or_init_settings(&paths.settings_file);
    assert_eq!(
        cfg.profiles,
        cemp_adapter_api::McpProfile::ALL.map(|profile| profile.as_str().to_string())
    );

    cfg.profiles = vec!["core".to_string(), "cad".to_string(), "sap2000".to_string()];
    validate_settings(&cfg).expect("valid custom profiles");
    let raw = serde_json::to_string_pretty(&cfg).unwrap();
    fs::write(&paths.settings_file, raw).unwrap();

    let reloaded = load_or_init_settings(&paths.settings_file);
    assert_eq!(
        reloaded.profiles,
        vec!["core".to_string(), "cad".to_string(), "sap2000".to_string()]
    );

    let mut all_cfg = reloaded.clone();
    all_cfg.profiles = vec!["all".to_string()];
    let validated_all =
        validate_settings(&all_cfg).expect("explicit all-tools option remains valid");
    assert_eq!(
        validated_all.profiles.len(),
        cemp_adapter_api::McpProfile::ALL.len()
    );

    let catalog = cemp_mcp::catalog::build_platform_tool_catalog();
    let active = std::collections::BTreeSet::from([cemp_adapter_api::McpProfile::Core]);
    let summaries = cemp_mcp::catalog::build_profile_summaries(&catalog, &active);
    assert!(summaries
        .iter()
        .any(|s| s.profile == cemp_adapter_api::McpProfile::Core && s.active && s.tool_count > 0));
    let total_profile_tools: usize = summaries.iter().map(|s| s.tool_count).sum();
    assert_eq!(total_profile_tools, catalog.len());

    let integrations = cemp_mcp::desktop_introspection::build_integrations_report(
        std::path::Path::new(&reloaded.workspace_path),
    )
    .await;
    assert!(integrations.integrations.iter().all(|item| {
        !item.installation_status.is_empty()
            && !item.connectivity_status.is_empty()
            && !item.capability_status.is_empty()
            && !item.capability_notes.is_empty()
    }));
}

#[test]
fn per_agent_session_attribution_and_stdio_isolation_pr02() {
    let root = TempDir::new().unwrap();
    let workspace = root.path().join("ws");
    fs::create_dir_all(&workspace).unwrap();
    let paths = test_paths(&root);
    let logs = DesktopLogStore::new(&paths.log_dir);
    let mut settings = DesktopSettings {
        workspace_path: workspace.to_string_lossy().to_string(),
        default_agent_scope: AgentScope::Workspace,
        ..Default::default()
    };
    settings = validate_settings(&settings).unwrap();

    // Configure Antigravity and Cursor in workspace scope
    let agy_cfg = workspace.join(".agents").join("mcp_config.json");
    let cursor_cfg = workspace.join(".cursor").join("mcp.json");
    fs::create_dir_all(agy_cfg.parent().unwrap()).unwrap();
    fs::create_dir_all(cursor_cfg.parent().unwrap()).unwrap();
    let endpoint = "http://127.0.0.1:43120/mcp".to_string();

    let server_with_antigravity_only = cemp_desktop_lib::supervisor::ServerStatusSnapshot {
        state: ServerLifecycleState::Running,
        transport: "streamable_http".to_string(),
        endpoint: Some(endpoint.clone()),
        health_url: Some("http://127.0.0.1:43120/health".to_string()),
        pid: Some(4242),
        cemp_version: "0.4.0".to_string(),
        binary_path: None,
        binary_source: "test".to_string(),
        workspace_path: settings.workspace_path.clone(),
        active_profiles: vec!["core".to_string()],
        uptime_seconds: Some(12),
        started_at: None,
        last_message: None,
        last_error: None,
        connected_sessions: 1,
        active_sessions: vec![cemp_mcp::http_transport::AttributedSessionInfo {
            session_id: "sess-agy-1".to_string(),
            client_name: Some("Antigravity".to_string()),
            client_version: Some("1.0".to_string()),
            connected_at: "2026-12-05T10:00:00Z".to_string(),
            last_seen_at: "2026-12-05T10:00:05Z".to_string(),
        }],
        verified_tool_count: Some(5),
        total_tool_calls: 0,
        tool_call_counts: Vec::new(),
        stdio_tool_call_counts: Vec::new(),
        protocol_version: Some("2025-11-25".to_string()),
    };

    agents::connect_client(
        &agents::ConnectAgentRequest {
            client_id: AgentClientId::Antigravity,
            scope: AgentScope::Workspace,
            workspace_path: settings.workspace_path.clone(),
            server_name: Some("cemp".to_string()),
            authorized: true,
            overwrite_existing: true,
            prefer_codex_http: false,
            config_path_override: Some(agy_cfg.to_string_lossy().to_string()),
        },
        &paths,
        &settings,
        &server_with_antigravity_only,
        "tok-pr02",
        &logs,
    )
    .unwrap();
    agents::connect_client(
        &agents::ConnectAgentRequest {
            client_id: AgentClientId::Cursor,
            scope: AgentScope::Workspace,
            workspace_path: settings.workspace_path.clone(),
            server_name: Some("cemp".to_string()),
            authorized: true,
            overwrite_existing: true,
            prefer_codex_http: false,
            config_path_override: Some(cursor_cfg.to_string_lossy().to_string()),
        },
        &paths,
        &settings,
        &server_with_antigravity_only,
        "tok-pr02",
        &logs,
    )
    .unwrap();

    let agy_info = agents::inspect_single_client(
        AgentClientId::Antigravity,
        AgentScope::Workspace,
        &paths,
        &settings,
        &server_with_antigravity_only,
    );
    let cursor_info = agents::inspect_single_client(
        AgentClientId::Cursor,
        AgentScope::Workspace,
        &paths,
        &settings,
        &server_with_antigravity_only,
    );

    assert_eq!(agy_info.status, agents::AgentConnectionStatus::Connected);
    assert_ne!(
        cursor_info.status,
        agents::AgentConnectionStatus::Connected,
        "Antigravity session must NOT falsely mark Cursor as Connected"
    );
    assert_eq!(
        cursor_info.status,
        agents::AgentConnectionStatus::ConfigurationInstalled
    );

    // Claude Desktop stdio config must stay ConfigurationInstalled (not RestartRequired)
    let claude_cfg = root.path().join("claude_desktop_config.json");
    fs::write(
        &claude_cfg,
        r#"{"mcpServers":{"cemp":{"command":"cemp-mcp.exe","args":["--workspace","."]}}}"#,
    )
    .unwrap();
    let claude_info = agents::other_clients::inspect_claude_desktop(
        &paths,
        &workspace,
        "cemp",
        &server_with_antigravity_only,
        Some(&claude_cfg),
    );
    assert_eq!(
        claude_info.status,
        agents::AgentConnectionStatus::ConfigurationInstalled
    );
}

#[test]
fn desktop_window_config_is_compact_non_maximizable_and_bounded_pr03() {
    let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let conf_raw = fs::read_to_string(manifest_dir.join("tauri.conf.json")).unwrap();
    let conf: Value = serde_json::from_str(&conf_raw).unwrap();
    let win = &conf["app"]["windows"][0];
    assert_eq!(win["maximized"], Value::Bool(false));
    assert_eq!(win["maximizable"], Value::Bool(false));
    assert_eq!(win["fullscreen"], Value::Bool(false));
    assert_eq!(win["resizable"], Value::Bool(true));
    assert!(win["maxWidth"].as_u64().unwrap() <= 540);
    assert!(win["maxHeight"].as_u64().unwrap() <= 960);

    let cap_raw =
        fs::read_to_string(manifest_dir.join("capabilities").join("default.json")).unwrap();
    assert!(!cap_raw.contains("allow-maximize"));
    assert!(!cap_raw.contains("allow-set-fullscreen"));
}
