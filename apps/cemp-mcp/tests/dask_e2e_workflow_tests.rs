use cemp_adapter_api::McpProfile;
use cemp_dask::{
    DaskCalibrationUpdateRequest, DaskMassAndStockReport, DaskRevisionComparisonReport,
};
use cemp_mcp::{catalog::CapabilitiesSearchReport, CempServer};
use rmcp::{
    model::{CallToolRequestParam, ClientInfo, ErrorCode},
    ClientHandler, ServiceError, ServiceExt,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default)]
struct H8TestClient;

impl ClientHandler for H8TestClient {
    fn get_info(&self) -> ClientInfo {
        ClientInfo::default()
    }
}

fn sha256_bytes(path: &Path) -> String {
    let bytes = fs::read(path).expect("read file for sha256");
    hex::encode(Sha256::digest(&bytes))
}

fn call_args(val: Value) -> Option<serde_json::Map<String, Value>> {
    Some(val.as_object().expect("JSON object args").clone())
}

fn parse_tool_json(res: rmcp::model::CallToolResult, name: &str) -> Value {
    assert_eq!(
        res.is_error,
        Some(false),
        "tool '{name}' returned error: {:?}",
        res.content
    );
    let txt = &res.content[0].as_text().expect("text content").text;
    serde_json::from_str::<Value>(txt)
        .unwrap_or_else(|e| panic!("failed to parse JSON from '{name}': {e}\n{txt}"))
}

fn minimal_synthetic_dask_json() -> String {
    r#"{
      "schemaVersion": "1.4.0",
      "version": "H8-SYN-R04",
      "projectId": "11-orgu_avlu",
      "alternativeId": "SYN-H8",
      "scenarioId": "nominal",
      "track": "DESIGN",
      "scope": "isolated scratch fallback",
      "units": { "length": "mm", "mass": "g", "angle": "deg" },
      "coordinates": { "handedness": "right", "vertical": "+Z", "origin": [0, 0, 0] },
      "provenance": { "adapter": "h8-test", "limitations": [] },
      "levels": [
        { "id": "L00", "index": 0, "name": "Base", "zMm": 0.0 },
        { "id": "L01", "index": 1, "name": "Story 1", "zMm": 90.0 }
      ],
      "nodes": [
        { "id": "N0", "position": [-50.0, -50.0, 0.0] },
        { "id": "N1", "position": [-50.0, -50.0, 90.0] },
        { "id": "N2", "position": [-10.0, -50.0, 0.0] },
        { "id": "N3", "position": [-10.0, -50.0, 90.0] },
        { "id": "W0", "position": [-47.0, -50.0, 0.0] },
        { "id": "W1", "position": [-13.0, -50.0, 0.0] },
        { "id": "W2", "position": [-13.0, -50.0, 90.0] },
        { "id": "W3", "position": [-47.0, -50.0, 90.0] }
      ],
      "sections": [
        { "id": "S6", "shape": "rectangle", "breadthMm": 6.0, "depthMm": 6.0, "material": "balsa" }
      ],
      "columnLines": [
        { "id": "A-C01", "tower": "A", "partIds": ["A-C01-P01"] }
      ],
      "parts": [
        {
          "id": "A-C01-P01", "kind": "rod", "role": "column", "tower": "A",
          "columnLineId": "A-C01", "levelRange": [0, 1], "nodeA": "N0", "nodeB": "N1",
          "sectionId": "S6", "cutLengthMm": 90.0,
          "mass": { "lowG": 0.4, "highG": 0.6, "basis": "estimated", "recordId": "ROD-G" }
        },
        {
          "id": "A-C02-P01", "kind": "rod", "role": "column", "tower": "A",
          "levelRange": [0, 1], "nodeA": "N2", "nodeB": "N3",
          "sectionId": "S6", "cutLengthMm": 90.0,
          "mass": { "lowG": 0.4, "highG": 0.6, "basis": "estimated", "recordId": "ROD-G" }
        },
        {
          "id": "A-WX1-1", "kind": "panel", "role": "wall", "tower": "A",
          "levelRange": [0, 1],
          "polygonNodeIds": ["W0", "W1", "W2", "W3"],
          "thicknessMm": 3.0,
          "endMemberIds": ["A-C01-P01", "A-C02-P01"],
          "stockId": "SHEET-01",
          "mass": { "lowG": 0.8, "highG": 1.4, "basis": "estimated", "recordId": "SHEET-G" }
        }
      ],
      "joints": [],
      "stocks": [
        {
          "id": "SHEET-01", "kind": "sheet", "lengthMm": 1000.0, "widthMm": 100.0, "thicknessMm": 3.0,
          "mass": { "lowG": 36.0, "highG": 54.0, "basis": "estimated", "recordId": "SHEET-G" },
          "recordId": "SHEET-G"
        }
      ],
      "inputRecords": [
        { "id": "ROD-G", "kind": "assumption", "source": "spec", "basis": "estimated", "range": [4.3, 6.5] },
        { "id": "SHEET-G", "kind": "assumption", "source": "spec", "basis": "estimated", "range": [36.0, 54.0] }
      ],
      "wallAssemblies": [
        { "id": "WA-X1", "tower": "A", "partIds": ["A-WX1-1"], "spliceJointIds": [], "continuityBasis": "geometric-only" }
      ],
      "designRelations": [
        {
          "id": "REL-01", "family": "wall-end", "applicable": true,
          "purpose": "test", "revisionReason": "baseline",
          "basis": { "kind": "rule", "reference": "5.4.b" },
          "source": { "path": "m.json", "sha256": "abc" },
          "scope": { "partIds": ["A-WX1-1"] },
          "expected": { "ok": true }
        }
      ]
    }"#
    .to_string()
}

fn minimal_dxf_text() -> &'static str {
    "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n\
     0\nLINE\n8\nYT_FRAME\n10\n-50.0\n20\n-50.0\n30\n0.0\n11\n-10.0\n21\n-50.0\n31\n0.0\n\
     0\nENDSEC\n0\nEOF\n"
}

#[tokio::test]
async fn h8_isolated_scratch_dask_e2e_workflows_a_through_e(
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let scratch_ws = std::env::temp_dir().join(format!("cemp_h8_e2e_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&scratch_ws)?;

    #[cfg(debug_assertions)]
    cemp_project::security::set_test_approval_signing_key(Some(vec![0x42u8; 32]))
        .expect("configure test signing key");
    #[cfg(not(debug_assertions))]
    std::env::set_var(
        cemp_project::security::ENV_PLATFORM_APPROVAL_KEY,
        "cemp_h8_approval_test_secret_key_32_bytes!",
    );

    let real_json = PathBuf::from(
        r"C:\Users\Berkay\Desktop\dask yarışma\02_Gelistirme\12_Orgu_Avlu\R04\Orgu_Avlu_R04_Model.json",
    );
    let real_dxf = PathBuf::from(
        r"C:\Users\Berkay\Desktop\dask yarışma\05_Yonetim_Merkezi\data\phase10\r04-cad-native\Pafta.dxf",
    );
    let real_xlsx = PathBuf::from(
        r"C:\Users\Berkay\Desktop\dask yarışma\03_Denemeler\10_Orgu_Avlu\R04\Orgu_Avlu_R04.xlsx",
    );

    let using_real_dask = real_json.is_file() && real_dxf.is_file() && real_xlsx.is_file();
    let real_hashes = if using_real_dask {
        Some((
            sha256_bytes(&real_json),
            sha256_bytes(&real_dxf),
            sha256_bytes(&real_xlsx),
        ))
    } else {
        None
    };

    if using_real_dask {
        fs::copy(&real_json, scratch_ws.join("Orgu_Avlu_Model.json"))?;
        fs::copy(&real_dxf, scratch_ws.join("Pafta.dxf"))?;
        fs::copy(&real_xlsx, scratch_ws.join("Orgu_Avlu.xlsx"))?;
    } else {
        fs::write(
            scratch_ws.join("Orgu_Avlu_Model.json"),
            minimal_synthetic_dask_json(),
        )?;
        fs::write(scratch_ws.join("Pafta.dxf"), minimal_dxf_text())?;
    }

    let server = CempServer::with_profiles(scratch_ws.clone(), McpProfile::all_set());

    let (server_transport, client_transport) = tokio::io::duplex(65536);
    let server_handle = tokio::spawn(async move {
        let running = server.serve(server_transport).await?;
        running.waiting().await?;
        Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
    });

    let client = H8TestClient.serve(client_transport).await?;

    let py_info_res = client
        .call_tool(CallToolRequestParam {
            name: "cemp_python_runtime_info".into(),
            arguments: call_args(json!({})),
        })
        .await?;
    let py_info_json = parse_tool_json(py_info_res, "cemp_python_runtime_info");
    let has_py_runtime = py_info_json["runtime"]["available"]
        .as_bool()
        .unwrap_or(false);

    // Initialize CEMP workspace manifest
    let init_res = client
        .call_tool(CallToolRequestParam {
            name: "cemp_project_init".into(),
            arguments: call_args(json!({
                "project_name": "DASK Orgu Avlu H8 Scratch",
                "unit_preset": "SI_MM_N"
            })),
        })
        .await?;
    assert_eq!(
        init_res.is_error,
        Some(false),
        "cemp_project_init failed: {:?}",
        init_res.content
    );

    // Verify all 76 tools indexed & Dask profile has 6 tools
    let search_res = client
        .call_tool(CallToolRequestParam {
            name: "cemp_capabilities_search".into(),
            arguments: call_args(json!({ "profile": "dask" })),
        })
        .await?;
    let search_report: CapabilitiesSearchReport =
        serde_json::from_str(&search_res.content[0].as_text().unwrap().text)?;
    assert_eq!(search_report.matched_tool_count, 11);
    assert_eq!(search_report.total_catalog_tools, 117);

    // Workflow A.1: Inspect & validate DASK model
    let inspect_res = client
        .call_tool(CallToolRequestParam {
            name: "cemp_dask_inspect_and_validate".into(),
            arguments: call_args(json!({ "model_file": "Orgu_Avlu_Model.json" })),
        })
        .await?;
    let inspect_json = parse_tool_json(inspect_res, "cemp_dask_inspect_and_validate");
    if using_real_dask {
        assert_eq!(inspect_json["part_count"], 1139);
        assert_eq!(inspect_json["node_count"], 2758);
    }

    // Workflow A.2: Convert to file-ref ExtendedStructuralModel + IdMap (>1 MiB safe!)
    let conv_res = client
        .call_tool(CallToolRequestParam {
            name: "cemp_dask_convert_extended".into(),
            arguments: call_args(json!({
                "model_file": "Orgu_Avlu_Model.json",
                "output_extended_model_file": "extended_model.json",
                "output_entity_id_map_file": "entity_id_map.json",
                "include_inline_model": false,
                "register_manifest": true
            })),
        })
        .await?;
    let conv_json = parse_tool_json(conv_res, "cemp_dask_convert_extended");
    assert_eq!(
        conv_json["output_extended_model_file"],
        "extended_model.json"
    );
    assert!(scratch_ws.join("extended_model.json").is_file());
    assert!(scratch_ws.join("entity_id_map.json").is_file());

    // Workflow A.3: Structural verify fails closed against EngineeringChecked when uncalibrated
    let verify_res = client
        .call_tool(CallToolRequestParam {
            name: "cemp_structural_verify".into(),
            arguments: call_args(json!({
                "extended_model_file": "extended_model.json"
            })),
        })
        .await?;
    let verify_json = parse_tool_json(verify_res, "cemp_structural_verify");
    assert_ne!(
        verify_json["achieved_level"].as_str(),
        Some("EngineeringChecked"),
        "Uncalibrated DASK model must never promote to EngineeringChecked"
    );

    // Workflow B: CAD query on scratch Pafta.dxf (37K+ entities paginated without IPC overflow)
    let dxf_res = client
        .call_tool(CallToolRequestParam {
            name: "cemp_dxf_query_entities".into(),
            arguments: call_args(json!({
                "input_file": "Pafta.dxf",
                "unit_override": "millimeters",
                "limit": 20
            })),
        })
        .await?;
    let dxf_json = parse_tool_json(dxf_res, "cemp_dxf_query_entities");
    if using_real_dask {
        assert!(dxf_json["total_matched_entities"].as_u64().unwrap_or(0) >= 37_000);
    }

    // Workflow C.1: Reconcile mass & stock (+ baseline self-diff sanity)
    let rec_res = client
        .call_tool(CallToolRequestParam {
            name: "cemp_dask_reconcile_mass_and_stock".into(),
            arguments: call_args(json!({
                "model_file": "Orgu_Avlu_Model.json",
                "baseline_model_file": "Orgu_Avlu_Model.json"
            })),
        })
        .await?;
    let rec_json = parse_tool_json(rec_res, "cemp_dask_reconcile_mass_and_stock");
    let rec_report: DaskMassAndStockReport =
        serde_json::from_value(rec_json["reconciliation"].clone())?;
    let cmp_report: DaskRevisionComparisonReport =
        serde_json::from_value(rec_json["comparison_vs_baseline"].clone())?;
    assert!(!rec_report.eligible_for_engineering_checked);
    assert!(cmp_report.moved_or_changed_column_lines.is_empty());

    // Workflow C.2: Excel preservation inspect + patch on scratch Orgu_Avlu.xlsx
    let mut excel_out_rel: Option<String> = None;
    if using_real_dask && has_py_runtime {
        let einspect = client
            .call_tool(CallToolRequestParam {
                name: "cemp_excel_inspect_formulas".into(),
                arguments: call_args(json!({
                    "input_file": "Orgu_Avlu.xlsx",
                    "sheets": ["Ozet"],
                    "max_rows": 30
                })),
            })
            .await?;
        let einspect_json = parse_tool_json(einspect, "cemp_excel_inspect_formulas");
        assert_eq!(
            einspect_json["preservation"]["inventory"]["media_parts"], 21,
            "unexpected preservation JSON: {einspect_json}"
        );

        let eprev = client
            .call_tool(CallToolRequestParam {
                name: "cemp_excel_patch_preview".into(),
                arguments: call_args(json!({
                    "input_file": "Orgu_Avlu.xlsx",
                    "output_file": "Orgu_Avlu_Patched.xlsx",
                    "cell_patches": [{ "sheet": "Ozet", "cell": "H1", "value": "H8 Scratch Verified" }]
                })),
            })
            .await?;
        let eprev_json = parse_tool_json(eprev, "cemp_excel_patch_preview");
        let token = eprev_json["preview_token"]
            .as_str()
            .expect("preview_token")
            .to_string();

        let eapply = client
            .call_tool(CallToolRequestParam {
                name: "cemp_excel_patch_apply".into(),
                arguments: call_args(json!({
                    "input_file": "Orgu_Avlu.xlsx",
                    "output_file": "Orgu_Avlu_Patched.xlsx",
                    "cell_patches": [{ "sheet": "Ozet", "cell": "H1", "value": "H8 Scratch Verified" }],
                    "preview_token": token,
                    "approved": true
                })),
            })
            .await?;
        let eapply_json = parse_tool_json(eapply, "cemp_excel_patch_apply");
        assert_eq!(
            eapply_json["manifest_registered"], true,
            "patch apply failed: {eapply_json}"
        );
        assert_eq!(
            eapply_json["post_patch_preservation"]["inventory"]["media_parts"],
            21
        );
        assert!(scratch_ws.join("Orgu_Avlu_Patched.xlsx").is_file());
        excel_out_rel = Some("Orgu_Avlu_Patched.xlsx".into());
    }

    // Workflow D: Full 1,139-part workshop assembly CPM schedule
    let sched_res = client
        .call_tool(CallToolRequestParam {
            name: "cemp_dask_assembly_schedule".into(),
            arguments: call_args(json!({
                "model_file": "Orgu_Avlu_Model.json",
                "output_schedule_model_file": "assembly_schedule.json"
            })),
        })
        .await?;
    let sched_json = parse_tool_json(sched_res, "cemp_dask_assembly_schedule");
    if using_real_dask {
        assert_eq!(sched_json["dask_part_count"], 1139);
        assert!(sched_json["activity_count"].as_u64().unwrap_or(0) > 1139);
    }
    assert!(scratch_ws.join("assembly_schedule.json").is_file());

    // Workflow E: M8 Scientific operations (when Python + numpy available)
    if has_py_runtime {
        let stats_res = client
            .call_tool(CallToolRequestParam {
                name: "cemp_python_worker_execute".into(),
                arguments: call_args(json!({
                    "worker_id": "cemp-python-scientific",
                    "operation_id": "cemp.scientific.balsa_coupon_stats.v1",
                    "payload": {
                        "sample_masses_g": [5.4, 5.5, 5.6, 5.5, 5.7],
                        "sample_length_mm": 1000.0,
                        "sample_width_mm": 6.0,
                        "sample_thickness_mm": 6.0,
                        "provenance": "measured"
                    }
                })),
            })
            .await?;
        let stats_json = parse_tool_json(stats_res, "balsa_coupon_stats");
        assert_eq!(stats_json["provenance"]["engineering_certified"], false);

        let kyh_res = client
            .call_tool(CallToolRequestParam {
                name: "cemp_python_worker_execute".into(),
                arguments: call_args(json!({
                    "worker_id": "cemp-python-scientific",
                    "operation_id": "cemp.scientific.kyh_response_envelope.v1",
                    "payload": {
                        "record_name": "KYH1",
                        "dt_s": 0.01,
                        "accelerations": [0.0, 0.1, 0.2, 0.05, -0.15, 0.0],
                        "acceleration_unit": "g",
                        "damping_ratio": 0.02
                    }
                })),
            })
            .await?;
        let kyh_json = parse_tool_json(kyh_res, "kyh_response_envelope");
        assert!(kyh_json["result"]["pga_g"].as_f64().unwrap() > 0.19);
    }

    // Cross-artifact provenance registration & audit
    let prov_res = client
        .call_tool(CallToolRequestParam {
            name: "cemp_dask_cross_artifact_verify".into(),
            arguments: call_args(json!({
                "register_artifacts": true,
                "paths": {
                    "dask_source_rel_path": "Orgu_Avlu_Model.json",
                    "extended_model_rel_path": "extended_model.json",
                    "entity_id_map_rel_path": "entity_id_map.json",
                    "excel_schedule_rel_path": excel_out_rel,
                    "autocad_drawing_rel_path": "Pafta.dxf"
                },
                "output_bundle_file": "dask_provenance_bundle.json"
            })),
        })
        .await?;
    let prov_json = parse_tool_json(prov_res, "cemp_dask_cross_artifact_verify");
    assert_eq!(prov_json["verification_report"]["all_valid"], true);

    // Assert zero mutations to original competition source files
    if let Some((h_json, h_dxf, h_xlsx)) = real_hashes {
        assert_eq!(
            sha256_bytes(&real_json),
            h_json,
            "Orgu_Avlu_R04_Model.json must be untouched"
        );
        assert_eq!(
            sha256_bytes(&real_dxf),
            h_dxf,
            "Pafta.dxf must be untouched"
        );
        assert_eq!(
            sha256_bytes(&real_xlsx),
            h_xlsx,
            "Orgu_Avlu_R04.xlsx must be untouched"
        );
    }

    let _ = client.cancel().await;
    let _ = server_handle.await;
    let _ = fs::remove_dir_all(&scratch_ws);
    Ok(())
}

#[tokio::test]
async fn h8_dask_strict_schema_and_calibration_fail_closed_gates() {
    let ws = std::env::temp_dir().join(format!("cemp_h8_neg_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&ws).unwrap();
    fs::write(ws.join("m.json"), minimal_synthetic_dask_json()).unwrap();

    let server = CempServer::with_profiles(ws.clone(), BTreeSet::from([McpProfile::Dask]));
    let (server_transport, client_transport) = tokio::io::duplex(65536);
    let server_handle = tokio::spawn(async move {
        let running = server.serve(server_transport).await?;
        running.waiting().await?;
        Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
    });

    let client = H8TestClient.serve(client_transport).await.unwrap();
    let tools = client.list_tools(None).await.unwrap().tools;
    assert_eq!(tools.len(), 14); // 3 always-loaded + 6 Dask + 5 M11 cross-app tools

    // Unknown field rejected (-32602) on Dask tool
    let bad = client
        .call_tool(CallToolRequestParam {
            name: "cemp_dask_inspect_and_validate".into(),
            arguments: call_args(json!({ "model_file": "m.json", "unexpected_h8": true })),
        })
        .await
        .expect_err("unknown field must be rejected with -32602");
    match bad {
        ServiceError::McpError(e) => assert_eq!(e.code, ErrorCode::INVALID_PARAMS),
        other => panic!("expected McpError, got {other:?}"),
    }

    // Calibration rejects empty source reference on Measured density
    let bad_cal = client
        .call_tool(CallToolRequestParam {
            name: "cemp_dask_calibration_update".into(),
            arguments: call_args(json!({
                "model_file": "m.json",
                "update": {
                    "fallback_volume_density_kg_m3": [165.0, "measured"]
                }
            })),
        })
        .await
        .unwrap();
    assert_eq!(bad_cal.is_error, Some(true));

    // Verify DaskCalibrationUpdateRequest parses cleanly when valid
    let req = DaskCalibrationUpdateRequest {
        fallback_volume_density_kg_m3: Some((
            165.0,
            cemp_structural::InputProvenanceStatus::Measured,
        )),
        lab_source_reference: Some("LAB-SCALE-01".into()),
        ..Default::default()
    };
    let ok_cal = client
        .call_tool(CallToolRequestParam {
            name: "cemp_dask_calibration_update".into(),
            arguments: call_args(json!({
                "model_file": "m.json",
                "update": req,
                "output_options_file": "calibrated_opts.json"
            })),
        })
        .await
        .unwrap();
    let ok_json = parse_tool_json(ok_cal, "cemp_dask_calibration_update");
    assert_eq!(
        ok_json["report"]["provenance_summary"]
            ["eligible_for_engineering_checked_when_live_solved"],
        false
    );
    assert!(ws.join("calibrated_opts.json").is_file());

    let _ = client.cancel().await;
    let _ = server_handle.await;
    let _ = fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn dask_concurrent_manifest_registration_preserves_all_updates() {
    let ws = tempfile::tempdir().expect("tempdir");
    let proj = cemp_project::Project::new("DASK-CONC", cemp_project::UnitSystemPreset::SiMmN);
    proj.save_to_file(&ws.path().join("cemp_project.json"))
        .unwrap();
    cemp_project::ArtifactManifest::new(proj.id.clone(), proj.revision)
        .save_atomically(&ws.path().join("manifest.json"))
        .unwrap();

    let json_a = minimal_synthetic_dask_json();
    let json_b = json_a.replace("SYN-H8", "SYN-H8-B");

    let ws_a = ws.path().to_path_buf();
    let ws_b = ws.path().to_path_buf();

    let fut_a = tokio::task::spawn_blocking(move || {
        cemp_mcp::workflows::dask::handle_dask_convert_extended(
            &ws_a,
            &cemp_mcp::workflows::dask::DaskConvertExtendedParams {
                model_file: None,
                model_json: Some(json_a),
                calibration_options_file: None,
                calibration_options: None,
                output_extended_model_file: Some("ext_a.json".into()),
                output_entity_id_map_file: Some("map_a.json".into()),
                include_inline_model: false,
                register_manifest: true,
            },
        )
    });
    let fut_b = tokio::task::spawn_blocking(move || {
        cemp_mcp::workflows::dask::handle_dask_convert_extended(
            &ws_b,
            &cemp_mcp::workflows::dask::DaskConvertExtendedParams {
                model_file: None,
                model_json: Some(json_b),
                calibration_options_file: None,
                calibration_options: None,
                output_extended_model_file: Some("ext_b.json".into()),
                output_entity_id_map_file: Some("map_b.json".into()),
                include_inline_model: false,
                register_manifest: true,
            },
        )
    });

    let (res_a, res_b) = tokio::join!(fut_a, fut_b);
    res_a.unwrap().expect("concurrent reg A succeeds");
    res_b.unwrap().expect("concurrent reg B succeeds");

    let manifest = cemp_project::ArtifactManifest::load_from_file(&ws.path().join("manifest.json"))
        .expect("reload manifest");
    for expected in ["ext_a.json", "map_a.json", "ext_b.json", "map_b.json"] {
        assert!(
            manifest.artifacts.iter().any(|a| a.path == expected),
            "concurrent registration dropped '{expected}': {:?}",
            manifest
                .artifacts
                .iter()
                .map(|a| &a.path)
                .collect::<Vec<_>>()
        );
    }
}
