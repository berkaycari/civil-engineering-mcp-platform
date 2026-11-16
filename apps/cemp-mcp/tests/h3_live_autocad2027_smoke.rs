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
            ea_data["transaction_state"],
            "committed",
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
}
