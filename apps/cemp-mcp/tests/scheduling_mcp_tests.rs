//! End-to-end MCP protocol, functional, and security integration tests for M7.7
//! scheduling and Primavera P6 MCP tools (`apps/cemp-mcp`).

mod common;

use cemp_mcp::stdio_transport::{
    CempStdioTransport, MAX_MCP_JSONRPC_DEPTH, MAX_MCP_JSONRPC_LINE_BYTES,
};
use cemp_mcp::CempServer;
use cemp_schedule::{
    Activity, ActivityId, ActivityStatus, ActivityType, Calendar, CalendarId, CalendarType,
    CempRevisionBinding, CostAmount, CurrencyCode, Dependency, DependencyId, ExactDecimal,
    ExtensionMap, HumanReviewId, HumanReviewRecord, LagCalendarBasis, Money, PercentCompleteType,
    Project, ProjectId, RelationshipType, ReviewDecision, ReviewerId, ReviewerIdentity,
    ScheduleAuthorityStatus, ScheduleDateTime, ScheduleDuration, ScheduleMode, ScheduleModel,
    SignedDuration, TimeOfDay, TimeZoneId, TimestampUtc, WorkingInterval, WorkingWeek,
};
use chrono::{NaiveDate, NaiveDateTime, NaiveTime, Utc};
use rmcp::{
    model::{CallToolRequestParam, ClientInfo},
    transport::Transport,
    ClientHandler, ServiceExt,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use tokio::io::{AsyncWriteExt, BufReader};

#[derive(Debug, Clone, Default)]
struct TestClientHandler;

impl ClientHandler for TestClientHandler {
    fn get_info(&self) -> ClientInfo {
        ClientInfo::default()
    }
}

struct McpHarness {
    workspace: PathBuf,
    client: rmcp::service::RunningService<rmcp::RoleClient, TestClientHandler>,
    server_task: tokio::task::JoinHandle<Result<(), Box<dyn std::error::Error + Send + Sync>>>,
    temp_dir: tempfile::TempDir,
}

impl McpHarness {
    async fn start() -> Self {
        let temp_dir = tempfile::tempdir().expect("tempdir");
        let workspace = temp_dir.path().to_path_buf();
        let (server_transport, client_transport) = tokio::io::duplex(256 * 1024);
        let server = CempServer::new(workspace.clone());
        let server_task = tokio::spawn(async move {
            let svc = server.serve(server_transport).await?;
            svc.waiting().await?;
            Ok(())
        });
        let client = TestClientHandler
            .serve(client_transport)
            .await
            .expect("client handshake");
        Self {
            workspace,
            client,
            server_task,
            temp_dir,
        }
    }

    async fn call_json(&self, tool_name: &str, args: Value) -> (bool, Value) {
        let map = args.as_object().cloned();
        let res = self
            .client
            .call_tool(CallToolRequestParam {
                name: tool_name.to_string().into(),
                arguments: map,
            })
            .await
            .expect("MCP call_tool should succeed at transport layer");
        let is_err = res.is_error.unwrap_or(false);
        let text = res
            .content
            .first()
            .and_then(|c| c.as_text())
            .map(|t| t.text.clone())
            .expect("text content");
        let val: Value = serde_json::from_str(&text).unwrap_or_else(|e| {
            panic!("Expected JSON text response for {tool_name}, got '{text}': {e}")
        });
        (is_err, val)
    }

    async fn shutdown(self) {
        let _ = self.client.cancel().await;
        let _ = self.server_task.await;
        drop(self.temp_dir);
    }
}

fn dt_utc(y: i32, m: u32, d: u32, hh: u32, mm: u32) -> ScheduleDateTime {
    let nd = NaiveDate::from_ymd_opt(y, m, d).unwrap();
    let nt = NaiveTime::from_hms_opt(hh, mm, 0).unwrap();
    ScheduleDateTime::LocalDateTime {
        date_time: cemp_schedule::LocalCalendarDateTime(NaiveDateTime::new(nd, nt)),
        time_zone: Some(TimeZoneId::utc()),
    }
}

fn build_sample_schedule(include_unknown_cost: bool) -> ScheduleModel {
    let proj_id = ProjectId::new("PROJ-M77").unwrap();
    let cal_id = CalendarId::new("CAL-5D").unwrap();
    let work_interval =
        WorkingInterval::new(TimeOfDay::hm(8, 0).unwrap(), TimeOfDay::hm(16, 0).unwrap());
    let cal = Calendar {
        calendar_id: cal_id.clone(),
        project_id: proj_id.clone(),
        name: "Standard 5-Day 8h".to_string(),
        calendar_type: CalendarType::Project,
        time_zone: TimeZoneId::utc(),
        default_working_week: WorkingWeek::five_day_mon_fri(vec![work_interval]),
        holidays: Vec::new(),
        exceptions: Vec::new(),
        adapter_extensions: ExtensionMap::new(),
    };
    let project = Project {
        project_id: proj_id.clone(),
        project_code: "P-M77".to_string(),
        name: "Bridge Substructure".to_string(),
        description: None,
        project_start: Some(dt_utc(2026, 1, 5, 8, 0)),
        planned_project_finish: None,
        data_date: None,
        default_calendar_id: Some(cal_id.clone()),
        base_currency: CurrencyCode::new("USD").unwrap(),
        time_zone: Some(TimeZoneId::utc()),
        schedule_mode: ScheduleMode::ForwardFromStart,
        adapter_extensions: ExtensionMap::new(),
    };

    let usd = CurrencyCode::new("USD").unwrap();
    let act_a = Activity {
        activity_id: ActivityId::new("ACT-A").unwrap(),
        project_id: proj_id.clone(),
        activity_code: "A100".to_string(),
        name: "Excavation".to_string(),
        description: None,
        wbs_id: None,
        activity_type: ActivityType::TaskDependent,
        original_duration: ScheduleDuration::from_seconds(2 * 8 * 3600).unwrap(),
        remaining_duration: None,
        actual_duration: None,
        planned_start: None,
        planned_finish: None,
        actual_start: None,
        actual_finish: None,
        percent_complete: None,
        percent_complete_type: PercentCompleteType::Duration,
        calendar_id: None,
        budgeted_cost: CostAmount::known(Money::new(ExactDecimal::from_i64(1000), usd.clone())),
        actual_cost: CostAmount::known_zero(usd.clone()),
        remaining_cost: CostAmount::known(Money::new(ExactDecimal::from_i64(1000), usd.clone())),
        cost_account_id: None,
        status: ActivityStatus::NotStarted,
        source_provenance: None,
        adapter_extensions: ExtensionMap::new(),
    };
    let act_b = Activity {
        activity_id: ActivityId::new("ACT-B").unwrap(),
        project_id: proj_id.clone(),
        activity_code: "A200".to_string(),
        name: "Footings".to_string(),
        description: None,
        wbs_id: None,
        activity_type: ActivityType::TaskDependent,
        original_duration: ScheduleDuration::from_seconds(3 * 8 * 3600).unwrap(),
        remaining_duration: None,
        actual_duration: None,
        planned_start: None,
        planned_finish: None,
        actual_start: None,
        actual_finish: None,
        percent_complete: None,
        percent_complete_type: PercentCompleteType::Duration,
        calendar_id: None,
        budgeted_cost: if include_unknown_cost {
            CostAmount::unknown_with_reason("Pending tender quote")
        } else {
            CostAmount::known_zero(usd.clone())
        },
        actual_cost: CostAmount::known_zero(usd.clone()),
        remaining_cost: if include_unknown_cost {
            CostAmount::unknown_with_reason("Pending tender quote")
        } else {
            CostAmount::known_zero(usd.clone())
        },
        cost_account_id: None,
        status: ActivityStatus::NotStarted,
        source_provenance: None,
        adapter_extensions: ExtensionMap::new(),
    };
    let act_c = Activity {
        activity_id: ActivityId::new("ACT-C").unwrap(),
        project_id: proj_id.clone(),
        activity_code: "A300".to_string(),
        name: "Side Drainage".to_string(),
        description: None,
        wbs_id: None,
        activity_type: ActivityType::TaskDependent,
        original_duration: ScheduleDuration::from_seconds(8 * 3600).unwrap(),
        remaining_duration: None,
        actual_duration: None,
        planned_start: None,
        planned_finish: None,
        actual_start: None,
        actual_finish: None,
        percent_complete: None,
        percent_complete_type: PercentCompleteType::Duration,
        calendar_id: None,
        budgeted_cost: CostAmount::known(Money::new(ExactDecimal::from_i64(500), usd.clone())),
        actual_cost: CostAmount::known_zero(usd.clone()),
        remaining_cost: CostAmount::known(Money::new(ExactDecimal::from_i64(500), usd)),
        cost_account_id: None,
        status: ActivityStatus::NotStarted,
        source_provenance: None,
        adapter_extensions: ExtensionMap::new(),
    };

    let dep_ab = Dependency {
        dependency_id: DependencyId::new("DEP-AB").unwrap(),
        project_id: proj_id.clone(),
        predecessor_activity_id: ActivityId::new("ACT-A").unwrap(),
        successor_activity_id: ActivityId::new("ACT-B").unwrap(),
        relationship_type: RelationshipType::Fs,
        lag: SignedDuration::ZERO,
        lag_calendar_basis: LagCalendarBasis::PredecessorCalendar,
        adapter_extensions: ExtensionMap::new(),
    };
    let dep_ac = Dependency {
        dependency_id: DependencyId::new("DEP-AC").unwrap(),
        project_id: proj_id,
        predecessor_activity_id: ActivityId::new("ACT-A").unwrap(),
        successor_activity_id: ActivityId::new("ACT-C").unwrap(),
        relationship_type: RelationshipType::Fs,
        lag: SignedDuration::ZERO,
        lag_calendar_basis: LagCalendarBasis::PredecessorCalendar,
        adapter_extensions: ExtensionMap::new(),
    };

    let mut model = ScheduleModel::new(project);
    model.calendars.push(cal);
    model.activities = vec![act_a, act_b, act_c];
    model.dependencies = vec![dep_ab, dep_ac];
    model.revision = CempRevisionBinding {
        cemp_project_id: Some("CEMP-1001".to_string()),
        cemp_project_revision: Some(1),
        schedule_revision: 1,
        model_sha256: None,
        source_artifacts: Vec::new(),
        export_artifacts: Vec::new(),
    };
    model
}

fn build_matching_review(model: &ScheduleModel) -> HumanReviewRecord {
    let sha = model.canonical_sha256().unwrap();
    HumanReviewRecord {
        schema_version: cemp_schedule::HUMAN_REVIEW_SCHEMA_VERSION.to_string(),
        review_id: HumanReviewId::new("REV-001").unwrap(),
        reviewer: ReviewerIdentity {
            reviewer_id: ReviewerId::new("USER-ENG1").unwrap(),
            display_name: "Lead Planner".to_string(),
            role: Some("Senior Planner".to_string()),
        },
        decision: ReviewDecision::Approved,
        reviewed_at: TimestampUtc(Utc::now()),
        decision_rationale: Some("Verified manual schedule parameters".to_string()),
        review_policy_version: cemp_schedule::CURRENT_REVIEW_POLICY_VERSION.to_string(),
        bound_source_document_hashes: BTreeMap::new(),
        bound_extraction_batch_sha256: "a".repeat(64),
        bound_reviewed_model_sha256: sha,
        bound_project_id: model.project.project_id.clone(),
        bound_schedule_revision: model.revision.schedule_revision,
        field_decisions: Vec::new(),
    }
}

fn minimal_single_project_xer() -> String {
    let cal_data = "(0||CalendarData()(0||DaysOfWeek()(0||2()(0||0(s|08:00|f|16:00)()))(0||3()(0||0(s|08:00|f|16:00)()))(0||4()(0||0(s|08:00|f|16:00)()))(0||5()(0||0(s|08:00|f|16:00)()))(0||6()(0||0(s|08:00|f|16:00)()))))";
    [
        "ERMHDR\t22.12\t2026-01-05\tProject\tCEMP\tCEMP\tUSD".to_string(),
        "%T\tCURRTYPE".to_string(),
        "%F\tcurr_id\tcurr_short_name\tcurr_symbol\tbase_exch_rate\tdecimal_digit_cnt".to_string(),
        "%R\t1\tUSD\t$\t1\t2".to_string(),
        "%T\tCALENDAR".to_string(),
        "%F\tclndr_id\tclndr_name\tdefault_flag\tproj_id\tclndr_type\tclndr_data".to_string(),
        format!("%R\t10\tStd5Day\tY\t1\tCA_Base\t{cal_data}"),
        "%T\tPROJECT".to_string(),
        "%F\tproj_id\tproj_short_name\tplan_start_date\tclndr_id\tlast_recalc_date".to_string(),
        "%R\t1\tP-XER-1\t2026-01-05 08:00\t10\t2026-01-05 08:00".to_string(),
        "%T\tPROJWBS".to_string(),
        "%F\twbs_id\tproj_id\tparent_wbs_id\twbs_short_name\twbs_name\tseq_num\tproj_node_flag".to_string(),
        "%R\t100\t1\t\tROOT\tRoot WBS\t1\tY".to_string(),
        "%T\tTASK".to_string(),
        "%F\ttask_id\tproj_id\twbs_id\tclndr_id\ttask_code\ttask_name\ttask_type\tstatus_code\ttarget_drtn_hr_cnt\tremain_drtn_hr_cnt\tearly_start_date\tearly_end_date\tlate_start_date\tlate_end_date\ttotal_float_hr_cnt".to_string(),
        "%R\t1001\t1\t100\t10\tA10\tPiling\tTT_Task\tTK_NotStart\t16\t16\t2026-01-05 08:00\t2026-01-06 16:00\t2026-01-05 08:00\t2026-01-06 16:00\t0".to_string(),
        "%R\t1002\t1\t100\t10\tA20\tPile Cap\tTT_Task\tTK_NotStart\t8\t8\t2026-01-07 08:00\t2026-01-07 16:00\t2026-01-07 08:00\t2026-01-07 16:00\t0".to_string(),
        "%T\tTASKPRED".to_string(),
        "%F\ttask_pred_id\ttask_id\tpred_task_id\tproj_id\tpred_proj_id\tpred_type\tlag_hr_cnt".to_string(),
        "%R\t5001\t1002\t1001\t1\t1\tPR_FS\t0".to_string(),
        "%E".to_string(),
    ]
    .join("\n")
}

fn minimal_multi_project_xer() -> String {
    let cal_data = "(0||CalendarData()(0||DaysOfWeek()(0||2()(0||0(s|08:00|f|16:00)()))(0||3()(0||0(s|08:00|f|16:00)()))(0||4()(0||0(s|08:00|f|16:00)()))(0||5()(0||0(s|08:00|f|16:00)()))(0||6()(0||0(s|08:00|f|16:00)()))))";
    [
        "ERMHDR\t22.12\t2026-01-05\tProject\tCEMP\tCEMP\tUSD".to_string(),
        "%T\tCURRTYPE".to_string(),
        "%F\tcurr_id\tcurr_short_name\tcurr_symbol\tbase_exch_rate\tdecimal_digit_cnt".to_string(),
        "%R\t1\tUSD\t$\t1\t2".to_string(),
        "%T\tCALENDAR".to_string(),
        "%F\tclndr_id\tclndr_name\tdefault_flag\tproj_id\tclndr_type\tclndr_data".to_string(),
        format!("%R\t10\tStd5Day\tY\t1\tCA_Base\t{cal_data}"),
        format!("%R\t20\tStd5Day2\tY\t2\tCA_Base\t{cal_data}"),
        "%T\tPROJECT".to_string(),
        "%F\tproj_id\tproj_short_name\tplan_start_date\tclndr_id".to_string(),
        "%R\t1\tPROJ-ONE\t2026-01-05 08:00\t10".to_string(),
        "%R\t2\tPROJ-TWO\t2026-02-02 08:00\t20".to_string(),
        "%T\tPROJWBS".to_string(),
        "%F\twbs_id\tproj_id\tparent_wbs_id\twbs_short_name\twbs_name\tseq_num\tproj_node_flag".to_string(),
        "%R\t100\t1\t\tW1\tWBS 1\t1\tY".to_string(),
        "%R\t200\t2\t\tW2\tWBS 2\t1\tY".to_string(),
        "%T\tTASK".to_string(),
        "%F\ttask_id\tproj_id\twbs_id\tclndr_id\ttask_code\ttask_name\ttask_type\tstatus_code\ttarget_drtn_hr_cnt\tremain_drtn_hr_cnt".to_string(),
        "%R\t1001\t1\t100\t10\tP1-A1\tProj1 Act1\tTT_Task\tTK_NotStart\t8\t8".to_string(),
        "%R\t2001\t2\t200\t20\tP2-A1\tProj2 Act1\tTT_Task\tTK_NotStart\t16\t16".to_string(),
        "%E".to_string(),
    ]
    .join("\n")
}

#[tokio::test]
async fn m77_01_discovery_schema_and_existing_tools_preserved() {
    let h = McpHarness::start().await;
    let list = h.client.list_tools(None).await.expect("list_tools");
    let expected_new = [
        "cemp_schedule_build",
        "cemp_schedule_validate",
        "cemp_schedule_primavera_export",
        "cemp_schedule_xer_audit",
        "cemp_schedule_what_if",
        "cemp_schedule_compare",
    ];
    for name in expected_new {
        let tool = list
            .tools
            .iter()
            .find(|t| t.name == name)
            .unwrap_or_else(|| panic!("Missing M7.7 tool '{name}' in tools/list"));
        assert!(!tool.description.as_deref().unwrap_or("").trim().is_empty());
        assert!(tool.input_schema.get("properties").is_some());
    }
    let names: Vec<&str> = list.tools.iter().map(|t| t.name.as_ref()).collect();
    assert!(names.contains(&"cemp_system_info"));
    assert!(names.contains(&"cemp_project_init"));
    assert!(names.contains(&"cemp_structural_verify"));
    assert!(names.contains(&"cemp_dxf_quantity_preview"));

    // Existing non-scheduling tool continues working cleanly.
    let sys_res = h
        .client
        .call_tool(CallToolRequestParam {
            name: "cemp_system_info".into(),
            arguments: None,
        })
        .await
        .expect("cemp_system_info");
    assert_eq!(sys_res.is_error, Some(false));
    h.shutdown().await;
}

#[tokio::test]
async fn m77_02_malformed_parameters_and_stdio_frame_limits() {
    let h = McpHarness::start().await;
    // Unknown field rejected by deny_unknown_fields at MCP protocol layer cleanly.
    let err = h
        .client
        .call_tool(CallToolRequestParam {
            name: "cemp_schedule_validate".into(),
            arguments: Some(
                json!({ "unknown_rogue_field": 42 })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        })
        .await;
    assert!(err.is_err());

    // Wrong JSON type for limits triggers clean deserialization failure without panic.
    let err2 = h
        .client
        .call_tool(CallToolRequestParam {
            name: "cemp_schedule_build".into(),
            arguments: Some(
                json!({ "compute_cpm": "not_a_bool" })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        })
        .await;
    assert!(err2.is_err());
    h.shutdown().await;

    // Stdio transport frame byte limit test.
    let (mut writer, reader) = tokio::io::duplex(64 * 1024);
    let (out_writer, mut out_reader) = tokio::io::duplex(8192);
    let oversized_line = "x".repeat(MAX_MCP_JSONRPC_LINE_BYTES + 8) + "\n";
    tokio::spawn(async move {
        let _ = writer.write_all(oversized_line.as_bytes()).await;
    });
    let mut transport = CempStdioTransport::new(BufReader::new(reader), out_writer);
    assert!(transport.receive().await.is_none());
    let mut err_buf = vec![0u8; 4096];
    let n = tokio::io::AsyncReadExt::read(&mut out_reader, &mut err_buf)
        .await
        .unwrap();
    let err_line = std::str::from_utf8(&err_buf[..n]).unwrap();
    assert!(
        err_line.contains("-32600"),
        "Expected -32600 error frame, got {err_line}"
    );

    // Stdio transport JSON nesting depth limit test (> MAX_MCP_JSONRPC_DEPTH).
    let (mut writer2, reader2) = tokio::io::duplex(64 * 1024);
    let (out_writer2, mut out_reader2) = tokio::io::duplex(8192);
    let depth = MAX_MCP_JSONRPC_DEPTH + 10;
    let deep_payload = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\",\"params\":{}{}}}\n",
        "[".repeat(depth),
        "]".repeat(depth)
    );
    tokio::spawn(async move {
        let _ = writer2.write_all(deep_payload.as_bytes()).await;
    });
    let mut transport2 = CempStdioTransport::new(BufReader::new(reader2), out_writer2);
    assert!(transport2.receive().await.is_none());
    let mut err_buf2 = vec![0u8; 4096];
    let n2 = tokio::io::AsyncReadExt::read(&mut out_reader2, &mut err_buf2)
        .await
        .unwrap();
    let err_line2 = std::str::from_utf8(&err_buf2[..n2]).unwrap();
    assert!(
        err_line2.contains("-32600"),
        "Expected -32600 depth error frame, got {err_line2}"
    );
}

#[tokio::test]
async fn m77_03_build_and_calculate_schedule_inline_file_unknown_cost_and_cycle_rejection() {
    let h = McpHarness::start().await;
    let model = build_sample_schedule(true);

    // 1. Inline model with unknown ACT-B cost preserved separately from 0 actual cost.
    let (is_err, res) = h
        .call_json(
            "cemp_schedule_build",
            json!({
                "schedule_model": model,
                "include_cash_flow": true,
                "include_activity_details": true
            }),
        )
        .await;
    assert!(!is_err, "Expected success, got {res}");
    assert_eq!(res["success"], true);
    assert_eq!(res["result"]["engineering_checked"], false);
    assert_eq!(
        res["result"]["cpm_summary"]["total_project_duration_ticks"],
        374400
    );
    assert_eq!(
        res["result"]["cpm_summary"]["critical_activity_ids"],
        json!(["ACT-A", "ACT-B"])
    );
    assert_eq!(
        res["result"]["cost_summary"]["project_totals"]["planned"]["unknown_item_count"],
        1
    );
    assert_eq!(
        res["result"]["cost_summary"]["project_totals"]["planned"]["is_complete"],
        false
    );
    assert_eq!(
        res["result"]["cost_summary"]["project_totals"]["actual"]["is_complete"],
        true
    );
    assert!(res["result"]["cost_summary"]["cash_flow"].is_object());
    // Must never write files into workspace.
    assert_eq!(fs::read_dir(&h.workspace).unwrap().count(), 0);

    // 2. Workspace-relative file input + known zero vs positive budget totals.
    let known_model = build_sample_schedule(false);
    let model_path = h.workspace.join("sched.json");
    fs::write(
        &model_path,
        serde_json::to_vec_pretty(&known_model).unwrap(),
    )
    .unwrap();
    let (is_err2, res2) = h
        .call_json(
            "cemp_schedule_build",
            json!({ "schedule_model_file": "sched.json" }),
        )
        .await;
    assert!(!is_err2, "Expected file success: {res2}");
    assert_eq!(
        res2["result"]["cost_summary"]["project_totals"]["planned"]["is_complete"],
        true
    );
    assert_eq!(
        res2["result"]["cost_summary"]["project_totals"]["planned"]["known_totals_by_currency"]
            ["USD"],
        "1500"
    );

    // 3. Cycle fails deterministically.
    let mut cyclic = build_sample_schedule(false);
    cyclic.dependencies.push(Dependency {
        dependency_id: DependencyId::new("DEP-BA-CYC").unwrap(),
        project_id: cyclic.project.project_id.clone(),
        predecessor_activity_id: ActivityId::new("ACT-B").unwrap(),
        successor_activity_id: ActivityId::new("ACT-A").unwrap(),
        relationship_type: RelationshipType::Fs,
        lag: SignedDuration::ZERO,
        lag_calendar_basis: LagCalendarBasis::PredecessorCalendar,
        adapter_extensions: ExtensionMap::new(),
    });
    let (is_err3, res3) = h
        .call_json("cemp_schedule_build", json!({ "schedule_model": cyclic }))
        .await;
    assert!(is_err3);
    assert_eq!(res3["error_kind"], "invalid_schedule");
    h.shutdown().await;
}

#[tokio::test]
async fn m77_04_validate_schedule_model_separates_authority_layers() {
    let h = McpHarness::start().await;
    let model = build_sample_schedule(false);

    // Structurally valid but unapproved -> must NOT claim human review, import ready, or EngineeringChecked.
    let (is_err, res) = h
        .call_json(
            "cemp_schedule_validate",
            json!({
                "schedule_model": model,
                "check_cpm_feasibility": true,
                "check_cost_feasibility": true,
                "target_primavera_version": "22.12",
                "target_primavera_format": "xer"
            }),
        )
        .await;
    assert!(!is_err, "{res}");
    assert_eq!(
        res["result"]["authority_matrix"]["structural_schema_valid"],
        true
    );
    assert_eq!(
        res["result"]["authority_matrix"]["strict_validation_passed"],
        true
    );
    assert_eq!(res["result"]["authority_matrix"]["cpm_feasible"], true);
    assert_eq!(res["result"]["authority_matrix"]["cost_feasible"], true);
    assert_eq!(
        res["result"]["authority_matrix"]["human_review_approved"],
        false
    );
    assert_eq!(res["result"]["authority_matrix"]["export_eligible"], false);
    assert_eq!(
        res["result"]["authority_matrix"]["primavera_import_ready"],
        false
    );
    assert_eq!(
        res["result"]["authority_matrix"]["engineering_checked"],
        false
    );

    // Unsupported Primavera version fails explicitly.
    let (is_err2, res2) = h
        .call_json(
            "cemp_schedule_validate",
            json!({
                "schedule_model": model,
                "target_primavera_version": "18.8"
            }),
        )
        .await;
    assert!(is_err2);
    assert_eq!(res2["error_kind"], "unsupported_operation");
    h.shutdown().await;
}

fn build_p6_exportable_schedule() -> ScheduleModel {
    let mut model = build_sample_schedule(false);
    for act in &mut model.activities {
        act.budgeted_cost = CostAmount::unknown();
        act.actual_cost = CostAmount::unknown();
        act.remaining_cost = CostAmount::unknown();
    }
    model.authority_status = ScheduleAuthorityStatus::HumanReviewed;
    model
}

#[tokio::test]
async fn m77_05_export_primavera_file_gates_formats_and_workspace_security() {
    let h = McpHarness::start().await;
    let model = build_p6_exportable_schedule();
    fs::write(
        h.workspace.join("model.json"),
        serde_json::to_vec_pretty(&model).unwrap(),
    )
    .unwrap();

    // 1. Refused without HumanReviewRecord.
    let (is_err, res) = h
        .call_json(
            "cemp_schedule_primavera_export",
            json!({
                "schedule_model_file": "model.json",
                "format": "xer",
                "target_version": "22.12",
                "output_file": "out/unapproved.xer",
                "compatibility_policy": "allow_synthetic_profile_only",
                "template": { "use_synthetic_test_template": true }
            }),
        )
        .await;
    assert!(is_err);
    assert_eq!(res["error_kind"], "human_review_required");
    assert!(!h.workspace.join("out/unapproved.xer").exists());

    // 2. Refused with stale/mismatched HumanReviewRecord hash.
    let mut stale_review = build_matching_review(&model);
    stale_review.bound_reviewed_model_sha256 = "0".repeat(64);
    let (is_err_stale, res_stale) = h
        .call_json(
            "cemp_schedule_primavera_export",
            json!({
                "schedule_model_file": "model.json",
                "human_review": stale_review,
                "format": "xer",
                "target_version": "22.12",
                "output_file": "out/stale.xer",
                "compatibility_policy": "allow_synthetic_profile_only",
                "template": { "use_synthetic_test_template": true }
            }),
        )
        .await;
    assert!(is_err_stale);
    assert_eq!(res_stale["error_kind"], "stale_approval");

    // 3. Valid XER export with synthetic profile never claims ImportReady.
    let valid_review = build_matching_review(&model);
    fs::write(
        h.workspace.join("review.json"),
        serde_json::to_vec_pretty(&valid_review).unwrap(),
    )
    .unwrap();
    let (is_err_xer, res_xer) = h
        .call_json(
            "cemp_schedule_primavera_export",
            json!({
                "schedule_model_file": "model.json",
                "human_review_file": "review.json",
                "format": "xer",
                "target_version": "22.12",
                "output_file": "exports/project.xer",
                "compatibility_policy": "allow_synthetic_profile_only",
                "template": { "use_synthetic_test_template": true }
            }),
        )
        .await;
    assert!(!is_err_xer, "{res_xer}");
    assert_eq!(
        res_xer["result"]["certification"],
        "structurally_verified_synthetic_only"
    );
    assert!(h.workspace.join("exports/project.xer").exists());

    // 4. Overwrite without authorization fails; overwrite WITH authorization succeeds.
    let (is_err_ov1, res_ov1) = h
        .call_json(
            "cemp_schedule_primavera_export",
            json!({
                "schedule_model_file": "model.json",
                "human_review": valid_review,
                "format": "xer",
                "target_version": "22.12",
                "output_file": "exports/project.xer",
                "compatibility_policy": "allow_synthetic_profile_only",
                "template": { "use_synthetic_test_template": true }
            }),
        )
        .await;
    assert!(is_err_ov1);
    assert_eq!(res_ov1["error_kind"], "export_write_failure");

    let (is_err_ov2, _) = h
        .call_json(
            "cemp_schedule_primavera_export",
            json!({
                "schedule_model_file": "model.json",
                "human_review": valid_review,
                "format": "xer",
                "target_version": "22.12",
                "output_file": "exports/project.xer",
                "overwrite_authorized": true,
                "compatibility_policy": "allow_synthetic_profile_only",
                "template": { "use_synthetic_test_template": true }
            }),
        )
        .await;
    assert!(!is_err_ov2);

    // 5. Protected source file cannot be overwritten even with overwrite_authorized = true.
    let (is_err_prot, res_prot) = h
        .call_json(
            "cemp_schedule_primavera_export",
            json!({
                "schedule_model_file": "model.json",
                "human_review": valid_review,
                "format": "xer",
                "target_version": "22.12",
                "output_file": "model.json",
                "overwrite_authorized": true,
                "compatibility_policy": "allow_synthetic_profile_only",
                "template": { "use_synthetic_test_template": true }
            }),
        )
        .await;
    assert!(is_err_prot);
    assert_eq!(res_prot["error_kind"], "workspace_boundary_violation");

    // 6. PMXML export fails closed under RequireVerifiedNativeCompatibility (no XSD), succeeds cleanly under AllowSyntheticProfileOnly and writes <APIBusinessObjects>.
    let (is_err_pmxml_block, res_pmxml_block) = h
        .call_json(
            "cemp_schedule_primavera_export",
            json!({
                "schedule_model_file": "model.json",
                "human_review": valid_review,
                "format": "pmxml",
                "target_version": "22.12",
                "output_file": "exports/blocked.xml",
                "compatibility_policy": "require_verified_native_compatibility"
            }),
        )
        .await;
    assert!(is_err_pmxml_block);
    assert_eq!(res_pmxml_block["error_kind"], "pmxml_schema_unavailable");

    let (is_err_pmxml_ok, res_pmxml_ok) = h
        .call_json(
            "cemp_schedule_primavera_export",
            json!({
                "schedule_model_file": "model.json",
                "human_review": valid_review,
                "format": "pmxml",
                "target_version": "22.12",
                "output_file": "exports/native.xml",
                "compatibility_policy": "allow_synthetic_profile_only"
            }),
        )
        .await;
    assert!(!is_err_pmxml_ok, "{res_pmxml_ok}");
    let pmxml_body = fs::read_to_string(h.workspace.join("exports/native.xml")).unwrap();
    assert!(pmxml_body.contains("APIBusinessObjects"));
    assert!(!pmxml_body.contains("schemas.microsoft.com/project"));

    // 7. Reject workspace escape paths: .., absolute, Windows drive, UNC, ADS.
    for bad_path in [
        "../outside.xer",
        "exports/../../outside.xer",
        "/tmp/outside.xer",
        "C:\\Windows\\Temp\\outside.xer",
        "\\\\server\\share\\outside.xer",
        "exports/test.xer:hiddenstream",
    ] {
        let (is_err_bad, res_bad) = h
            .call_json(
                "cemp_schedule_primavera_export",
                json!({
                    "schedule_model_file": "model.json",
                    "human_review": valid_review,
                    "format": "pmxml",
                    "target_version": "22.12",
                    "output_file": bad_path,
                    "compatibility_policy": "allow_synthetic_profile_only"
                }),
            )
            .await;
        assert!(is_err_bad, "Path '{bad_path}' should be rejected!");
        assert!(
            matches!(
                res_bad["error_kind"].as_str(),
                Some("invalid_file_path") | Some("workspace_boundary_violation")
            ),
            "Unexpected error_kind for '{bad_path}': {res_bad}"
        );
    }

    // 8. Reparse/junction/symlink escape test outside workspace.
    let outside_dir = tempfile::tempdir().unwrap();
    let link_path = h.workspace.join("escape_link");
    let link_created = create_dir_link(&link_path, outside_dir.path());
    if link_created {
        let (is_err_link, res_link) = h
            .call_json(
                "cemp_schedule_primavera_export",
                json!({
                    "schedule_model_file": "model.json",
                    "human_review": valid_review,
                    "format": "pmxml",
                    "target_version": "22.12",
                    "output_file": "escape_link/outside.xml",
                    "compatibility_policy": "allow_synthetic_profile_only"
                }),
            )
            .await;
        assert!(is_err_link, "Symlink/junction escape must fail: {res_link}");
        assert_eq!(res_link["error_kind"], "workspace_boundary_violation");
        assert!(!outside_dir.path().join("outside.xml").exists());
    }

    h.shutdown().await;
}

#[cfg(windows)]
fn create_dir_link(link: &Path, target: &Path) -> bool {
    std::process::Command::new("cmd")
        .args([
            "/C",
            "mklink",
            "/J",
            &link.to_string_lossy(),
            &target.to_string_lossy(),
        ])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[cfg(unix)]
fn create_dir_link(link: &Path, target: &Path) -> bool {
    std::os::unix::fs::symlink(target, link).is_ok()
}

#[tokio::test]
async fn m77_06_read_and_audit_schedule_isolation_multiproject_and_limits() {
    let h = McpHarness::start().await;
    fs::write(h.workspace.join("single.xer"), minimal_single_project_xer()).unwrap();
    fs::write(h.workspace.join("multi.xer"), minimal_multi_project_xer()).unwrap();

    // 1. Clean single project with compute_cpm_after_import = true keeps P6 pre-calc dates separate.
    let (is_err, res) = h
        .call_json(
            "cemp_schedule_xer_audit",
            json!({
                "xer_file": "single.xer",
                "compute_cpm_after_import": true
            }),
        )
        .await;
    assert!(!is_err, "{res}");
    assert_eq!(res["result"]["selected_p6_proj_id"], "1");
    assert!(res["result"]["mapped_model"]["calculation_results"].is_null());
    assert!(res["result"]["recalculated_cpm"].is_object());
    assert_eq!(res["provenance"]["engineering_checked"], false);
    assert!(
        !res["result"]["mapped_model"]["activities"][0]["adapter_extensions"]["primavera_p6"]
            .is_null()
    );

    // 2. Multi-project XER without selected_project_id fails cleanly.
    let (is_err_mp, res_mp) = h
        .call_json(
            "cemp_schedule_xer_audit",
            json!({ "xer_file": "multi.xer" }),
        )
        .await;
    assert!(is_err_mp);
    assert_eq!(res_mp["error_kind"], "project_selection_required");

    // 3. Multi-project XER WITH selected_project_id = "2" isolates Project 2 strictly.
    let (is_err_p2, res_p2) = h
        .call_json(
            "cemp_schedule_xer_audit",
            json!({ "xer_file": "multi.xer", "selected_project_id": "2" }),
        )
        .await;
    assert!(!is_err_p2, "{res_p2}");
    assert_eq!(res_p2["result"]["selected_p6_proj_id"], "2");
    let acts = res_p2["result"]["mapped_model"]["activities"]
        .as_array()
        .unwrap();
    assert_eq!(acts.len(), 1);
    assert_eq!(acts[0]["activity_code"], "P2-A1");

    // 4. Oversize file check via limits.max_file_bytes.
    let (is_err_big, res_big) = h
        .call_json(
            "cemp_schedule_xer_audit",
            json!({
                "xer_file": "single.xer",
                "limits": { "max_file_bytes": 32 }
            }),
        )
        .await;
    assert!(is_err_big);
    assert_eq!(res_big["error_kind"], "file_too_large");

    // 5. Workspace traversal blocked.
    let (is_err_esc, res_esc) = h
        .call_json(
            "cemp_schedule_xer_audit",
            json!({ "xer_file": "../secret.xer" }),
        )
        .await;
    assert!(is_err_esc);
    assert_eq!(res_esc["error_kind"], "workspace_boundary_violation");
    h.shutdown().await;
}

#[tokio::test]
async fn m77_07_simulate_what_if_scenario_and_compare_schedules() {
    let h = McpHarness::start().await;
    let baseline = build_sample_schedule(false);
    let baseline_bytes = serde_json::to_vec_pretty(&baseline).unwrap();
    fs::write(h.workspace.join("baseline.json"), &baseline_bytes).unwrap();
    let baseline_sha = baseline.canonical_sha256().unwrap();

    // 1. Duration extension shifts finish date cleanly without mutating baseline file.
    let (is_err, res) = h
        .call_json(
            "cemp_schedule_what_if",
            json!({
                "baseline_model_file": "baseline.json",
                "scenario_name": "Extend Footings +2d",
                "include_scenario_model": true,
                "changes": [
                    {
                        "change_type": "modify_activity_duration",
                        "activity_id": "ACT-B",
                        "new_original_duration_seconds": 5 * 8 * 3600
                    },
                    {
                        "change_type": "modify_activity_budget_cost",
                        "activity_id": "ACT-B",
                        "budgeted_cost": {
                            "status": "known",
                            "value": { "amount": "400", "currency": "USD" }
                        }
                    }
                ]
            }),
        )
        .await;
    assert!(!is_err, "{res}");
    assert_eq!(
        res["result"]["cpm_delta"]["project_finish_delta_ticks"],
        345600
    );
    assert_eq!(
        res["result"]["cost_delta"]["planned_by_currency_deltas"][0]["delta_planned"],
        "400"
    );
    assert_eq!(res["result"]["scenario_engineering_checked"], false);
    assert_eq!(
        fs::read(h.workspace.join("baseline.json")).unwrap(),
        baseline_bytes
    );
    let scenario_model: ScheduleModel =
        serde_json::from_value(res["result"]["scenario_model"].clone()).unwrap();
    assert_eq!(
        scenario_model.authority_status,
        ScheduleAuthorityStatus::Draft
    );
    assert_ne!(res["result"]["scenario_model_sha256"], baseline_sha);

    // 2. Compare baseline vs scenario deterministically.
    let (is_err_cmp, res_cmp) = h
        .call_json(
            "cemp_schedule_compare",
            json!({
                "baseline_model_file": "baseline.json",
                "target_model": scenario_model,
                "compute_cpm_comparison": true,
                "compute_cost_comparison": true
            }),
        )
        .await;
    assert!(!is_err_cmp, "{res_cmp}");
    assert_eq!(
        res_cmp["result"]["structural_diff"]["models_canonically_identical"],
        false
    );
    assert_eq!(
        res_cmp["result"]["structural_diff"]["modified_activities"][0]["activity_id"],
        "ACT-B"
    );
    assert_eq!(
        res_cmp["result"]["cpm_delta"]["project_finish_delta_ticks"],
        345600
    );
    assert_eq!(
        res_cmp["result"]["cost_delta"]["planned_by_currency_deltas"][0]["delta_planned"],
        "400"
    );

    // 3. Unknown entity ID in what-if fails cleanly.
    let (is_err_unk, res_unk) = h
        .call_json(
            "cemp_schedule_what_if",
            json!({
                "baseline_model": baseline,
                "changes": [
                    {
                        "change_type": "modify_activity_duration",
                        "activity_id": "ACT-MISSING",
                        "new_original_duration_seconds": 3600
                    }
                ]
            }),
        )
        .await;
    assert!(is_err_unk);
    assert_eq!(res_unk["error_kind"], "invalid_request");

    // 4. Dependency cycle introduced by scenario fails cleanly.
    let (is_err_cyc, res_cyc) = h
        .call_json(
            "cemp_schedule_what_if",
            json!({
                "baseline_model": baseline,
                "changes": [
                    {
                        "change_type": "add_dependency",
                        "dependency": {
                            "dependency_id": "DEP-CYC",
                            "project_id": "PROJ-M77",
                            "predecessor_activity_id": "ACT-B",
                            "successor_activity_id": "ACT-A",
                            "relationship_type": "FS",
                            "lag": 0,
                            "lag_calendar_basis": { "basis": "predecessor_calendar" }
                        }
                    }
                ]
            }),
        )
        .await;
    assert!(is_err_cyc);
    assert_eq!(res_cyc["error_kind"], "invalid_schedule");
    h.shutdown().await;
}

#[tokio::test]
async fn m77_08_security_bounds_depth_output_size_and_collection_limits() {
    let h = McpHarness::start().await;
    let model = build_sample_schedule(false);

    // 1. max_activities bound enforced cleanly.
    let (is_err_act, res_act) = h
        .call_json(
            "cemp_schedule_build",
            json!({
                "schedule_model": model,
                "limits": { "max_activities": 2 }
            }),
        )
        .await;
    assert!(is_err_act);
    assert_eq!(res_act["error_kind"], "resource_limit_exceeded");

    // 2. max_output_bytes bound enforced cleanly with bounded error envelope.
    let (is_err_out, res_out) = h
        .call_json(
            "cemp_schedule_build",
            json!({
                "schedule_model": model,
                "limits": { "max_output_bytes": 128 }
            }),
        )
        .await;
    assert!(is_err_out);
    assert_eq!(res_out["error_code"], "MCP_OUTPUT_SIZE_EXCEEDED");

    // 3. Deep JSON file rejected before full DOM parse when limits.max_json_depth exceeded.
    let deep_file = format!(
        "{{\"schema_version\":\"cemp.schedule.model.v1\",\"x\":{}{}}}",
        "[".repeat(40),
        "]".repeat(40)
    );
    fs::write(h.workspace.join("deep.json"), deep_file).unwrap();
    let (is_err_dep, res_dep) = h
        .call_json(
            "cemp_schedule_validate",
            json!({
                "schedule_model_file": "deep.json",
                "limits": { "max_json_depth": 16 }
            }),
        )
        .await;
    assert!(is_err_dep);
    assert_eq!(res_dep["error_kind"], "resource_limit_exceeded");
    h.shutdown().await;
}

#[tokio::test]
async fn h6_01_primavera_export_registers_manifest_and_rolls_back_on_error() {
    use cemp_project::manifest::{ArtifactManifest, ArtifactType};

    let h = McpHarness::start().await;
    let mut model = build_p6_exportable_schedule();
    model.revision.cemp_project_id = Some("PROJ-H6-REG".to_string());
    model.revision.cemp_project_revision = Some(1);
    let model_sha = model.canonical_sha256().unwrap();
    model.revision.model_sha256 = Some(model_sha.clone());

    let review = build_matching_review(&model);
    fs::write(
        h.workspace.join("model.json"),
        serde_json::to_vec_pretty(&model).unwrap(),
    )
    .unwrap();
    fs::write(
        h.workspace.join("review.json"),
        serde_json::to_vec_pretty(&review).unwrap(),
    )
    .unwrap();

    // 1. require_manifest_registration = true fails closed when manifest.json does not exist.
    let (is_err_no_man, res_no_man) = h
        .call_json(
            "cemp_schedule_primavera_export",
            json!({
                "schedule_model_file": "model.json",
                "human_review_file": "review.json",
                "format": "xer",
                "target_version": "25.12",
                "output_file": "exports/no_manifest.xer",
                "require_manifest_registration": true,
                "compatibility_policy": "allow_synthetic_profile_only",
                "template": { "use_synthetic_test_template": true }
            }),
        )
        .await;
    assert!(is_err_no_man);
    assert_eq!(res_no_man["error_code"], "PROJECT_MANIFEST_REQUIRED");
    assert!(!h.workspace.join("exports/no_manifest.xer").exists());

    // 2. Initialize project manifest matching model project_id & revision 1.
    let manifest = ArtifactManifest::new("PROJ-H6-REG", 1);
    manifest
        .save_atomically(&h.workspace.join("manifest.json"))
        .unwrap();

    // Export XER & PMXML and verify both register cleanly into manifest.json.
    let (is_err_xer, res_xer) = h
        .call_json(
            "cemp_schedule_primavera_export",
            json!({
                "schedule_model_file": "model.json",
                "human_review_file": "review.json",
                "format": "xer",
                "target_version": "25.12",
                "output_file": "exports/tower.xer",
                "require_manifest_registration": true,
                "compatibility_policy": "allow_synthetic_profile_only",
                "template": { "use_synthetic_test_template": true }
            }),
        )
        .await;
    assert!(!is_err_xer, "{res_xer}");
    assert_eq!(res_xer["result"]["manifest_registered"], true);
    assert_eq!(res_xer["result"]["manifest_artifact_type"], "ScheduleXer");
    assert_eq!(res_xer["result"]["registered_project_id"], "PROJ-H6-REG");
    assert_eq!(res_xer["result"]["registered_project_revision"], 1);

    let (is_err_xml, res_xml) = h
        .call_json(
            "cemp_schedule_primavera_export",
            json!({
                "schedule_model_file": "model.json",
                "human_review_file": "review.json",
                "format": "pmxml",
                "target_version": "25.12",
                "output_file": "exports/tower.xml",
                "require_manifest_registration": true,
                "compatibility_policy": "allow_synthetic_profile_only"
            }),
        )
        .await;
    assert!(!is_err_xml, "{res_xml}");
    assert_eq!(res_xml["result"]["manifest_registered"], true);
    assert_eq!(res_xml["result"]["manifest_artifact_type"], "SchedulePmxml");

    let saved_manifest =
        ArtifactManifest::load_from_file(&h.workspace.join("manifest.json")).unwrap();
    let xer_entry = saved_manifest
        .artifacts
        .iter()
        .find(|a| a.path == "exports/tower.xer")
        .expect("XER artifact registered");
    assert_eq!(xer_entry.artifact_type, ArtifactType::ScheduleXer);
    assert_eq!(xer_entry.sha256, res_xer["result"]["verified_sha256"]);

    let xml_entry = saved_manifest
        .artifacts
        .iter()
        .find(|a| a.path == "exports/tower.xml")
        .expect("PMXML artifact registered");
    assert_eq!(xml_entry.artifact_type, ArtifactType::SchedulePmxml);
    assert_eq!(xml_entry.sha256, res_xml["result"]["verified_sha256"]);

    let report = saved_manifest.verify_on_disk(&h.workspace);
    assert!(
        report.is_all_valid,
        "manifest verification must pass: {report:?}"
    );

    // 3. Revision mismatch refuses export cleanly without touching disk or manifest.
    let mut bumped = saved_manifest.clone();
    bumped.project_revision = 2;
    bumped
        .save_atomically(&h.workspace.join("manifest.json"))
        .unwrap();
    let (is_err_rev, res_rev) = h
        .call_json(
            "cemp_schedule_primavera_export",
            json!({
                "schedule_model_file": "model.json",
                "human_review_file": "review.json",
                "format": "xer",
                "target_version": "25.12",
                "output_file": "exports/stale_rev.xer",
                "compatibility_policy": "allow_synthetic_profile_only",
                "template": { "use_synthetic_test_template": true }
            }),
        )
        .await;
    assert!(is_err_rev);
    assert_eq!(res_rev["error_code"], "MANIFEST_REVISION_MISMATCH");
    assert!(!h.workspace.join("exports/stale_rev.xer").exists());

    // 4. Post-write manifest lock failure rolls back overwritten file cleanly.
    saved_manifest
        .save_atomically(&h.workspace.join("manifest.json"))
        .unwrap();
    let sentinel = b"PRE_OVERWRITE_SENTINEL";
    fs::write(h.workspace.join("exports/rollback_target.xer"), sentinel).unwrap();
    let _ = fs::remove_file(h.workspace.join(".cemp/manifest.lock"));
    fs::create_dir_all(h.workspace.join(".cemp/manifest.lock")).unwrap();
    let (is_err_rb, res_rb) = h
        .call_json(
            "cemp_schedule_primavera_export",
            json!({
                "schedule_model_file": "model.json",
                "human_review_file": "review.json",
                "format": "xer",
                "target_version": "25.12",
                "output_file": "exports/rollback_target.xer",
                "overwrite_authorized": true,
                "require_manifest_registration": true,
                "compatibility_policy": "allow_synthetic_profile_only",
                "template": { "use_synthetic_test_template": true }
            }),
        )
        .await;
    assert!(is_err_rb);
    assert_eq!(res_rb["error_code"], "MANIFEST_REGISTRATION_FAILED");
    assert_eq!(
        fs::read(h.workspace.join("exports/rollback_target.xer")).unwrap(),
        sentinel,
        "overwritten file must roll back to previous bytes on manifest failure"
    );

    h.shutdown().await;
}

fn build_minimal_schedule_pdf_bytes(lines: &[&str]) -> Vec<u8> {
    let mut stream_lines = vec![
        "BT".to_string(),
        "/F1 10 Tf".to_string(),
        "40 740 Td".to_string(),
        "14 TL".to_string(),
    ];
    for (idx, ln) in lines.iter().enumerate() {
        let escaped = ln
            .replace('\\', "\\\\")
            .replace('(', "\\(")
            .replace(')', "\\)");
        if idx == 0 {
            stream_lines.push(format!("({escaped}) Tj"));
        } else {
            stream_lines.push(format!("T* ({escaped}) Tj"));
        }
    }
    stream_lines.push("ET".to_string());
    let stream_data = stream_lines.join("\n");

    let objs = [
        "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n".to_string(),
        "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n".to_string(),
        "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>\nendobj\n".to_string(),
        format!(
            "4 0 obj\n<< /Length {} >>\nstream\n{}\nendstream\nendobj\n",
            stream_data.len(),
            stream_data
        ),
        "5 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n".to_string(),
    ];

    let mut buf = Vec::from(b"%PDF-1.4\n".as_slice());
    let mut offsets = vec![0usize];
    for obj in &objs {
        offsets.push(buf.len());
        buf.extend_from_slice(obj.as_bytes());
    }
    let xref_pos = buf.len();
    buf.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for off in &offsets[1..] {
        buf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    buf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
            objs.len() + 1,
            xref_pos
        )
        .as_bytes(),
    );
    buf
}

#[tokio::test]
async fn h6_03_pdf_extract_through_human_review_to_primavera_export() {
    use cemp_project::manifest::{ArtifactManifest, ArtifactType};
    use cemp_schedule::{
        compute_bytes_sha256, materialize_extraction_draft, ExtractionBatch, ExtractionLimits,
        HumanReviewId, HumanReviewRecord, MaterializationConfig, MaterializationStatus, ProjectId,
        ReviewDecision, ReviewerId, ReviewerIdentity, ScheduleAuthorityStatus, TimestampUtc,
        HUMAN_REVIEW_SCHEMA_VERSION,
    };
    use std::collections::BTreeMap;

    let h = McpHarness::start().await;
    ArtifactManifest::new("PROJ-H6-PDF", 1)
        .save_atomically(&h.workspace.join("manifest.json"))
        .unwrap();

    // 1. Write a clean digital PDF with schedule table + advisory CPM column
    let pdf_bytes = build_minimal_schedule_pdf_bytes(&[
        "Activity ID | Activity Name | Duration | Predecessors | WBS | Early Finish",
        "A100 | Foundation Formwork | 16h | - | WBS-1 | 2026-03-04",
        "A200 | Concrete Pour | 8h | A100FS | WBS-1 | 2026-03-05",
    ]);
    let expected_pdf_sha = compute_bytes_sha256(&pdf_bytes);
    fs::write(h.workspace.join("schedule.pdf"), &pdf_bytes).unwrap();

    // 2. Call cemp_schedule_pdf_extract -> ExtractionBatch + ScheduleModel draft (unapproved)
    let (is_err_ext, res_ext) = h
        .call_json(
            "cemp_schedule_pdf_extract",
            json!({
                "pdf_file": "schedule.pdf",
                "output_batch_file": "drafts/batch.json",
                "output_schedule_model_file": "drafts/model.json",
                "project_id": "PROJ-H6-PDF",
                "materialize_model": true
            }),
        )
        .await;
    assert!(!is_err_ext, "PDF extract failed: {res_ext}");
    assert_eq!(res_ext["result"]["verified_pdf_sha256"], expected_pdf_sha);
    assert_eq!(res_ext["result"]["activity_candidate_count"], 2);
    assert_eq!(res_ext["result"]["dependency_candidate_count"], 1);
    assert_eq!(
        res_ext["result"]["export_eligibility"]["status"],
        "blocked_missing_review"
    );
    assert_eq!(
        res_ext["result"]["export_eligibility"]["is_eligible"],
        false
    );

    // 3. Unreviewed Primavera export MUST fail closed
    let (is_err_unrev, res_unrev) = h
        .call_json(
            "cemp_schedule_primavera_export",
            json!({
                "schedule_model_file": "drafts/model.json",
                "extraction_batch_file": "drafts/batch.json",
                "format": "xer",
                "target_version": "25.12",
                "output_file": "exports/unreviewed.xer",
                "compatibility_policy": "allow_synthetic_profile_only",
                "template": { "use_synthetic_test_template": true }
            }),
        )
        .await;
    assert!(is_err_unrev);
    assert!(
        matches!(
            res_unrev["error_kind"].as_str(),
            Some("human_review_required") | Some("stale_approval")
        ),
        "unexpected error_kind for unreviewed export: {res_unrev}"
    );

    // 4. Bind a HumanReviewRecord to exact PDF SHA-256, ExtractionBatch SHA-256, and HumanReviewed model SHA-256
    let batch_raw = fs::read_to_string(h.workspace.join("drafts/batch.json")).unwrap();
    let batch = ExtractionBatch::from_json_str(&batch_raw, &ExtractionLimits::default()).unwrap();
    let project_id = ProjectId::new("PROJ-H6-PDF").unwrap();
    let mat = materialize_extraction_draft(
        &batch,
        None,
        &MaterializationConfig {
            project_id: project_id.clone(),
            revision_number: 1,
            model_version: Some("PROJ-H6-PDF".to_string()),
            limits: ExtractionLimits::default(),
        },
    );
    assert_eq!(mat.status, MaterializationStatus::MaterializedValid);
    let mut model = mat.model.unwrap();
    model.authority_status = ScheduleAuthorityStatus::HumanReviewed;
    let model_sha = model.canonical_sha256().unwrap();
    model.revision.model_sha256 = Some(model_sha.clone());
    fs::write(
        h.workspace.join("drafts/reviewed_model.json"),
        serde_json::to_vec_pretty(&model).unwrap(),
    )
    .unwrap();

    let mut doc_hashes = BTreeMap::new();
    doc_hashes.insert(
        batch.source_documents[0].source_document_id.clone(),
        expected_pdf_sha.clone(),
    );

    let rejected_review = HumanReviewRecord {
        schema_version: HUMAN_REVIEW_SCHEMA_VERSION.to_string(),
        review_id: HumanReviewId::new("rev-pdf-reject").unwrap(),
        reviewer: ReviewerIdentity {
            reviewer_id: ReviewerId::new("eng-berkay").unwrap(),
            display_name: "Berkay Engineer".to_string(),
            role: Some("Lead Planner".to_string()),
        },
        decision: ReviewDecision::Rejected,
        reviewed_at: TimestampUtc::from_ymd_hms(2026, 3, 2, 10, 0, 0).unwrap(),
        decision_rationale: Some("Rejected for test".to_string()),
        review_policy_version: cemp_schedule::CURRENT_REVIEW_POLICY_VERSION.to_string(),
        bound_source_document_hashes: doc_hashes.clone(),
        bound_extraction_batch_sha256: batch.canonical_sha256().unwrap(),
        bound_reviewed_model_sha256: model_sha.clone(),
        bound_project_id: project_id.clone(),
        bound_schedule_revision: 1,
        field_decisions: Vec::new(),
    };
    let (is_err_rej, res_rej) = h
        .call_json(
            "cemp_schedule_primavera_export",
            json!({
                "schedule_model_file": "drafts/reviewed_model.json",
                "extraction_batch_file": "drafts/batch.json",
                "human_review": rejected_review,
                "format": "xer",
                "target_version": "25.12",
                "output_file": "exports/rejected.xer",
                "compatibility_policy": "allow_synthetic_profile_only",
                "template": { "use_synthetic_test_template": true }
            }),
        )
        .await;
    assert!(is_err_rej);
    assert!(
        matches!(
            res_rej["error_kind"].as_str(),
            Some("human_review_required") | Some("stale_approval")
        ),
        "unexpected error_kind for rejected review: {res_rej}"
    );

    let approved_review = HumanReviewRecord {
        review_id: HumanReviewId::new("rev-pdf-approve").unwrap(),
        decision: ReviewDecision::Approved,
        decision_rationale: Some("Verified against PDF schedule table".to_string()),
        ..rejected_review
    };
    let (is_err_ok, res_ok) = h
        .call_json(
            "cemp_schedule_primavera_export",
            json!({
                "schedule_model_file": "drafts/reviewed_model.json",
                "extraction_batch_file": "drafts/batch.json",
                "human_review": approved_review,
                "format": "xer",
                "target_version": "25.12",
                "output_file": "exports/from_pdf.xer",
                "require_manifest_registration": true,
                "compatibility_policy": "allow_synthetic_profile_only",
                "template": { "use_synthetic_test_template": true }
            }),
        )
        .await;
    assert!(!is_err_ok, "Approved PDF-to-XER export failed: {res_ok}");
    assert_eq!(res_ok["result"]["manifest_registered"], true);

    let saved_manifest =
        ArtifactManifest::load_from_file(&h.workspace.join("manifest.json")).unwrap();
    assert!(saved_manifest
        .artifacts
        .iter()
        .any(|a| a.path == "exports/from_pdf.xer" && a.artifact_type == ArtifactType::ScheduleXer));

    // 5. Fail-closed check on empty/corrupted PDF over MCP
    fs::write(h.workspace.join("corrupt.pdf"), b"not-a-pdf").unwrap();
    let (is_err_bad_pdf, res_bad_pdf) = h
        .call_json(
            "cemp_schedule_pdf_extract",
            json!({ "pdf_file": "corrupt.pdf" }),
        )
        .await;
    assert!(is_err_bad_pdf);
    assert!(res_bad_pdf["error_message"]
        .as_str()
        .unwrap_or("")
        .contains("ERR_CORRUPTED_PDF"));

    h.shutdown().await;
}

#[tokio::test]
async fn p6_h0_preview_export_label_and_desktop_capability_status_are_truthful() {
    let h = McpHarness::start().await;
    let model = build_sample_schedule(false);
    let mut model_with_rev = model.clone();
    let sha = model_with_rev.canonical_sha256().unwrap();
    model_with_rev.revision.model_sha256 = Some(sha.clone());
    let review = HumanReviewRecord {
        schema_version: cemp_schedule::HUMAN_REVIEW_SCHEMA_VERSION.to_string(),
        review_id: HumanReviewId::new("rev-h0-preview").unwrap(),
        reviewer: ReviewerIdentity {
            reviewer_id: ReviewerId::new("eng-berkay").unwrap(),
            display_name: "Berkay Engineer".to_string(),
            role: Some("Lead Planner".to_string()),
        },
        decision: ReviewDecision::Approved,
        reviewed_at: TimestampUtc::from_ymd_hms(2026, 3, 2, 10, 0, 0).unwrap(),
        decision_rationale: Some("Preview export test".to_string()),
        review_policy_version: cemp_schedule::CURRENT_REVIEW_POLICY_VERSION.to_string(),
        bound_source_document_hashes: BTreeMap::new(),
        bound_extraction_batch_sha256: "0".repeat(64),
        bound_reviewed_model_sha256: sha,
        bound_project_id: model_with_rev.project.project_id.clone(),
        bound_schedule_revision: model_with_rev.revision.schedule_revision,
        field_decisions: Vec::new(),
    };

    // Fake metadata-only VerifiedXsdSource must be rejected in strict mode.
    let (is_err_fake_xsd, fake_xsd_res) = h
        .call_json(
            "cemp_schedule_primavera_export",
            json!({
                "schedule_model": model_with_rev,
                "human_review": review,
                "format": "pmxml",
                "target_version": "25.12",
                "output_file": "exports/fake_xsd.xml",
                "compatibility_policy": "require_verified_native_compatibility",
                "pmxml_schema_source": {
                    "kind": "verified_xsd_source",
                    "schema_version": "25.12",
                    "xsd_sha256": "deadbeef",
                    "description": "unexecuted"
                }
            }),
        )
        .await;
    assert!(
        is_err_fake_xsd,
        "Metadata-only XSD must be rejected: {fake_xsd_res}"
    );

    // Preview export must explicitly label preview_artifact_written and emit [PREVIEW_WRITE] warning.
    let (is_err_prev, prev_res) = h
        .call_json(
            "cemp_schedule_primavera_export",
            json!({
                "schedule_model": model_with_rev,
                "human_review": review,
                "format": "pmxml",
                "target_version": "25.12",
                "mode": "preview",
                "output_file": "exports/preview_diag.xml"
            }),
        )
        .await;
    assert!(
        !is_err_prev,
        "Preview PMXML export should succeed: {prev_res}"
    );
    assert_eq!(prev_res["result"]["preview_artifact_written"], true);
    assert_eq!(
        prev_res["result"]["certification"],
        "preview_diagnostic_only"
    );
    assert!(prev_res["result"]["format_note"]
        .as_str()
        .unwrap_or("")
        .starts_with("PREVIEW DIAGNOSTIC ARTIFACT"));
    let warnings = prev_res["warnings"].as_array().unwrap();
    assert!(warnings
        .iter()
        .any(|w| w.as_str().unwrap_or("").contains("[PREVIEW_WRITE]")));

    // Desktop integration report must report PARTIAL for Primavera (never FULL offline).
    let integrations =
        cemp_mcp::desktop_introspection::build_integrations_report(&h.workspace).await;
    let p6_item = integrations
        .integrations
        .iter()
        .find(|i| i.id == "primavera")
        .expect("primavera integration entry");
    assert_eq!(p6_item.capability_status, "PARTIAL");

    h.shutdown().await;
}

#[tokio::test]
async fn p6_h2_xer_inventory_and_pmxml_audit_with_local_xsd_over_mcp() {
    let h = McpHarness::start().await;

    // 1. Multi-project XER inventory_only=true succeeds without selected_project_id
    let multi_xer = "ERMHDR\t25.12\t2026-06-01\tProject\tcemp\tcemp\tdbx\tP6\tUSD\n\
%T\tCURRTYPE\n\
%F\tcurr_id\tcurr_short_name\tcurr_type\tbase_exch_rate\n\
%R\t1\tUSD\tUS Dollar\t1\n\
%T\tPROJECT\n\
%F\tproj_id\tproj_short_name\tclndr_id\tcurr_id\tplan_start_date\n\
%R\t10\tPRJ-ONE\t20\t1\t2026-06-01 08:00\n\
%R\t11\tPRJ-TWO\t20\t1\t2026-06-01 08:00\n\
%E\n";
    let (is_err_inv, inv_res) = h
        .call_json(
            "cemp_schedule_xer_audit",
            json!({
                "xer_text": multi_xer,
                "inventory_only": true
            }),
        )
        .await;
    assert!(!is_err_inv, "XER inventory_only failed: {inv_res}");
    assert_eq!(inv_res["result"]["inventory"]["selection_required"], true);
    assert_eq!(
        inv_res["result"]["inventory"]["projects"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // 2. cemp_schedule_pmxml_audit inventory, full map + CPM, and XSD-invalid detection
    let pmxml_sample = r#"<?xml version="1.0" encoding="UTF-8"?>
<APIBusinessObjects xmlns="http://xmlns.oracle.com/Primavera/P6/V25.12/API/BusinessObjects">
  <Currency><ObjectId>1</ObjectId><Id>USD</Id><Name>USD</Name><Symbol>$</Symbol></Currency>
  <Calendar>
    <ObjectId>10</ObjectId><Name>Std5d</Name><Type>Global</Type><IsDefault>true</IsDefault>
    <StandardWorkWeek>
      <StandardWorkHours><DayOfWeek>Monday</DayOfWeek><WorkTime><Start>08:00:00</Start><Finish>16:00:00</Finish></WorkTime></StandardWorkHours>
      <StandardWorkHours><DayOfWeek>Tuesday</DayOfWeek><WorkTime><Start>08:00:00</Start><Finish>16:00:00</Finish></WorkTime></StandardWorkHours>
      <StandardWorkHours><DayOfWeek>Wednesday</DayOfWeek><WorkTime><Start>08:00:00</Start><Finish>16:00:00</Finish></WorkTime></StandardWorkHours>
      <StandardWorkHours><DayOfWeek>Thursday</DayOfWeek><WorkTime><Start>08:00:00</Start><Finish>16:00:00</Finish></WorkTime></StandardWorkHours>
      <StandardWorkHours><DayOfWeek>Friday</DayOfWeek><WorkTime><Start>08:00:00</Start><Finish>16:00:00</Finish></WorkTime></StandardWorkHours>
    </StandardWorkWeek>
  </Calendar>
  <Project>
    <ObjectId>100</ObjectId><Id>H2-XML</Id><Name>PMXML MCP Audit</Name>
    <CurrencyObjectId>1</CurrencyObjectId><DefaultCalendarObjectId>10</DefaultCalendarObjectId>
    <PlannedStartDate>2026-06-01T08:00:00</PlannedStartDate>
    <WBS><ObjectId>200</ObjectId><Code>ROOT</Code><Name>Root</Name><SequenceNumber>1</SequenceNumber></WBS>
    <Activity>
      <ObjectId>300</ObjectId><WBSObjectId>200</WBSObjectId><CalendarObjectId>10</CalendarObjectId>
      <Id>A10</Id><Name>First Task</Name><Type>Task Dependent</Type><Status>Not Started</Status>
      <PercentCompleteType>Duration</PercentCompleteType><PlannedDuration>16</PlannedDuration>
    </Activity>
  </Project>
</APIBusinessObjects>"#;

    let (is_err_px, px_res) = h
        .call_json(
            "cemp_schedule_pmxml_audit",
            json!({
                "pmxml_text": pmxml_sample,
                "compute_cpm_after_import": true
            }),
        )
        .await;
    assert!(!is_err_px, "PMXML audit failed: {px_res}");
    assert_eq!(px_res["result"]["audit_report"]["is_valid"], true);
    assert!(px_res["result"]["mapped_model"]["calculation_results"].is_null());
    assert!(px_res["result"]["recalculated_cpm"].is_object());

    // Local XSD requiring missing child element flags is_valid=false
    let bad_xsd = r#"<?xml version="1.0" encoding="UTF-8"?>
<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema" targetNamespace="http://xmlns.oracle.com/Primavera/P6/V25.12/API/BusinessObjects">
  <xs:element name="APIBusinessObjects">
    <xs:complexType><xs:sequence>
      <xs:element name="Currency" minOccurs="0"/>
      <xs:element name="Calendar" minOccurs="0"/>
      <xs:element name="Project" minOccurs="1"/>
      <xs:element name="MissingRequiredNode" minOccurs="1"/>
    </xs:sequence></xs:complexType>
  </xs:element>
</xs:schema>"#;
    fs::write(h.workspace.join("strict_check.xsd"), bad_xsd).unwrap();

    let (is_err_xsd, xsd_res) = h
        .call_json(
            "cemp_schedule_pmxml_audit",
            json!({
                "pmxml_text": pmxml_sample,
                "xsd_file": "strict_check.xsd"
            }),
        )
        .await;
    assert!(
        !is_err_xsd,
        "Tool call should return structured invalid audit report: {xsd_res}"
    );
    assert_eq!(xsd_res["result"]["audit_report"]["is_valid"], false);
    assert_eq!(
        xsd_res["result"]["audit_report"]["xsd_validation"]["validated_ok"],
        false
    );

    h.shutdown().await;
}

#[tokio::test]
async fn pr13_mcp_roundtrip_verify_handoff_and_extended_xer_patch_operations() {
    common::configure_test_signing_key();
    let h = McpHarness::start().await;
    // Activate schedule profile
    let (err_act, _) = h
        .call_json(
            "cemp_capabilities_search",
            json!({
                "query": "primavera roundtrip xer patch",
                "enable_profiles": ["schedule"]
            }),
        )
        .await;
    assert!(!err_act);

    let baseline_pmxml = r#"<?xml version="1.0" encoding="UTF-8"?>
<APIBusinessObjects xmlns="http://xmlns.oracle.com/Primavera/P6/V25.12/API/BusinessObjects">
  <Currency><ObjectId>1</ObjectId><Id>USD</Id><Name>USD</Name><Symbol>$</Symbol></Currency>
  <Calendar>
    <ObjectId>10</ObjectId><Name>Std5d</Name><Type>Global</Type><IsDefault>true</IsDefault>
    <StandardWorkWeek>
      <StandardWorkHours><DayOfWeek>Monday</DayOfWeek><WorkTime><Start>08:00:00</Start><Finish>16:00:00</Finish></WorkTime></StandardWorkHours>
      <StandardWorkHours><DayOfWeek>Tuesday</DayOfWeek><WorkTime><Start>08:00:00</Start><Finish>16:00:00</Finish></WorkTime></StandardWorkHours>
      <StandardWorkHours><DayOfWeek>Wednesday</DayOfWeek><WorkTime><Start>08:00:00</Start><Finish>16:00:00</Finish></WorkTime></StandardWorkHours>
      <StandardWorkHours><DayOfWeek>Thursday</DayOfWeek><WorkTime><Start>08:00:00</Start><Finish>16:00:00</Finish></WorkTime></StandardWorkHours>
      <StandardWorkHours><DayOfWeek>Friday</DayOfWeek><WorkTime><Start>08:00:00</Start><Finish>16:00:00</Finish></WorkTime></StandardWorkHours>
    </StandardWorkWeek>
  </Calendar>
  <Project>
    <ObjectId>100</ObjectId><Id>PR13-RT</Id><Name>Roundtrip Check</Name>
    <CurrencyObjectId>1</CurrencyObjectId><DefaultCalendarObjectId>10</DefaultCalendarObjectId>
    <PlannedStartDate>2026-06-01T08:00:00</PlannedStartDate>
    <WBS><ObjectId>200</ObjectId><Code>ROOT</Code><Name>Root</Name><SequenceNumber>1</SequenceNumber></WBS>
    <Activity>
      <ObjectId>300</ObjectId><WBSObjectId>200</WBSObjectId><CalendarObjectId>10</CalendarObjectId>
      <Id>A10</Id><Name>Excavation</Name><Type>Task Dependent</Type><Status>Not Started</Status>
      <PercentCompleteType>Duration</PercentCompleteType><PlannedDuration>16</PlannedDuration><RemainingDuration>16</RemainingDuration>
    </Activity>
  </Project>
</APIBusinessObjects>"#;
    let reexported_remapped_pmxml = baseline_pmxml
        .replace("<ObjectId>200</ObjectId>", "<ObjectId>9200</ObjectId>")
        .replace(
            "<WBSObjectId>200</WBSObjectId>",
            "<WBSObjectId>9200</WBSObjectId>",
        )
        .replace("<ObjectId>300</ObjectId>", "<ObjectId>9300</ObjectId>");
    let reexported_drifted_pmxml = reexported_remapped_pmxml.replace(
        "<PlannedDuration>16</PlannedDuration>",
        "<PlannedDuration>40</PlannedDuration>",
    );

    fs::write(h.workspace.join("baseline.xml"), baseline_pmxml).unwrap();
    fs::write(
        h.workspace.join("p6_reexport.xml"),
        reexported_remapped_pmxml,
    )
    .unwrap();
    fs::write(h.workspace.join("p6_drifted.xml"), reexported_drifted_pmxml).unwrap();

    // 1. Pre-handoff readiness + operator instructions (reexported_file omitted)
    let (err_pre, pre_res) = h
        .call_json(
            "cemp_schedule_roundtrip_verify",
            json!({
                "baseline_file": "baseline.xml"
            }),
        )
        .await;
    assert!(!err_pre, "pre-handoff verify failed: {pre_res}");
    assert_eq!(pre_res["result"]["execution_mode"], "operator_handoff");
    assert_eq!(pre_res["result"]["status"], "AwaitingOperatorHandoff");
    assert_eq!(pre_res["result"]["native_scheduling_verified"], false);
    assert_eq!(
        pre_res["result"]["exchange_parity"],
        serde_json::Value::Null
    );
    assert!(!pre_res["result"]["operator_handoff_steps"]
        .as_array()
        .unwrap()
        .is_empty());

    // 2. Verified round-trip despite P6 numeric ObjectId remap
    let (err_ok, ok_res) = h
        .call_json(
            "cemp_schedule_roundtrip_verify",
            json!({
                "baseline_file": "baseline.xml",
                "reexported_file": "p6_reexport.xml"
            }),
        )
        .await;
    assert!(!err_ok, "roundtrip parity check failed: {ok_res}");
    assert_eq!(ok_res["result"]["status"], "RoundtripVerified");
    assert_eq!(ok_res["result"]["comparison"]["passed"], true);

    // 3. Drifted re-export flags RoundtripDriftDetected
    let (err_drift, drift_res) = h
        .call_json(
            "cemp_schedule_roundtrip_verify",
            json!({
                "baseline_file": "baseline.xml",
                "reexported_file": "p6_drifted.xml"
            }),
        )
        .await;
    assert!(!err_drift);
    assert_eq!(drift_res["result"]["status"], "RoundtripDriftDetected");
    assert_eq!(drift_res["result"]["comparison"]["passed"], false);

    // 4. Extended XerPatchOperation via cemp_schedule_xer_patch_preview
    let sample_xer = "ERMHDR\t25.12\t2026-11-01\tProject\tadmin\tadmin\tdbx\tP6\tTRY\r\n\
%T\tCURRTYPE\r\n\
%F\tcurr_id\tcurr_short_name\tcurr_type\tbase_exch_rate\r\n\
%R\t1\tTRY\tTurkish Lira\t1\r\n\
%T\tPROJECT\r\n\
%F\tproj_id\tproj_short_name\tclndr_id\tcurr_id\r\n\
%R\t100\tT1\t200\t1\r\n\
%T\tCALENDAR\r\n\
%F\tclndr_id\tdefault_flag\tclndr_name\tclndr_type\tday_hr_cnt\tweek_hr_cnt\tclndr_data\r\n\
%R\t200\tY\tStd\tCA_Base\t8\t40\t(0||CalendarData()())\r\n\
%T\tPROJWBS\r\n\
%F\twbs_id\tproj_id\tparent_wbs_id\twbs_short_name\twbs_name\tseq_num\r\n\
%R\t300\t100\t\tROOT\tRoot\t1\r\n\
%T\tRSRC\r\n\
%F\trsrc_id\trsrc_short_name\trsrc_name\r\n\
%R\t801\tC1\tCrew 1\r\n\
%T\tTASK\r\n\
%F\ttask_id\tproj_id\twbs_id\tclndr_id\ttask_code\ttask_name\ttask_type\tstatus_code\ttarget_drtn_hr_cnt\tremain_drtn_hr_cnt\tphys_complete_pct\tact_start_date\tact_end_date\tcstr_type\tcstr_date\tcstr_type2\tcstr_date2\r\n\
%R\t401\t100\t300\t200\tA10\tExcavation\tTT_Task\tTK_NotStart\t16\t16\t0\t\t\t\t\t\t\r\n\
%T\tTASKRSRC\r\n\
%F\ttaskrsrc_id\ttask_id\tproj_id\trsrc_id\tacct_id\ttarget_qty\tact_reg_qty\tremain_qty\ttarget_cost\tact_reg_cost\tremain_cost\r\n\
%R\t701\t401\t100\t801\t\t8\t0\t8\t500\t0\t500\r\n\
%E\r\n";
    fs::write(h.workspace.join("mcp_patch.xer"), sample_xer).unwrap();
    let (err_xp, xp_res) = h
        .call_json(
            "cemp_schedule_xer_patch_preview",
            json!({
                "source_xer_file": "mcp_patch.xer",
                "plan": {
                    "selected_p6_proj_id": "100",
                    "destination_rel_path": "out/mcp_patched.xer",
                    "operations": [
                        {
                            "op": "set_activity_constraint",
                            "task_code": "A10",
                            "constraint_type": "CS_SNET",
                            "constraint_date": "2026-11-10 08:00"
                        },
                        {
                            "op": "patch_activity_actuals",
                            "task_code": "A10",
                            "status_code": "TK_Active",
                            "actual_start_date": "2026-11-02 08:00",
                            "physical_percent_complete": "25"
                        },
                        {
                            "op": "upsert_resource_assignment",
                            "task_code": "A10",
                            "resource_id": "801",
                            "target_cost": "750"
                        }
                    ]
                }
            }),
        )
        .await;
    assert!(!err_xp, "xer patch preview failed: {xp_res}");
    assert!(xp_res["result"]["field_changes"].as_array().unwrap().len() >= 5);

    h.shutdown().await;
}
