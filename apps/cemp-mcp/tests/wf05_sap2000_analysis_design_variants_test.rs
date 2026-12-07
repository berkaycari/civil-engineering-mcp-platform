use cemp_adapter_api::McpProfile;
use cemp_mcp::{
    workflows::sap2000_hardening::{
        handle_sap2000_native_design_with_slot, handle_sap2000_parametric_compare_with_slot,
        Sap2000NativeDesignParams, Sap2000ParametricCompareParams,
    },
    CempServer,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::PathBuf;

fn temp_workspace(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cemp_wf05_{tag}_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).expect("create temp workspace");
    dir
}

#[tokio::test]
#[cfg_attr(
    not(all(windows, target_arch = "x86_64")),
    ignore = "Requires the Windows x64 SAP2000 worker"
)]
async fn wf05_worker_steel_concrete_design_and_isolated_variants_preserve_baseline() {
    let ws = temp_workspace("design_variants");
    let server = CempServer::with_profiles(ws.clone(), McpProfile::all_set());

    let base_rel = "models/baseline.sdb";
    let base_abs = ws.join(base_rel);
    fs::create_dir_all(base_abs.parent().unwrap()).unwrap();
    fs::write(&base_abs, b"; SAP2000 WF-05 baseline\n").unwrap();
    let base_sha = format!("{:x}", Sha256::digest(fs::read(&base_abs).unwrap()));

    // 1. Worker-backed steel design check
    let steel_params: Sap2000NativeDesignParams = serde_json::from_value(json!({
        "model_file": base_rel,
        "design_kind": "steel",
        "code_name": "AISC 360-16",
        "combo_names": ["1.2D+1.6L"],
        "model_sha256": base_sha,
        "approved": true,
        "allow_mock_host": true
    }))
    .unwrap();
    let steel_res =
        handle_sap2000_native_design_with_slot(&ws, &server.sap2000_runtime, &steel_params)
            .await
            .expect("steel design run");
    assert_eq!(steel_res["evidence_source"], "worker_mock");
    assert_eq!(steel_res["worker_design_result"]["governing_member"], "B1");

    // 2. Worker-backed concrete design check
    let conc_params: Sap2000NativeDesignParams = serde_json::from_value(json!({
        "model_file": base_rel,
        "design_kind": "concrete",
        "code_name": "ACI 318-19",
        "combo_names": ["1.4D+1.6L"],
        "model_sha256": base_sha,
        "approved": true,
        "allow_mock_host": true
    }))
    .unwrap();
    let conc_res =
        handle_sap2000_native_design_with_slot(&ws, &server.sap2000_runtime, &conc_params)
            .await
            .expect("concrete design run");
    assert_eq!(conc_res["evidence_source"], "worker_mock");
    assert_eq!(conc_res["worker_design_result"]["design_kind"], "concrete");

    // 3. Benchmark fixture mode explicitly labeled as fixture_benchmark
    let bench_params: Sap2000NativeDesignParams = serde_json::from_value(json!({
        "benchmark_kind": "steel"
    }))
    .unwrap();
    let bench_res =
        handle_sap2000_native_design_with_slot(&ws, &server.sap2000_runtime, &bench_params)
            .await
            .expect("benchmark summary");
    assert_eq!(bench_res["evidence_source"], "fixture_benchmark");

    // 4. Baseline + 2 isolated parametric variants
    let var_params: Sap2000ParametricCompareParams = serde_json::from_value(json!({
        "approved": true,
        "allow_mock_host": true,
        "worker_variant_run": {
            "baseline_model_file": base_rel,
            "unit_preset": "kn_meter_c",
            "variants": [
                {
                    "variant_id": "VAR-C50",
                    "target_model_file": "models/var_c50.sdb",
                    "edits": [{
                        "table_key": "Frame Section Assignments",
                        "object_name": "C1",
                        "field_key": "AnalSect",
                        "new_value": "C50X50"
                    }],
                    "cases_to_run": ["DEAD", "MODAL"]
                },
                {
                    "variant_id": "VAR-C60",
                    "target_model_file": "models/var_c60.sdb",
                    "edits": [{
                        "table_key": "Frame Section Assignments",
                        "object_name": "C1",
                        "field_key": "AnalSect",
                        "new_value": "C60X60"
                    }],
                    "cases_to_run": ["DEAD", "MODAL"]
                }
            ]
        }
    }))
    .unwrap();

    let var_res =
        handle_sap2000_parametric_compare_with_slot(&ws, &server.sap2000_runtime, &var_params)
            .await
            .expect("worker variant run");
    assert_eq!(var_res["evidence_source"], "worker_mock");
    assert_eq!(
        var_res["worker_variant_result"]["baseline_preserved_unchanged"],
        true
    );
    let outcomes = var_res["worker_variant_result"]["outcomes"]
        .as_array()
        .unwrap();
    assert_eq!(outcomes.len(), 2);
    assert!(ws.join("models/var_c50.sdb").is_file());
    assert!(ws.join("models/var_c60.sdb").is_file());

    let base_sha_after = format!("{:x}", Sha256::digest(fs::read(&base_abs).unwrap()));
    assert_eq!(base_sha, base_sha_after);

    // 5. Unsupported explicit design combination must be rejected cleanly
    let bad_combo_params: Sap2000NativeDesignParams = serde_json::from_value(json!({
        "model_file": base_rel,
        "design_kind": "steel",
        "code_name": "AISC 360-16",
        "combo_names": ["UNSUPPORTED_COMBO_X"],
        "model_sha256": base_sha,
        "approved": true,
        "allow_mock_host": true
    }))
    .unwrap();
    let bad_combo_err =
        handle_sap2000_native_design_with_slot(&ws, &server.sap2000_runtime, &bad_combo_params)
            .await
            .expect_err("unsupported design combo must fail");
    assert!(
        bad_combo_err.contains("SAP2000_DESIGN_COMBO_UNSUPPORTED")
            || bad_combo_err.contains("unsupported"),
        "unexpected error: {bad_combo_err}"
    );

    let _ = fs::remove_dir_all(&ws);
}
