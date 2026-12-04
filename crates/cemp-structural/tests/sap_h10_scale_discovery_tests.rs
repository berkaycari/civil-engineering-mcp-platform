use cemp_structural::{
    build_sap2000_bilingual_discovery_index, evaluate_sap2000_packaging_gate,
    evaluate_scale_benchmarks, search_sap2000_bilingual_discovery, Sap2000ScaleBenchmarkRecord,
    Sap2000ScaleBudget, Sap2000ScaleTier,
};

#[test]
fn sap_h10_bilingual_discovery_searches_turkish_english_and_oapi_signatures() {
    let index = build_sap2000_bilingual_discovery_index();
    assert!(!index.is_empty());

    let tr_hits = search_sap2000_bilingual_discovery(&index, "betonarme");
    assert_eq!(tr_hits.len(), 1);
    assert_eq!(tr_hits[0].tool_name, "cemp_sap2000_native_design");

    let en_hits = search_sap2000_bilingual_discovery(&index, "paging");
    assert_eq!(en_hits.len(), 1);
    assert_eq!(en_hits[0].tool_name, "cemp_sap2000_table_query");

    let oapi_hits = search_sap2000_bilingual_discovery(&index, "ApplyEditedTables");
    assert_eq!(oapi_hits.len(), 1);
    assert_eq!(oapi_hits[0].tool_name, "cemp_sap2000_edit_apply");
}

#[test]
fn sap_h10_scale_benchmarks_and_packaging_gate_enforce_budgets() {
    let budget = Sap2000ScaleBudget::default();
    let ok_records = vec![
        Sap2000ScaleBenchmarkRecord {
            tier: Sap2000ScaleTier::Small,
            object_count: 50,
            dof_count: 300,
            case_count: 3,
            result_rows: 400,
            cold_start_ms: 4_500,
            table_read_ms: 120,
            snapshot_ms: 150,
            apply_ms: 900,
            solve_ms: 1_800,
            extract_ms: 400,
            peak_memory_mb: 320.0,
            payload_bytes: 64 * 1024,
            paging_or_offload_enabled: false,
        },
        Sap2000ScaleBenchmarkRecord {
            tier: Sap2000ScaleTier::Large,
            object_count: 10_000,
            dof_count: 60_000,
            case_count: 12,
            result_rows: 120_000,
            cold_start_ms: 9_000,
            table_read_ms: 1_400,
            snapshot_ms: 2_100,
            apply_ms: 5_000,
            solve_ms: 18_000,
            extract_ms: 4_200,
            peak_memory_mb: 1_250.0,
            payload_bytes: 2 * 1024 * 1024,
            paging_or_offload_enabled: true,
        },
    ];
    let rep = evaluate_scale_benchmarks(&ok_records, &budget).expect("eval succeeds");
    assert!(rep.within_budget);

    let mut unpaged_large = ok_records;
    unpaged_large[1].paging_or_offload_enabled = false;
    let bad_rep = evaluate_scale_benchmarks(&unpaged_large, &budget).expect("eval succeeds");
    assert!(!bad_rep.within_budget);

    let pkg = evaluate_sap2000_packaging_gate(
        "windows-x86_64",
        "0.3.0",
        true,
        true,
        true,
        true,
        true,
        true,
    );
    assert!(pkg.gate_passed);
}
