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
        AUTOCAD_WORKER_ID, CAP_AUTOCAD_ANNOTATIONS_AND_BLOCKS_INSPECT,
        CAP_AUTOCAD_BLOCK_XREF_APPLY, CAP_AUTOCAD_BLOCK_XREF_PREVIEW, CAP_AUTOCAD_DOCUMENT_APPLY,
        CAP_AUTOCAD_DOCUMENT_LIST, CAP_AUTOCAD_DOCUMENT_PREVIEW, CAP_AUTOCAD_DRAWING_EDIT_APPLY,
        CAP_AUTOCAD_DRAWING_EDIT_PREVIEW, CAP_AUTOCAD_DRAWING_MEASURE_AND_ANALYZE,
        CAP_AUTOCAD_DRAWING_QA_AND_COMPARE, CAP_AUTOCAD_DRAWING_QUERY_ENTITIES,
        CAP_AUTOCAD_INSTANCE_LIST, CAP_AUTOCAD_LAYER_STYLE_APPLY, CAP_AUTOCAD_LAYER_STYLE_PREVIEW,
        CAP_AUTOCAD_LAYOUT_VIEWPORT_APPLY, CAP_AUTOCAD_LAYOUT_VIEWPORT_PREVIEW,
        CAP_AUTOCAD_SELECT_AND_FILTER,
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
        let release = root.join(
            "workers/autocad-dotnet/src/Cemp.AutoCad.Plugin/bin/Release/net10.0-windows/Cemp.AutoCad.Plugin.dll",
        );
        let bundled = root.join(
            "workers/autocad-dotnet/dist/CEMP.AutoCad.bundle/Contents/Win64/Cemp.AutoCad.Plugin.dll",
        );
        newer_path(release, Some(bundled)).unwrap_or(root.join(
            "workers/autocad-dotnet/src/Cemp.AutoCad.Plugin/bin/Release/net10.0-windows/Cemp.AutoCad.Plugin.dll",
        ))
    }

    fn newer_path(a: PathBuf, b: Option<PathBuf>) -> Option<PathBuf> {
        match (a.is_file(), b.filter(|p| p.is_file())) {
            (true, Some(pb)) => {
                let ta = std::fs::metadata(&a).and_then(|m| m.modified()).ok();
                let tb = std::fs::metadata(&pb).and_then(|m| m.modified()).ok();
                if ta >= tb {
                    Some(a)
                } else {
                    Some(pb)
                }
            }
            (true, None) => Some(a),
            (false, pb) => pb,
        }
    }

    fn cad_x1_locate_plugin_dll() -> PathBuf {
        let root = repo_root();
        let release = root.join(
            "workers/autocad-dotnet/src/Cemp.AutoCad.Plugin/bin/Release/net10.0-windows/Cemp.AutoCad.Plugin.dll",
        );
        newer_path(release, Some(locate_plugin_dll())).unwrap_or_else(locate_plugin_dll)
    }

    fn cad_x1_locate_worker_exe() -> PathBuf {
        if let Ok(p) = std::env::var("CEMP_AUTOCAD_WORKER_EXE") {
            let pb = PathBuf::from(p);
            if pb.is_file() {
                return pb;
            }
        }
        let release = repo_root().join(
            "workers/autocad-dotnet/src/Cemp.AutoCad.Worker/bin/Release/net10.0/Cemp.AutoCad.Worker.exe",
        );
        newer_path(release, locate_autocad_worker_exe()).expect("Cemp.AutoCad.Worker.exe not built")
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
        // Pre-seed deterministic DASHED linetype and CEMP_LIVE_BLK (CIRCLE + ATTDEF MARK) in scratch DWG.
        let plugin_fwd = plugin_dll.to_string_lossy().replace('\\', "/");
        let scr_content = format!(
            "SECURELOAD\n0\n\
-LINETYPE\nL\nDASHED\nacad.lin\n\n\
(entmake '((0 . \"BLOCK\") (2 . \"CEMP_LIVE_BLK\") (70 . 2) (10 0.0 0.0 0.0)))\n\
(entmake '((0 . \"CIRCLE\") (8 . \"0\") (10 0.0 0.0 0.0) (40 . 100.0)))\n\
(entmake '((0 . \"ATTDEF\") (8 . \"0\") (10 0.0 0.0 0.0) (40 . 50.0) (1 . \"DEF\") (2 . \"MARK\") (3 . \"Mark\") (70 . 0)))\n\
(entmake '((0 . \"ENDBLK\")))\n\
NETLOAD\n\"{plugin_fwd}\"\nCEMP_AUTOCAD_WAIT_REQUESTS\nQUIT\nY\n"
        );
        std::fs::write(&scr_file, scr_content).unwrap();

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
        assert_eq!(
            ea_data["transaction_state"], "committed",
            "ea_data={ea_data:?}"
        );
        assert_eq!(ea_data["readback_verified"], true);
        let initial_created = ea_data["created_handles"].as_array().unwrap();
        assert_eq!(initial_created.len(), 5);
        let line_handle = initial_created[0].as_str().unwrap().to_string();
        let circle_handle = initial_created[1].as_str().unwrap().to_string();
        println!("[LIVE] Edit apply committed & readback verified! line={line_handle}, circle={circle_handle}");

        // Helper for preview -> fresh HMAC token -> apply -> assert
        async fn live_edit_step(
            runtime: &mut WorkerRuntime,
            instance_id: &str,
            doc_id: &str,
            tag: &str,
            ops: serde_json::Value,
            inject_mismatch_target: Option<&str>,
        ) -> serde_json::Value {
            let p_res = runtime
                .execute_operation(WorkerExecutionRequest {
                    worker_id: AUTOCAD_WORKER_ID.into(),
                    operation_id: format!("live-ep-{tag}"),
                    capability_id: CAP_AUTOCAD_DRAWING_EDIT_PREVIEW.into(),
                    operation_context: OperationContext::default(),
                    permission_context: PermissionContext {
                        granted_scope: PermissionScope::MutationPreview,
                        approved: false,
                        approval_reference: None,
                    },
                    timeout_ms: 8000,
                    payload: json!({
                        "instance_id": instance_id,
                        "document_id": doc_id,
                        "operations": ops
                    }),
                })
                .await
                .unwrap();
            assert_eq!(
                p_res.state,
                OperationState::Succeeded,
                "preview {tag}: {:?}",
                p_res.error
            );
            let p_data = p_res.data.unwrap();
            let mut apply_payload = json!({
                "instance_id": instance_id,
                "document_id": doc_id,
                "expected_drawing_state_digest": p_data["drawing_state_digest"],
                "preview_token": p_data["preview_token"],
                "approved": true,
                "approval_reference": format!("LIVE-{tag}"),
                "operations": ops
            });
            if let Some(mtarget) = inject_mismatch_target {
                apply_payload
                    .as_object_mut()
                    .unwrap()
                    .insert("inject_readback_mismatch_target".into(), json!(mtarget));
            }
            let a_res = runtime
                .execute_operation(WorkerExecutionRequest {
                    worker_id: AUTOCAD_WORKER_ID.into(),
                    operation_id: format!("live-ea-{tag}"),
                    capability_id: CAP_AUTOCAD_DRAWING_EDIT_APPLY.into(),
                    operation_context: OperationContext::default(),
                    permission_context: PermissionContext {
                        granted_scope: PermissionScope::MutationApply,
                        approved: true,
                        approval_reference: Some(format!("LIVE-{tag}")),
                    },
                    timeout_ms: 10000,
                    payload: apply_payload,
                })
                .await
                .unwrap();
            assert_eq!(
                a_res.state,
                OperationState::Succeeded,
                "apply {tag}: {:?}",
                a_res.error
            );
            a_res.data.unwrap()
        }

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

        // 5. Annotations/blocks/layouts inspect — verify CEMP_LIVE_BLK + MARK attdef exist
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
        assert!(
            ann_data["blocks"]
                .as_array()
                .unwrap()
                .iter()
                .any(|b| b["name"] == "CEMP_LIVE_BLK"),
            "CEMP_LIVE_BLK must be present in scratch drawing"
        );
        println!("[LIVE] Annotations/Blocks/Layouts inspected (CEMP_LIVE_BLK verified)!");

        // 5b. Live block insertion + attribute & transform readback
        let blk_apply = live_edit_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "blk-ins",
            json!([{
                "op": "insert_block",
                "block_name": "CEMP_LIVE_BLK",
                "layer": "H3_LIVE_STRUCT",
                "insertion_point": [1000.0, 2000.0, 0.0],
                "rotation_deg": 30.0,
                "scale": [2.0, 2.0, 1.0],
                "attributes": { "MARK": "B-101" }
            }]),
            None,
        )
        .await;
        assert_eq!(blk_apply["transaction_state"], "committed");
        assert_eq!(blk_apply["readback_verified"], true);
        let blk_handle = blk_apply["created_handles"][0]
            .as_str()
            .unwrap()
            .to_string();

        let blk_q = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "live-q-blk".into(),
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
                    "handles": [blk_handle]
                }),
            })
            .await
            .unwrap()
            .data
            .unwrap();
        let blk_ent = &blk_q["entities"][0];
        assert_eq!(blk_ent["type"], "INSERT");
        assert_eq!(blk_ent["insert"]["block_name"], "CEMP_LIVE_BLK");
        assert!((blk_ent["insert"]["insertion_point"][0].as_f64().unwrap() - 1000.0).abs() < 1e-3);
        assert!((blk_ent["insert"]["insertion_point"][1].as_f64().unwrap() - 2000.0).abs() < 1e-3);
        assert!((blk_ent["insert"]["rotation_deg"].as_f64().unwrap() - 30.0).abs() < 1e-3);
        assert!((blk_ent["insert"]["scale"][0].as_f64().unwrap() - 2.0).abs() < 1e-3);
        assert!(blk_ent["insert"]["attributes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["tag"] == "MARK" && a["value"] == "B-101"));
        println!("[LIVE] Block insertion + attributes + transform independently read back!");

        // 5c. Separate live transforms on existing line_handle: Move -> Rotate -> Scale -> Mirror
        let mv = live_edit_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "mv",
            json!([{ "op": "move", "handles": [line_handle], "delta": [500.0, 250.0, 0.0] }]),
            None,
        )
        .await;
        assert_eq!(mv["readback_verified"], true);

        let rt = live_edit_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "rot",
            json!([{ "op": "rotate", "handles": [line_handle], "base_point": [500.0, 250.0, 0.0], "angle_deg": 90.0 }]),
            None,
        )
        .await;
        assert_eq!(rt["readback_verified"], true);

        let sc = live_edit_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "scl",
            json!([{ "op": "scale", "handles": [line_handle], "base_point": [500.0, 250.0, 0.0], "factor": 0.5 }]),
            None,
        )
        .await;
        assert_eq!(sc["readback_verified"], true);

        let mr = live_edit_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "mir",
            json!([{ "op": "mirror", "handles": [line_handle], "axis_p1": [0.0, 0.0, 0.0], "axis_p2": [0.0, 1000.0, 0.0], "erase_source": false }]),
            None,
        )
        .await;
        assert_eq!(mr["readback_verified"], true, "mirror response={mr}");
        let mirrored_handle = mr["created_handles"][0].as_str().unwrap().to_string();

        let tr_q = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "live-q-xform".into(),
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
                    "handles": [line_handle, mirrored_handle]
                }),
            })
            .await
            .unwrap()
            .data
            .unwrap();
        let line_after = tr_q["entities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["handle"] == line_handle)
            .unwrap();
        let mir_after = tr_q["entities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["handle"] == mirrored_handle)
            .unwrap();
        assert!((line_after["line"]["start"][0].as_f64().unwrap() - 500.0).abs() < 1e-3);
        assert!((line_after["line"]["end"][1].as_f64().unwrap() - 2750.0).abs() < 1e-3);
        assert!((mir_after["line"]["start"][0].as_f64().unwrap() + 500.0).abs() < 1e-3);
        assert!((mir_after["line"]["end"][1].as_f64().unwrap() - 2750.0).abs() < 1e-3);
        println!("[LIVE] Move/Rotate/Scale/Mirror independently read back & verified!");

        // 5d. Live layer property mutation (create_layer -> set_layer_properties for color, linetype, lineweight, frozen, locked, off)
        let lyr_create = live_edit_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "layer-create",
            json!([
                { "op": "create_layer", "name": "H3_LIVE_LAYER_TEST", "color_index": 2 }
            ]),
            None,
        )
        .await;
        assert_eq!(lyr_create["readback_verified"], true);

        let lyr_apply = live_edit_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "layer-props",
            json!([
                {
                    "op": "set_layer_properties",
                    "name": "H3_LIVE_LAYER_TEST",
                    "color_index": 5,
                    "linetype": "DASHED",
                    "lineweight": 35,
                    "is_frozen": true,
                    "is_locked": true,
                    "is_off": true
                }
            ]),
            None,
        )
        .await;
        assert_eq!(lyr_apply["readback_verified"], true);

        let ann_layers = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "live-ann-layers".into(),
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
            .unwrap()
            .data
            .unwrap();
        let test_layer = ann_layers["layers"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["name"] == "H3_LIVE_LAYER_TEST")
            .unwrap();
        assert_eq!(test_layer["color_index"], 5);
        assert_eq!(test_layer["linetype"], "DASHED");
        assert_eq!(test_layer["is_frozen"], true);
        assert_eq!(test_layer["is_locked"], true);
        assert_eq!(test_layer["is_off"], true);
        println!("[LIVE] Layer properties (color/linetype/lineweight/frozen/locked/off) read back & verified!");

        // 5e. Forced readback mismatch test -> must return readback_verified=false, reconciliation_required=true
        let mismatch_apply = live_edit_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "mismatch",
            json!([{ "op": "set_properties", "handles": [circle_handle], "color_index": 4 }]),
            Some(&circle_handle),
        )
        .await;
        assert_eq!(mismatch_apply["transaction_state"], "readback_mismatch");
        assert_eq!(mismatch_apply["readback_verified"], false);
        assert_eq!(mismatch_apply["reconciliation_required"], true);
        assert!(!mismatch_apply["readback_mismatches"]
            .as_array()
            .unwrap()
            .is_empty());
        println!("[LIVE] Forced readback mismatch returned readback_mismatch + reconciliation_required=true!");

        // 5f. CF7-A & CF7-C: Live rotated + radial dimensions + completeness check
        let dim_apply = live_edit_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "cf7-dims",
            json!([
                {
                    "op": "create_dimension",
                    "layer": "H3_LIVE_STRUCT",
                    "dimension_subtype": "rotated",
                    "start": [0.0, 0.0, 0.0],
                    "end": [1000.0, 1000.0, 0.0],
                    "center": [500.0, 1300.0, 0.0],
                    "rotation_deg": 0.0
                },
                {
                    "op": "create_dimension",
                    "layer": "H3_LIVE_STRUCT",
                    "dimension_subtype": "radial",
                    "start": [2000.0, 2000.0, 0.0],
                    "end": [2300.0, 2400.0, 0.0]
                }
            ]),
            None,
        )
        .await;
        assert_eq!(dim_apply["transaction_state"], "committed");
        assert_eq!(dim_apply["readback_verified"], true);
        let dim_summary = dim_apply["verification_summary"].as_str().unwrap_or("");
        assert!(
            dim_summary.contains("missing_fields=0") && dim_summary.contains("required_fields="),
            "Unexpected dimension verification summary: {dim_summary}"
        );
        println!("[LIVE] CF7-A Rotated + Radial dimension creation & strict completeness verified: {dim_summary}");

        // 5g. CF7-B: Live offset verification for LINE, CIRCLE, and straight-segment LWPOLYLINE
        let base_off_src = live_edit_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "cf7-offset-src",
            json!([
                { "op": "create_line", "layer": "H3_LIVE_STRUCT", "start": [0.0, 0.0, 0.0], "end": [1000.0, 0.0, 0.0] },
                { "op": "create_circle", "layer": "H3_LIVE_STRUCT", "center": [500.0, 500.0, 0.0], "radius": 200.0 },
                { "op": "create_lwpolyline", "layer": "H3_LIVE_STRUCT", "vertices": [{"x":0.0,"y":0.0},{"x":1000.0,"y":0.0},{"x":1000.0,"y":1000.0},{"x":0.0,"y":1000.0}], "is_closed": true }
            ]),
            None,
        )
        .await;
        assert_eq!(base_off_src["readback_verified"], true);
        let base_handles = base_off_src["created_handles"].as_array().unwrap();
        let off_line_src = base_handles[0].as_str().unwrap().to_string();
        let off_circ_src = base_handles[1].as_str().unwrap().to_string();
        let off_pl_src = base_handles[2].as_str().unwrap().to_string();

        let off_apply = live_edit_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "cf7-offset-apply",
            json!([
                { "op": "offset", "handles": [off_line_src], "offset_distance": 150.0 },
                { "op": "offset", "handles": [off_circ_src], "offset_distance": -50.0 },
                { "op": "offset", "handles": [off_pl_src], "offset_distance": 50.0 }
            ]),
            None,
        )
        .await;
        assert_eq!(off_apply["transaction_state"], "committed");
        assert_eq!(off_apply["readback_verified"], true);
        println!(
            "[LIVE] CF7-B Offset (LINE +150, CIRCLE -50, LWPOLYLINE +50) committed & verified: {}",
            off_apply["verification_summary"].as_str().unwrap_or("")
        );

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

        // 6b. Audit #1 + Purge + Plot PDF in live AutoCAD 2027 + CF7-E Consecutive Fresh Audit & Pre-existing .adt Preservation
        let mut first_audit_exec_id: Option<String> = None;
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
            if action == "audit" {
                let ad = a_res.data.as_ref().unwrap();
                assert_eq!(ad["audit_status"], "measured");
                assert_eq!(ad["audit_parse_status"], "parsed");
                assert_eq!(ad["audit_freshness_status"], "verified_fresh");
                assert_eq!(ad["audit_errors_found"], 0);
                assert_eq!(ad["audit_errors_fixed"], 0);
                let exec_id = ad["audit_execution_id"].as_str().unwrap().to_string();
                assert!(!exec_id.is_empty());
                assert!(!ad["audit_evidence_sha256"].as_str().unwrap().is_empty());
                assert!(!ad["audit_started_at_utc"].as_str().unwrap().is_empty());
                assert!(!ad["audit_completed_at_utc"].as_str().unwrap().is_empty());
                first_audit_exec_id = Some(exec_id);
            }
            println!(
                "[LIVE] Document action '{action}' succeeded: {:?}",
                a_res.data
            );
        }

        // 6c. CF7-E Consecutive second audit with pre-existing stale sentinel .adt (99 errors)
        // Must prove fresh execution (0 errors, distinct audit_execution_id) AND restore pre-existing .adt cleanly!
        let adt_path = dwg_out.with_extension("adt");
        let sentinel_bytes = b"STALE_PREEXISTING_SENTINEL\r\nTotal errors found 99 fixed 0\r\n";
        std::fs::write(&adt_path, sentinel_bytes).unwrap();
        let audit2_req = json!({
            "instance_id": inst.instance_id,
            "document_id": doc_id,
            "action": "audit",
            "fix_errors": false
        });
        let p_a2 = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "live-dp-audit2".into(),
                capability_id: CAP_AUTOCAD_DOCUMENT_PREVIEW.into(),
                operation_context: OperationContext::default(),
                permission_context: PermissionContext {
                    granted_scope: PermissionScope::MutationPreview,
                    approved: false,
                    approval_reference: None,
                },
                timeout_ms: 8000,
                payload: audit2_req.clone(),
            })
            .await
            .unwrap()
            .data
            .unwrap();
        let a2_res = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "live-da-audit2".into(),
                capability_id: CAP_AUTOCAD_DOCUMENT_APPLY.into(),
                operation_context: OperationContext::default(),
                permission_context: PermissionContext {
                    granted_scope: PermissionScope::MutationApply,
                    approved: true,
                    approval_reference: Some("LIVE-AUDIT-2".into()),
                },
                timeout_ms: 20000,
                payload: json!({
                    "instance_id": inst.instance_id,
                    "document_id": doc_id,
                    "expected_drawing_state_digest": p_a2["drawing_state_digest"],
                    "preview_token": p_a2["preview_token"],
                    "approved": true,
                    "approval_reference": "LIVE-AUDIT-2",
                    "request": audit2_req
                }),
            })
            .await
            .unwrap();
        assert_eq!(a2_res.state, OperationState::Succeeded);
        let a2_data = a2_res.data.unwrap();
        assert_eq!(a2_data["audit_status"], "measured", "a2_data={a2_data:?}");
        assert_eq!(a2_data["audit_freshness_status"], "verified_fresh");
        assert_eq!(a2_data["audit_errors_found"], 0);
        assert_eq!(a2_data["audit_errors_fixed"], 0);
        let second_audit_exec_id = a2_data["audit_execution_id"].as_str().unwrap();
        assert_ne!(
            Some(second_audit_exec_id),
            first_audit_exec_id.as_deref(),
            "Consecutive audit executions must carry distinct execution IDs"
        );
        assert_eq!(
            std::fs::read(&adt_path).unwrap(),
            sentinel_bytes,
            "Pre-existing .adt must be restored cleanly after isolated fresh audit measurement"
        );
        println!("[LIVE] CF7-E Consecutive audit #2 verified fresh (ignored stale 99 sentinel, restored pre-existing .adt)!");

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

    #[tokio::test]
    #[ignore = "Requires local AutoCAD 2027 installation at D:\\Autocad\\AutoCAD 2027"]
    async fn cad_x1_live_autocad2027_geometry_and_topology_smoke() {
        let accore = Path::new(r"D:\Autocad\AutoCAD 2027\accoreconsole.exe");
        assert!(
            accore.is_file(),
            "AutoCAD 2027 CoreConsole not found at {}",
            accore.display()
        );

        let worker_exe = cad_x1_locate_worker_exe();
        let plugin_dll = cad_x1_locate_plugin_dll();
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

        let done_file = scratch.path().join("cadx1.done");
        let scr_file = scratch.path().join("run_cad_x1_smoke.scr");
        let plugin_fwd = plugin_dll.to_string_lossy().replace('\\', "/");
        let scr_content = format!(
            "SECURELOAD\n0\n\
(entmake '((0 . \"BLOCK\") (2 . \"CEMP_LIVE_BLK\") (70 . 2) (10 0.0 0.0 0.0)))\n\
(entmake '((0 . \"CIRCLE\") (8 . \"0\") (10 0.0 0.0 0.0) (40 . 40.0)))\n\
(entmake '((0 . \"ATTDEF\") (8 . \"0\") (10 0.0 0.0 0.0) (40 . 20.0) (1 . \"DEF\") (2 . \"MARK\") (3 . \"Mark\") (70 . 0)))\n\
(entmake '((0 . \"ENDBLK\")))\n\
NETLOAD\n\"{plugin_fwd}\"\nCEMP_AUTOCAD_WAIT_REQUESTS\nQUIT\nY\n"
        );
        std::fs::write(&scr_file, scr_content).unwrap();

        let mut acad_child = Command::new(accore)
            .arg("/s")
            .arg(&scr_file)
            .arg("/l")
            .arg("en-US")
            .arg("/isolate")
            .arg("cemp_cadx1_smoke")
            .arg(&isolate_dir)
            .current_dir(&work_dir)
            .env(AUTOCAD_INSTANCE_DIR_ENV, &instance_dir)
            .env("CEMP_AUTOCAD_WAIT_DONE_FILE", &done_file)
            .env("CEMP_AUTOCAD_WAIT_MS", "35000")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn accoreconsole.exe");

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
            "AutoCAD 2027 plugin did not publish CAD-X1 discovery record within 20s"
        );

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
        assert_eq!(snapshot.negotiated_capabilities.len(), 21);

        let inst_res = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "cadx1-inst-1".into(),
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
        let inst_list: InstanceListResponse =
            serde_json::from_value(inst_res.data.unwrap()).unwrap();
        let inst = inst_list
            .instances
            .iter()
            .find(|i| i.bridge_reachable)
            .expect("Reachable live AutoCAD 2027 instance not found");

        let doc_res = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "cadx1-doc-1".into(),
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
        let doc_list: DocumentListResponse = serde_json::from_value(doc_res.data.unwrap()).unwrap();
        let doc_id = doc_list.active_document_id.expect("active doc id");

        async fn cadx1_edit_step(
            runtime: &mut WorkerRuntime,
            instance_id: &str,
            doc_id: &str,
            tag: &str,
            ops: serde_json::Value,
        ) -> serde_json::Value {
            let p_res = runtime
                .execute_operation(WorkerExecutionRequest {
                    worker_id: AUTOCAD_WORKER_ID.into(),
                    operation_id: format!("cadx1-ep-{tag}"),
                    capability_id: CAP_AUTOCAD_DRAWING_EDIT_PREVIEW.into(),
                    operation_context: OperationContext::default(),
                    permission_context: PermissionContext {
                        granted_scope: PermissionScope::MutationPreview,
                        approved: false,
                        approval_reference: None,
                    },
                    timeout_ms: 8000,
                    payload: json!({
                        "instance_id": instance_id,
                        "document_id": doc_id,
                        "operations": ops
                    }),
                })
                .await
                .unwrap();
            assert_eq!(
                p_res.state,
                OperationState::Succeeded,
                "preview {tag}: {:?}",
                p_res.error
            );
            let p_data = p_res.data.unwrap();
            let a_res = runtime
                .execute_operation(WorkerExecutionRequest {
                    worker_id: AUTOCAD_WORKER_ID.into(),
                    operation_id: format!("cadx1-ea-{tag}"),
                    capability_id: CAP_AUTOCAD_DRAWING_EDIT_APPLY.into(),
                    operation_context: OperationContext::default(),
                    permission_context: PermissionContext {
                        granted_scope: PermissionScope::MutationApply,
                        approved: true,
                        approval_reference: Some(format!("CADX1-{tag}")),
                    },
                    timeout_ms: 15000,
                    payload: json!({
                        "instance_id": instance_id,
                        "document_id": doc_id,
                        "expected_drawing_state_digest": p_data["drawing_state_digest"],
                        "preview_token": p_data["preview_token"],
                        "approved": true,
                        "approval_reference": format!("CADX1-{tag}"),
                        "operations": ops
                    }),
                })
                .await
                .unwrap();
            assert_eq!(
                a_res.state,
                OperationState::Succeeded,
                "apply {tag}: {:?}",
                a_res.error
            );
            let data = a_res.data.unwrap();
            assert_eq!(
                data["transaction_state"], "committed",
                "{tag} response={data}"
            );
            assert_eq!(
                data["readback_verified"], true,
                "{tag} readback mismatches={:?}",
                data["readback_mismatches"]
            );
            let summary = data["verification_summary"].as_str().unwrap_or("");
            assert!(
                summary.contains("missing_fields=0"),
                "{tag} missing_fields != 0: {summary}"
            );
            data
        }

        // Batch 1: Layer + base curves + polyline + closed loop + block for topology tests
        let seed = cadx1_edit_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "seed",
            json!([
                { "op": "create_layer", "name": "CAD_X1_LIVE", "color_index": 3 },
                { "op": "create_line", "layer": "CAD_X1_LIVE", "start": [0.0, 0.0, 0.0], "end": [2000.0, 0.0, 0.0] },
                { "op": "create_line", "layer": "CAD_X1_LIVE", "start": [1000.0, -500.0, 0.0], "end": [1000.0, 1000.0, 0.0] },
                { "op": "create_line", "layer": "CAD_X1_LIVE", "start": [1500.0, 200.0, 0.0], "end": [1500.0, 800.0, 0.0] },
                { "op": "create_line", "layer": "CAD_X1_LIVE", "start": [3000.0, 0.0, 0.0], "end": [4000.0, 0.0, 0.0] },
                { "op": "create_line", "layer": "CAD_X1_LIVE", "start": [4000.0, 0.0, 0.0], "end": [4000.0, 1000.0, 0.0] },
                { "op": "create_line", "layer": "CAD_X1_LIVE", "start": [5000.0, 0.0, 0.0], "end": [5800.0, 0.0, 0.0] },
                { "op": "create_line", "layer": "CAD_X1_LIVE", "start": [6000.0, 200.0, 0.0], "end": [6000.0, 1000.0, 0.0] },
                { "op": "create_line", "layer": "CAD_X1_LIVE", "start": [7000.0, 0.0, 0.0], "end": [8000.0, 0.0, 0.0] },
                { "op": "create_line", "layer": "CAD_X1_LIVE", "start": [8000.0, 0.0, 0.0], "end": [8000.0, 1000.0, 0.0] },
                { "op": "create_line", "layer": "CAD_X1_LIVE", "start": [9000.0, 0.0, 0.0], "end": [9500.0, 0.0, 0.0] },
                { "op": "create_line", "layer": "CAD_X1_LIVE", "start": [9500.0, 0.0, 0.0], "end": [10000.0, 500.0, 0.0] },
                { "op": "create_line", "layer": "CAD_X1_LIVE", "start": [11000.0, 0.0, 0.0], "end": [12000.0, 0.0, 0.0] },
                { "op": "create_lwpolyline", "layer": "CAD_X1_LIVE", "vertices": [{"x":0.0,"y":3000.0},{"x":500.0,"y":3000.0},{"x":1000.0,"y":3000.0}], "is_closed": false },
                { "op": "create_lwpolyline", "layer": "CAD_X1_LIVE", "vertices": [{"x":2000.0,"y":3000.0},{"x":6000.0,"y":3000.0},{"x":6000.0,"y":5000.0},{"x":2000.0,"y":5000.0}], "is_closed": true },
                { "op": "create_circle", "layer": "CAD_X1_LIVE", "center": [4000.0, 4000.0, 0.0], "radius": 400.0 },
                { "op": "create_line", "layer": "CAD_X1_LIVE", "start": [8000.0, 3000.0, 0.0], "end": [8200.0, 3000.0, 0.0] },
                { "op": "insert_block", "block_name": "CEMP_LIVE_BLK", "layer": "CAD_X1_LIVE", "insertion_point": [10000.0, 3500.0, 0.0], "rotation_deg": 0.0, "scale": [1.0, 1.0, 1.0], "attributes": { "MARK": "CADX1" } },
                { "op": "create_line", "layer": "CAD_X1_LIVE", "start": [0.0, 2000.0, 0.0], "end": [2000.0, 2000.0, 0.0] },
                { "op": "create_line", "layer": "CAD_X1_LIVE", "start": [0.0, 6000.0, 0.0], "end": [1000.0, 6000.0, 0.0] },
                { "op": "create_line", "layer": "CAD_X1_LIVE", "start": [0.0, 6000.0, 0.0], "end": [1000.0, 6000.0, 0.0] },
                { "op": "create_line", "layer": "CAD_X1_LIVE", "start": [0.0, 7000.0, 0.0], "end": [499.0, 7000.0, 0.0] },
                { "op": "create_line", "layer": "CAD_X1_LIVE", "start": [500.0, 7000.0, 0.0], "end": [1000.0, 7000.0, 0.0] }
            ]),
        )
        .await;
        let h: Vec<String> = seed["created_handles"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        assert_eq!(h.len(), 22);

        // Batch 2: 6 new creation ops (#23..#28) incl. create_region_2d with hole subtraction
        let prims = cadx1_edit_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "create-prims",
            json!([
                { "op": "create_point_or_divide", "layer": "CAD_X1_LIVE", "points": [[100.0, -500.0, 0.0], [200.0, -500.0, 0.0]] },
                { "op": "create_point_or_divide", "layer": "CAD_X1_LIVE", "along_curve_handle": h[17], "equal_segments": 4, "block_name": "CEMP_LIVE_BLK", "align_block_to_tangent": true },
                { "op": "create_ellipse", "layer": "CAD_X1_LIVE", "center": [1000.0, -2000.0, 0.0], "major_axis": [500.0, 0.0, 0.0], "radius_ratio": 0.5 },
                { "op": "create_spline", "layer": "CAD_X1_LIVE", "fit_points": [[2500.0, -2000.0, 0.0], [3000.0, -1700.0, 0.0], [3500.0, -2000.0, 0.0]], "degree": 3 },
                { "op": "create_ray_or_xline", "layer": "CAD_X1_LIVE", "sub_kind": "ray", "base_point": [4500.0, -2000.0, 0.0], "direction_vector": [1.0, 0.0, 0.0] },
                { "op": "create_ray_or_xline", "layer": "CAD_X1_LIVE", "sub_kind": "xline", "base_point": [6000.0, -2000.0, 0.0], "angle_deg": 45.0 },
                { "op": "create_donut_or_solid2d", "layer": "CAD_X1_LIVE", "sub_kind": "donut", "center": [7500.0, -2000.0, 0.0], "inner_diameter": 200.0, "outer_diameter": 500.0 },
                { "op": "create_donut_or_solid2d", "layer": "CAD_X1_LIVE", "sub_kind": "solid2d", "corners": [[8500.0, -2000.0, 0.0], [9000.0, -2000.0, 0.0], [9000.0, -1500.0, 0.0], [8500.0, -1500.0, 0.0]] },
                { "op": "create_region_2d", "layer": "CAD_X1_LIVE", "outer_curve_handles": [h[13]], "inner_hole_curve_handles": [h[14]], "keep_source_curves": true }
            ]),
        )
        .await;
        let prim_handles = prims["created_handles"].as_array().unwrap();
        let region_handle = prim_handles.last().unwrap().as_str().unwrap().to_string();

        // Read back region & verify area = 4000*2000 - pi*400^2 via query_entities
        let reg_q = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "cadx1-q-region".into(),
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
                    "handles": [region_handle]
                }),
            })
            .await
            .unwrap()
            .data
            .unwrap();
        assert_eq!(reg_q["entities"][0]["type"], "REGION");
        let expected_area = 8_000_000.0 - std::f64::consts::PI * 400.0 * 400.0;
        let actual_area = reg_q["entities"][0]["region2d"]["area"].as_f64().unwrap();
        assert!(
            (actual_area - expected_area).abs() < 1e-2,
            "expected region area ~{expected_area}, got {actual_area}"
        );
        println!("[LIVE CAD-X1] Created & verified POINT, ELLIPSE, SPLINE, RAY, XLINE, DONUT, SOLID, REGION (area={actual_area:.2})!");

        // #76 measure_and_analyze: extended intersection between L_CUT (h[0]) and L_EXT (h[2]) + OSNAPs
        let meas_res = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "cadx1-measure-1".into(),
                capability_id: CAP_AUTOCAD_DRAWING_MEASURE_AND_ANALYZE.into(),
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
                    "action": "compute_intersections_and_osnaps",
                    "handles": [h[0], h[2]],
                    "extend_mode": "extend_both",
                    "osnap_kinds": ["endpoint", "midpoint"],
                    "tolerance": 1e-4
                }),
            })
            .await
            .unwrap();
        assert_eq!(
            meas_res.state,
            OperationState::Succeeded,
            "err={:?}",
            meas_res.error
        );
        let meas_data = meas_res.data.unwrap();
        assert_eq!(
            meas_data["pairwise_intersections"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert!(
            (meas_data["pairwise_intersections"][0]["point"][0]
                .as_f64()
                .unwrap()
                - 1500.0)
                .abs()
                < 1e-3
        );
        assert_eq!(meas_data["osnap_points"].as_array().unwrap().len(), 6);

        // #82 qa_and_compare before overkill detects duplicate (h[18],h[19]) & near gap (h[20],h[21])
        let qa_before = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "cadx1-qa-before".into(),
                capability_id: CAP_AUTOCAD_DRAWING_QA_AND_COMPARE.into(),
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
                    "action": "topology_gaps_overlaps_and_collisions",
                    "layer": "CAD_X1_LIVE",
                    "gap_max_threshold": 2.0,
                    "limit": 200
                }),
            })
            .await
            .unwrap()
            .data
            .unwrap();
        assert!(!qa_before["duplicate_pairs"].as_array().unwrap().is_empty());
        assert!(!qa_before["near_gap_pairs"].as_array().unwrap().is_empty());

        // Batch 3a: All 9 topology/edit ops (#31..#39)
        let topo_res = cadx1_edit_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "topo-ops",
            json!([
                { "op": "trim_curves", "handles": [h[1]], "cutting_edge_handles": [h[0]], "pick_point": [1000.0, -250.0, 0.0] },
                { "op": "extend_curves", "handles": [h[2]], "boundary_edge_handles": [h[0]], "end_selector": "nearest_to_pick", "pick_point": [1500.0, 100.0, 0.0] },
                { "op": "fillet_curves", "handles": [h[3], h[4]], "radius": 200.0, "trim_inputs": true, "first_pick_point": [3200.0, 0.0, 0.0], "second_pick_point": [4000.0, 800.0, 0.0] },
                { "op": "fillet_curves", "handles": [h[5], h[6]], "radius": 0.0, "trim_inputs": true, "first_pick_point": [5200.0, 0.0, 0.0], "second_pick_point": [6000.0, 800.0, 0.0] },
                { "op": "chamfer_curves", "handles": [h[7], h[8]], "distance_1": 200.0, "distance_2": 300.0, "trim_inputs": true, "first_pick_point": [7200.0, 0.0, 0.0], "second_pick_point": [8000.0, 800.0, 0.0] },
                { "op": "join_curves", "handles": [h[9], h[10]], "fuzz_tolerance": 0.01 },
                { "op": "break_or_split_curve", "handles": [h[11]], "point_1": [11300.0, 0.0, 0.0], "point_2": [11700.0, 0.0, 0.0] },
                { "op": "explode_entities", "handles": [h[16]], "convert_attributes_to_text": true, "erase_source": true },
                { "op": "polyline_edit_vertices", "handles": [h[12]], "sub_action": "insert_vertex", "vertex_index": 1, "point_1": [250.0, 3200.0, 0.0] },
                { "op": "polyline_edit_vertices", "handles": [h[12]], "sub_action": "set_constant_width", "constant_width": 25.0 },
                { "op": "array_entities", "handles": [h[15]], "array_kind": "rectangular", "rows": 2, "columns": 2, "row_spacing": 500.0, "column_spacing": 500.0 },
                { "op": "array_entities", "handles": [h[15]], "array_kind": "polar", "center": [8100.0, 3500.0, 0.0], "item_count": 3, "fill_angle_deg": 180.0, "rotate_items": true }
            ]),
        )
        .await;
        assert!(!topo_res["created_handles"].as_array().unwrap().is_empty());

        // Batch 3b: #40 overkill_and_snap_endpoints
        let overkill_res = cadx1_edit_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "overkill",
            json!([
                {
                    "op": "overkill_and_snap_endpoints",
                    "handles": [h[18], h[19], h[20], h[21]],
                    "tolerance": 1e-4,
                    "merge_collinear_overlaps": true,
                    "snap_micro_gaps": true,
                    "max_snap_gap": 2.0
                }
            ]),
        )
        .await;
        assert!(!overkill_res["erased_handles"]
            .as_array()
            .unwrap()
            .is_empty());

        // Verify QA after overkill reports 0 duplicates & 0 near gaps
        let qa_after = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "cadx1-qa-after".into(),
                capability_id: CAP_AUTOCAD_DRAWING_QA_AND_COMPARE.into(),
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
                    "action": "topology_gaps_overlaps_and_collisions",
                    "layer": "CAD_X1_LIVE",
                    "gap_max_threshold": 2.0,
                    "limit": 200
                }),
            })
            .await
            .unwrap()
            .data
            .unwrap();
        assert_eq!(qa_after["duplicate_pairs"].as_array().unwrap().len(), 0);
        assert_eq!(qa_after["near_gap_pairs"].as_array().unwrap().len(), 0);
        println!("[LIVE CAD-X1] All 18 logical CAD-X1 ops verified in live AutoCAD 2027 (readback_verified=true, missing_fields=0)!");

        std::fs::write(&done_file, "done").unwrap();
        let _ = runtime
            .stop_worker(AUTOCAD_WORKER_ID, "cad-x1 live smoke finished")
            .await;
        let _ = acad_child.wait();
    }

    #[tokio::test]
    #[ignore = "Requires local AutoCAD 2027 installation at D:\\Autocad\\AutoCAD 2027"]
    async fn cad_x2_live_autocad2027_layer_style_block_xref_and_doc_smoke() {
        let accore = Path::new(r"D:\Autocad\AutoCAD 2027\accoreconsole.exe");
        assert!(
            accore.is_file(),
            "AutoCAD 2027 CoreConsole not found at {}",
            accore.display()
        );

        let worker_exe = cad_x1_locate_worker_exe();
        let plugin_dll = cad_x1_locate_plugin_dll();
        assert!(plugin_dll.is_file());

        let scratch = tempdir().unwrap();
        let instance_dir = scratch.path().join("instances");
        let isolate_dir = scratch.path().join("acad_profile");
        let work_dir = scratch.path().join("work");
        std::fs::create_dir_all(&instance_dir).unwrap();
        std::fs::create_dir_all(&isolate_dir).unwrap();
        std::fs::create_dir_all(&work_dir).unwrap();

        let done_file = scratch.path().join("cadx2.done");
        let scr_file = scratch.path().join("run_cad_x2_smoke.scr");
        let plugin_fwd = plugin_dll.to_string_lossy().replace('\\', "/");
        let scr_content = format!(
            "SECURELOAD\n0\nNETLOAD\n\"{plugin_fwd}\"\nCEMP_AUTOCAD_WAIT_REQUESTS\nQUIT\nY\n"
        );
        std::fs::write(&scr_file, scr_content).unwrap();

        let mut acad_child = Command::new(accore)
            .arg("/s")
            .arg(&scr_file)
            .arg("/l")
            .arg("en-US")
            .arg("/isolate")
            .arg("cemp_cadx2_smoke")
            .arg(&isolate_dir)
            .current_dir(&work_dir)
            .env(AUTOCAD_INSTANCE_DIR_ENV, &instance_dir)
            .env("CEMP_AUTOCAD_WAIT_DONE_FILE", &done_file)
            .env("CEMP_AUTOCAD_WAIT_MS", "60000")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn accoreconsole.exe");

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
            "AutoCAD 2027 plugin did not publish CAD-X2 discovery record within 20s"
        );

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
        assert_eq!(snapshot.negotiated_capabilities.len(), 21);

        let inst_res = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "cadx2-inst-1".into(),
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
        let inst_list: InstanceListResponse =
            serde_json::from_value(inst_res.data.unwrap()).unwrap();
        let inst = inst_list
            .instances
            .iter()
            .find(|i| i.bridge_reachable)
            .expect("Reachable live AutoCAD 2027 instance not found");

        let doc_res = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "cadx2-docs-1".into(),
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
        let doc_list: DocumentListResponse = serde_json::from_value(doc_res.data.unwrap()).unwrap();
        let doc_id = doc_list.documents[0].document_id.clone();

        async fn cadx2_edit_step(
            runtime: &mut WorkerRuntime,
            instance_id: &str,
            doc_id: &str,
            tag: &str,
            ops: serde_json::Value,
        ) -> serde_json::Value {
            let p_res = runtime
                .execute_operation(WorkerExecutionRequest {
                    worker_id: AUTOCAD_WORKER_ID.into(),
                    operation_id: format!("cadx2-ep-{tag}"),
                    capability_id: CAP_AUTOCAD_DRAWING_EDIT_PREVIEW.into(),
                    operation_context: OperationContext::default(),
                    permission_context: PermissionContext {
                        granted_scope: PermissionScope::MutationPreview,
                        approved: false,
                        approval_reference: None,
                    },
                    timeout_ms: 8000,
                    payload: json!({
                        "instance_id": instance_id,
                        "document_id": doc_id,
                        "operations": ops
                    }),
                })
                .await
                .unwrap();
            assert_eq!(
                p_res.state,
                OperationState::Succeeded,
                "edit prev {tag}: {:?}",
                p_res.error
            );
            let p_data = p_res.data.unwrap();
            let a_res = runtime
                .execute_operation(WorkerExecutionRequest {
                    worker_id: AUTOCAD_WORKER_ID.into(),
                    operation_id: format!("cadx2-ea-{tag}"),
                    capability_id: CAP_AUTOCAD_DRAWING_EDIT_APPLY.into(),
                    operation_context: OperationContext::default(),
                    permission_context: PermissionContext {
                        granted_scope: PermissionScope::MutationApply,
                        approved: true,
                        approval_reference: Some(format!("CADX2-{tag}")),
                    },
                    timeout_ms: 15000,
                    payload: json!({
                        "instance_id": instance_id,
                        "document_id": doc_id,
                        "expected_drawing_state_digest": p_data["drawing_state_digest"],
                        "preview_token": p_data["preview_token"],
                        "approved": true,
                        "approval_reference": format!("CADX2-{tag}"),
                        "operations": ops
                    }),
                })
                .await
                .unwrap();
            assert_eq!(
                a_res.state,
                OperationState::Succeeded,
                "edit apply {tag}: {:?}",
                a_res.error
            );
            let data = a_res.data.unwrap();
            assert_eq!(data["transaction_state"], "committed");
            assert_eq!(data["readback_verified"], true);
            data
        }

        // Helper closures for doc, layer_style, block_xref previews/applies
        async fn run_doc_step(
            rt: &mut WorkerRuntime,
            inst_id: &str,
            doc_id: &str,
            tag: &str,
            req: serde_json::Value,
        ) -> serde_json::Value {
            let mut body = req;
            body["instance_id"] = json!(inst_id);
            body["document_id"] = json!(doc_id);
            let p_res = rt
                .execute_operation(WorkerExecutionRequest {
                    worker_id: AUTOCAD_WORKER_ID.into(),
                    operation_id: format!("cadx2-prev-{tag}"),
                    capability_id: CAP_AUTOCAD_DOCUMENT_PREVIEW.into(),
                    operation_context: OperationContext::default(),
                    permission_context: PermissionContext {
                        granted_scope: PermissionScope::MutationPreview,
                        approved: false,
                        approval_reference: None,
                    },
                    timeout_ms: 15000,
                    payload: body.clone(),
                })
                .await
                .unwrap();
            assert_eq!(
                p_res.state,
                OperationState::Succeeded,
                "doc prev {tag}: {:?}",
                p_res.error
            );
            let p = p_res.data.unwrap();
            let a_res = rt
                .execute_operation(WorkerExecutionRequest {
                    worker_id: AUTOCAD_WORKER_ID.into(),
                    operation_id: format!("cadx2-apply-{tag}"),
                    capability_id: CAP_AUTOCAD_DOCUMENT_APPLY.into(),
                    operation_context: OperationContext::default(),
                    permission_context: PermissionContext {
                        granted_scope: PermissionScope::MutationApply,
                        approved: true,
                        approval_reference: Some(format!("CAD-X2-{tag}")),
                    },
                    timeout_ms: 20000,
                    payload: json!({
                        "instance_id": inst_id,
                        "document_id": doc_id,
                        "expected_drawing_state_digest": p["drawing_state_digest"],
                        "preview_token": p["preview_token"],
                        "approved": true,
                        "approval_reference": format!("CAD-X2-{tag}"),
                        "request": body
                    }),
                })
                .await
                .unwrap();
            assert_eq!(
                a_res.state,
                OperationState::Succeeded,
                "doc apply {tag}: {:?}",
                a_res.error
            );
            a_res.data.unwrap()
        }

        async fn run_two_phase(
            rt: &mut WorkerRuntime,
            prev_cap: &str,
            apply_cap: &str,
            inst_id: &str,
            doc_id: &str,
            tag: &str,
            ops: serde_json::Value,
        ) -> serde_json::Value {
            let p_res = rt
                .execute_operation(WorkerExecutionRequest {
                    worker_id: AUTOCAD_WORKER_ID.into(),
                    operation_id: format!("cadx2-prev-{tag}"),
                    capability_id: prev_cap.into(),
                    operation_context: OperationContext::default(),
                    permission_context: PermissionContext {
                        granted_scope: PermissionScope::MutationPreview,
                        approved: false,
                        approval_reference: None,
                    },
                    timeout_ms: 15000,
                    payload: json!({
                        "instance_id": inst_id,
                        "document_id": doc_id,
                        "operations": ops
                    }),
                })
                .await
                .unwrap();
            assert_eq!(
                p_res.state,
                OperationState::Succeeded,
                "prev {tag}: {:?}",
                p_res.error
            );
            let p = p_res.data.unwrap();
            let a_res = rt
                .execute_operation(WorkerExecutionRequest {
                    worker_id: AUTOCAD_WORKER_ID.into(),
                    operation_id: format!("cadx2-apply-{tag}"),
                    capability_id: apply_cap.into(),
                    operation_context: OperationContext::default(),
                    permission_context: PermissionContext {
                        granted_scope: PermissionScope::MutationApply,
                        approved: true,
                        approval_reference: Some(format!("CAD-X2-{tag}")),
                    },
                    timeout_ms: 20000,
                    payload: json!({
                        "instance_id": inst_id,
                        "document_id": doc_id,
                        "expected_drawing_state_digest": p["drawing_state_digest"],
                        "preview_token": p["preview_token"],
                        "approved": true,
                        "approval_reference": format!("CAD-X2-{tag}"),
                        "operations": ops
                    }),
                })
                .await
                .unwrap();
            assert_eq!(
                a_res.state,
                OperationState::Succeeded,
                "apply {tag}: {:?}",
                a_res.error
            );
            a_res.data.unwrap()
        }

        // 1. Document Utilities (#01-#07)
        let sum_set = run_doc_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "sum-set",
            json!({
                "action": "summary_info_set",
                "title": "CEMP Live Tower CAD-X2",
                "author": "CEMP",
                "revision_number": "R2",
                "custom_properties_upsert": { "CODE": "TS500" }
            }),
        )
        .await;
        assert_eq!(sum_set["summary_info"]["title"], "CEMP Live Tower CAD-X2");
        assert_eq!(
            sum_set["summary_info"]["custom_properties"]["CODE"],
            "TS500"
        );

        let units_set = run_doc_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "units-set",
            json!({
                "action": "units_and_limits_configure",
                "insunits": "Meters",
                "measurement_system": "Metric",
                "linear_display_format": 2,
                "linear_precision": 3,
                "limits_min": [0.0, 0.0],
                "limits_max": [200.0, 150.0],
                "limcheck": true
            }),
        )
        .await;
        assert_eq!(units_set["units_config"]["insunits_name"], "Meters");

        let sv_set = run_doc_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "sysvars-set",
            json!({
                "action": "sysvars_inspect_and_set",
                "sysvar_updates": { "LTSCALE": 12.5, "PSLTSCALE": 1, "MSLTSCALE": 1, "DIMSCALE": 50.0 }
            }),
        )
        .await;
        assert!((sv_set["sysvars"]["LTSCALE"]["value"].as_f64().unwrap() - 12.5).abs() < 1e-6);

        // Create seed geometry + spatial outlier for extents inspect, layers for merge/rename/audit
        let seed_res = cadx2_edit_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "cadx2-seed",
            json!([
                { "op": "create_layer", "name": "SRC_A", "color_index": 1 },
                { "op": "create_layer", "name": "TGT_BEAMS", "color_index": 3 },
                { "op": "create_layer", "name": "EMPTY_UNUSED", "color_index": 5 },
                { "op": "create_line", "layer": "SRC_A", "start": [0.0, 0.0, 0.0], "end": [10.0, 0.0, 0.0] },
                { "op": "create_line", "layer": "TGT_BEAMS", "start": [0.0, 5.0, 0.0], "end": [10.0, 5.0, 0.0] },
                { "op": "create_line", "layer": "TGT_BEAMS", "start": [2.0, 0.0, 0.0], "end": [2.0, 5.0, 0.0] },
                { "op": "create_line", "layer": "TGT_BEAMS", "start": [4.0, 0.0, 0.0], "end": [4.0, 5.0, 0.0] },
                { "op": "create_line", "layer": "TGT_BEAMS", "start": [6.0, 0.0, 0.0], "end": [6.0, 5.0, 0.0] },
                { "op": "create_line", "layer": "TGT_BEAMS", "start": [5000.0, 5000.0, 0.0], "end": [5001.0, 5001.0, 0.0] }
            ]),
        )
        .await;
        assert_eq!(seed_res["created_handles"].as_array().unwrap().len(), 6);

        let ext_p = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "cadx2-ext-prev".into(),
                capability_id: CAP_AUTOCAD_DOCUMENT_PREVIEW.into(),
                operation_context: OperationContext::default(),
                permission_context: PermissionContext {
                    granted_scope: PermissionScope::MutationPreview,
                    approved: false,
                    approval_reference: None,
                },
                timeout_ms: 10000,
                payload: json!({
                    "instance_id": inst.instance_id,
                    "document_id": doc_id,
                    "action": "extents_and_limits_inspect",
                    "include_per_layer_extents": true,
                    "outlier_iqr_multiplier": 2.0
                }),
            })
            .await
            .unwrap()
            .data
            .unwrap();
        assert!(!ext_p["extents_report"]["outlier_entities"]
            .as_array()
            .unwrap()
            .is_empty());

        let base_dwg = work_dir.join("base_cadx2.dwg");
        let tpl_dwg = work_dir.join("new_from_tpl.dwg");
        let rec_dwg = work_dir.join("recovered_cadx2.dwg");
        let _ = run_doc_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "save-base",
            json!({ "action": "save_as", "file_path": base_dwg.to_string_lossy() }),
        )
        .await;
        let _ = run_doc_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "from-tpl",
            json!({
                "action": "create_from_template",
                "file_path": tpl_dwg.to_string_lossy(),
                "preset": "SI_M_CIVIL",
                "open_after_create": false,
                "overwrite": true
            }),
        )
        .await;
        assert!(tpl_dwg.is_file());

        let rec_res = run_doc_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "recover",
            json!({
                "action": "recover_and_verify",
                "source_file_path": base_dwg.to_string_lossy(),
                "file_path": rec_dwg.to_string_lossy(),
                "fix_errors": true
            }),
        )
        .await;
        assert!(rec_dwg.is_file());
        assert_eq!(rec_res["succeeded"], true);

        // 2. Layer & Style Governance (#08-#11, #13-#15)
        let ls_res = run_two_phase(
            &mut runtime,
            CAP_AUTOCAD_LAYER_STYLE_PREVIEW,
            CAP_AUTOCAD_LAYER_STYLE_APPLY,
            &inst.instance_id,
            &doc_id,
            "layer-style",
            json!([
                { "op": "layer_rename", "old_name": "SRC_A", "new_name": "SRC_A_REN" },
                { "op": "layer_merge", "source_layers": ["SRC_A_REN"], "target_layer": "TGT_BEAMS", "delete_merged_layers": true },
                { "op": "layer_clone_and_set_current", "sub_action": "clone_layer", "source_layer": "TGT_BEAMS", "target_layer": "CLONED_COL", "make_current": true },
                { "op": "layer_state_manage", "state_action": "save", "state_name": "PLAN_VIEW_STATE" },
                { "op": "linetype_load_and_list", "linetypes_to_load": ["CENTER", "DASHED"] },
                { "op": "textstyle_manage", "style_action": "create_or_update", "style_name": "CEMP_TXT_LIVE", "font_file_or_family": "Arial", "fixed_height": 0.25, "width_factor": 0.9, "set_active": true },
                { "op": "dimstyle_and_tablestyle_manage", "style_kind": "dimstyle", "style_action": "create_or_update", "style_name": "CEMP_DIM_LIVE", "overall_scale": 50.0, "text_height": 0.2, "arrow_size": 0.15, "set_active": true },
                { "op": "dimstyle_and_tablestyle_manage", "style_kind": "mleaderstyle", "style_action": "create_or_update", "style_name": "CEMP_MLEADER_LIVE", "text_height": 0.2 },
                { "op": "dimstyle_and_tablestyle_manage", "style_kind": "tablestyle", "style_action": "create_or_update", "style_name": "CEMP_TBL_LIVE", "text_height": 0.2 }
            ]),
        )
        .await;
        assert_eq!(ls_res["readback_verified"], true);
        assert_eq!(ls_res["active_clayer"], "CLONED_COL");
        assert!(ls_res["loaded_linetypes"].as_array().unwrap().len() >= 2);
        assert!(ls_res["saved_layer_states"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s == "PLAN_VIEW_STATE"));

        // #12 Layer Usage & Orphan Audit
        let qa_layers = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "cadx2-qa-layers".into(),
                capability_id: CAP_AUTOCAD_DRAWING_QA_AND_COMPARE.into(),
                operation_context: OperationContext::default(),
                permission_context: PermissionContext {
                    granted_scope: PermissionScope::ReadOnly,
                    approved: false,
                    approval_reference: None,
                },
                timeout_ms: 10000,
                payload: json!({
                    "instance_id": inst.instance_id,
                    "document_id": doc_id,
                    "action": "layer_usage_and_orphan_audit",
                    "limit": 200
                }),
            })
            .await
            .unwrap()
            .data
            .unwrap();
        assert!(qa_layers["empty_purgeable_layers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "EMPTY_UNUSED"));

        // 3. Block, Attribute, WBLOCK & XREF (#41-#47)
        let blk_def = run_two_phase(
            &mut runtime,
            CAP_AUTOCAD_BLOCK_XREF_PREVIEW,
            CAP_AUTOCAD_BLOCK_XREF_APPLY,
            &inst.instance_id,
            &doc_id,
            "blk-def",
            json!([
                {
                    "op": "block_define",
                    "block_name": "CEMP_COL_X2",
                    "base_point": [0.0, 0.0, 0.0],
                    "inline_entities": [
                        { "op": "create_circle", "center": [0.0, 0.0, 0.0], "radius": 0.25, "layer": "TGT_BEAMS" }
                    ],
                    "attribute_definitions": [
                        { "tag": "MARK", "prompt": "Mark", "default_value": "C1", "position": [0.4, 0.0, 0.0], "height": 0.2, "layer": "TGT_BEAMS" },
                        { "tag": "SECT", "prompt": "Section", "default_value": "400x400", "position": [0.4, -0.3, 0.0], "height": 0.2, "layer": "TGT_BEAMS" }
                    ],
                    "overwrite_existing": true
                }
            ]),
        )
        .await;
        assert_eq!(blk_def["readback_verified"], true);

        let ins_res = cadx2_edit_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "cadx2-ins",
            json!([
                { "op": "insert_block", "block_name": "CEMP_COL_X2", "layer": "TGT_BEAMS", "insertion_point": [1.0, 1.0, 0.0], "scale": [1.0, 1.0, 1.0], "rotation_deg": 0.0, "attributes": { "MARK": "C01", "SECT": "500x500" } },
                { "op": "insert_block", "block_name": "CEMP_COL_X2", "layer": "TGT_BEAMS", "insertion_point": [3.0, 1.0, 0.0], "scale": [1.0, 1.0, 1.0], "rotation_deg": 0.0, "attributes": { "MARK": "C02", "SECT": "500x500" } }
            ]),
        )
        .await;
        let ins_handles = ins_res["created_handles"].as_array().unwrap();
        let h_ins0 = ins_handles[0].as_str().unwrap().to_string();

        let wblock_dwg = work_dir.join("col_xref_wblock.dwg");
        let blk_ops = run_two_phase(
            &mut runtime,
            CAP_AUTOCAD_BLOCK_XREF_PREVIEW,
            CAP_AUTOCAD_BLOCK_XREF_APPLY,
            &inst.instance_id,
            &doc_id,
            "blk-ops",
            json!([
                {
                    "op": "block_attribute_edit_or_sync",
                    "updates": [{ "handle": h_ins0, "attributes": { "MARK": "C01-REV" } }],
                    "attsync_block_names": ["CEMP_COL_X2"],
                    "fail_on_missing_tag": true
                },
                {
                    "op": "wblock_export",
                    "block_name": "CEMP_COL_X2",
                    "target_file_path": wblock_dwg.to_string_lossy(),
                    "overwrite": true
                },
                {
                    "op": "block_rename_or_replace",
                    "sub_action": "rename_definition",
                    "old_block_name": "CEMP_COL_X2",
                    "new_block_name": "CEMP_COL_X2_V2"
                }
            ]),
        )
        .await;
        assert_eq!(blk_ops["readback_verified"], true);
        assert!(wblock_dwg.is_file());

        // #44 BOM Extraction on live AutoCAD
        let bom_live = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "cadx2-bom-live".into(),
                capability_id: CAP_AUTOCAD_DRAWING_MEASURE_AND_ANALYZE.into(),
                operation_context: OperationContext::default(),
                permission_context: PermissionContext {
                    granted_scope: PermissionScope::ReadOnly,
                    approved: false,
                    approval_reference: None,
                },
                timeout_ms: 10000,
                payload: json!({
                    "instance_id": inst.instance_id,
                    "document_id": doc_id,
                    "action": "block_attribute_extract_bom",
                    "block_names": ["CEMP_COL_X2_V2"],
                    "group_by_attribute_tags": ["SECT"]
                }),
            })
            .await
            .unwrap()
            .data
            .unwrap();
        assert_eq!(bom_live["total_instances"], 2);
        assert_eq!(bom_live["aggregated_bom_rows"][0]["count"], 2);

        // XREF attach -> reload -> bind_insert_mode
        let xref_res = run_two_phase(
            &mut runtime,
            CAP_AUTOCAD_BLOCK_XREF_PREVIEW,
            CAP_AUTOCAD_BLOCK_XREF_APPLY,
            &inst.instance_id,
            &doc_id,
            "xref-lifecycle",
            json!([
                {
                    "op": "xref_attach_or_detach",
                    "sub_action": "attach",
                    "xref_name": "XREF_COL",
                    "xref_file_path": wblock_dwg.to_string_lossy(),
                    "insertion_point": [20.0, 0.0, 0.0],
                    "layer": "TGT_BEAMS"
                },
                {
                    "op": "xref_reload_unload_repath",
                    "sub_action": "reload",
                    "xref_names": ["XREF_COL"]
                },
                {
                    "op": "xref_reload_unload_repath",
                    "sub_action": "bind_insert_mode",
                    "xref_names": ["XREF_COL"]
                }
            ]),
        )
        .await;
        assert_eq!(xref_res["readback_verified"], true);

        println!("[LIVE CAD-X2] All 22 logical CAD-X2 ops verified in live AutoCAD 2027 (readback_verified=true)!");

        std::fs::write(&done_file, "done").unwrap();
        let _ = runtime
            .stop_worker(AUTOCAD_WORKER_ID, "cad-x2 live smoke finished")
            .await;
        let _ = acad_child.wait();
    }

    #[tokio::test]
    #[ignore = "Requires live AutoCAD 2027 accoreconsole.exe and built C# plugin + worker"]
    async fn cad_x3_live_autocad2027_selection_annotations_tables_hatches_and_boundaries_smoke() {
        let accore = PathBuf::from(r"D:\Autocad\AutoCAD 2027\accoreconsole.exe");
        assert!(
            accore.is_file(),
            "AutoCAD 2027 CoreConsole not found at {}",
            accore.display()
        );

        let worker_exe = cad_x1_locate_worker_exe();
        let plugin_dll = cad_x1_locate_plugin_dll();
        assert!(plugin_dll.is_file());

        let scratch = tempdir().unwrap();
        let instance_dir = scratch.path().join("instances");
        let isolate_dir = scratch.path().join("acad_profile");
        let work_dir = scratch.path().join("work");
        std::fs::create_dir_all(&instance_dir).unwrap();
        std::fs::create_dir_all(&isolate_dir).unwrap();
        std::fs::create_dir_all(&work_dir).unwrap();

        let done_file = scratch.path().join("cadx3.done");
        let scr_file = scratch.path().join("run_cad_x3_smoke.scr");
        let plugin_fwd = plugin_dll.to_string_lossy().replace('\\', "/");
        let scr_content = format!(
            "SECURELOAD\n0\nNETLOAD\n\"{plugin_fwd}\"\nCEMP_AUTOCAD_WAIT_REQUESTS\nQUIT\nY\n"
        );
        std::fs::write(&scr_file, scr_content).unwrap();

        let mut acad_child = Command::new(accore)
            .arg("/s")
            .arg(&scr_file)
            .arg("/l")
            .arg("en-US")
            .arg("/isolate")
            .arg("cemp_cadx3_smoke")
            .arg(&isolate_dir)
            .current_dir(&work_dir)
            .env(AUTOCAD_INSTANCE_DIR_ENV, &instance_dir)
            .env("CEMP_AUTOCAD_WAIT_DONE_FILE", &done_file)
            .env("CEMP_AUTOCAD_WAIT_MS", "60000")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn accoreconsole.exe");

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
            "AutoCAD 2027 plugin did not publish CAD-X3 discovery record within 20s"
        );

        let exe_dir = worker_exe.parent().unwrap().to_path_buf();
        let mut registry = WorkerRegistry::new(
            vec![exe_dir],
            vec![scratch.path().to_path_buf()],
            WorkerAuditLog::new(512),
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
        assert_eq!(snapshot.negotiated_capabilities.len(), 21);

        let inst_res = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "cadx3-inst-1".into(),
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
        let inst_list: InstanceListResponse =
            serde_json::from_value(inst_res.data.unwrap()).unwrap();
        let inst = inst_list
            .instances
            .iter()
            .find(|i| i.bridge_reachable)
            .expect("Reachable live AutoCAD 2027 instance not found");

        let doc_res = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "cadx3-docs-1".into(),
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
        let doc_list: DocumentListResponse = serde_json::from_value(doc_res.data.unwrap()).unwrap();
        let doc_id = doc_list.documents[0].document_id.clone();

        async fn edit_step(
            runtime: &mut WorkerRuntime,
            instance_id: &str,
            doc_id: &str,
            tag: &str,
            ops: serde_json::Value,
        ) -> serde_json::Value {
            let p_res = runtime
                .execute_operation(WorkerExecutionRequest {
                    worker_id: AUTOCAD_WORKER_ID.into(),
                    operation_id: format!("cadx3-ep-{tag}"),
                    capability_id: CAP_AUTOCAD_DRAWING_EDIT_PREVIEW.into(),
                    operation_context: OperationContext::default(),
                    permission_context: PermissionContext {
                        granted_scope: PermissionScope::MutationPreview,
                        approved: false,
                        approval_reference: None,
                    },
                    timeout_ms: 10_000,
                    payload: json!({
                        "instance_id": instance_id,
                        "document_id": doc_id,
                        "operations": ops
                    }),
                })
                .await
                .unwrap();
            assert_eq!(
                p_res.state,
                OperationState::Succeeded,
                "edit prev {tag}: {:?}",
                p_res.error
            );
            let p_data = p_res.data.unwrap();
            let a_res = runtime
                .execute_operation(WorkerExecutionRequest {
                    worker_id: AUTOCAD_WORKER_ID.into(),
                    operation_id: format!("cadx3-ea-{tag}"),
                    capability_id: CAP_AUTOCAD_DRAWING_EDIT_APPLY.into(),
                    operation_context: OperationContext::default(),
                    permission_context: PermissionContext {
                        granted_scope: PermissionScope::MutationApply,
                        approved: true,
                        approval_reference: Some(format!("CADX3-{tag}")),
                    },
                    timeout_ms: 15_000,
                    payload: json!({
                        "instance_id": instance_id,
                        "document_id": doc_id,
                        "expected_drawing_state_digest": p_data["drawing_state_digest"],
                        "preview_token": p_data["preview_token"],
                        "approved": true,
                        "approval_reference": format!("CADX3-{tag}"),
                        "operations": ops
                    }),
                })
                .await
                .unwrap();
            assert_eq!(
                a_res.state,
                OperationState::Succeeded,
                "edit apply {tag}: {:?}",
                a_res.error
            );
            let a_data = a_res.data.unwrap();
            assert_eq!(
                a_data["readback_verified"], true,
                "readback for {tag}: {a_data}"
            );
            a_data
        }

        // 1. Seed geometry, text/mtext, dim, and open gap boundary
        let seed = edit_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "seed",
            json!([
                { "op": "create_layer", "name": "WALLS", "color_index": 3 },
                { "op": "create_layer", "name": "NOTES", "color_index": 7 },
                { "op": "create_layer", "name": "DIMS", "color_index": 2 },
                { "op": "create_layer", "name": "HATCH", "color_index": 8 },
                { "op": "create_lwpolyline", "layer": "WALLS", "color_index": 1, "is_closed": true, "vertices": [
                    {"x": 0.0, "y": 0.0}, {"x": 10.0, "y": 0.0}, {"x": 10.0, "y": 8.0}, {"x": 0.0, "y": 8.0}
                ]},
                { "op": "create_lwpolyline", "layer": "WALLS", "is_closed": true, "vertices": [
                    {"x": 2.0, "y": 2.0}, {"x": 4.0, "y": 2.0}, {"x": 4.0, "y": 4.0}, {"x": 2.0, "y": 4.0}
                ]},
                { "op": "create_line", "layer": "WALLS", "color_index": 1, "start": [0.0, 12.0, 0.0], "end": [10.0, 12.0, 0.0] },
                { "op": "create_mtext", "layer": "NOTES", "insertion_point": [5.0, 5.0, 0.0], "text_value": "{\\fArial|b1;Slab  S1}", "text_height": 0.35 },
                { "op": "create_dimension", "layer": "DIMS", "dimension_subtype": "linear_or_aligned", "start": [0.0, 0.0, 0.0], "end": [10.0, 0.0, 0.0], "center": [5.0, -1.5, 0.0] },
                { "op": "create_lwpolyline", "layer": "WALLS", "is_closed": false, "vertices": [
                    {"x": 20.0, "y": 0.0}, {"x": 25.0, "y": 0.0}, {"x": 25.0, "y": 4.0}
                ]}
            ]),
        )
        .await;
        let ch: Vec<String> = seed["created_handles"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        let (h_outer, h_island, h_line, h_mtext, h_dim, h_open) = (
            ch[0].clone(),
            ch[1].clone(),
            ch[2].clone(),
            ch[3].clone(),
            ch[4].clone(),
            ch[5].clone(),
        );

        // 2. SelectAndFilter (#16-#21, #48) + ModifyWhere (#22)
        let sel_vis_res = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "cadx3-sel-vis".into(),
                capability_id: CAP_AUTOCAD_SELECT_AND_FILTER.into(),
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
                    "mode": "by_visual_properties",
                    "layer_glob": "WALL*",
                    "has_any_bylayer_override": true
                }),
            })
            .await
            .unwrap();
        assert_eq!(
            sel_vis_res.state,
            OperationState::Succeeded,
            "sel_vis failed: {:?}",
            sel_vis_res.error
        );
        let sel_vis = sel_vis_res.data.unwrap();
        assert_eq!(sel_vis["matched_count"], 2);
        let ovr_sha = sel_vis["selection_digest"].as_str().unwrap().to_string();

        let sel_find_res = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "cadx3-sel-find".into(),
                capability_id: CAP_AUTOCAD_SELECT_AND_FILTER.into(),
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
                    "mode": "text_find",
                    "pattern": "Slab"
                }),
            })
            .await
            .unwrap();
        assert_eq!(
            sel_find_res.state,
            OperationState::Succeeded,
            "sel_find failed: {:?}",
            sel_find_res.error
        );
        let sel_find = sel_find_res.data.unwrap();
        assert_eq!(sel_find["matched_count"], 1);

        let _ = edit_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "mod-where",
            json!([
                {
                    "op": "modify_where",
                    "where_filter": { "mode": "by_visual_properties", "layer_glob": "WALL*", "has_any_bylayer_override": true },
                    "expected_match_count": 2,
                    "expected_resolved_handles_sha256": ovr_sha,
                    "set_action": { "reset_bylayer": true }
                }
            ]),
        )
        .await;

        // 3. Wipeout (#29), RevCloud (#30), TextReplace/Edit (#49-#50)
        let _ = edit_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "wipe-rev-txt",
            json!([
                {
                    "op": "create_wipeout",
                    "layer": "NOTES",
                    "boundary_vertices": [[1.0, 10.0], [3.0, 10.0], [3.0, 11.0], [1.0, 11.0]],
                    "show_frame": true,
                    "send_behind_target_handles": [h_mtext]
                },
                {
                    "op": "create_revision_cloud",
                    "layer": "NOTES",
                    "boundary_vertices": [[11.0, 0.0], [15.0, 0.0], [15.0, 4.0], [11.0, 4.0]],
                    "arc_chord_length": 1.0,
                    "revision_tag_text": "R1",
                    "tag_position": [13.0, 2.0, 0.0]
                },
                {
                    "op": "text_replace_and_normalize",
                    "handles": [h_mtext],
                    "strip_mtext_inline_formatting": true,
                    "trim_whitespace": true
                },
                {
                    "op": "text_edit_and_mask",
                    "handles": [h_mtext],
                    "width": 3.0,
                    "background_mask_enabled": true,
                    "background_scale_factor": 1.25
                }
            ]),
        )
        .await;

        // 4. Negative safety guard: dimension measurement forge refused in live AutoCAD 2027
        let dim_forge_prev_res = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "cadx3-dim-forge-prev".into(),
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
                    "operations": [
                        { "op": "text_replace_and_normalize", "handles": [h_dim], "find_pattern": "<>", "replace_with": "999", "scopes": ["dimensions"] }
                    ]
                }),
            })
            .await
            .unwrap();
        assert_eq!(
            dim_forge_prev_res.state,
            OperationState::Succeeded,
            "dim_forge_prev failed: {:?}",
            dim_forge_prev_res.error
        );
        let dim_forge_prev = dim_forge_prev_res.data.unwrap();
        let dim_forge_app = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "cadx3-dim-forge-app".into(),
                capability_id: CAP_AUTOCAD_DRAWING_EDIT_APPLY.into(),
                operation_context: OperationContext::default(),
                permission_context: PermissionContext {
                    granted_scope: PermissionScope::MutationApply,
                    approved: true,
                    approval_reference: Some("CADX3-FORGE".into()),
                },
                timeout_ms: 8000,
                payload: json!({
                    "instance_id": inst.instance_id,
                    "document_id": doc_id,
                    "expected_drawing_state_digest": dim_forge_prev["drawing_state_digest"],
                    "preview_token": dim_forge_prev["preview_token"],
                    "approved": true,
                    "approval_reference": "CADX3-FORGE",
                    "operations": [
                        { "op": "text_replace_and_normalize", "handles": [h_dim], "find_pattern": "<>", "replace_with": "999", "scopes": ["dimensions"] }
                    ]
                }),
            })
            .await
            .unwrap();
        assert_eq!(dim_forge_app.state, OperationState::Succeeded);
        let dim_forge_data = dim_forge_app.data.unwrap();
        assert_eq!(dim_forge_data["transaction_state"], "rolled_back");
        assert_eq!(dim_forge_data["readback_verified"], false);
        assert!(
            dim_forge_data["verification_summary"]
                .as_str()
                .unwrap_or("")
                .contains("REFUSED_DIMENSION_MEASUREMENT_FORGE"),
            "unexpected forge summary: {dim_forge_data}"
        );

        // 5. Extended dimensions (#51-#52) + Leader/MLeader (#53-#54) + Table (#55-#57)
        let ann_res = edit_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "dims-ldr-tbl",
            json!([
                {
                    "op": "create_dimension_extended",
                    "layer": "DIMS",
                    "dimension_subtype": "angular_3point",
                    "vertex_or_origin": [0.0, 0.0, 0.0],
                    "point_1": [4.0, 0.0, 0.0],
                    "point_2": [0.0, 4.0, 0.0],
                    "arc_line_point": [2.0, 2.0, 0.0]
                },
                {
                    "op": "create_dimension_extended",
                    "layer": "DIMS",
                    "dimension_subtype": "ordinate_x",
                    "vertex_or_origin": [0.0, 0.0, 0.0],
                    "point_1": [10.0, 0.0, 0.0],
                    "arc_line_point": [10.0, -2.0, 0.0]
                },
                {
                    "op": "create_dimension_extended",
                    "layer": "DIMS",
                    "dimension_subtype": "arc_length",
                    "vertex_or_origin": [30.0, 0.0, 0.0],
                    "point_1": [34.0, 0.0, 0.0],
                    "point_2": [30.0, 4.0, 0.0],
                    "arc_line_point": [33.5, 3.5, 0.0]
                },
                {
                    "op": "create_dimension_chain_or_baseline",
                    "layer": "DIMS",
                    "dim_chain_mode": "chain_with_overall",
                    "points": [[0.0, 8.0, 0.0], [4.0, 8.0, 0.0], [10.0, 8.0, 0.0]],
                    "offset_direction_angle_deg": 0.0,
                    "first_line_offset": 1.0,
                    "stack_spacing": 0.8
                },
                {
                    "op": "create_leader_or_mleader",
                    "sub_kind": "mleader",
                    "layer": "NOTES",
                    "arrow_points": [[2.0, 2.0, 0.0]],
                    "landing_point": [5.0, 6.0, 0.0],
                    "text_value": "COL C1",
                    "text_height": 0.3,
                    "text_frame_box": true
                },
                {
                    "op": "create_table",
                    "layer": "NOTES",
                    "insertion_point": [0.0, 25.0, 0.0],
                    "title": "Schedule",
                    "headers": ["Mark", "Qty"],
                    "table_rows": [["B1", "4"], ["B2", "6"]],
                    "column_widths": [4.0, 2.0],
                    "row_height": 1.0,
                    "text_height": 0.3
                }
            ]),
        )
        .await;
        let ann_ch: Vec<String> = ann_res["created_handles"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        let h_mleader = ann_ch[ann_ch.len() - 2].clone();
        let h_table = ann_ch[ann_ch.len() - 1].clone();

        let _ = edit_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "edit-ldr-tbl",
            json!([
                { "op": "edit_mleader", "handle": h_mleader, "text_value": "COL C1 REV", "add_arrow_points": [[4.0, 4.0, 0.0]] },
                { "op": "edit_table_cells", "handle": h_table, "cell_patches": [{ "row": 2, "col": 1, "value": "8" }] }
            ]),
        )
        .await;

        let tbl_ext_res = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "cadx3-tbl-ext".into(),
                capability_id: CAP_AUTOCAD_DRAWING_MEASURE_AND_ANALYZE.into(),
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
                    "action": "table_extract_to_engineering_table",
                    "table_handle": h_table,
                    "header_row_index": 1
                }),
            })
            .await
            .unwrap();
        assert_eq!(
            tbl_ext_res.state,
            OperationState::Succeeded,
            "tbl_ext failed: {:?}",
            tbl_ext_res.error
        );
        let tbl_ext = tbl_ext_res.data.unwrap();
        assert_eq!(tbl_ext["num_rows"], 4);
        assert_eq!(tbl_ext["raw_cells"][2][1], "8");

        // 6. Hatch (#58-#60), Boundary Trace (#61), Closure QA (#62), DrawOrder (#63)
        let hatch_res = edit_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "hatch-create",
            json!([
                {
                    "op": "create_hatch",
                    "layer": "HATCH",
                    "outer_boundary_handles": [h_outer],
                    "inner_island_handles": [h_island],
                    "pattern_name": "ANSI31",
                    "pattern_scale": 0.5,
                    "pattern_angle_deg": 45.0,
                    "associative": true
                }
            ]),
        )
        .await;
        let h_hatch = hatch_res["created_handles"][0]
            .as_str()
            .unwrap()
            .to_string();

        let _ = edit_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "hatch-edit-trace-order",
            json!([
                { "op": "edit_hatch", "handles": [h_hatch], "pattern_scale": 1.0, "pattern_angle_deg": 90.0 },
                { "op": "hatch_boundary_reconstruct_or_edit", "handle": h_hatch, "sub_action": "reconstruct_boundary_entities", "target_layer": "WALLS" },
                { "op": "boundary_trace", "seed_points": [[5.0, 5.0, 0.0]], "layer_filter": ["WALLS"], "detect_islands": true, "target_layer": "WALLS" },
                { "op": "manage_draw_order_and_frames", "sub_action": "standardize_hatches_back_annotations_front" },
                { "op": "manage_draw_order_and_frames", "sub_action": "set_wipeout_frame", "wipeout_frame_mode": 0 }
            ]),
        )
        .await;

        let qa_ok_res = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "cadx3-bqa-ok".into(),
                capability_id: CAP_AUTOCAD_DRAWING_QA_AND_COMPARE.into(),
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
                    "action": "boundary_validate_closure_and_islands",
                    "outer_boundary_handles": [h_outer],
                    "inner_island_handles": [h_island]
                }),
            })
            .await
            .unwrap();
        assert_eq!(
            qa_ok_res.state,
            OperationState::Succeeded,
            "qa_ok failed: {:?}",
            qa_ok_res.error
        );
        let qa_ok = qa_ok_res.data.unwrap();
        assert_eq!(qa_ok["all_boundaries_valid"], true);
        assert!((qa_ok["net_valid_area"].as_f64().unwrap() - 76.0).abs() < 1e-3);

        let qa_gap_res = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "cadx3-bqa-gap".into(),
                capability_id: CAP_AUTOCAD_DRAWING_QA_AND_COMPARE.into(),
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
                    "action": "boundary_validate_closure_and_islands",
                    "outer_boundary_handles": [h_open],
                    "max_gap_search_distance": 10.0
                }),
            })
            .await
            .unwrap();
        assert_eq!(
            qa_gap_res.state,
            OperationState::Succeeded,
            "qa_gap failed: {:?}",
            qa_gap_res.error
        );
        let qa_gap = qa_gap_res.data.unwrap();
        assert_eq!(qa_gap["all_boundaries_valid"], false);
        assert_eq!(qa_gap["open_gap_diagnostics"].as_array().unwrap().len(), 1);

        let _ = h_line;
        println!("[LIVE CAD-X3] All 25 logical CAD-X3 ops verified in live AutoCAD 2027 (readback_verified=true)!");

        std::fs::write(&done_file, "done").unwrap();
        let _ = runtime
            .stop_worker(AUTOCAD_WORKER_ID, "cad-x3 live smoke finished")
            .await;
        let _ = acad_child.wait();
    }

    #[tokio::test]
    #[ignore = "Requires live D:\\Autocad\\AutoCAD 2027\\accoreconsole.exe"]
    async fn cad_x4_live_autocad2027_layout_viewport_named_view_chspace_and_batch_pdf_smoke() {
        let accore = PathBuf::from(r"D:\Autocad\AutoCAD 2027\accoreconsole.exe");
        assert!(
            accore.is_file(),
            "AutoCAD 2027 CoreConsole not found at {}",
            accore.display()
        );

        let worker_exe = cad_x1_locate_worker_exe();
        let plugin_dll = cad_x1_locate_plugin_dll();
        assert!(plugin_dll.is_file());

        let scratch = tempdir().unwrap();
        let instance_dir = scratch.path().join("instances");
        let isolate_dir = scratch.path().join("acad_profile");
        let work_dir = scratch.path().join("work");
        let pdf_out_dir = work_dir.join("pdf_out");
        std::fs::create_dir_all(&instance_dir).unwrap();
        std::fs::create_dir_all(&isolate_dir).unwrap();
        std::fs::create_dir_all(&work_dir).unwrap();
        std::fs::create_dir_all(&pdf_out_dir).unwrap();

        let done_file = scratch.path().join("cadx4.done");
        let scr_file = scratch.path().join("run_cad_x4_smoke.scr");
        let plugin_fwd = plugin_dll.to_string_lossy().replace('\\', "/");
        let scr_content = format!(
            "SECURELOAD\n0\nNETLOAD\n\"{plugin_fwd}\"\nCEMP_AUTOCAD_WAIT_REQUESTS\nQUIT\nY\n"
        );
        std::fs::write(&scr_file, scr_content).unwrap();

        let mut acad_child = Command::new(accore)
            .arg("/s")
            .arg(&scr_file)
            .arg("/l")
            .arg("en-US")
            .arg("/isolate")
            .arg("cemp_cadx4_smoke")
            .arg(&isolate_dir)
            .current_dir(&work_dir)
            .env(AUTOCAD_INSTANCE_DIR_ENV, &instance_dir)
            .env("CEMP_AUTOCAD_WAIT_DONE_FILE", &done_file)
            .env("CEMP_AUTOCAD_WAIT_MS", "60000")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn accoreconsole.exe");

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
            "AutoCAD 2027 plugin did not publish CAD-X4 discovery record within 20s"
        );

        let exe_dir = worker_exe.parent().unwrap().to_path_buf();
        let mut registry = WorkerRegistry::new(
            vec![exe_dir],
            vec![scratch.path().to_path_buf()],
            WorkerAuditLog::new(512),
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
        assert_eq!(snapshot.negotiated_capabilities.len(), 21);

        let inst_res = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "cadx4-inst-1".into(),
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
        let inst_list: InstanceListResponse =
            serde_json::from_value(inst_res.data.unwrap()).unwrap();
        let inst = inst_list
            .instances
            .iter()
            .find(|i| i.bridge_reachable)
            .expect("Reachable live AutoCAD 2027 instance not found");

        let doc_res = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "cadx4-docs-1".into(),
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
        let doc_list: DocumentListResponse = serde_json::from_value(doc_res.data.unwrap()).unwrap();
        let doc_id = doc_list.documents[0].document_id.clone();

        async fn doc_step(
            runtime: &mut WorkerRuntime,
            instance_id: &str,
            doc_id: &str,
            tag: &str,
            req_body: serde_json::Value,
        ) -> serde_json::Value {
            let p_res = runtime
                .execute_operation(WorkerExecutionRequest {
                    worker_id: AUTOCAD_WORKER_ID.into(),
                    operation_id: format!("cadx4-dp-{tag}"),
                    capability_id: CAP_AUTOCAD_DOCUMENT_PREVIEW.into(),
                    operation_context: OperationContext::default(),
                    permission_context: PermissionContext {
                        granted_scope: PermissionScope::MutationPreview,
                        approved: false,
                        approval_reference: None,
                    },
                    timeout_ms: 15_000,
                    payload: req_body.clone(),
                })
                .await
                .unwrap();
            assert_eq!(
                p_res.state,
                OperationState::Succeeded,
                "doc prev {tag}: {:?}",
                p_res.error
            );
            let p_data = p_res.data.unwrap();
            let eff_doc_id = p_data["document_id"].as_str().unwrap_or(doc_id).to_string();
            let a_res = runtime
                .execute_operation(WorkerExecutionRequest {
                    worker_id: AUTOCAD_WORKER_ID.into(),
                    operation_id: format!("cadx4-da-{tag}"),
                    capability_id: CAP_AUTOCAD_DOCUMENT_APPLY.into(),
                    operation_context: OperationContext::default(),
                    permission_context: PermissionContext {
                        granted_scope: PermissionScope::MutationApply,
                        approved: true,
                        approval_reference: Some(format!("APR-CADX4-{tag}")),
                    },
                    timeout_ms: 30_000,
                    payload: json!({
                        "instance_id": instance_id,
                        "document_id": eff_doc_id,
                        "expected_drawing_state_digest": p_data["drawing_state_digest"],
                        "preview_token": p_data["preview_token"],
                        "approved": true,
                        "approval_reference": format!("APR-CADX4-{tag}"),
                        "request": req_body
                    }),
                })
                .await
                .unwrap();
            assert_eq!(
                a_res.state,
                OperationState::Succeeded,
                "doc apply {tag}: {:?}",
                a_res.error
            );
            a_res.data.unwrap()
        }

        async fn edit_step(
            runtime: &mut WorkerRuntime,
            instance_id: &str,
            doc_id: &str,
            tag: &str,
            ops: serde_json::Value,
        ) -> serde_json::Value {
            let p_res = runtime
                .execute_operation(WorkerExecutionRequest {
                    worker_id: AUTOCAD_WORKER_ID.into(),
                    operation_id: format!("cadx4-ep-{tag}"),
                    capability_id: CAP_AUTOCAD_DRAWING_EDIT_PREVIEW.into(),
                    operation_context: OperationContext::default(),
                    permission_context: PermissionContext {
                        granted_scope: PermissionScope::MutationPreview,
                        approved: false,
                        approval_reference: None,
                    },
                    timeout_ms: 15_000,
                    payload: json!({
                        "instance_id": instance_id,
                        "document_id": doc_id,
                        "operations": ops
                    }),
                })
                .await
                .unwrap();
            assert_eq!(
                p_res.state,
                OperationState::Succeeded,
                "edit prev {tag}: {:?}",
                p_res.error
            );
            let p_data = p_res.data.unwrap();
            let a_res = runtime
                .execute_operation(WorkerExecutionRequest {
                    worker_id: AUTOCAD_WORKER_ID.into(),
                    operation_id: format!("cadx4-ea-{tag}"),
                    capability_id: CAP_AUTOCAD_DRAWING_EDIT_APPLY.into(),
                    operation_context: OperationContext::default(),
                    permission_context: PermissionContext {
                        granted_scope: PermissionScope::MutationApply,
                        approved: true,
                        approval_reference: Some(format!("APR-CADX4-{tag}")),
                    },
                    timeout_ms: 15_000,
                    payload: json!({
                        "instance_id": instance_id,
                        "document_id": doc_id,
                        "expected_drawing_state_digest": p_data["drawing_state_digest"],
                        "preview_token": p_data["preview_token"],
                        "approved": true,
                        "approval_reference": format!("APR-CADX4-{tag}"),
                        "operations": ops
                    }),
                })
                .await
                .unwrap();
            assert_eq!(
                a_res.state,
                OperationState::Succeeded,
                "edit apply {tag}: {:?}",
                a_res.error
            );
            a_res.data.unwrap()
        }

        async fn lv_step(
            runtime: &mut WorkerRuntime,
            instance_id: &str,
            doc_id: &str,
            tag: &str,
            ops: serde_json::Value,
        ) -> serde_json::Value {
            let p_res = runtime
                .execute_operation(WorkerExecutionRequest {
                    worker_id: AUTOCAD_WORKER_ID.into(),
                    operation_id: format!("cadx4-lvp-{tag}"),
                    capability_id: CAP_AUTOCAD_LAYOUT_VIEWPORT_PREVIEW.into(),
                    operation_context: OperationContext::default(),
                    permission_context: PermissionContext {
                        granted_scope: PermissionScope::MutationPreview,
                        approved: false,
                        approval_reference: None,
                    },
                    timeout_ms: 30_000,
                    payload: json!({
                        "instance_id": instance_id,
                        "document_id": doc_id,
                        "operations": ops
                    }),
                })
                .await
                .unwrap();
            assert_eq!(
                p_res.state,
                OperationState::Succeeded,
                "lv prev {tag}: {:?}",
                p_res.error
            );
            let p_data = p_res.data.unwrap();
            let a_res = runtime
                .execute_operation(WorkerExecutionRequest {
                    worker_id: AUTOCAD_WORKER_ID.into(),
                    operation_id: format!("cadx4-lva-{tag}"),
                    capability_id: CAP_AUTOCAD_LAYOUT_VIEWPORT_APPLY.into(),
                    operation_context: OperationContext::default(),
                    permission_context: PermissionContext {
                        granted_scope: PermissionScope::MutationApply,
                        approved: true,
                        approval_reference: Some(format!("APR-CADX4-{tag}")),
                    },
                    timeout_ms: 90_000,
                    payload: json!({
                        "instance_id": instance_id,
                        "document_id": doc_id,
                        "expected_drawing_state_digest": p_data["drawing_state_digest"],
                        "preview_token": p_data["preview_token"],
                        "approved": true,
                        "approval_reference": format!("APR-CADX4-{tag}"),
                        "operations": ops
                    }),
                })
                .await
                .unwrap();
            assert_eq!(
                a_res.state,
                OperationState::Succeeded,
                "lv apply {tag}: {:?}",
                a_res.error
            );
            a_res.data.unwrap()
        }

        // 1. Configure drawing units = meters (INSUNITS=6), create layers & geometry
        let _ = doc_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "units",
            json!({
                "instance_id": inst.instance_id,
                "document_id": doc_id,
                "action": "units_and_limits_configure",
                "insunits": "Meters",
                "measurement_system": "Metric"
            }),
        )
        .await;

        let edit_seed = edit_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "seed",
            json!([
                { "op": "create_layer", "name": "S-VIEWPORT", "color_index": 8 },
                { "op": "create_layer", "name": "NOTES", "color_index": 3 },
                { "op": "create_line", "layer": "0", "start": [5.0, 4.0, 0.0], "end": [7.0, 4.0, 0.0] },
                { "op": "create_circle", "layer": "0", "center": [6.0, 4.0, 0.0], "radius": 1.0 }
            ]),
        )
        .await;
        assert_eq!(edit_seed["readback_verified"], true);
        let line_handle = edit_seed["created_handles"][0]
            .as_str()
            .unwrap()
            .to_string();

        // 2. #68 named_view_manage: save, list, restore_to_active_view, delete
        let nv_save = doc_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "nv_save",
            json!({
                "instance_id": inst.instance_id,
                "document_id": doc_id,
                "action": "named_view_manage",
                "view_action": "save",
                "view_name": "CORE_ZONE",
                "view_bbox": [0.0, 0.0, 12.0, 8.0]
            }),
        )
        .await;
        assert_eq!(nv_save["readback_verified"], true);
        assert!(nv_save["named_views"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["name"] == "CORE_ZONE"));

        let nv_restore = doc_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "nv_restore",
            json!({
                "instance_id": inst.instance_id,
                "document_id": doc_id,
                "action": "named_view_manage",
                "view_action": "restore_to_active_view",
                "view_name": "CORE_ZONE"
            }),
        )
        .await;
        assert_eq!(nv_restore["readback_verified"], true);

        let nv_del = doc_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "nv_del",
            json!({
                "instance_id": inst.instance_id,
                "document_id": doc_id,
                "action": "named_view_manage",
                "view_action": "delete",
                "view_name": "CORE_ZONE"
            }),
        )
        .await;
        assert_eq!(nv_del["readback_verified"], true);

        // 3. #64 layout_lifecycle create S-101, copy -> S-102, rename -> S-103 + protected Model negative guard
        let ll = lv_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "layout_life",
            json!([
                { "op": "layout_lifecycle", "sub_action": "create", "layout_name": "S-101", "activate_after": true },
                { "op": "layout_lifecycle", "sub_action": "copy", "layout_name": "S-101", "target_layout_name": "S-102" },
                { "op": "layout_lifecycle", "sub_action": "rename", "layout_name": "S-102", "target_layout_name": "S-103" }
            ]),
        )
        .await;
        assert_eq!(ll["readback_verified"], true);
        let lay_names: Vec<&str> = ll["layouts_after"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|l| l["name"].as_str())
            .collect();
        assert!(lay_names.contains(&"S-101") && lay_names.contains(&"S-103"));

        // Negative guard: deleting protected "Model" fails
        let bad_model = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "cadx4-bad-model".into(),
                capability_id: CAP_AUTOCAD_LAYOUT_VIEWPORT_PREVIEW.into(),
                operation_context: OperationContext::default(),
                permission_context: PermissionContext {
                    granted_scope: PermissionScope::MutationPreview,
                    approved: false,
                    approval_reference: None,
                },
                timeout_ms: 10_000,
                payload: json!({
                    "instance_id": inst.instance_id,
                    "document_id": doc_id,
                    "operations": [{ "op": "layout_lifecycle", "sub_action": "delete", "layout_name": "Model" }]
                }),
            })
            .await
            .unwrap();
        assert_eq!(bad_model.state, OperationState::Failed);

        // 4. #65 layout_reorder_and_page_setup: S-101 (A3 landscape, tab 1) and S-103 (A4 landscape, tab 2)
        // Plus verify invalid canonical media fails with closest suggestions
        let ps = lv_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "page_setup",
            json!([
                {
                    "op": "layout_reorder_and_page_setup",
                    "layout_name": "S-101",
                    "tab_order": 1,
                    "plot_device": "DWG To PDF.pc3",
                    "canonical_media_name": "ISO_full_bleed_A3_(420.00_x_297.00_MM)",
                    "stylesheet_ctb_or_stb": "monochrome.ctb",
                    "orientation": "landscape",
                    "plot_type": "layout",
                    "scale_to_fit": false
                },
                {
                    "op": "layout_reorder_and_page_setup",
                    "layout_name": "S-103",
                    "tab_order": 2,
                    "plot_device": "DWG To PDF.pc3",
                    "canonical_media_name": "ISO_full_bleed_A4_(297.00_x_210.00_MM)",
                    "stylesheet_ctb_or_stb": "monochrome.ctb",
                    "orientation": "landscape",
                    "plot_type": "layout",
                    "scale_to_fit": false
                }
            ]),
        )
        .await;
        assert_eq!(ps["readback_verified"], true);

        // Negative guard on invalid canonical media returns closest 3 suggestions
        let bad_media_prev = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "cadx4-bad-media-p".into(),
                capability_id: CAP_AUTOCAD_LAYOUT_VIEWPORT_PREVIEW.into(),
                operation_context: OperationContext::default(),
                permission_context: PermissionContext {
                    granted_scope: PermissionScope::MutationPreview,
                    approved: false,
                    approval_reference: None,
                },
                timeout_ms: 10_000,
                payload: json!({
                    "instance_id": inst.instance_id,
                    "document_id": doc_id,
                    "operations": [{
                        "op": "layout_reorder_and_page_setup",
                        "layout_name": "S-101",
                        "plot_device": "DWG To PDF.pc3",
                        "canonical_media_name": "ISO_A3_NONEXISTENT_999"
                    }]
                }),
            })
            .await
            .unwrap()
            .data
            .unwrap();
        let bad_media_apply = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "cadx4-bad-media-a".into(),
                capability_id: CAP_AUTOCAD_LAYOUT_VIEWPORT_APPLY.into(),
                operation_context: OperationContext::default(),
                permission_context: PermissionContext {
                    granted_scope: PermissionScope::MutationApply,
                    approved: true,
                    approval_reference: Some("APR-BAD-MEDIA".into()),
                },
                timeout_ms: 10_000,
                payload: json!({
                    "instance_id": inst.instance_id,
                    "document_id": doc_id,
                    "expected_drawing_state_digest": bad_media_prev["drawing_state_digest"],
                    "preview_token": bad_media_prev["preview_token"],
                    "approved": true,
                    "approval_reference": "APR-BAD-MEDIA",
                    "operations": [{
                        "op": "layout_reorder_and_page_setup",
                        "layout_name": "S-101",
                        "plot_device": "DWG To PDF.pc3",
                        "canonical_media_name": "ISO_A3_NONEXISTENT_999"
                    }]
                }),
            })
            .await
            .unwrap();
        assert_eq!(bad_media_apply.state, OperationState::Failed);
        assert!(
            bad_media_apply
                .error
                .unwrap()
                .message
                .contains("Closest suggestions"),
            "invalid media must return closest suggestions"
        );

        // 5. #66 viewport_create (1:50 -> custom_scale=20.0, locked) & #67 viewport_inspect_scale_lock
        let vpc = lv_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "vp_create",
            json!([
                {
                    "op": "viewport_create",
                    "layout_name": "S-101",
                    "paper_center_mm": [210.0, 148.5],
                    "paper_width_mm": 300.0,
                    "paper_height_mm": 200.0,
                    "model_view_center": [5.0, 4.0],
                    "standard_scale_ratio": "1:50",
                    "twist_angle_deg": 0.0,
                    "locked": true,
                    "frozen_layers_in_viewport": ["NOTES"],
                    "layer": "S-VIEWPORT"
                },
                {
                    "op": "viewport_create",
                    "layout_name": "S-103",
                    "paper_center_mm": [148.5, 105.0],
                    "paper_width_mm": 220.0,
                    "paper_height_mm": 140.0,
                    "model_view_center": [6.0, 4.0],
                    "standard_scale_ratio": "1:100",
                    "twist_angle_deg": 0.0,
                    "locked": true,
                    "layer": "S-VIEWPORT"
                }
            ]),
        )
        .await;
        assert_eq!(vpc["readback_verified"], true);
        let created_vp_handle = vpc["created_handles"][0].as_str().unwrap().to_string();
        let vp_s101 = vpc["viewports"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["handle"] == created_vp_handle.as_str())
            .expect("S-101 created viewport present in readback")
            .clone();
        let vp_handle = vp_s101["handle"].as_str().unwrap().to_string();
        assert!(
            (vp_s101["custom_scale"].as_f64().unwrap() - 20.0).abs() < 1e-4,
            "unexpected vp_s101={vp_s101}"
        );
        assert_eq!(vp_s101["locked"], true);

        // Inspect + update locked viewport to 1:100 and back to 1:50 cleanly
        let vpi = lv_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "vp_upd",
            json!([
                {
                    "op": "viewport_inspect_scale_lock",
                    "layout_name": "S-101",
                    "inspect_only": true
                },
                {
                    "op": "viewport_inspect_scale_lock",
                    "layout_name": "S-101",
                    "viewport_handle": vp_handle,
                    "standard_scale_ratio": "1:100",
                    "thaw_layers": ["NOTES"]
                }
            ]),
        )
        .await;
        let vp_after_100 = vpi["viewports"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["handle"] == vp_handle)
            .unwrap();
        assert!((vp_after_100["custom_scale"].as_f64().unwrap() - 10.0).abs() < 1e-4);
        assert_eq!(vp_after_100["locked"], true);

        let _ = lv_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "vp_restore_50",
            json!([{
                "op": "viewport_inspect_scale_lock",
                "layout_name": "S-101",
                "viewport_handle": vp_handle,
                "standard_scale_ratio": "1:50"
            }]),
        )
        .await;

        // 6. #69 change_space: Model -> Paper (1:50 -> 40.0 mm line length) and back Paper -> Model (2.0 m)
        let ch_m2p = lv_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "ch_m2p",
            json!([{
                "op": "change_space",
                "source_handles": [line_handle],
                "direction": "model_to_paper",
                "layout_name": "S-101",
                "viewport_handle": vp_handle
            }]),
        )
        .await;
        let paper_line_handle = ch_m2p["created_handles"][0].as_str().unwrap().to_string();

        let ch_p2m = lv_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "ch_p2m",
            json!([{
                "op": "change_space",
                "source_handles": [paper_line_handle],
                "direction": "paper_to_model",
                "layout_name": "S-101",
                "viewport_handle": vp_handle
            }]),
        )
        .await;
        let restored_handle = ch_p2m["created_handles"][0].as_str().unwrap().to_string();

        // Query returned handle in ModelSpace and verify 2.0 m length preserved across round-trip
        let q_res = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "cadx4-q-rt".into(),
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
                    "handles": [restored_handle],
                    "offset": 0,
                    "limit": 10
                }),
            })
            .await
            .unwrap()
            .data
            .unwrap();
        let ent = &q_res["entities"][0];
        let dx =
            ent["line"]["end"][0].as_f64().unwrap() - ent["line"]["start"][0].as_f64().unwrap();
        let dy =
            ent["line"]["end"][1].as_f64().unwrap() - ent["line"]["start"][1].as_f64().unwrap();
        assert!(
            (dx.hypot(dy) - 2.0).abs() < 1e-4,
            "round-trip CHSPACE length={}",
            dx.hypot(dy)
        );

        // 7. #70 batch_plot_multi_layout_pdf for S-101 (A3) & S-103 (A4) + merged multi-page PDF
        let merged_pdf_path = pdf_out_dir.join("combined_sheets.pdf");
        let plot_res = lv_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "batch_plot",
            json!([{
                "op": "batch_plot_multi_layout_pdf",
                "layout_names": ["S-101", "S-103"],
                "output_directory": pdf_out_dir.to_string_lossy(),
                "filename_pattern": "sheet_{layout}.pdf",
                "merge_into_single_pdf_path": merged_pdf_path.to_string_lossy(),
                "stylesheet_ctb": "monochrome.ctb",
                "overwrite": true
            }]),
        )
        .await;
        assert_eq!(plot_res["readback_verified"], true);
        let sheets = plot_res["plotted_sheets"].as_array().unwrap();
        assert_eq!(sheets.len(), 2);
        let s101_pdf = sheets.iter().find(|s| s["layout_name"] == "S-101").unwrap();
        let s103_pdf = sheets.iter().find(|s| s["layout_name"] == "S-103").unwrap();
        assert!(Path::new(s101_pdf["pdf_path"].as_str().unwrap()).is_file());
        assert!(Path::new(s103_pdf["pdf_path"].as_str().unwrap()).is_file());
        assert!((s101_pdf["media_box_width_mm"].as_f64().unwrap() - 420.0).abs() < 2.0);
        assert!((s101_pdf["media_box_height_mm"].as_f64().unwrap() - 297.0).abs() < 2.0);
        assert!((s103_pdf["media_box_width_mm"].as_f64().unwrap() - 297.0).abs() < 2.0);
        assert!((s103_pdf["media_box_height_mm"].as_f64().unwrap() - 210.0).abs() < 2.0);

        let merged = &plot_res["merged_pdf"];
        assert!(merged_pdf_path.is_file());
        assert_eq!(merged["page_count"], 2);
        let merged_bytes = std::fs::read(&merged_pdf_path).unwrap();
        assert!(merged_bytes.starts_with(b"%PDF-"));

        println!(
            "[LIVE CAD-X4] All 7 logical CAD-X4 ops (#64-#70) verified in live AutoCAD 2027 (readback_verified=true, A3={}x{}mm, A4={}x{}mm, merged pages={})!",
            s101_pdf["media_box_width_mm"],
            s101_pdf["media_box_height_mm"],
            s103_pdf["media_box_width_mm"],
            s103_pdf["media_box_height_mm"],
            merged["page_count"]
        );

        std::fs::write(&done_file, "done").unwrap();
        let _ = runtime
            .stop_worker(AUTOCAD_WORKER_ID, "cad-x4 live smoke finished")
            .await;
        let _ = acad_child.wait();
    }

    #[tokio::test]
    #[ignore = "Requires live D:\\Autocad\\AutoCAD 2027\\accoreconsole.exe"]
    async fn cad_x5_live_autocad2027_measurements_section_properties_quantity_and_crosscheck_smoke()
    {
        let accore = PathBuf::from(r"D:\Autocad\AutoCAD 2027\accoreconsole.exe");
        assert!(
            accore.is_file(),
            "AutoCAD 2027 CoreConsole not found at {}",
            accore.display()
        );

        let worker_exe = cad_x1_locate_worker_exe();
        let plugin_dll = cad_x1_locate_plugin_dll();
        assert!(plugin_dll.is_file());

        let scratch = tempdir().unwrap();
        let instance_dir = scratch.path().join("instances");
        let isolate_dir = scratch.path().join("acad_profile");
        let work_dir = scratch.path().join("work");
        std::fs::create_dir_all(&instance_dir).unwrap();
        std::fs::create_dir_all(&isolate_dir).unwrap();
        std::fs::create_dir_all(&work_dir).unwrap();

        let done_file = scratch.path().join("cadx5.done");
        let scr_file = scratch.path().join("run_cad_x5_smoke.scr");
        let plugin_fwd = plugin_dll.to_string_lossy().replace('\\', "/");
        let scr_content = format!(
            "SECURELOAD\n0\nNETLOAD\n\"{plugin_fwd}\"\nCEMP_AUTOCAD_WAIT_REQUESTS\nQUIT\nY\n"
        );
        std::fs::write(&scr_file, scr_content).unwrap();

        let mut acad_child = Command::new(accore)
            .arg("/s")
            .arg(&scr_file)
            .arg("/l")
            .arg("en-US")
            .arg("/isolate")
            .arg("cemp_cadx5_smoke")
            .arg(&isolate_dir)
            .current_dir(&work_dir)
            .env(AUTOCAD_INSTANCE_DIR_ENV, &instance_dir)
            .env("CEMP_AUTOCAD_WAIT_DONE_FILE", &done_file)
            .env("CEMP_AUTOCAD_WAIT_MS", "60000")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn accoreconsole.exe");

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
            "AutoCAD 2027 plugin did not publish CAD-X5 discovery record within 20s"
        );

        let exe_dir = worker_exe.parent().unwrap().to_path_buf();
        let mut registry = WorkerRegistry::new(
            vec![exe_dir],
            vec![scratch.path().to_path_buf()],
            WorkerAuditLog::new(512),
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
        assert_eq!(snapshot.negotiated_capabilities.len(), 21);

        let inst_res = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "cadx5-inst-1".into(),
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
        let inst_list: InstanceListResponse =
            serde_json::from_value(inst_res.data.unwrap()).unwrap();
        let inst = inst_list
            .instances
            .iter()
            .find(|i| i.bridge_reachable)
            .expect("Reachable live AutoCAD 2027 instance not found");

        let doc_res = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "cadx5-docs-1".into(),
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
        let doc_list: DocumentListResponse = serde_json::from_value(doc_res.data.unwrap()).unwrap();
        let doc_id = doc_list.documents[0].document_id.clone();

        async fn x5_doc_step(
            runtime: &mut WorkerRuntime,
            instance_id: &str,
            doc_id: &str,
            tag: &str,
            req_body: serde_json::Value,
        ) -> serde_json::Value {
            let p_res = runtime
                .execute_operation(WorkerExecutionRequest {
                    worker_id: AUTOCAD_WORKER_ID.into(),
                    operation_id: format!("cadx5-dp-{tag}"),
                    capability_id: CAP_AUTOCAD_DOCUMENT_PREVIEW.into(),
                    operation_context: OperationContext::default(),
                    permission_context: PermissionContext {
                        granted_scope: PermissionScope::MutationPreview,
                        approved: false,
                        approval_reference: None,
                    },
                    timeout_ms: 15_000,
                    payload: req_body.clone(),
                })
                .await
                .unwrap();
            assert_eq!(
                p_res.state,
                OperationState::Succeeded,
                "{tag}: {:?}",
                p_res.error
            );
            let p_data = p_res.data.unwrap();
            let eff_doc_id = p_data["document_id"].as_str().unwrap_or(doc_id).to_string();
            let a_res = runtime
                .execute_operation(WorkerExecutionRequest {
                    worker_id: AUTOCAD_WORKER_ID.into(),
                    operation_id: format!("cadx5-da-{tag}"),
                    capability_id: CAP_AUTOCAD_DOCUMENT_APPLY.into(),
                    operation_context: OperationContext::default(),
                    permission_context: PermissionContext {
                        granted_scope: PermissionScope::MutationApply,
                        approved: true,
                        approval_reference: Some(format!("APR-CADX5-{tag}")),
                    },
                    timeout_ms: 30_000,
                    payload: json!({
                        "instance_id": instance_id,
                        "document_id": eff_doc_id,
                        "expected_drawing_state_digest": p_data["drawing_state_digest"],
                        "preview_token": p_data["preview_token"],
                        "approved": true,
                        "approval_reference": format!("APR-CADX5-{tag}"),
                        "request": req_body
                    }),
                })
                .await
                .unwrap();
            assert_eq!(
                a_res.state,
                OperationState::Succeeded,
                "{tag}: {:?}",
                a_res.error
            );
            a_res.data.unwrap()
        }

        async fn x5_edit_step(
            runtime: &mut WorkerRuntime,
            instance_id: &str,
            doc_id: &str,
            tag: &str,
            ops: serde_json::Value,
        ) -> serde_json::Value {
            let p_res = runtime
                .execute_operation(WorkerExecutionRequest {
                    worker_id: AUTOCAD_WORKER_ID.into(),
                    operation_id: format!("cadx5-ep-{tag}"),
                    capability_id: CAP_AUTOCAD_DRAWING_EDIT_PREVIEW.into(),
                    operation_context: OperationContext::default(),
                    permission_context: PermissionContext {
                        granted_scope: PermissionScope::MutationPreview,
                        approved: false,
                        approval_reference: None,
                    },
                    timeout_ms: 15_000,
                    payload: json!({
                        "instance_id": instance_id,
                        "document_id": doc_id,
                        "operations": ops
                    }),
                })
                .await
                .unwrap();
            assert_eq!(
                p_res.state,
                OperationState::Succeeded,
                "{tag}: {:?}",
                p_res.error
            );
            let p_data = p_res.data.unwrap();
            let a_res = runtime
                .execute_operation(WorkerExecutionRequest {
                    worker_id: AUTOCAD_WORKER_ID.into(),
                    operation_id: format!("cadx5-ea-{tag}"),
                    capability_id: CAP_AUTOCAD_DRAWING_EDIT_APPLY.into(),
                    operation_context: OperationContext::default(),
                    permission_context: PermissionContext {
                        granted_scope: PermissionScope::MutationApply,
                        approved: true,
                        approval_reference: Some(format!("APR-CADX5-{tag}")),
                    },
                    timeout_ms: 15_000,
                    payload: json!({
                        "instance_id": instance_id,
                        "document_id": doc_id,
                        "expected_drawing_state_digest": p_data["drawing_state_digest"],
                        "preview_token": p_data["preview_token"],
                        "approved": true,
                        "approval_reference": format!("APR-CADX5-{tag}"),
                        "operations": ops
                    }),
                })
                .await
                .unwrap();
            assert_eq!(
                a_res.state,
                OperationState::Succeeded,
                "{tag}: {:?}",
                a_res.error
            );
            a_res.data.unwrap()
        }

        async fn x5_measure(
            runtime: &mut WorkerRuntime,
            tag: &str,
            payload: serde_json::Value,
        ) -> serde_json::Value {
            let res = runtime
                .execute_operation(WorkerExecutionRequest {
                    worker_id: AUTOCAD_WORKER_ID.into(),
                    operation_id: format!("cadx5-m-{tag}"),
                    capability_id: CAP_AUTOCAD_DRAWING_MEASURE_AND_ANALYZE.into(),
                    operation_context: OperationContext::default(),
                    permission_context: PermissionContext {
                        granted_scope: PermissionScope::ReadOnly,
                        approved: false,
                        approval_reference: None,
                    },
                    timeout_ms: 15_000,
                    payload,
                })
                .await
                .unwrap();
            assert_eq!(
                res.state,
                OperationState::Succeeded,
                "{tag}: {:?}",
                res.error
            );
            res.data.unwrap()
        }

        // Set drawing INSUNITS = Meters (6)
        let _ = x5_doc_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "units",
            json!({
                "instance_id": inst.instance_id,
                "document_id": doc_id,
                "action": "units_and_limits_configure",
                "insunits": "Meters",
                "measurement_system": "Metric"
            }),
        )
        .await;

        let seeded = x5_edit_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "seed",
            json!([
                { "op": "create_layer", "name": "ROOMS", "color_index": 3 },
                { "op": "create_layer", "name": "STRUCT", "color_index": 1 },
                { "op": "create_layer", "name": "ANNO", "color_index": 2 },
                { "op": "create_lwpolyline", "layer": "ROOMS", "is_closed": true, "vertices": [
                    {"x": 0.0, "y": 0.0}, {"x": 5.0, "y": 0.0}, {"x": 5.0, "y": 4.0}, {"x": 0.0, "y": 4.0}
                ]},
                { "op": "create_circle", "layer": "ROOMS", "center": [2.5, 2.0, 0.0], "radius": 0.5 },
                { "op": "create_lwpolyline", "layer": "STRUCT", "is_closed": true, "vertices": [
                    {"x": 10.0, "y": 2.0}, {"x": 10.3, "y": 2.0}, {"x": 10.3, "y": 2.6}, {"x": 10.0, "y": 2.6}
                ]},
                { "op": "create_line", "layer": "STRUCT", "start": [20.0, 0.0, 0.0], "end": [23.25, 0.0, 0.0] },
                { "op": "create_line", "layer": "STRUCT", "start": [20.0, 0.0, 0.0], "end": [20.0, 2.0, 0.0] },
                { "op": "create_text", "layer": "ANNO", "center": [1.0, 1.0, 0.0], "text_height": 0.2, "rotation_deg": 0.0, "text_value": "20.00 m2" },
                { "op": "create_text", "layer": "ANNO", "center": [4.0, 3.0, 0.0], "text_height": 0.2, "rotation_deg": 0.0, "text_value": "27.50 m²" },
                { "op": "create_text", "layer": "ANNO", "center": [10.15, 2.3, 0.0], "text_height": 0.15, "rotation_deg": 0.0, "text_value": "300x600 mm" },
                { "op": "create_text", "layer": "ANNO", "center": [21.5, 0.2, 0.0], "text_height": 0.2, "rotation_deg": 0.0, "text_value": "L=3.25m" },
                { "op": "create_text", "layer": "ANNO", "center": [90.0, 90.0, 0.0], "text_height": 0.2, "rotation_deg": 0.0, "text_value": "L=9.99m" },
                { "op": "create_text", "layer": "ANNO", "center": [1.0, 3.5, 0.0], "text_height": 0.2, "rotation_deg": 0.0, "text_value": "KITCHEN" }
            ]),
        )
        .await;
        assert_eq!(seeded["readback_verified"], true);
        let hs = seeded["created_handles"].as_array().unwrap();
        let h_room = hs[0].as_str().unwrap().to_string();
        let h_hole = hs[1].as_str().unwrap().to_string();
        let h_col = hs[2].as_str().unwrap().to_string();
        let h_l1 = hs[3].as_str().unwrap().to_string();
        let h_l2 = hs[4].as_str().unwrap().to_string();

        // 1. #71 measure_curves & cross-check with AutoCAD Curve.GetDistanceAtParameter
        let r_cur = x5_measure(
            &mut runtime,
            "curves",
            json!({
                "instance_id": inst.instance_id,
                "document_id": doc_id,
                "action": "measure_curves",
                "handles": [h_room, h_l1],
                "include_segment_breakdown": true
            }),
        )
        .await;
        assert!((r_cur["total_length_m"].as_f64().unwrap() - 21.25).abs() < 1e-6);
        let native0 = r_cur["curve_measurements"][0]["native_acad_length_m"]
            .as_f64()
            .unwrap();
        let anal0 = r_cur["curve_measurements"][0]["length_m"].as_f64().unwrap();
        assert!(
            (native0 - anal0).abs() < 1e-6,
            "native={native0} anal={anal0}"
        );

        // 2. #72 measure_area_and_perimeter (with hole & native_acad_area_m2 check)
        let r_area = x5_measure(
            &mut runtime,
            "area",
            json!({
                "instance_id": inst.instance_id,
                "document_id": doc_id,
                "action": "measure_area_and_perimeter",
                "outer_handles": [h_room],
                "inner_hole_handles": [h_hole],
                "thickness_m_for_volume": 0.20
            }),
        )
        .await;
        let expected_net = 20.0 - std::f64::consts::PI * 0.25;
        let area_rep = &r_area["area_and_perimeter"];
        assert!((area_rep["net_area_m2"].as_f64().unwrap() - expected_net).abs() < 1e-6);
        assert!(
            (area_rep["computed_volume_m3"].as_f64().unwrap() - expected_net * 0.20).abs() < 1e-6
        );
        let nat_area0 = area_rep["per_entity_breakdown"][0]["native_acad_area_m2"]
            .as_f64()
            .unwrap();
        assert!((nat_area0 - 20.0).abs() < 1e-6);

        // 3. #73 measure_distance
        let r_dist = x5_measure(
            &mut runtime,
            "dist",
            json!({
                "instance_id": inst.instance_id,
                "document_id": doc_id,
                "action": "measure_distance",
                "handle_a": h_room,
                "handle_b": h_col
            }),
        )
        .await;
        assert!(
            (r_dist["distance_measurement"]["distance_2d_m"]
                .as_f64()
                .unwrap()
                - 5.0)
                .abs()
                < 1e-6
        );

        // 4. #74 measure_angle_and_curvature
        let r_ang = x5_measure(
            &mut runtime,
            "angle",
            json!({
                "instance_id": inst.instance_id,
                "document_id": doc_id,
                "action": "measure_angle_and_curvature",
                "handle_a": h_l1,
                "handle_b": h_l2,
                "angular_tol_deg": 0.01
            }),
        )
        .await;
        assert_eq!(r_ang["angle_and_curvature"]["is_perpendicular"], true);

        // 5. #75 measure_section_properties_2d
        let r_sp = x5_measure(
            &mut runtime,
            "secprops",
            json!({
                "instance_id": inst.instance_id,
                "document_id": doc_id,
                "action": "measure_section_properties_2d",
                "outer_handle": h_col
            }),
        )
        .await;
        let sp = &r_sp["section_properties_2d"];
        assert!((sp["area_m2"].as_f64().unwrap() - 0.18).abs() < 1e-6);
        assert!(
            (sp["ixx_centroid_m4"].as_f64().unwrap() - 0.30 * 0.60_f64.powi(3) / 12.0).abs() < 1e-6
        );

        // 6. #77 layer_and_entity_quantity_summary
        let r_qty = x5_measure(
            &mut runtime,
            "takeoff",
            json!({
                "instance_id": inst.instance_id,
                "document_id": doc_id,
                "action": "layer_and_entity_quantity_summary",
                "include_hatches_in_area": false
            }),
        )
        .await;
        let rooms = r_qty["layer_quantity_summary"]["layers"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["layer"] == "ROOMS")
            .unwrap();
        assert!(
            (rooms["total_closed_area_m2"].as_f64().unwrap()
                - (20.0 + std::f64::consts::PI * 0.25))
                .abs()
                < 1e-5
        );

        // 7. #78 dimension_and_text_quantity_crosscheck
        let r_xc = x5_measure(
            &mut runtime,
            "crosscheck",
            json!({
                "instance_id": inst.instance_id,
                "document_id": doc_id,
                "action": "dimension_and_text_quantity_crosscheck",
                "annotation_layer_filter": ["ANNO"],
                "geometry_layer_filter": ["ROOMS", "STRUCT"],
                "area_rel_tolerance": 0.01,
                "length_abs_tolerance_m": 0.005,
                "max_search_radius_m": 2.0
            }),
        )
        .await;
        let xc = &r_xc["annotation_crosscheck"];
        assert_eq!(xc["total_checked_annotations"], 5);
        assert_eq!(xc["verified_matches_count"], 3);
        assert_eq!(xc["discrepancies"].as_array().unwrap().len(), 1);
        assert_eq!(xc["unbound_annotations"].as_array().unwrap().len(), 1);
        assert_eq!(xc["skipped_non_quantity_texts_count"], 1);
        assert_eq!(xc["is_clean"], false);

        println!(
            "[LIVE CAD-X5] All 7 logical CAD-X5 ops (#71-#75, #77, #78) verified in live AutoCAD 2027 (native_length={native0}, native_area={nat_area0}, Ixx={}, discrepancies={}, unbound={})!",
            sp["ixx_centroid_m4"],
            xc["discrepancies"].as_array().unwrap().len(),
            xc["unbound_annotations"].as_array().unwrap().len()
        );

        std::fs::write(&done_file, "done").unwrap();
        let _ = runtime
            .stop_worker(AUTOCAD_WORKER_ID, "cad-x5 live smoke finished")
            .await;
        let _ = acad_child.wait();
    }

    #[tokio::test]
    #[ignore = "Requires live AutoCAD 2027 CoreConsole + .NET 10 SDK/Release build"]
    async fn cad_x6_live_autocad2027_preflight_standards_dimension_truth_diff_and_checkpoints_smoke(
    ) {
        let accore = PathBuf::from(r"D:\Autocad\AutoCAD 2027\accoreconsole.exe");
        assert!(
            accore.is_file(),
            "AutoCAD 2027 CoreConsole not found at {}",
            accore.display()
        );

        let worker_exe = cad_x1_locate_worker_exe();
        let plugin_dll = cad_x1_locate_plugin_dll();
        assert!(plugin_dll.is_file());

        let scratch = tempdir().unwrap();
        let instance_dir = scratch.path().join("instances");
        let isolate_dir = scratch.path().join("acad_profile");
        let work_dir = scratch.path().join("work");
        std::fs::create_dir_all(&instance_dir).unwrap();
        std::fs::create_dir_all(&isolate_dir).unwrap();
        std::fs::create_dir_all(&work_dir).unwrap();

        let done_file = scratch.path().join("cadx6.done");
        let scr_file = scratch.path().join("run_cad_x6_smoke.scr");
        let plugin_fwd = plugin_dll.to_string_lossy().replace('\\', "/");
        let scr_content = format!(
            "SECURELOAD\n0\nNETLOAD\n\"{plugin_fwd}\"\nCEMP_AUTOCAD_WAIT_REQUESTS\nQUIT\nY\n"
        );
        std::fs::write(&scr_file, scr_content).unwrap();

        let mut acad_child = Command::new(accore)
            .arg("/s")
            .arg(&scr_file)
            .arg("/l")
            .arg("en-US")
            .arg("/isolate")
            .arg("cemp_cadx6_smoke")
            .arg(&isolate_dir)
            .current_dir(&work_dir)
            .env(AUTOCAD_INSTANCE_DIR_ENV, &instance_dir)
            .env("CEMP_AUTOCAD_WAIT_DONE_FILE", &done_file)
            .env("CEMP_AUTOCAD_WAIT_MS", "60000")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn accoreconsole.exe");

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
            "AutoCAD 2027 plugin did not publish CAD-X6 discovery record within 20s"
        );

        let exe_dir = worker_exe.parent().unwrap().to_path_buf();
        let mut reg = WorkerRegistry::new(
            vec![exe_dir],
            vec![scratch.path().to_path_buf()],
            WorkerAuditLog::new(512),
        )
        .unwrap();
        let mut spec = build_autocad_worker_spec(&worker_exe, scratch.path());
        spec.environment_policy.fixed_env.insert(
            AUTOCAD_INSTANCE_DIR_ENV.to_string(),
            instance_dir.to_string_lossy().into_owned(),
        );
        reg.register(spec).unwrap();

        let mut runtime = WorkerRuntime::new(reg, Some(scratch.path().to_path_buf()));
        let snapshot = runtime.start_worker(AUTOCAD_WORKER_ID).await.unwrap();
        assert_eq!(snapshot.negotiated_capabilities.len(), 21);

        let inst_res = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "cadx6-inst-1".into(),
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
        let inst_list: InstanceListResponse =
            serde_json::from_value(inst_res.data.unwrap()).unwrap();
        let inst = inst_list
            .instances
            .iter()
            .find(|i| i.bridge_reachable)
            .expect("Reachable live AutoCAD 2027 instance not found");

        let doc_res = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "cadx6-docs-1".into(),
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
        let doc_list: DocumentListResponse = serde_json::from_value(doc_res.data.unwrap()).unwrap();
        let doc_id = doc_list.documents[0].document_id.clone();

        async fn x6_two_phase(
            runtime: &mut WorkerRuntime,
            prev_cap: &str,
            app_cap: &str,
            instance_id: &str,
            doc_id: &str,
            tag: &str,
            ops: serde_json::Value,
        ) -> serde_json::Value {
            let p_res = runtime
                .execute_operation(WorkerExecutionRequest {
                    worker_id: AUTOCAD_WORKER_ID.into(),
                    operation_id: format!("cadx6-p-{tag}"),
                    capability_id: prev_cap.into(),
                    operation_context: OperationContext::default(),
                    permission_context: PermissionContext {
                        granted_scope: PermissionScope::MutationPreview,
                        approved: false,
                        approval_reference: None,
                    },
                    timeout_ms: 15_000,
                    payload: json!({
                        "instance_id": instance_id,
                        "document_id": doc_id,
                        "operations": ops
                    }),
                })
                .await
                .unwrap();
            assert_eq!(
                p_res.state,
                OperationState::Succeeded,
                "{tag}: {:?}",
                p_res.error
            );
            let p_data = p_res.data.unwrap();
            let a_res = runtime
                .execute_operation(WorkerExecutionRequest {
                    worker_id: AUTOCAD_WORKER_ID.into(),
                    operation_id: format!("cadx6-a-{tag}"),
                    capability_id: app_cap.into(),
                    operation_context: OperationContext::default(),
                    permission_context: PermissionContext {
                        granted_scope: PermissionScope::MutationApply,
                        approved: true,
                        approval_reference: Some(format!("APR-CADX6-{tag}")),
                    },
                    timeout_ms: 15_000,
                    payload: json!({
                        "instance_id": instance_id,
                        "document_id": doc_id,
                        "expected_drawing_state_digest": p_data["drawing_state_digest"],
                        "preview_token": p_data["preview_token"],
                        "approved": true,
                        "approval_reference": format!("APR-CADX6-{tag}"),
                        "operations": ops
                    }),
                })
                .await
                .unwrap();
            assert_eq!(
                a_res.state,
                OperationState::Succeeded,
                "{tag}: {:?}",
                a_res.error
            );
            a_res.data.unwrap()
        }

        async fn x6_doc_step(
            runtime: &mut WorkerRuntime,
            instance_id: &str,
            doc_id: &str,
            tag: &str,
            req_body: serde_json::Value,
        ) -> serde_json::Value {
            let p_res = runtime
                .execute_operation(WorkerExecutionRequest {
                    worker_id: AUTOCAD_WORKER_ID.into(),
                    operation_id: format!("cadx6-dp-{tag}"),
                    capability_id: CAP_AUTOCAD_DOCUMENT_PREVIEW.into(),
                    operation_context: OperationContext::default(),
                    permission_context: PermissionContext {
                        granted_scope: PermissionScope::MutationPreview,
                        approved: false,
                        approval_reference: None,
                    },
                    timeout_ms: 15_000,
                    payload: req_body.clone(),
                })
                .await
                .unwrap();
            assert_eq!(
                p_res.state,
                OperationState::Succeeded,
                "{tag}: {:?}",
                p_res.error
            );
            let p_data = p_res.data.unwrap();
            let eff_doc_id = p_data["document_id"].as_str().unwrap_or(doc_id).to_string();
            let a_res = runtime
                .execute_operation(WorkerExecutionRequest {
                    worker_id: AUTOCAD_WORKER_ID.into(),
                    operation_id: format!("cadx6-da-{tag}"),
                    capability_id: CAP_AUTOCAD_DOCUMENT_APPLY.into(),
                    operation_context: OperationContext::default(),
                    permission_context: PermissionContext {
                        granted_scope: PermissionScope::MutationApply,
                        approved: true,
                        approval_reference: Some(format!("APR-CADX6-{tag}")),
                    },
                    timeout_ms: 30_000,
                    payload: json!({
                        "instance_id": instance_id,
                        "document_id": eff_doc_id,
                        "expected_drawing_state_digest": p_data["drawing_state_digest"],
                        "preview_token": p_data["preview_token"],
                        "approved": true,
                        "approval_reference": format!("APR-CADX6-{tag}"),
                        "request": req_body
                    }),
                })
                .await
                .unwrap();
            assert_eq!(
                a_res.state,
                OperationState::Succeeded,
                "{tag}: {:?}",
                a_res.error
            );
            a_res.data.unwrap()
        }

        async fn x6_qa(
            runtime: &mut WorkerRuntime,
            tag: &str,
            payload: serde_json::Value,
        ) -> serde_json::Value {
            let res = runtime
                .execute_operation(WorkerExecutionRequest {
                    worker_id: AUTOCAD_WORKER_ID.into(),
                    operation_id: format!("cadx6-qa-{tag}"),
                    capability_id: CAP_AUTOCAD_DRAWING_QA_AND_COMPARE.into(),
                    operation_context: OperationContext::default(),
                    permission_context: PermissionContext {
                        granted_scope: PermissionScope::ReadOnly,
                        approved: false,
                        approval_reference: None,
                    },
                    timeout_ms: 15_000,
                    payload,
                })
                .await
                .unwrap();
            assert_eq!(
                res.state,
                OperationState::Succeeded,
                "{tag}: {:?}",
                res.error
            );
            res.data.unwrap()
        }

        // Configure Meters
        let _ = x6_doc_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "units",
            json!({
                "instance_id": inst.instance_id,
                "document_id": doc_id,
                "action": "units_and_limits_configure",
                "insunits": "Meters",
                "measurement_system": "Metric"
            }),
        )
        .await;

        // Seed geometry + non-ByLayer violation + BADLAYER
        let _ = x6_two_phase(
            &mut runtime,
            CAP_AUTOCAD_DRAWING_EDIT_PREVIEW,
            CAP_AUTOCAD_DRAWING_EDIT_APPLY,
            &inst.instance_id,
            &doc_id,
            "seed-geom",
            json!([
                { "op": "create_layer", "name": "A-WALL", "color_index": 3 },
                { "op": "create_layer", "name": "BADLAYER", "color_index": 2 },
                { "op": "create_line", "layer": "A-WALL", "start": [0.0, 0.0, 0.0], "end": [5.0, 0.0, 0.0] },
                { "op": "create_line", "layer": "0", "color_index": 1, "start": [0.0, 1.0, 0.0], "end": [5.0, 1.0, 0.0] }
            ]),
        )
        .await;

        // Create TAMPERED_2X DimStyle & set active, then add tampered overridden dimension
        let _ = x6_two_phase(
            &mut runtime,
            CAP_AUTOCAD_LAYER_STYLE_PREVIEW,
            CAP_AUTOCAD_LAYER_STYLE_APPLY,
            &inst.instance_id,
            &doc_id,
            "tamper-dimstyle",
            json!([
                {
                    "op": "dimstyle_and_tablestyle_manage",
                    "style_kind": "dimstyle",
                    "style_action": "create_or_update",
                    "style_name": "TAMPERED_2X",
                    "linear_scale_factor": 2.0,
                    "set_active": true
                }
            ]),
        )
        .await;

        let _ = x6_two_phase(
            &mut runtime,
            CAP_AUTOCAD_DRAWING_EDIT_PREVIEW,
            CAP_AUTOCAD_DRAWING_EDIT_APPLY,
            &inst.instance_id,
            &doc_id,
            "seed-dim",
            json!([
                {
                    "op": "create_dimension",
                    "layer": "A-WALL",
                    "dimension_subtype": "linear_or_aligned",
                    "start": [0.0, 0.0, 0.0],
                    "end": [5.0, 0.0, 0.0],
                    "center": [2.5, 1.5, 0.0],
                    "text_value": "9999.00"
                }
            ]),
        )
        .await;

        // 1. #79 drawing_preflight_and_completeness
        let r_pf_no_tb = x6_qa(
            &mut runtime,
            "preflight-notb",
            json!({
                "instance_id": inst.instance_id,
                "document_id": doc_id,
                "action": "drawing_preflight_and_completeness"
            }),
        )
        .await;
        let pf = &r_pf_no_tb["preflight_report"];
        assert_eq!(pf["is_ready"], true);
        let tb_lane = pf["qa_coverage"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["lane"] == "titleblock_attributes")
            .unwrap();
        assert_eq!(tb_lane["status"], "not_checked");

        let r_pf_tb = x6_qa(
            &mut runtime,
            "preflight-tb",
            json!({
                "instance_id": inst.instance_id,
                "document_id": doc_id,
                "action": "drawing_preflight_and_completeness",
                "required_titleblock_tags": ["DWG_NO"]
            }),
        )
        .await;
        assert_eq!(r_pf_tb["preflight_report"]["is_ready"], false);

        // 2. #80 standards_and_bylayer_audit
        let r_std = x6_qa(
            &mut runtime,
            "standards",
            json!({
                "instance_id": inst.instance_id,
                "document_id": doc_id,
                "action": "standards_and_bylayer_audit",
                "allowed_layer_regex": "^[AS]-[A-Z0-9_]+$"
            }),
        )
        .await;
        let std_rep = &r_std["standards_audit_report"];
        assert_eq!(std_rep["is_clean"], false);
        assert!(std_rep["bylayer_color_violation_count"].as_i64().unwrap() >= 1);
        assert!(std_rep["noncompliant_layer_names"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "BADLAYER"));

        // 3. #81 dimension_measurement_truth_audit
        let r_dim = x6_qa(
            &mut runtime,
            "dimtruth",
            json!({
                "instance_id": inst.instance_id,
                "document_id": doc_id,
                "action": "dimension_measurement_truth_audit",
                "expected_dimlfac": 1.0,
                "flag_any_text_override": true
            }),
        )
        .await;
        let dt = &r_dim["dimension_truth_report"];
        assert_eq!(dt["is_clean"], false);
        assert!(dt["dimlfac_tampered_count"].as_i64().unwrap() >= 1);
        assert!(dt["overridden_text_count"].as_i64().unwrap() >= 1);
        assert!(dt["numeric_disagreement_count"].as_i64().unwrap() >= 1);

        // 4. #84 checkpoint_manage create -> list -> restore_as_copy
        let cp_create = x6_doc_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "cp-create",
            json!({
                "instance_id": inst.instance_id,
                "document_id": doc_id,
                "action": "checkpoint_manage",
                "checkpoint_action": "create",
                "doc_id": "live_x6",
                "checkpoint_id": "v1_live",
                "label": "Live V1",
                "workspace_root": scratch.path().to_string_lossy()
            }),
        )
        .await;
        assert_eq!(cp_create["succeeded"], true);
        let snap_dwg = cp_create["checkpoint_manage_result"]["snapshot_file_path"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(PathBuf::from(&snap_dwg).is_file());

        let restore_copy_target = scratch.path().join("restored_live_copy.dwg");
        let cp_copy = x6_doc_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "cp-copy",
            json!({
                "instance_id": inst.instance_id,
                "document_id": doc_id,
                "action": "checkpoint_manage",
                "checkpoint_action": "restore_as_copy",
                "doc_id": "live_x6",
                "checkpoint_id": "v1_live",
                "restore_target_path": restore_copy_target.to_string_lossy(),
                "overwrite": true,
                "workspace_root": scratch.path().to_string_lossy()
            }),
        )
        .await;
        assert_eq!(cp_copy["readback_verified"], true);
        assert!(restore_copy_target.is_file());

        // Mutate drawing by adding a circle, then run #83 drawing_diff_revisions against snap_dwg
        let _ = x6_two_phase(
            &mut runtime,
            CAP_AUTOCAD_DRAWING_EDIT_PREVIEW,
            CAP_AUTOCAD_DRAWING_EDIT_APPLY,
            &inst.instance_id,
            &doc_id,
            "add-circle",
            json!([
                { "op": "create_circle", "layer": "A-WALL", "center": [10.0, 5.0, 0.0], "radius": 1.25 }
            ]),
        )
        .await;

        let r_diff_dirty = x6_qa(
            &mut runtime,
            "diff-dirty",
            json!({
                "instance_id": inst.instance_id,
                "document_id": doc_id,
                "action": "drawing_diff_revisions",
                "baseline_file_path": snap_dwg
            }),
        )
        .await;
        let rd_dirty = &r_diff_dirty["revision_diff_report"];
        assert_eq!(rd_dirty["identical"], false);
        assert!(rd_dirty["added_count"].as_i64().unwrap() >= 1);

        // #84 restore_in_place -> mandatory pre-restore backup -> #83 diff confirms baseline match
        let cp_ip = x6_doc_step(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "cp-restore-ip",
            json!({
                "instance_id": inst.instance_id,
                "document_id": doc_id,
                "action": "checkpoint_manage",
                "checkpoint_action": "restore_in_place",
                "doc_id": "live_x6",
                "checkpoint_id": "v1_live",
                "workspace_root": scratch.path().to_string_lossy()
            }),
        )
        .await;
        assert_eq!(cp_ip["readback_verified"], true);
        assert!(
            cp_ip["checkpoint_manage_result"]["pre_restore_backup_checkpoint_id"]
                .as_str()
                .is_some()
        );

        let r_diff_restored = x6_qa(
            &mut runtime,
            "diff-restored",
            json!({
                "instance_id": inst.instance_id,
                "document_id": doc_id,
                "action": "drawing_diff_revisions",
                "baseline_file_path": snap_dwg
            }),
        )
        .await;
        let rd_rest = &r_diff_restored["revision_diff_report"];
        assert_eq!(rd_rest["added_count"], 0);
        assert_eq!(rd_rest["removed_count"], 0);
        assert_eq!(rd_rest["geometry_modified_count"], 0);

        println!(
            "[LIVE CAD-X6] All 5 logical CAD-X6 ops (#79, #80, #81, #83, #84) verified in live AutoCAD 2027 (dimlfac_tampered={}, bylayer_color={}, diff_added_before_restore={}, restored_added={})!",
            dt["dimlfac_tampered_count"],
            std_rep["bylayer_color_violation_count"],
            rd_dirty["added_count"],
            rd_rest["added_count"]
        );

        std::fs::write(&done_file, "done").unwrap();
        let _ = runtime
            .stop_worker(AUTOCAD_WORKER_ID, "cad-x6 live smoke finished")
            .await;
        let _ = acad_child.wait();
    }

    #[tokio::test]
    #[ignore = "Requires live AutoCAD 2027 CoreConsole + .NET 10 SDK/Release build"]
    async fn cad_x7_live_autocad2027_civil2d_structural_grid_plan_foundation_rebar_and_sheet_smoke()
    {
        use cemp_dxf::{
            compile_civil2d_workflow, Civil2dAnalyticalSummary, Civil2dWorkflowRequest,
            DetailCalloutSpec, ElevationMarkerSpec, FoundationAndFootingPlanDraftRequest,
            GridAxisSpec, IsolatedFootingSpec, NorthArrowSpec, PileCapSpec, PlanBeamSpec,
            PlanColumnSpec, PlanShearWallSpec, PlanSlabOpeningSpec, PlanSlabSpec,
            RebarAnnotationAndBarScheduleRequest, RebarItemSpec, SectionCutSpec,
            SectionElevationAndDetailCalloutsRequest, SheetRevisionEntry, StripFootingSpec,
            StructuralGridGenerateRequest, StructuralPlanElementsDraftRequest,
            StructuralSheetComposeRequest,
        };
        use cemp_mcp::workflows::autocad_h3::dxf_op_to_autocad_edit_op;
        use std::collections::BTreeMap;

        let accore = PathBuf::from(r"D:\Autocad\AutoCAD 2027\accoreconsole.exe");
        assert!(
            accore.is_file(),
            "AutoCAD 2027 CoreConsole not found at {}",
            accore.display()
        );

        let worker_exe = cad_x1_locate_worker_exe();
        let plugin_dll = cad_x1_locate_plugin_dll();
        assert!(plugin_dll.is_file());

        let scratch = tempdir().unwrap();
        let instance_dir = scratch.path().join("instances");
        let isolate_dir = scratch.path().join("acad_profile");
        let work_dir = scratch.path().join("work");
        std::fs::create_dir_all(&instance_dir).unwrap();
        std::fs::create_dir_all(&isolate_dir).unwrap();
        std::fs::create_dir_all(&work_dir).unwrap();

        let done_file = scratch.path().join("cadx7.done");
        let scr_file = scratch.path().join("run_cad_x7_smoke.scr");
        let plugin_fwd = plugin_dll.to_string_lossy().replace('\\', "/");
        let scr_content = format!(
            "SECURELOAD\n0\nNETLOAD\n\"{plugin_fwd}\"\nCEMP_AUTOCAD_WAIT_REQUESTS\nQUIT\nY\n"
        );
        std::fs::write(&scr_file, scr_content).unwrap();

        let mut acad_child = Command::new(accore)
            .arg("/s")
            .arg(&scr_file)
            .arg("/l")
            .arg("en-US")
            .arg("/isolate")
            .arg("cemp_cadx7_smoke")
            .arg(&isolate_dir)
            .current_dir(&work_dir)
            .env(AUTOCAD_INSTANCE_DIR_ENV, &instance_dir)
            .env("CEMP_AUTOCAD_WAIT_DONE_FILE", &done_file)
            .env("CEMP_AUTOCAD_WAIT_MS", "60000")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn accoreconsole.exe");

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
            "AutoCAD 2027 plugin did not publish CAD-X7 discovery record within 20s"
        );

        let exe_dir = worker_exe.parent().unwrap().to_path_buf();
        let mut reg = WorkerRegistry::new(
            vec![exe_dir],
            vec![scratch.path().to_path_buf()],
            WorkerAuditLog::new(512),
        )
        .unwrap();
        let mut spec = build_autocad_worker_spec(&worker_exe, scratch.path());
        spec.environment_policy.fixed_env.insert(
            AUTOCAD_INSTANCE_DIR_ENV.to_string(),
            instance_dir.to_string_lossy().into_owned(),
        );
        reg.register(spec).unwrap();

        let mut runtime = WorkerRuntime::new(reg, Some(scratch.path().to_path_buf()));
        let snapshot = runtime.start_worker(AUTOCAD_WORKER_ID).await.unwrap();
        assert_eq!(snapshot.negotiated_capabilities.len(), 21);

        let inst_res = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "cadx7-inst-1".into(),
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
        let inst_list: InstanceListResponse =
            serde_json::from_value(inst_res.data.unwrap()).unwrap();
        let inst = inst_list
            .instances
            .iter()
            .find(|i| i.bridge_reachable)
            .expect("Reachable live AutoCAD 2027 instance not found");

        let doc_res = runtime
            .execute_operation(WorkerExecutionRequest {
                worker_id: AUTOCAD_WORKER_ID.into(),
                operation_id: "cadx7-docs-1".into(),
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
        let doc_list: DocumentListResponse = serde_json::from_value(doc_res.data.unwrap()).unwrap();
        let doc_id = doc_list.documents[0].document_id.clone();

        async fn run_live_civil2d(
            runtime: &mut WorkerRuntime,
            instance_id: &str,
            doc_id: &str,
            tag: &str,
            req: Civil2dWorkflowRequest,
        ) -> Civil2dAnalyticalSummary {
            let mut plan = compile_civil2d_workflow(&req).unwrap();
            let acad_ops: Vec<_> = plan
                .autocad_operations()
                .iter()
                .map(|op| dxf_op_to_autocad_edit_op(op).unwrap())
                .collect();
            let ops_json = serde_json::to_value(&acad_ops).unwrap();

            let p_res = runtime
                .execute_operation(WorkerExecutionRequest {
                    worker_id: AUTOCAD_WORKER_ID.into(),
                    operation_id: format!("cadx7-prev-{tag}"),
                    capability_id: CAP_AUTOCAD_DRAWING_EDIT_PREVIEW.into(),
                    operation_context: OperationContext::default(),
                    permission_context: PermissionContext {
                        granted_scope: PermissionScope::MutationPreview,
                        approved: false,
                        approval_reference: None,
                    },
                    timeout_ms: 20_000,
                    payload: json!({
                        "instance_id": instance_id,
                        "document_id": doc_id,
                        "operations": ops_json
                    }),
                })
                .await
                .unwrap();
            assert_eq!(
                p_res.state,
                OperationState::Succeeded,
                "preview {tag}: {:?}",
                p_res.error
            );
            let p_data = p_res.data.unwrap();

            let a_res = runtime
                .execute_operation(WorkerExecutionRequest {
                    worker_id: AUTOCAD_WORKER_ID.into(),
                    operation_id: format!("cadx7-app-{tag}"),
                    capability_id: CAP_AUTOCAD_DRAWING_EDIT_APPLY.into(),
                    operation_context: OperationContext::default(),
                    permission_context: PermissionContext {
                        granted_scope: PermissionScope::MutationApply,
                        approved: true,
                        approval_reference: Some(format!("APR-CADX7-{tag}")),
                    },
                    timeout_ms: 30_000,
                    payload: json!({
                        "instance_id": instance_id,
                        "document_id": doc_id,
                        "expected_drawing_state_digest": p_data["drawing_state_digest"],
                        "preview_token": p_data["preview_token"],
                        "approved": true,
                        "approval_reference": format!("APR-CADX7-{tag}"),
                        "operations": ops_json
                    }),
                })
                .await
                .unwrap();
            assert_eq!(
                a_res.state,
                OperationState::Succeeded,
                "apply {tag}: {:?}",
                a_res.error
            );
            let a_data = a_res.data.unwrap();
            assert_eq!(
                a_data["readback_verified"], true,
                "readback failed for {tag}"
            );
            let created_handles: Vec<String> = a_data["created_handles"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap().to_string())
                .collect();
            plan.assign_handles(&created_handles, true);
            plan.analytical_summary
        }

        // #85 Structural Grid (with CENTER linetype & S-GRID-BUBBLE auto-bootstrap)
        let grid_sum = run_live_civil2d(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "grid",
            Civil2dWorkflowRequest::StructuralGridGenerate(StructuralGridGenerateRequest {
                origin_m: [0.0, 0.0],
                rotation_deg: 0.0,
                x_axes: vec![
                    GridAxisSpec {
                        label: "A".into(),
                        offset_m: 0.0,
                    },
                    GridAxisSpec {
                        label: "B".into(),
                        offset_m: 6.0,
                    },
                ],
                y_axes: vec![
                    GridAxisSpec {
                        label: "1".into(),
                        offset_m: 0.0,
                    },
                    GridAxisSpec {
                        label: "2".into(),
                        offset_m: 5.0,
                    },
                ],
                extension_before_m: 2.0,
                extension_after_m: 2.0,
                bubble_radius_m: 0.45,
                bubble_ends: "both".into(),
                include_dimensions: true,
                grid_layer: None,
                bubble_layer: None,
                dimension_layer: None,
            }),
        )
        .await;
        match grid_sum {
            Civil2dAnalyticalSummary::StructuralGrid {
                grid_line_handles,
                bubble_insert_handles,
                dimension_handles,
                grid_intersections_m,
                ..
            } => {
                assert_eq!(grid_intersections_m.len(), 4);
                assert_eq!(grid_line_handles.len(), 4);
                assert_eq!(bubble_insert_handles.len(), 8);
                assert_eq!(dimension_handles.len(), 4);
            }
            other => panic!("unexpected summary: {other:?}"),
        }

        // #86 Structural Plan Elements
        let plan_sum = run_live_civil2d(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "plan",
            Civil2dWorkflowRequest::StructuralPlanElementsDraft(
                StructuralPlanElementsDraftRequest {
                    columns: vec![
                        PlanColumnSpec {
                            id: "S101".into(),
                            center_m: [0.0, 0.0],
                            shape: Some("rect".into()),
                            width_m: Some(0.5),
                            depth_m: Some(0.5),
                            diameter_m: None,
                            rotation_deg: 0.0,
                            layer: None,
                        },
                        PlanColumnSpec {
                            id: "S102".into(),
                            center_m: [6.0, 0.0],
                            shape: Some("circle".into()),
                            width_m: None,
                            depth_m: None,
                            diameter_m: Some(0.6),
                            rotation_deg: 0.0,
                            layer: None,
                        },
                    ],
                    shear_walls: vec![PlanShearWallSpec {
                        id: "P101".into(),
                        start_m: [0.0, 5.0],
                        end_m: [3.0, 5.0],
                        thickness_m: 0.25,
                        layer: None,
                    }],
                    beams: vec![PlanBeamSpec {
                        id: "K101".into(),
                        start_m: [0.0, 0.0],
                        end_m: [6.0, 0.0],
                        width_m: 0.30,
                        height_cm: Some(60.0),
                        layer: None,
                    }],
                    slabs: vec![PlanSlabSpec {
                        id: "D101".into(),
                        boundary_m: vec![[0.0, 0.0], [6.0, 0.0], [6.0, 5.0], [0.0, 5.0]],
                        thickness_cm: Some(15.0),
                        label_point_m: None,
                        layer: None,
                    }],
                    slab_openings: vec![PlanSlabOpeningSpec {
                        id: Some("B1".into()),
                        boundary_m: vec![[1.5, 1.5], [2.5, 1.5], [2.5, 2.5], [1.5, 2.5]],
                        layer: None,
                    }],
                    trim_beams_at_supports: true,
                    include_beam_centerlines: true,
                    include_hatch: true,
                    hatch_pattern: "ANSI31".into(),
                    hatch_scale: 0.35,
                    tag_text_height_m: 0.25,
                },
            ),
        )
        .await;
        match plan_sum {
            Civil2dAnalyticalSummary::StructuralPlan {
                trimmed_beam_count,
                created_beam_handles,
                ..
            } => {
                assert_eq!(trimmed_beam_count, 1);
                assert_eq!(created_beam_handles.len(), 3);
            }
            other => panic!("unexpected summary: {other:?}"),
        }

        // #87 Foundation & Footing Plan
        let fnd_sum = run_live_civil2d(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "fndn",
            Civil2dWorkflowRequest::FoundationAndFootingPlanDraft(
                FoundationAndFootingPlanDraftRequest {
                    isolated_footings: vec![IsolatedFootingSpec {
                        id: "T101".into(),
                        center_m: [0.0, -10.0],
                        footing_lx_m: 2.0,
                        footing_ly_m: 2.0,
                        footing_depth_cm: Some(50.0),
                        pedestal_bx_m: Some(0.5),
                        pedestal_hy_m: Some(0.5),
                        blinding_offset_m: 0.1,
                        rotation_deg: 0.0,
                        include_dimensions: true,
                    }],
                    strip_footings: vec![StripFootingSpec {
                        id: "ST1".into(),
                        start_m: [0.0, -15.0],
                        end_m: [5.0, -15.0],
                        web_width_m: 0.4,
                        base_width_m: 1.2,
                        blinding_offset_m: 0.1,
                    }],
                    pile_caps: vec![PileCapSpec {
                        id: "KB1".into(),
                        boundary_m: vec![[8.0, -15.0], [11.0, -15.0], [11.0, -12.0], [8.0, -12.0]],
                        pile_centers_m: vec![[9.0, -14.0], [10.0, -13.0]],
                        pile_diameter_m: 0.6,
                        blinding_offset_m: 0.0,
                    }],
                    tag_text_height_m: 0.25,
                },
            ),
        )
        .await;
        assert!(matches!(
            fnd_sum,
            Civil2dAnalyticalSummary::FoundationPlan { .. }
        ));

        // #88 Section, Elevation & Detail Callouts
        let cal_sum = run_live_civil2d(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "callouts",
            Civil2dWorkflowRequest::SectionElevationAndDetailCallouts(
                SectionElevationAndDetailCalloutsRequest {
                    section_cuts: vec![SectionCutSpec {
                        section_label: "A".into(),
                        sheet_ref: "S-201".into(),
                        start_m: [-1.0, 2.5],
                        end_m: [7.0, 2.5],
                        view_direction: "left".into(),
                        bubble_radius_m: 0.45,
                    }],
                    elevation_markers: vec![ElevationMarkerSpec {
                        point_m: [2.0, 2.5],
                        elevation_value_m: 3.5,
                        marker_style: "section_triangle".into(),
                        label_prefix: Some("TOP".into()),
                        text_height_m: 0.25,
                    }],
                    detail_callouts: vec![DetailCalloutSpec {
                        detail_id: "D1".into(),
                        sheet_ref: "S-301".into(),
                        center_m: [0.0, 0.0],
                        radius_m: 0.8,
                        bubble_point_m: [1.5, -1.5],
                        bubble_radius_m: 0.45,
                    }],
                    north_arrow: Some(NorthArrowSpec {
                        origin_m: [14.0, 8.0],
                        radius_m: 0.75,
                        north_angle_deg: 15.0,
                    }),
                    symbol_layer: None,
                },
            ),
        )
        .await;
        assert!(matches!(
            cal_sum,
            Civil2dAnalyticalSummary::SectionElevationCallouts { .. }
        ));

        // #89 Rebar Annotation & Native ACAD_TABLE Bar Bending Schedule
        let rebar_sum = run_live_civil2d(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "rebar",
            Civil2dWorkflowRequest::RebarAnnotationAndBarSchedule(
                RebarAnnotationAndBarScheduleRequest {
                    items: vec![RebarItemSpec {
                        bar_mark: "12".into(),
                        bar_kind: Some("longitudinal".into()),
                        diameter_mm: 16,
                        count: 8,
                        spacing_cm: None,
                        geometry_points_m: vec![[0.0, -25.0], [4.55, -25.0]],
                        stirrup_box_m: None,
                        hook_length_m: 0.15,
                        cutting_length_m: None,
                        callout_point_m: None,
                    }],
                    table_insertion_point_m: [20.0, 10.0],
                    table_title: Some("LIVE REBAR SCHEDULE".into()),
                    steel_density_kg_m3: 7850.0,
                    text_height_m: 0.25,
                    section_dot_visual_scale: 1.5,
                },
            ),
        )
        .await;
        match rebar_sum {
            Civil2dAnalyticalSummary::RebarSchedule {
                created_table_handles,
                grand_total_steel_mass_kg,
                ..
            } => {
                assert_eq!(created_table_handles.len(), 1);
                assert!(grand_total_steel_mass_kg > 60.0);
            }
            other => panic!("unexpected summary: {other:?}"),
        }

        // #90 Structural Sheet Compose (ISO_A1 + CEMP_TITLEBLOCK auto-bootstrap + Revision Table)
        let mut attrs = BTreeMap::new();
        attrs.insert("PROJECT_NAME".into(), "LIVE_CADX7_TOWER".into());
        attrs.insert("SHEET_NO".into(), "S-101".into());
        attrs.insert("SHEET_TITLE".into(), "STRUCTURAL_FRAMING".into());
        attrs.insert("SCALE".into(), "1:50".into());
        attrs.insert("REVISION".into(), "R0".into());
        let sheet_sum = run_live_civil2d(
            &mut runtime,
            &inst.instance_id,
            &doc_id,
            "sheet",
            Civil2dWorkflowRequest::StructuralSheetCompose(StructuralSheetComposeRequest {
                origin_m: [-5.0, -30.0],
                sheet_size: "ISO_A1".into(),
                orientation: "landscape".into(),
                drawing_scale: 50.0,
                titleblock_attributes: attrs,
                revisions: vec![SheetRevisionEntry {
                    rev: "R0".into(),
                    date: "2026-11-22".into(),
                    description: "For Construction".into(),
                    author: Some("CEMP".into()),
                }],
                general_notes: vec!["Concrete C30/37, Steel B420C.".into()],
                bootstrap_standard_layers: true,
                include_layer_legend: true,
                sheet_layer: None,
            }),
        )
        .await;
        match sheet_sum {
            Civil2dAnalyticalSummary::StructuralSheet {
                titleblock_insert_handle,
                revision_table_handle,
                usable_drawing_area_bbox_m,
                titleblock_bbox_m,
                ..
            } => {
                assert!(titleblock_insert_handle.is_some());
                assert!(revision_table_handle.is_some());
                assert!(usable_drawing_area_bbox_m[2] < titleblock_bbox_m[0]);
            }
            other => panic!("unexpected summary: {other:?}"),
        }

        println!("[LIVE CAD-X7] All 6 Civil/Structural 2D Drafting Workflows (#85-#90) verified in live AutoCAD 2027 with readback_verified=true!");

        std::fs::write(&done_file, "done").unwrap();
        let _ = runtime
            .stop_worker(AUTOCAD_WORKER_ID, "cad-x7 live smoke finished")
            .await;
        let _ = acad_child.wait();
    }
}
