use cemp_structural::{
    build_sap2000_table_catalog, execute_table_query, verify_joint_coordinates_crosscheck,
    Sap2000TableQueryRequest, Sap2000TableQueryStatus, Sap2000UnitPreset,
};
use std::collections::BTreeMap;

#[test]
fn sap_h3_table_catalog_discovers_and_pages_group_subset_with_csv_checksum() {
    let catalog = build_sap2000_table_catalog();
    assert!(catalog.iter().any(|t| t.table_key == "Joint Coordinates"));
    assert!(catalog.iter().any(|t| t.table_key == "Joint Displacements"));

    let mut rows = Vec::new();
    for i in 1..=5 {
        let mut r = BTreeMap::new();
        r.insert("Joint".to_string(), format!("J{i}"));
        r.insert("CoordSys".to_string(), "GLOBAL".to_string());
        r.insert("XorR".to_string(), format!("{i}.0"));
        r.insert("Y".to_string(), "0.0".to_string());
        r.insert("Z".to_string(), "3.0".to_string());
        r.insert("SpecialJt".to_string(), "Yes".to_string());
        r.insert(
            "_group".to_string(),
            if i <= 3 {
                "ROOF".to_string()
            } else {
                "BASE".to_string()
            },
        );
        rows.push(r);
    }

    let req1 = Sap2000TableQueryRequest {
        table_key: "Joint Coordinates".to_string(),
        model_sha256: "a".repeat(64),
        unit_preset: Sap2000UnitPreset::KnMeterC,
        group_name: Some("ROOF".to_string()),
        output_cases: Vec::new(),
        output_combos: Vec::new(),
        object_names: Vec::new(),
        selected_fields: Some(vec!["Joint".to_string(), "Z".to_string()]),
        offset: 0,
        page_size: 2,
        cursor: None,
        offload_csv: true,
        authorized: true,
    };

    let p1 = execute_table_query(&catalog, &rows, &req1, false);
    assert_eq!(p1.status, Sap2000TableQueryStatus::Ok);
    assert_eq!(p1.total_rows, 3);
    assert_eq!(p1.returned_rows, 2);
    assert_eq!(p1.field_keys, vec!["Joint", "Z"]);
    assert!(p1.omitted_fields.contains(&"CoordSys".to_string()));
    assert!(p1.csv_sha256.as_ref().is_some_and(|s| s.len() == 64));
    let cursor = p1.next_cursor.expect("page 1 must return cursor");

    let mut req2 = req1;
    req2.cursor = Some(cursor);
    let p2 = execute_table_query(&catalog, &rows, &req2, false);
    assert_eq!(p2.returned_rows, 1);
    assert!(p2.next_cursor.is_none());
}

#[test]
fn sap_h3_distinguishes_missing_results_unsupported_and_unauthorized() {
    let catalog = build_sap2000_table_catalog();
    let req_unauth = Sap2000TableQueryRequest {
        table_key: "Joint Displacements".to_string(),
        model_sha256: "a".repeat(64),
        unit_preset: Sap2000UnitPreset::KnMeterC,
        group_name: None,
        output_cases: vec!["DEAD".to_string()],
        output_combos: Vec::new(),
        object_names: Vec::new(),
        selected_fields: None,
        offset: 0,
        page_size: 10,
        cursor: None,
        offload_csv: false,
        authorized: false,
    };
    assert_eq!(
        execute_table_query(&catalog, &[], &req_unauth, true).status,
        Sap2000TableQueryStatus::Unauthorized
    );

    let mut req_missing_res = req_unauth.clone();
    req_missing_res.authorized = true;
    assert_eq!(
        execute_table_query(&catalog, &[], &req_missing_res, false).status,
        Sap2000TableQueryStatus::MissingResults
    );

    let mut req_unsupported = req_missing_res;
    req_unsupported.table_key = "NonExistent Table".to_string();
    assert_eq!(
        execute_table_query(&catalog, &[], &req_unsupported, true).status,
        Sap2000TableQueryStatus::UnsupportedTable
    );
}

#[test]
fn sap_h3_joint_coordinates_crosscheck_verifies_keys_and_retains_disagreements() {
    let mut oapi = BTreeMap::new();
    oapi.insert("J1".to_string(), [0.0, 0.0, 0.0]);
    oapi.insert("J2".to_string(), [4.0, 0.0, 3.0]);

    let mut table = BTreeMap::new();
    table.insert("J1".to_string(), [0.0, 0.0, 0.0]);
    table.insert("J2".to_string(), [4.05, 0.0, 3.0]);

    // Same row count (2 == 2), but J2 disagrees by 0.05 m!
    let report =
        verify_joint_coordinates_crosscheck(&oapi, &table, Sap2000UnitPreset::KnMeterC, 1e-4)
            .expect("crosscheck runs");

    assert_eq!(report.oapi_count, 2);
    assert_eq!(report.table_count, 2);
    assert_eq!(report.matched_count, 1);
    assert!(!report.agrees_within_tolerance);
    assert_eq!(report.disagreements.len(), 1);
    assert_eq!(report.disagreements[0].joint_name, "J2");
}
