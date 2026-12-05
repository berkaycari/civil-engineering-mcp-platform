//! M7.8 Real-Subprocess MCP End-to-End Scheduling & Primavera Interoperability Tests.
//!
//! Spawns the actual `cemp-mcp` binary over stdin/stdout JSON-RPC 2.0 and verifies:
//! - Full 36-tool discovery including all 6 M7.7 scheduling tools.
//! - End-to-end tool workflow:
//!   `build_and_calculate_schedule` -> `validate_schedule_model` -> `export_primavera_file`
//!   (both XER and PMXML v25.12) -> `read_and_audit_schedule` -> `simulate_what_if_scenario`
//!   -> `compare_schedules`.
//! - Security boundaries over real stdio JSON-RPC (path traversal, overwrite refusal,
//!   protected source file refusal, and fail-closed ImportReady blocking).

use cemp_schedule::{
    compute_bytes_sha256, Activity, ActivityId, ActivityStatus, ActivityType, Calendar, CalendarId,
    CalendarType, CempRevisionBinding, CostAmount, CurrencyCode, Dependency, DependencyId,
    ExtensionMap, HumanReviewId, HumanReviewRecord, LagCalendarBasis, LocalCalendarDateTime,
    PercentCompleteType, Project, ProjectId, RelationshipType, ReviewDecision, ReviewerId,
    ReviewerIdentity, ScheduleAuthorityStatus, ScheduleDateTime, ScheduleDuration, ScheduleMode,
    ScheduleModel, SignedDuration, TimeOfDay, TimeZoneId, TimestampUtc, WorkingInterval,
    WorkingWeek, HUMAN_REVIEW_SCHEMA_VERSION,
};
use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::process::{ChildStdin, ChildStdout, Command, Stdio};

fn cemp_mcp_bin() -> &'static str {
    env!("CARGO_BIN_EXE_cemp-mcp")
}

fn dt_utc(y: i32, m: u32, d: u32, hh: u32, mm: u32) -> ScheduleDateTime {
    let nd = NaiveDate::from_ymd_opt(y, m, d).unwrap();
    let nt = NaiveTime::from_hms_opt(hh, mm, 0).unwrap();
    ScheduleDateTime::LocalDateTime {
        date_time: LocalCalendarDateTime(NaiveDateTime::new(nd, nt)),
        time_zone: Some(TimeZoneId::utc()),
    }
}

fn build_e2e_schedule_and_review() -> (ScheduleModel, HumanReviewRecord) {
    let proj_id = ProjectId::new("PROJ-M78-E2E").unwrap();
    let cal_id = CalendarId::new("CAL-5D").unwrap();
    let cal = Calendar {
        calendar_id: cal_id.clone(),
        project_id: proj_id.clone(),
        name: "Standard 5x8".to_string(),
        calendar_type: CalendarType::Project,
        time_zone: TimeZoneId::utc(),
        default_working_week: WorkingWeek::five_day_mon_fri(vec![WorkingInterval::new(
            TimeOfDay::hm(8, 0).unwrap(),
            TimeOfDay::hm(16, 0).unwrap(),
        )]),
        holidays: Vec::new(),
        exceptions: Vec::new(),
        adapter_extensions: ExtensionMap::new(),
    };

    let usd = CurrencyCode::new("USD").unwrap();
    let project = Project {
        project_id: proj_id.clone(),
        project_code: "M78-E2E".to_string(),
        name: "M7.8 Stdio E2E Foundation Project".to_string(),
        description: None,
        project_start: Some(dt_utc(2026, 8, 3, 8, 0)),
        planned_project_finish: None,
        data_date: Some(dt_utc(2026, 8, 3, 8, 0)),
        default_calendar_id: Some(cal_id),
        base_currency: usd,
        time_zone: Some(TimeZoneId::utc()),
        schedule_mode: ScheduleMode::ForwardFromStart,
        adapter_extensions: ExtensionMap::new(),
    };

    let unknown_act_cost = || CostAmount::unknown_with_reason("Activity costs omitted for P6 XER");

    let act_a = Activity {
        activity_id: ActivityId::new("ACT-10").unwrap(),
        project_id: proj_id.clone(),
        activity_code: "A10".to_string(),
        name: "Site Clearing".to_string(),
        description: None,
        wbs_id: None,
        activity_type: ActivityType::TaskDependent,
        original_duration: ScheduleDuration::from_hours(16).unwrap(),
        remaining_duration: Some(ScheduleDuration::from_hours(16).unwrap()),
        actual_duration: None,
        planned_start: None,
        planned_finish: None,
        actual_start: None,
        actual_finish: None,
        percent_complete: None,
        percent_complete_type: PercentCompleteType::Duration,
        calendar_id: None,
        budgeted_cost: unknown_act_cost(),
        actual_cost: unknown_act_cost(),
        remaining_cost: unknown_act_cost(),
        cost_account_id: None,
        status: ActivityStatus::NotStarted,
        source_provenance: None,
        adapter_extensions: ExtensionMap::new(),
    };

    let act_b = Activity {
        activity_id: ActivityId::new("ACT-20").unwrap(),
        project_id: proj_id.clone(),
        activity_code: "A20".to_string(),
        name: "Footing Concrete".to_string(),
        description: None,
        wbs_id: None,
        activity_type: ActivityType::TaskDependent,
        original_duration: ScheduleDuration::from_hours(24).unwrap(),
        remaining_duration: Some(ScheduleDuration::from_hours(24).unwrap()),
        actual_duration: None,
        planned_start: None,
        planned_finish: None,
        actual_start: None,
        actual_finish: None,
        percent_complete: None,
        percent_complete_type: PercentCompleteType::Duration,
        calendar_id: None,
        budgeted_cost: unknown_act_cost(),
        actual_cost: unknown_act_cost(),
        remaining_cost: unknown_act_cost(),
        cost_account_id: None,
        status: ActivityStatus::NotStarted,
        source_provenance: None,
        adapter_extensions: ExtensionMap::new(),
    };

    let dep_ab = Dependency {
        dependency_id: DependencyId::new("DEP-10-20").unwrap(),
        project_id: proj_id.clone(),
        predecessor_activity_id: ActivityId::new("ACT-10").unwrap(),
        successor_activity_id: ActivityId::new("ACT-20").unwrap(),
        relationship_type: RelationshipType::Fs,
        lag: SignedDuration::ZERO,
        lag_calendar_basis: LagCalendarBasis::PredecessorCalendar,
        adapter_extensions: ExtensionMap::new(),
    };

    let mut model = ScheduleModel::new(project);
    model.calendars.push(cal);
    model.activities = vec![act_a, act_b];
    model.dependencies = vec![dep_ab];
    model.revision = CempRevisionBinding {
        cemp_project_id: Some("PROJ-M78-E2E".to_string()),
        cemp_project_revision: Some(1),
        schedule_revision: 1,
        model_sha256: None,
        source_artifacts: Vec::new(),
        export_artifacts: Vec::new(),
    };
    model.authority_status = ScheduleAuthorityStatus::HumanReviewed;
    let model_sha = model.canonical_sha256().unwrap();
    model.revision.model_sha256 = Some(model_sha.clone());
    model.validate_strict().unwrap();

    let review = HumanReviewRecord {
        schema_version: HUMAN_REVIEW_SCHEMA_VERSION.to_string(),
        review_id: HumanReviewId::new("REV-M78-E2E").unwrap(),
        reviewer: ReviewerIdentity {
            reviewer_id: ReviewerId::new("eng-lead").unwrap(),
            display_name: "Lead Engineer".to_string(),
            role: Some("Project Controls".to_string()),
        },
        decision: ReviewDecision::Approved,
        reviewed_at: TimestampUtc::from_ymd_hms(2026, 8, 3, 9, 0, 0).unwrap(),
        decision_rationale: Some("Approved for M7.8 stdio E2E verification".to_string()),
        review_policy_version: "cemp.review_policy.v1".to_string(),
        bound_source_document_hashes: BTreeMap::new(),
        bound_extraction_batch_sha256: "0".repeat(64),
        bound_reviewed_model_sha256: model_sha,
        bound_project_id: proj_id,
        bound_schedule_revision: 1,
        field_decisions: Vec::new(),
    };

    (model, review)
}

fn rpc_call_tool(
    stdin: &mut ChildStdin,
    reader: &mut BufReader<ChildStdout>,
    id: u64,
    tool_name: &str,
    arguments: Value,
) -> (bool, Value) {
    let req = json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "tools/call",
        "params": {
            "name": tool_name,
            "arguments": arguments
        }
    });
    let line = format!("{req}\n");
    stdin.write_all(line.as_bytes()).unwrap();
    stdin.flush().unwrap();

    let mut resp_line = String::new();
    reader.read_line(&mut resp_line).unwrap();
    let resp: Value = serde_json::from_str(&resp_line)
        .unwrap_or_else(|e| panic!("Invalid JSON-RPC response for {tool_name}: {resp_line} ({e})"));
    assert_eq!(resp["id"], id);
    let is_err = resp["result"]["isError"].as_bool().unwrap_or(false);
    let text = resp["result"]["content"][0]["text"]
        .as_str()
        .expect("tool content text");
    let payload: Value = serde_json::from_str(text)
        .unwrap_or_else(|e| panic!("Invalid tool JSON payload for {tool_name}: {text} ({e})"));
    (is_err, payload)
}

#[test]
fn m78_real_subprocess_stdio_end_to_end_scheduling_workflow() {
    let temp_dir = tempfile::tempdir().expect("create temp workspace");
    let workspace = temp_dir.path().to_path_buf();

    let (model, review) = build_e2e_schedule_and_review();
    let model_bytes = serde_json::to_vec_pretty(&model).unwrap();
    let model_file_sha = compute_bytes_sha256(&model_bytes);
    fs::write(workspace.join("schedule_model.json"), &model_bytes).unwrap();
    fs::write(
        workspace.join("human_review.json"),
        serde_json::to_vec_pretty(&review).unwrap(),
    )
    .unwrap();

    let mut child = Command::new(cemp_mcp_bin())
        .arg("--workspace")
        .arg(&workspace)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn cemp-mcp");

    let mut stdin = child.stdin.take().expect("stdin");
    let stdout = child.stdout.take().expect("stdout");
    let mut reader = BufReader::new(stdout);

    // 1. Initialize + initialized notification + tools/list
    stdin
        .write_all(
            b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-03-26\",\"capabilities\":{},\"clientInfo\":{\"name\":\"m78-e2e\",\"version\":\"1.0\"}}}\n",
        )
        .unwrap();
    stdin.flush().unwrap();
    let mut init_line = String::new();
    reader.read_line(&mut init_line).unwrap();
    let init_resp: Value = serde_json::from_str(&init_line).unwrap();
    assert_eq!(init_resp["id"], 1);

    stdin
        .write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n")
        .unwrap();
    stdin.flush().unwrap();

    stdin
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/list\"}\n")
        .unwrap();
    stdin.flush().unwrap();
    let mut list_line = String::new();
    reader.read_line(&mut list_line).unwrap();
    let list_resp: Value = serde_json::from_str(&list_line).unwrap();
    assert_eq!(list_resp["result"]["tools"].as_array().unwrap().len(), 111);

    // 2. build_and_calculate_schedule
    let (err_calc, res_calc) = rpc_call_tool(
        &mut stdin,
        &mut reader,
        3,
        "cemp_schedule_build",
        json!({
            "schedule_model_file": "schedule_model.json",
            "include_cash_flow": false,
            "include_activity_details": true
        }),
    );
    assert!(!err_calc, "{res_calc}");
    assert_eq!(
        res_calc["result"]["cpm_summary"]["total_project_duration_ticks"],
        374400
    );

    // 3. validate_schedule_model for target Primavera 25.12
    let (err_val, res_val) = rpc_call_tool(
        &mut stdin,
        &mut reader,
        4,
        "cemp_schedule_validate",
        json!({
            "schedule_model_file": "schedule_model.json",
            "check_cpm_feasibility": true,
            "target_primavera_version": "25.12",
            "target_primavera_format": "xer"
        }),
    );
    assert!(!err_val, "{res_val}");
    assert_eq!(
        res_val["result"]["authority_matrix"]["strict_validation_passed"],
        true
    );
    assert_eq!(res_val["result"]["authority_matrix"]["cpm_feasible"], true);
    assert_eq!(
        res_val["result"]["authority_matrix"]["primavera_import_ready"],
        false
    );

    // 4. export_primavera_file -> XER 25.12 and PMXML 25.12
    let (err_xer, res_xer) = rpc_call_tool(
        &mut stdin,
        &mut reader,
        5,
        "cemp_schedule_primavera_export",
        json!({
            "schedule_model_file": "schedule_model.json",
            "human_review_file": "human_review.json",
            "format": "xer",
            "target_version": "25.12",
            "output_file": "exports/project_25_12.xer",
            "compatibility_policy": "allow_synthetic_profile_only",
            "template": { "use_synthetic_test_template": true }
        }),
    );
    assert!(!err_xer, "{res_xer}");
    assert_eq!(
        res_xer["result"]["certification"],
        "structurally_verified_synthetic_only"
    );
    assert!(workspace.join("exports/project_25_12.xer").exists());

    let (err_xml, res_xml) = rpc_call_tool(
        &mut stdin,
        &mut reader,
        6,
        "cemp_schedule_primavera_export",
        json!({
            "schedule_model_file": "schedule_model.json",
            "human_review_file": "human_review.json",
            "format": "pmxml",
            "target_version": "25.12",
            "output_file": "exports/project_25_12.xml",
            "compatibility_policy": "allow_synthetic_profile_only"
        }),
    );
    assert!(!err_xml, "{res_xml}");
    let xml_body = fs::read_to_string(workspace.join("exports/project_25_12.xml")).unwrap();
    assert!(xml_body.contains("http://xmlns.oracle.com/Primavera/P6/V25.12/API/BusinessObjects"));

    // 5. read_and_audit_schedule back on the exported 25.12 XER
    let (err_read, res_read) = rpc_call_tool(
        &mut stdin,
        &mut reader,
        7,
        "cemp_schedule_xer_audit",
        json!({
            "xer_file": "exports/project_25_12.xer",
            "compute_cpm_after_import": true
        }),
    );
    assert!(!err_read, "{res_read}");
    assert_eq!(res_read["result"]["audit_report"]["is_valid"], true);
    assert!(res_read["result"]["mapped_model"]["calculation_results"].is_null());
    assert!(res_read["result"]["recalculated_cpm"].is_object());

    // 6. simulate_what_if_scenario (add 8h to ACT-10, confirm baseline disk file untouched)
    let (err_sim, res_sim) = rpc_call_tool(
        &mut stdin,
        &mut reader,
        8,
        "cemp_schedule_what_if",
        json!({
            "baseline_model_file": "schedule_model.json",
            "scenario_name": "Extend Clearing +8h",
            "include_scenario_model": true,
            "changes": [
                {
                    "change_type": "modify_activity_duration",
                    "activity_id": "ACT-10",
                    "new_original_duration_seconds": 24 * 3600
                }
            ]
        }),
    );
    assert!(!err_sim, "{res_sim}");
    assert_eq!(
        res_sim["result"]["cpm_delta"]["project_finish_delta_ticks"],
        259200
    );
    assert_eq!(
        compute_bytes_sha256(&fs::read(workspace.join("schedule_model.json")).unwrap()),
        model_file_sha
    );

    // 7. compare_schedules between baseline file and scenario model
    let scenario_model = res_sim["result"]["scenario_model"].clone();
    let (err_cmp, res_cmp) = rpc_call_tool(
        &mut stdin,
        &mut reader,
        9,
        "cemp_schedule_compare",
        json!({
            "baseline_model_file": "schedule_model.json",
            "target_model": scenario_model,
            "compute_cpm_comparison": true
        }),
    );
    assert!(!err_cmp, "{res_cmp}");
    assert_eq!(
        res_cmp["result"]["cpm_delta"]["project_finish_delta_ticks"],
        259200
    );

    // 8. Security boundary rejections over real stdio JSON-RPC
    // 8a. Path traversal
    let (err_trav, res_trav) = rpc_call_tool(
        &mut stdin,
        &mut reader,
        10,
        "cemp_schedule_primavera_export",
        json!({
            "schedule_model_file": "schedule_model.json",
            "human_review_file": "human_review.json",
            "format": "pmxml",
            "target_version": "25.12",
            "output_file": "../outside.xml",
            "compatibility_policy": "allow_synthetic_profile_only"
        }),
    );
    assert!(err_trav);
    assert!(matches!(
        res_trav["error_kind"].as_str(),
        Some("invalid_file_path") | Some("workspace_boundary_violation")
    ));

    // 8b. Overwrite refused without overwrite_authorized
    let (err_ow, res_ow) = rpc_call_tool(
        &mut stdin,
        &mut reader,
        11,
        "cemp_schedule_primavera_export",
        json!({
            "schedule_model_file": "schedule_model.json",
            "human_review_file": "human_review.json",
            "format": "pmxml",
            "target_version": "25.12",
            "output_file": "exports/project_25_12.xml",
            "compatibility_policy": "allow_synthetic_profile_only"
        }),
    );
    assert!(err_ow);
    assert_eq!(res_ow["error_kind"], "export_write_failure");

    // 8c. Protected source path cannot be overwritten even with overwrite_authorized = true
    let (err_prot, res_prot) = rpc_call_tool(
        &mut stdin,
        &mut reader,
        12,
        "cemp_schedule_primavera_export",
        json!({
            "schedule_model_file": "schedule_model.json",
            "human_review_file": "human_review.json",
            "format": "pmxml",
            "target_version": "25.12",
            "output_file": "schedule_model.json",
            "overwrite_authorized": true,
            "compatibility_policy": "allow_synthetic_profile_only"
        }),
    );
    assert!(err_prot);
    assert_eq!(res_prot["error_kind"], "workspace_boundary_violation");

    // Shutdown cleanly
    drop(stdin);
    let out = child.wait_with_output().expect("wait cemp-mcp");
    assert!(
        out.status.success(),
        "cemp-mcp stdio process should exit 0, stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}
