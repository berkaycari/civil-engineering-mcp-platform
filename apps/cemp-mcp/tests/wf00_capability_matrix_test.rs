use cemp_adapter_api::{McpProfile, WorkflowCapabilityMatrix, WorkflowEvidenceLevel};
use cemp_mcp::{
    catalog::{self, CapabilitiesSearchParams},
    workflows::sap2000_hardening::{
        handle_sap2000_capability_matrix, Sap2000CapabilityMatrixParams,
    },
    CempServer,
};
use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

fn new_temp_workspace(prefix: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("{prefix}_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).expect("create temp workspace");
    dir
}

#[test]
fn wf00_matrix_validates_all_outcomes_fixtures_and_bilingual_search() {
    let matrix = WorkflowCapabilityMatrix::build_baseline();
    matrix.validate().expect("WF-00 matrix must validate");

    let summary = matrix.summary();
    assert!(summary.total_outcomes >= 8);
    assert!(summary.total_fixtures >= 7);
    assert_eq!(summary.native_verified_count, 0);

    // Every mapped tool must exist in the real CEMP catalog.
    let ws = new_temp_workspace("cemp_wf00_catalog");
    let server = CempServer::with_profiles(ws.clone(), McpProfile::all_set());
    let catalog_names: BTreeSet<&str> = server
        .catalog()
        .iter()
        .map(|m| m.tool_name.as_str())
        .collect();
    for entry in &matrix.entries {
        for tool in &entry.mapped_tools {
            assert!(
                catalog_names.contains(tool.as_str()),
                "WF-00 outcome '{}' references unknown MCP tool '{}'",
                entry.outcome_id,
                tool
            );
        }
        assert!(
            entry.evidence_level != WorkflowEvidenceLevel::NativeVerified
                || entry.live_host_verified,
            "live_host_verified must align with NativeVerified"
        );
    }

    // Check all 8 Section-4 bilingual prompts resolve cleanly.
    let prompts = [
        (
            "kolonları bul eksik referansları göster",
            "WF-OUTCOME-01-DWG-READ-TAKEOFF",
        ),
        (
            "temel planını çiz pafta ve pdf",
            "WF-OUTCOME-02-DRAFT-FOUNDATION-PDF",
        ),
        (
            "yalnızca işaretlediğim kirişleri düzenle",
            "WF-OUTCOME-03-ISOLATED-DWG-EDIT",
        ),
        ("kesit tablosunu getir", "WF-OUTCOME-04-SAP-TABLES-EDIT"),
        (
            "analiz modelini oluştur çöz",
            "WF-OUTCOME-05-DWG-TO-SAP-SOLVE",
        ),
        (
            "kesit veya bağlantı seçeneğini karşılaştır",
            "WF-OUTCOME-06-PARAMETRIC-VARIANTS",
        ),
        (
            "çelik ve betonarme tasarım kontrollerini çalıştır",
            "WF-OUTCOME-07-SAP-DESIGN-CHECK",
        ),
        (
            "okuyabildiğin kısmı çıkar",
            "WF-OUTCOME-08-PREFLIGHT-PARTIAL-HANDOFF",
        ),
    ];
    for (prompt, expected_id) in prompts {
        let hits = matrix.search(prompt);
        assert!(
            hits.iter().any(|e| e.outcome_id == expected_id),
            "prompt '{prompt}' failed to match expected outcome '{expected_id}'"
        );
    }

    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn wf00_capabilities_search_supports_turkish_keywords_and_matrix_distinguishes_evidence() {
    let ws = new_temp_workspace("cemp_wf00_search");
    let server = CempServer::with_profiles(ws.clone(), McpProfile::all_set());

    let tr_col = catalog::handle_capabilities_search(
        &server,
        &CapabilitiesSearchParams {
            query: Some("kolon metraj".to_string()),
            ..Default::default()
        },
    )
    .expect("Turkish column takeoff search");
    assert!(
        tr_col.matched_tool_count > 0,
        "Turkish query 'kolon metraj' should match CAD/DXF tools"
    );

    let tr_sap = catalog::handle_capabilities_search(
        &server,
        &CapabilitiesSearchParams {
            query: Some("çelik tasarım".to_string()),
            ..Default::default()
        },
    )
    .expect("Turkish steel design search");
    assert!(
        tr_sap.matched_tool_count > 0,
        "Turkish query 'çelik tasarım' should match SAP2000 tools"
    );

    let matrix_json = handle_sap2000_capability_matrix(&Sap2000CapabilityMatrixParams {
        query: Some("kesit tablosu".to_string()),
        ..Default::default()
    })
    .expect("SAP2000 capability matrix with WF-00 query");

    assert_eq!(
        matrix_json["workflow_capability_matrix"]["schema_version"],
        "cemp.wf00.capability_matrix.v1"
    );
    assert_eq!(matrix_json["evidence_distinction"]["api_present"], true);
    assert_eq!(
        matrix_json["evidence_distinction"]["adapter_supported"],
        true
    );
    assert_eq!(
        matrix_json["evidence_distinction"]["framework_tested"],
        true
    );
    assert_eq!(
        matrix_json["evidence_distinction"]["live_host_verified"],
        false
    );

    let _ = fs::remove_dir_all(&ws);
}
