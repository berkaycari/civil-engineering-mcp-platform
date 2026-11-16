//! Opt-in live AutoCAD 2027 (`accoreconsole.exe`) runtime integration smoke test for H3.
//!
//! Launches `D:\Autocad\AutoCAD 2027\accoreconsole.exe` with an isolated `/isolate` profile
//! and blank drawing, loads `Cemp.AutoCad.Plugin.dll`, connects via `Cemp.AutoCad.Worker.exe`
//! over Win32 Named Pipe, executes query/block-annotation/edit/save_as/purge/audit/plot_pdf,
//! and cleanly tears down. Does NOT touch `C:\Users\Berkay\Desktop\dask yarışma`.

#[cfg(windows)]
mod live_windows {
    use cemp_adapter_api::{OperationContext, OperationState, PermissionContext, PermissionScope};
    use cemp_mcp::workers::autocad::{
        build_autocad_worker_spec, locate_autocad_worker_exe, AUTOCAD_INSTANCE_DIR_ENV,
        AUTOCAD_WORKER_ID, CAP_AUTOCAD_ANNOTATIONS_AND_BLOCKS_INSPECT, CAP_AUTOCAD_DOCUMENT_APPLY,
        CAP_AUTOCAD_DOCUMENT_LIST, CAP_AUTOCAD_DOCUMENT_PREVIEW, CAP_AUTOCAD_DRAWING_EDIT_APPLY,
        CAP_AUTOCAD_DRAWING_EDIT_PREVIEW, CAP_AUTOCAD_DRAWING_QUERY_ENTITIES,
        CAP_AUTOCAD_INSTANCE_LIST,
    };
    use cemp_mcp::workers::{
        DiscoveredInstanceSummary, DocumentListRequest, DocumentListResponse, InstanceListRequest,
        InstanceListResponse, WorkerAuditLog, WorkerExecutionRequest, WorkerRegistry,
        WorkerRuntime,
    };
    use serde_json::json;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    use tempfile::tempdir;

    fn repo_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .unwrap()
            .to_path_buf()
    }

    fn locate_plugin_dll() -> PathBuf {
        let root = repo_root();
        let bundled = root.join(
            "workers/autocad-dotnet/dist/CEMP.AutoCad.bundle/Contents/Win64/Cemp.AutoCad.Plugin.dll",
        );
        if bundled.is_file() {
            return bundled;
        }
        root.join(
            "workers/autocad-dotnet/src/Cemp.AutoCad.Plugin/bin/Release/net10.0-windows/Cemp.AutoCad.Plugin.dll",
        )
    }

    #[tokio::test]
    #[ignore = "Requires local AutoCAD 2027 installation at D:\\Autocad\\AutoCAD 2027"]
    async fn live_autocad_2027_coreconsole_h3_end_to_end_smoke() {
        let accore = Path::new(r"D:\Autocad\AutoCAD 2027\accoreconsole.exe");
        assert!(
            accore.is_file(),
            "AutoCAD 2027 CoreConsole not found at {}",
            accore.display()
        );

        let worker_exe = locate_autocad_worker_exe().expect("Cemp.AutoCad.Worker.exe not built");
        let plugin_dll = locate_plugin_dll();
        assert!(
            plugin_dll.is_file(),
            "Cemp.AutoCad.Plugin.dll not found at {}",
            plugin_dll.display()
        );

        let scratch = tempdir().unwrap();
        let instance_dir = scratch.path().join("instances");
        let isolate_dir = scratch.path().join("acad_profile");
        let work_dir = scratch.path().join("work");
        std::fs::create_dir_all(&instance_dir).unwrap();
        std::fs::create_dir_all(&isolate_dir).unwrap();
        std::fs::create_dir_all(&work_dir).unwrap();

        let done_file = scratch.path().join("wait.done");
        let scr_file = scratch.path().join("run_h3_smoke.scr");
        // Note: SECURELOAD=0 avoids interactive trust prompt on scratch isolated profile.
        let plugin_fwd = plugin_dll.to_string_lossy().replace('\\', "/");
        std::fs::write(
            &scr_file,
            format!(
                "SECURELOAD\n0\nNETLOAD\n\"{plugin_fwd}\"\nCEMP_AUTOCAD_WAIT_REQUESTS\nQUIT\nY\n"
            ),
        )
        .unwrap();

        let mut acad_child = Command::new(accore)
            .arg("/s")
            .arg(&scr_file)
            .arg("/l")
            .arg("en-US")
            .arg("/isolate")
            .arg("cemp_h3_smoke")
            .arg(&isolate_dir)
            .current_dir(&work_dir)
            .env(AUTOCAD_INSTANCE_DIR_ENV, &instance_dir)
            .env("CEMP_AUTOCAD_WAIT_DONE_FILE", &done_file)
            .env("CEMP_AUTOCAD_WAIT_MS", "25000")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn accoreconsole.exe");

        // Wait up to 20s for AutoCAD 2027 to initialize Cemp.AutoCad.Plugin and write instance record
        let start = Instant::now();
        let mut discovered_file = false;
        while start.elapsed() < Duration::from_secs(20) {
            if let Ok(entries) = std::fs::read_dir(&instance_dir) {
                if entries
                    .flatten()
                    .any(|e| e.path().extension().and_then(|x| x.to_str()) == Some("json"))
                {
                    discovered_file = true;
                    break;
                }
            }
            if let Ok(Some(status)) = acad_child.try_wait() {
                let out = acad_child.wait_with_output().unwrap();
                panic!(
                    "accoreconsole exited early ({status}): stdout={} stderr={}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
            }
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
        assert!(
            discovered_file,
            "AutoCAD 2027 plugin did not publish instance discovery record within 20s"
        );

        // Connect using real Cemp.AutoCad.Worker.exe via WorkerRuntime
        let exe_dir = worker_exe.parent().unwrap().to_path_buf();
        let mut registry = WorkerRegistry::new(
            vec![exe_dir],
            vec![scratch.path().to_path_buf()],
            WorkerAuditLog::new(256),
        )
        .unwrap();
        let mut spec = build_autocad_worker_spec(&worker_exe, scratch.path());
        spec.environment_policy.fixed_env.insert(
            AUTOCAD_INSTANCE_DIR_ENV.to_string(),
            instance_dir.to_string_lossy().into_owned(),
        );
        registry.register(spec).unwrap();

        let mut runtime = WorkerRuntime::new(registry, Some(scratch.path().to_path_buf()));
        let snapshot = runtime.start_worker(AUTOCAD_WORKER_ID).await.unwrap();
        assert_eq!(snapshot.negotiated_version.unwrap().minor, 1);

        // 1. Instance discovery (no test host flag -> must accept real accoreconsole.exe)
        let inst_res = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "live-inst-1".into(),
                capability_id: CAP_AUTOCAD_INSTANCE_LIST.into(),
                operation_context: OperationContext::default(),
                permission_context: PermissionContext {
                    granted_scope: PermissionScope::ReadOnly,
                    approved: false,
                    approval_reference: None,
                },
                timeout_ms: 5000,
                payload: serde_json::to_value(InstanceListRequest {
                    include_unreachable: true,
                })
                .unwrap(),
            })
            .await
            .unwrap();
        assert_eq!(inst_res.state, OperationState::Succeeded);
        let inst_list: InstanceListResponse =
            serde_json::from_value(inst_res.data.unwrap()).unwrap();
        let inst: &DiscoveredInstanceSummary = inst_list
            .instances
            .iter()
            .find(|i| i.bridge_reachable)
            .expect("Reachable live AutoCAD 2027 instance not found");
        println!(
            "[LIVE] Connected AutoCAD instance: {} v{}",
            inst.product_name, inst.product_version
        );

        // 2. Document list
        let doc_res = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "live-doc-1".into(),
                capability_id: CAP_AUTOCAD_DOCUMENT_LIST.into(),
                operation_context: OperationContext::default(),
                permission_context: PermissionContext {
                    granted_scope: PermissionScope::ReadOnly,
                    approved: false,
                    approval_reference: None,
                },
                timeout_ms: 5000,
                payload: serde_json::to_value(DocumentListRequest {
                    instance_id: Some(inst.instance_id.clone()),
                })
                .unwrap(),
            })
            .await
            .unwrap();
        assert_eq!(doc_res.state, OperationState::Succeeded);
        let doc_list: DocumentListResponse = serde_json::from_value(doc_res.data.unwrap()).unwrap();
        let doc_id = doc_list.active_document_id.expect("active doc id");
        println!("[LIVE] Active document: {doc_id}");

        // 3. Edit preview & apply (Layer, LINE, CIRCLE, TEXT, DIMENSION, LWPOLYLINE)
        let edit_ops = json!([
            { "op": "create_layer", "name": "H3_LIVE_STRUCT", "color_index": 3 },
            { "op": "create_line", "layer": "H3_LIVE_STRUCT", "start": [0.0, 0.0, 0.0], "end": [5000.0, 0.0, 0.0] },
            { "op": "create_circle", "layer": "H3_LIVE_STRUCT", "center": [2500.0, 1500.0, 0.0], "radius": 400.0 },
            { "op": "create_text", "layer": "H3_LIVE_STRUCT", "center": [1000.0, 500.0, 0.0], "text_value": "LIVE_H3_BEAM", "text_height": 200.0, "rotation_deg": 0.0 },
            { "op": "create_dimension", "layer": "H3_LIVE_STRUCT", "start": [0.0, 0.0, 0.0], "end": [5000.0, 0.0, 0.0], "center": [2500.0, -400.0, 0.0], "dimension_subtype": "linear_or_aligned" },
            { "op": "create_lwpolyline", "layer": "H3_LIVE_STRUCT", "vertices": [{"x":0.0,"y":0.0},{"x":5000.0,"y":0.0},{"x":5000.0,"y":3000.0}], "is_closed": true }
        ]);
        let ep_res = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "live-ep-1".into(),
                capability_id: CAP_AUTOCAD_DRAWING_EDIT_PREVIEW.into(),
                operation_context: OperationContext::default(),
                permission_context: PermissionContext {
                    granted_scope: PermissionScope::MutationPreview,
                    approved: false,
                    approval_reference: None,
                },
                timeout_ms: 8000,
                payload: json!({
                    "instance_id": inst.instance_id,
                    "document_id": doc_id,
                    "operations": edit_ops
                }),
            })
            .await
            .unwrap();
        assert_eq!(
            ep_res.state,
            OperationState::Succeeded,
            "err={:?}",
            ep_res.error
        );
        let ep_data = ep_res.data.unwrap();
        let preview_token = ep_data["preview_token"].as_str().unwrap().to_string();
        let state_digest = ep_data["drawing_state_digest"]
            .as_str()
            .unwrap()
            .to_string();

        let ea_res = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "live-ea-1".into(),
                capability_id: CAP_AUTOCAD_DRAWING_EDIT_APPLY.into(),
                operation_context: OperationContext::default(),
                permission_context: PermissionContext {
                    granted_scope: PermissionScope::MutationApply,
                    approved: true,
                    approval_reference: Some("LIVE-SMOKE-01".into()),
                },
                timeout_ms: 10000,
                payload: json!({
                    "instance_id": inst.instance_id,
                    "document_id": doc_id,
                    "expected_drawing_state_digest": state_digest,
                    "preview_token": preview_token,
                    "approved": true,
                    "approval_reference": "LIVE-SMOKE-01",
                    "operations": edit_ops
                }),
            })
            .await
            .unwrap();
        assert_eq!(
            ea_res.state,
            OperationState::Succeeded,
            "err={:?}",
            ea_res.error
        );
        let ea_data = ea_res.data.unwrap();
        assert_eq!(ea_data["transaction_state"], "committed");
        assert_eq!(ea_data["readback_verified"], true);
        assert_eq!(ea_data["created_handles"].as_array().unwrap().len(), 5);
        println!("[LIVE] Edit apply committed & readback verified!");

        // 4. Query entities back by layer
        let q_res = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "live-q-1".into(),
                capability_id: CAP_AUTOCAD_DRAWING_QUERY_ENTITIES.into(),
                operation_context: OperationContext::default(),
                permission_context: PermissionContext {
                    granted_scope: PermissionScope::ReadOnly,
                    approved: false,
                    approval_reference: None,
                },
                timeout_ms: 8000,
                payload: json!({
                    "instance_id": inst.instance_id,
                    "document_id": doc_id,
                    "layer": "H3_LIVE_STRUCT",
                    "limit": 100
                }),
            })
            .await
            .unwrap();
        assert_eq!(q_res.state, OperationState::Succeeded);
        let q_data = q_res.data.unwrap();
        assert_eq!(q_data["total_matched"], 5);
        println!("[LIVE] Query entities matched all 5 live entities cleanly!");

        // 5. Annotations/blocks/layouts inspect
        let ann_res = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "live-ann-1".into(),
                capability_id: CAP_AUTOCAD_ANNOTATIONS_AND_BLOCKS_INSPECT.into(),
                operation_context: OperationContext::default(),
                permission_context: PermissionContext {
                    granted_scope: PermissionScope::ReadOnly,
                    approved: false,
                    approval_reference: None,
                },
                timeout_ms: 8000,
                payload: json!({ "instance_id": inst.instance_id, "document_id": doc_id }),
            })
            .await
            .unwrap();
        assert_eq!(ann_res.state, OperationState::Succeeded);
        let ann_data = ann_res.data.unwrap();
        assert!(!ann_data["layouts"].as_array().unwrap().is_empty());
        println!("[LIVE] Annotations/Blocks/Layouts inspected!");

        // 6. Document lifecycle: save_as -> audit -> purge
        let dwg_out = work_dir.join("live_smoke_out.dwg");
        let save_req = json!({
            "instance_id": inst.instance_id,
            "document_id": doc_id,
            "action": "save_as",
            "file_path": dwg_out.to_string_lossy()
        });
        let dp_res = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "live-dp-save".into(),
                capability_id: CAP_AUTOCAD_DOCUMENT_PREVIEW.into(),
                operation_context: OperationContext::default(),
                permission_context: PermissionContext {
                    granted_scope: PermissionScope::MutationPreview,
                    approved: false,
                    approval_reference: None,
                },
                timeout_ms: 8000,
                payload: save_req.clone(),
            })
            .await
            .unwrap();
        assert_eq!(
            dp_res.state,
            OperationState::Succeeded,
            "err={:?}",
            dp_res.error
        );
        let dp_data = dp_res.data.unwrap();
        let da_res = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "live-da-save".into(),
                capability_id: CAP_AUTOCAD_DOCUMENT_APPLY.into(),
                operation_context: OperationContext::default(),
                permission_context: PermissionContext {
                    granted_scope: PermissionScope::MutationApply,
                    approved: true,
                    approval_reference: Some("LIVE-SAVE-01".into()),
                },
                timeout_ms: 10000,
                payload: json!({
                    "instance_id": inst.instance_id,
                    "document_id": doc_id,
                    "expected_drawing_state_digest": dp_data["drawing_state_digest"],
                    "preview_token": dp_data["preview_token"],
                    "approved": true,
                    "approval_reference": "LIVE-SAVE-01",
                    "request": save_req
                }),
            })
            .await
            .unwrap();
        assert_eq!(
            da_res.state,
            OperationState::Succeeded,
            "err={:?}",
            da_res.error
        );
        let da_data = da_res.data.unwrap();
        assert!(da_data["output_size_bytes"].as_i64().unwrap() > 0);
        println!(
            "[LIVE] SaveAs verified on disk: {} bytes, sha256={}",
            da_data["output_size_bytes"], da_data["output_sha256"]
        );

        // 6b. Audit + Purge + Plot PDF in live AutoCAD 2027
        for (action, extra_key, extra_val) in [
            ("audit", "fix_errors", json!(false)),
            ("purge", "fix_errors", json!(null)),
            (
                "plot_pdf",
                "file_path",
                json!(work_dir.join("live_smoke_out.pdf").to_string_lossy()),
            ),
        ] {
            let mut req_obj = json!({
                "instance_id": inst.instance_id,
                "document_id": doc_id,
                "action": action
            });
            if !extra_val.is_null() {
                req_obj
                    .as_object_mut()
                    .unwrap()
                    .insert(extra_key.into(), extra_val);
            }
            let p_res = runtime
                .execute_operation(WorkerExecutionRequest {
                    worker_id: AUTOCAD_WORKER_ID.into(),
                    operation_id: format!("live-dp-{action}"),
                    capability_id: CAP_AUTOCAD_DOCUMENT_PREVIEW.into(),
                    operation_context: OperationContext::default(),
                    permission_context: PermissionContext {
                        granted_scope: PermissionScope::MutationPreview,
                        approved: false,
                        approval_reference: None,
                    },
                    timeout_ms: 8000,
                    payload: req_obj.clone(),
                })
                .await
                .unwrap();
            assert_eq!(
                p_res.state,
                OperationState::Succeeded,
                "preview {action} err={:?}",
                p_res.error
            );
            let p_data = p_res.data.unwrap();

            let a_res = runtime
                .execute_operation(WorkerExecutionRequest {
                    worker_id: AUTOCAD_WORKER_ID.into(),
                    operation_id: format!("live-da-{action}"),
                    capability_id: CAP_AUTOCAD_DOCUMENT_APPLY.into(),
                    operation_context: OperationContext::default(),
                    permission_context: PermissionContext {
                        granted_scope: PermissionScope::MutationApply,
                        approved: true,
                        approval_reference: Some(format!("LIVE-{action}")),
                    },
                    timeout_ms: 20000,
                    payload: json!({
                        "instance_id": inst.instance_id,
                        "document_id": doc_id,
                        "expected_drawing_state_digest": p_data["drawing_state_digest"],
                        "preview_token": p_data["preview_token"],
                        "approved": true,
                        "approval_reference": format!("LIVE-{action}"),
                        "request": req_obj
                    }),
                })
                .await
                .unwrap();
            assert_eq!(
                a_res.state,
                OperationState::Succeeded,
                "apply {action} err={:?}",
                a_res.error
            );
            println!(
                "[LIVE] Document action '{action}' succeeded: {:?}",
                a_res.data
            );
        }

        let pdf_out = work_dir.join("live_smoke_out.pdf");
        assert!(pdf_out.is_file());
        let pdf_bytes = std::fs::read(&pdf_out).unwrap();
        assert!(
            pdf_bytes.starts_with(b"%PDF-"),
            "Expected valid PDF header from AutoCAD PlotEngine"
        );
        println!(
            "[LIVE] Verified AutoCAD 2027 PDF plot on disk: {} bytes",
            pdf_bytes.len()
        );

        // 7. Signal AutoCAD Core Console to finish cleanly and stop worker
        std::fs::write(&done_file, "done").unwrap();
        let _ = runtime
            .stop_worker(AUTOCAD_WORKER_ID, "live smoke finished")
            .await;
        let _ = acad_child.wait();
    }
}
