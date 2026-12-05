//! PR-14 Agent Session Acceptance Tests.
//!
//! Exercises realistic AI-agent MCP sessions over BOTH stdio (`cemp-mcp --profiles core`)
//! and Streamable HTTP (`BoundHttpServer` starting from `BTreeSet::from([McpProfile::Core])`):
//! - core -> profile activation -> capability discovery -> preview -> approval -> apply -> readback
//! - AutoCAD / DXF, SAP2000 / Structural, Excel, and Primavera host families
//! - Connected cross-application journey (`DXF/DWG -> Structural/SDB -> Excel -> Primavera P6`)
//! - Deliberately blocked request per host returning an actionable error without corrupting artifacts.

use cemp_adapter_api::McpProfile;
use cemp_dxf::{DxfDrawingUnits, DxfExportOptions, DxfPolylineEncoding, DxfWriter};
use cemp_mcp::http_transport::{generate_http_token, BoundHttpServer, HttpTransportConfig};
use cemp_mcp::workflows::m11::{M11ElementRole, M11ElementSpec, M11StorySpec};
use cemp_project::security::{set_test_approval_signing_key, write_file_atomically};
use cemp_project::{ArtifactManifest, Project, UnitSystemPreset};
use cemp_schedule::{
    Activity, ActivityId, ActivityStatus, ActivityType, Calendar, CalendarId, CalendarType,
    CostAccount, CostAccountId, CostAmount, CurrencyCode, ExactDecimal, Money, PercentComplete,
    PercentCompleteType, Project as SchedProject, ProjectId, Resource, ResourceAssignment,
    ResourceAssignmentId, ResourceId, ResourceType, ResourceUnit, ScheduleDateTime,
    ScheduleDuration, ScheduleMode, ScheduleModel, TimeOfDay, TimeZoneId, WbsElement, WbsId,
    WorkingInterval, WorkingWeek,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;
use tokio::sync::watch;

fn temp_ws(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cemp_pr14_{tag}_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).expect("create PR-14 temp workspace");
    dir
}

struct StdioMcpClient {
    child: Child,
    stdin: ChildStdin,
    rx: mpsc::Receiver<Value>,
    reader_handle: Option<std::thread::JoinHandle<()>>,
    next_id: u64,
}

impl StdioMcpClient {
    fn spawn(workspace: &Path, profiles: &str) -> Self {
        let bin = env!("CARGO_BIN_EXE_cemp-mcp");
        let mut child = Command::new(bin)
            .args([
                "--workspace",
                &workspace.to_string_lossy(),
                "--profiles",
                profiles,
            ])
            .env(
                "CEMP_APPROVAL_KEY",
                "4242424242424242424242424242424242424242424242424242424242424242",
            )
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn cemp-mcp stdio child");

        let stdin = child.stdin.take().expect("child stdin");
        let stdout = child.stdout.take().expect("child stdout");
        let (tx, rx) = mpsc::channel();
        let handle = std::thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines().map_while(Result::ok) {
                if let Ok(v) = serde_json::from_str::<Value>(&line) {
                    if v.get("id").is_some() {
                        let _ = tx.send(v);
                    }
                }
            }
        });

        let mut client = Self {
            child,
            stdin,
            rx,
            reader_handle: Some(handle),
            next_id: 1,
        };
        let init_resp = client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "pr14-stdio-agent", "version": "0.4.1" }
            }),
        );
        assert!(
            init_resp.get("result").is_some(),
            "init failed: {init_resp}"
        );
        client.notify("notifications/initialized", json!({}));
        client
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        let msg = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        });
        writeln!(self.stdin, "{msg}").unwrap();
        self.stdin.flush().unwrap();
        loop {
            let resp = self
                .rx
                .recv_timeout(Duration::from_secs(20))
                .expect("timed out waiting for MCP JSON-RPC response");
            if resp.get("id").and_then(|v| v.as_u64()) == Some(id) {
                return resp;
            }
        }
    }

    fn notify(&mut self, method: &str, params: Value) {
        let msg = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params
        });
        writeln!(self.stdin, "{msg}").unwrap();
        self.stdin.flush().unwrap();
    }

    fn call_tool(&mut self, name: &str, arguments: Value) -> (bool, Value) {
        let resp = self.request(
            "tools/call",
            json!({
                "name": name,
                "arguments": arguments
            }),
        );
        if let Some(err) = resp.get("error") {
            return (true, err.clone());
        }
        let result = &resp["result"];
        let is_err = result
            .get("isError")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let text = result["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let parsed =
            serde_json::from_str::<Value>(&text).unwrap_or_else(|_| json!({ "raw_text": text }));
        (is_err, parsed)
    }

    fn list_tools(&mut self) -> Vec<String> {
        let resp = self.request("tools/list", json!({}));
        resp["result"]["tools"]
            .as_array()
            .expect("tools array")
            .iter()
            .filter_map(|t| t["name"].as_str().map(ToString::to_string))
            .collect()
    }

    fn shutdown(mut self) {
        drop(self.stdin);
        let status = self.child.wait().expect("wait cemp-mcp child");
        assert!(status.success(), "cemp-mcp stdio exit status: {status}");
        if let Some(h) = self.reader_handle.take() {
            let _ = h.join();
        }
    }
}

fn parse_sse_first_json(body: &str) -> Value {
    for line in body.lines() {
        let trimmed = line.trim();
        if let Some(data) = trimmed.strip_prefix("data:") {
            let payload = data.trim();
            if !payload.is_empty() {
                return serde_json::from_str(payload).expect("valid SSE JSON");
            }
        }
    }
    serde_json::from_str(body).expect("valid JSON body")
}

fn seed_plan_dxf(workspace: &Path, rel_path: &str) -> String {
    let abs = workspace.join(rel_path);
    let model = cemp_geometry::GeometryModel::new();
    let mut buf = Vec::new();
    DxfWriter::write_to_writer(
        &model,
        &mut buf,
        &DxfExportOptions {
            units: DxfDrawingUnits::Meters,
            polyline_encoding: DxfPolylineEncoding::Lightweight,
        },
    )
    .unwrap();
    write_file_atomically(&abs, &buf).unwrap();
    hex::encode(Sha256::digest(&buf))
}

fn usd(raw: &str) -> CostAmount {
    CostAmount::Known(Money::new(
        ExactDecimal::parse(raw).unwrap(),
        CurrencyCode::new("USD").unwrap(),
    ))
}

fn build_controls_schedule_model(project_id: &str, revision: u64) -> ScheduleModel {
    let prj_id = ProjectId::new("PRJ-PR14").unwrap();
    let cal_id = CalendarId::new("CAL-STD").unwrap();
    let project = SchedProject {
        project_id: prj_id.clone(),
        project_code: "PR14-PC".to_string(),
        name: "PR14 Integrated Project Controls".to_string(),
        description: None,
        project_start: Some(ScheduleDateTime::utc(2026, 11, 2, 8, 0, 0).unwrap()),
        planned_project_finish: None,
        data_date: None,
        default_calendar_id: Some(cal_id.clone()),
        base_currency: CurrencyCode::new("USD").unwrap(),
        time_zone: Some(TimeZoneId::utc()),
        schedule_mode: ScheduleMode::ForwardFromStart,
        adapter_extensions: BTreeMap::new(),
    };
    let mut model = ScheduleModel::new(project);
    model.revision.cemp_project_id = Some(project_id.to_string());
    model.revision.schedule_revision = revision;

    model.calendars = vec![Calendar {
        calendar_id: cal_id.clone(),
        project_id: prj_id.clone(),
        name: "Standard 5x8 UTC".to_string(),
        calendar_type: CalendarType::Project,
        time_zone: TimeZoneId::utc(),
        default_working_week: WorkingWeek::five_day_mon_fri(vec![WorkingInterval::new(
            TimeOfDay::hm(8, 0).unwrap(),
            TimeOfDay::hm(16, 0).unwrap(),
        )]),
        holidays: Vec::new(),
        exceptions: Vec::new(),
        adapter_extensions: BTreeMap::new(),
    }];

    model.wbs = vec![WbsElement {
        wbs_id: WbsId::new("WBS-ROOT").unwrap(),
        project_id: prj_id.clone(),
        wbs_code: "1".to_string(),
        name: "Superstructure".to_string(),
        parent_wbs_id: None,
        display_order: 1,
        description: None,
        adapter_extensions: BTreeMap::new(),
    }];

    model.cost_accounts = vec![CostAccount {
        cost_account_id: CostAccountId::new("CA-CONC").unwrap(),
        project_id: prj_id.clone(),
        account_code: "03-3000".to_string(),
        name: "Structural Concrete".to_string(),
        parent_cost_account_id: None,
        description: None,
        adapter_extensions: BTreeMap::new(),
    }];

    model.resources = vec![Resource {
        resource_id: ResourceId::new("RES-CONC").unwrap(),
        project_id: prj_id.clone(),
        resource_code: "CONC-M3".to_string(),
        name: "Ready-Mix C40 Concrete".to_string(),
        description: None,
        resource_type: ResourceType::Material,
        unit_of_measure: ResourceUnit::CubicMeters,
        default_calendar_id: Some(cal_id.clone()),
        default_currency: Some(CurrencyCode::new("USD").unwrap()),
        unit_cost: usd("100.00"),
        adapter_extensions: BTreeMap::new(),
    }];

    let unknown_cost = || CostAmount::Unknown { reason: None };
    model.activities = vec![Activity {
        activity_id: ActivityId::new("ACT-COL").unwrap(),
        project_id: prj_id.clone(),
        activity_code: "A100".to_string(),
        name: "Columns Concrete Pour".to_string(),
        description: None,
        wbs_id: Some(WbsId::new("WBS-ROOT").unwrap()),
        activity_type: ActivityType::TaskDependent,
        original_duration: ScheduleDuration::from_hours(16).unwrap(),
        remaining_duration: Some(ScheduleDuration::from_hours(16).unwrap()),
        actual_duration: Some(ScheduleDuration::ZERO),
        planned_start: None,
        planned_finish: None,
        actual_start: None,
        actual_finish: None,
        percent_complete: Some(PercentComplete::ZERO),
        percent_complete_type: PercentCompleteType::Duration,
        calendar_id: Some(cal_id),
        budgeted_cost: unknown_cost(),
        actual_cost: unknown_cost(),
        remaining_cost: unknown_cost(),
        cost_account_id: Some(CostAccountId::new("CA-CONC").unwrap()),
        status: ActivityStatus::NotStarted,
        source_provenance: None,
        adapter_extensions: BTreeMap::new(),
    }];

    model.resource_assignments = vec![ResourceAssignment {
        resource_assignment_id: ResourceAssignmentId::new("ASN-1").unwrap(),
        project_id: prj_id,
        activity_id: ActivityId::new("ACT-COL").unwrap(),
        resource_id: ResourceId::new("RES-CONC").unwrap(),
        cost_account_id: Some(CostAccountId::new("CA-CONC").unwrap()),
        unit_of_measure: ResourceUnit::CubicMeters,
        planned_quantity: Some(ExactDecimal::from_i64(50)),
        actual_quantity: Some(ExactDecimal::ZERO),
        remaining_quantity: Some(ExactDecimal::from_i64(50)),
        planned_cost: usd("5000.00"),
        actual_cost: usd("0.00"),
        remaining_cost: usd("5000.00"),
        adapter_extensions: BTreeMap::new(),
    }];

    model
}

#[test]
fn pr14_stdio_session_discovery_per_host_preview_apply_readback_and_blocked_paths() {
    let ws = temp_ws("stdio");
    let _ = fs::remove_dir_all(&ws);
    fs::create_dir_all(&ws).unwrap();

    let (_, _) =
        Project::create_new_in_workspace(&ws, "PR14 Stdio Host", UnitSystemPreset::SiMKn).unwrap();
    seed_plan_dxf(&ws, "cad/plan.dxf");

    let sample_xer = "ERMHDR\t25.12\t2026-11-01\tProject\tadmin\tadmin\tdbx\tP6\tTRY\r\n\
%T\tCURRTYPE\r\n\
%F\tcurr_id\tcurr_short_name\tcurr_type\tbase_exch_rate\r\n\
%R\t1\tTRY\tTurkish Lira\t1\r\n\
%T\tPROJECT\r\n\
%F\tproj_id\tproj_short_name\tclndr_id\tcurr_id\r\n\
%R\t100\tPR14-XER\t200\t1\r\n\
%T\tCALENDAR\r\n\
%F\tclndr_id\tdefault_flag\tclndr_name\tclndr_type\tday_hr_cnt\tweek_hr_cnt\tclndr_data\r\n\
%R\t200\tY\tStd\tCA_Base\t8\t40\t(0||CalendarData()())\r\n\
%T\tPROJWBS\r\n\
%F\twbs_id\tproj_id\tparent_wbs_id\twbs_short_name\twbs_name\tseq_num\r\n\
%R\t300\t100\t\tROOT\tRoot\t1\r\n\
%T\tRSRC\r\n\
%F\trsrc_id\trsrc_short_name\trsrc_name\r\n\
%R\t801\tCREW\tMain Crew\r\n\
%T\tTASK\r\n\
%F\ttask_id\tproj_id\twbs_id\tclndr_id\ttask_code\ttask_name\ttask_type\tstatus_code\ttarget_drtn_hr_cnt\tremain_drtn_hr_cnt\tphys_complete_pct\tact_start_date\tact_end_date\tcstr_type\tcstr_date\tcstr_type2\tcstr_date2\r\n\
%R\t401\t100\t300\t200\tA10\tFoundation\tTT_Task\tTK_NotStart\t16\t16\t0\t\t\t\t\t\t\r\n\
%T\tTASKRSRC\r\n\
%F\ttaskrsrc_id\ttask_id\tproj_id\trsrc_id\tacct_id\ttarget_qty\tact_reg_qty\tremain_qty\ttarget_cost\tact_reg_cost\tremain_cost\r\n\
%R\t701\t401\t100\t801\t\t8\t0\t8\t1000\t0\t1000\r\n\
%E\r\n";
    fs::create_dir_all(ws.join("excel")).unwrap();
    fs::create_dir_all(ws.join("p6")).unwrap();
    fs::write(ws.join("p6/base.xer"), sample_xer).unwrap();

    // Start stdio agent in minimal `core` profile
    let mut agent = StdioMcpClient::spawn(&ws, "core");
    let core_tools = agent.list_tools();
    assert_eq!(core_tools.len(), 5, "core profile must expose 5 tools");

    // 1. Discover + dynamically activate AutoCAD, SAP2000, Excel, Schedule, Dask profiles
    let (err_s, search_res) = agent.call_tool(
        "cemp_capabilities_search",
        json!({
            "query": "autocad sap2000 excel primavera roundtrip",
            "enable_profiles": ["autocad", "sap2000", "excel", "schedule", "dask"]
        }),
    );
    assert!(!err_s, "capability search failed: {search_res}");
    assert_eq!(search_res["profiles_changed"], true);

    let (err_d, desc_res) = agent.call_tool(
        "cemp_capability_describe",
        json!({
            "tool_name": "cemp_schedule_roundtrip_verify",
            "include_schema": true
        }),
    );
    assert!(!err_d, "capability describe failed: {desc_res}");
    assert_eq!(
        desc_res["availability"]["execution_mode"],
        "operator_handoff"
    );

    // 2. AutoCAD / DXF: preview -> apply -> readback + deliberately blocked dynamic property
    let (err_ac_prev, ac_prev) = agent.call_tool(
        "cemp_autocad_layout_viewport_preview",
        json!({
            "dxf_fallback_path": "cad/plan.dxf",
            "operations": [
                {
                    "op": "layout_lifecycle",
                    "sub_action": "create",
                    "layout_name": "A1-Sheet",
                    "activate_after": true
                }
            ]
        }),
    );
    assert!(!err_ac_prev, "autocad preview failed: {ac_prev}");
    let ac_token = ac_prev["preview_token"]
        .as_str()
        .expect("autocad preview_token")
        .to_string();
    let ac_fp = ac_prev["drawing_fingerprint"]
        .as_str()
        .expect("autocad drawing_fingerprint")
        .to_string();

    let (err_ac_app, ac_app) = agent.call_tool(
        "cemp_autocad_layout_viewport_apply",
        json!({
            "dxf_fallback_path": "cad/plan.dxf",
            "expected_drawing_fingerprint": ac_fp,
            "preview_token": ac_token,
            "approved": true,
            "approval_reference": "PR14-AUTOCAD-APPLY",
            "operations": [
                {
                    "op": "layout_lifecycle",
                    "sub_action": "create",
                    "layout_name": "A1-Sheet",
                    "activate_after": true
                }
            ]
        }),
    );
    assert!(!err_ac_app, "autocad apply failed: {ac_app}");

    let (err_dxf_rb, dxf_rb) =
        agent.call_tool("cemp_dxf_inspect", json!({ "input_file": "cad/plan.dxf" }));
    assert!(!err_dxf_rb, "dxf readback failed: {dxf_rb}");

    // Blocked AutoCAD request: dynamic property type mismatch returns actionable error
    let (err_ac_blk, ac_blk) = agent.call_tool(
        "cemp_autocad_block_xref_preview",
        json!({
            "document_id": "doc-pr14",
            "operations": [
                {
                    "op": "set_dynamic_block_property",
                    "dynamic_property_updates": [
                        {
                            "handle": "1A",
                            "property_name": "DoorWidth",
                            "value": true,
                            "expected_unit_type": "Distance"
                        }
                    ]
                }
            ]
        }),
    );
    assert!(err_ac_blk);
    assert!(
        ac_blk
            .to_string()
            .contains("ERR_DYNAMIC_PROPERTY_TYPE_MISMATCH"),
        "expected dynamic property guard: {ac_blk}"
    );

    // 3. SAP2000: health / inspect -> model_preview -> blocked unapproved apply
    let (err_sap_h, sap_h) = agent.call_tool(
        "cemp_sap2000_health",
        json!({
            "include_com_probe": false,
            "allow_mock_host": true
        }),
    );
    if !err_sap_h {
        assert_eq!(sap_h["is_mock_data"], true);
        let (err_sap_insp, sap_insp) = agent.call_tool(
            "cemp_sap2000_model_inspect",
            json!({
                "model_file": "tower.sdb",
                "unit_preset": "kn_meter_c",
                "include_model_data": true,
                "allow_mock_host": true
            }),
        );
        assert!(!err_sap_insp, "sap2000 mock inspect failed: {sap_insp}");
        let ext_model = sap_insp["extended_model"].clone();
        let (err_sap_prev, sap_prev) = agent.call_tool(
            "cemp_sap2000_model_preview",
            json!({
                "model_file": "struct/pr14.sdb",
                "extended_model_json": ext_model,
                "allow_mock_host": true
            }),
        );
        assert!(!err_sap_prev, "sap2000 model preview failed: {sap_prev}");
        let sap_tok = sap_prev["approval_token"]
            .as_str()
            .expect("sap2000 approval_token")
            .to_string();
        let (err_sap_blk, sap_blk) = agent.call_tool(
            "cemp_sap2000_model_apply",
            json!({
                "model_file": "struct/pr14.sdb",
                "extended_model_json": ext_model.clone(),
                "allow_mock_host": true,
                "approved": false,
                "approval_token": sap_tok
            }),
        );
        assert!(
            err_sap_blk,
            "unapproved SAP2000 apply must block: {sap_blk}"
        );

        let (err_sap_app, sap_app) = agent.call_tool(
            "cemp_sap2000_model_apply",
            json!({
                "model_file": "struct/pr14.sdb",
                "extended_model_json": ext_model,
                "allow_mock_host": true,
                "approved": true,
                "approval_token": sap_tok
            }),
        );
        assert!(!err_sap_app, "sap2000 mock apply failed: {sap_app}");
    } else {
        // Worker absent or blocked -> deliberate blocked apply still returns actionable error
        let (err_sap_blk, _) = agent.call_tool(
            "cemp_sap2000_model_apply",
            json!({
                "model_file": "struct/missing.sdb",
                "allow_mock_host": false,
                "approved": false,
                "approval_token": "invalid"
            }),
        );
        assert!(err_sap_blk);
    }

    // 4. Excel: table preview -> apply -> inspect readback + deliberately blocked .xlsm authoring
    let xl_table = cemp_units::EngineeringTable {
        definition: cemp_units::TableDefinition {
            id: "quantities".into(),
            name: "Quantities".into(),
            worksheet: "Quantities".into(),
            columns: vec![cemp_units::TableColumn {
                id: "count".into(),
                name: "Count".into(),
                data_type: cemp_units::TableDataType::Integer,
                required: true,
            }],
            provenance: None,
        },
        rows: vec![cemp_units::TableRow {
            id: "C1".into(),
            cells: vec![cemp_units::TableCell {
                value: cemp_units::TableCellValue::Integer(12),
                source: None,
            }],
        }],
    };
    let (err_xl_prev, xl_prev) = agent.call_tool(
        "cemp_excel_table_preview",
        json!({
            "output_file": "excel/boq.xlsx",
            "worksheet": "Quantities",
            "table": xl_table
        }),
    );
    assert!(!err_xl_prev, "excel table preview failed: {xl_prev}");
    let xl_tok = xl_prev["preview_token"]
        .as_str()
        .expect("excel preview_token")
        .to_string();

    let (err_xl_app, xl_app) = agent.call_tool(
        "cemp_excel_table_apply",
        json!({
            "output_file": "excel/boq.xlsx",
            "worksheet": "Quantities",
            "table": xl_table,
            "preview_token": xl_tok,
            "approved": true,
            "expected_project_revision": 1
        }),
    );
    assert!(!err_xl_app, "excel table apply failed: {xl_app}");
    assert_eq!(xl_app["committed"], true);
    assert_eq!(xl_app["readback_verified"], true);

    let (err_xl_insp, xl_insp) = agent.call_tool(
        "cemp_excel_inspect",
        json!({ "input_file": "excel/boq.xlsx" }),
    );
    assert!(!err_xl_insp, "excel inspect readback failed: {xl_insp}");
    assert_eq!(xl_insp["worksheets"][0]["name"], "Quantities");

    let (err_xl_blk, xl_blk) = agent.call_tool(
        "cemp_excel_workbook_preview",
        json!({
            "output_file": "excel/forbidden.xlsm",
            "operations": [{ "op": "create_sheet", "sheet_name": "S1" }]
        }),
    );
    assert!(
        err_xl_blk,
        "xlsm workbook authoring must be blocked: {xl_blk}"
    );

    // 5. Primavera: XER patch preview -> apply -> roundtrip verify + deliberately blocked delete
    let (err_xp_prev, xp_prev) = agent.call_tool(
        "cemp_schedule_xer_patch_preview",
        json!({
            "source_xer_file": "p6/base.xer",
            "plan": {
                "selected_p6_proj_id": "100",
                "destination_rel_path": "p6/patched.xer",
                "operations": [
                    {
                        "op": "set_activity_constraint",
                        "task_code": "A10",
                        "constraint_type": "CS_SNET",
                        "constraint_date": "2026-11-05 08:00"
                    }
                ]
            }
        }),
    );
    assert!(!err_xp_prev, "xer patch preview failed: {xp_prev}");
    let xp_sha = xp_prev["result"]["original_xer_sha256"]
        .as_str()
        .unwrap()
        .to_string();
    let xp_tok = xp_prev["result"]["approval_token"]
        .as_str()
        .unwrap()
        .to_string();

    let (err_xp_app, xp_app) = agent.call_tool(
        "cemp_schedule_xer_patch_apply",
        json!({
            "source_xer_file": "p6/base.xer",
            "expected_original_xer_sha256": xp_sha,
            "approved": true,
            "approval_token": xp_tok,
            "plan": {
                "selected_p6_proj_id": "100",
                "destination_rel_path": "p6/patched.xer",
                "operations": [
                    {
                        "op": "set_activity_constraint",
                        "task_code": "A10",
                        "constraint_type": "CS_SNET",
                        "constraint_date": "2026-11-05 08:00"
                    }
                ]
            }
        }),
    );
    assert!(!err_xp_app, "xer patch apply failed: {xp_app}");
    assert_eq!(xp_app["result"]["readback_audit_valid"], true);

    let (err_rt, rt_res) = agent.call_tool(
        "cemp_schedule_roundtrip_verify",
        json!({
            "baseline_file": "p6/patched.xer",
            "reexported_file": "p6/patched.xer"
        }),
    );
    assert!(!err_rt, "roundtrip verify failed: {rt_res}");
    assert_eq!(rt_res["result"]["status"], "RoundtripVerified");

    let (err_p6_blk, p6_blk) = agent.call_tool(
        "cemp_schedule_xer_patch_preview",
        json!({
            "source_xer_file": "p6/base.xer",
            "plan": {
                "selected_p6_proj_id": "100",
                "destination_rel_path": "p6/bad_del.xer",
                "operations": [
                    {
                        "op": "delete_activity",
                        "task_code": "A10",
                        "explicit_delete_authorized": false
                    }
                ]
            }
        }),
    );
    assert!(err_p6_blk);
    assert!(
        p6_blk
            .to_string()
            .contains("XER_PATCH_IMPLICIT_DELETE_REJECTED"),
        "expected implicit delete guard: {p6_blk}"
    );

    agent.shutdown();
    let _ = fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn pr14_streamable_http_session_connected_cross_app_journey_and_project_controls() {
    let _ = set_test_approval_signing_key(Some(vec![0x4b; 32]));
    let ws = temp_ws("http");
    let _ = fs::remove_dir_all(&ws);
    fs::create_dir_all(&ws).unwrap();

    let (project, _) =
        Project::create_new_in_workspace(&ws, "PR14 Cross-App", UnitSystemPreset::SiMKn).unwrap();
    let cad_sha = seed_plan_dxf(&ws, "source_plan.dxf");

    let token = generate_http_token();
    let bound = BoundHttpServer::bind(HttpTransportConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        workspace: ws.clone(),
        initial_profiles: BTreeSet::from([McpProfile::Core]),
        auth_token: token.clone(),
        allow_non_loopback: false,
        exit_on_stdin_eof: false,
        ready_file: None,
    })
    .await
    .expect("bind streamable http server");

    let endpoint = bound.readiness.endpoint.clone();
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let server_task = tokio::spawn(async move {
        bound.serve_until(shutdown_rx).await.expect("serve http");
    });

    let client = reqwest::Client::new();
    let init_resp = client
        .post(&endpoint)
        .bearer_auth(&token)
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "pr14-http-agent", "version": "0.4.1" }
            }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(init_resp.status(), reqwest::StatusCode::OK);
    let session_id = init_resp
        .headers()
        .get("mcp-session-id")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    let _ = init_resp.text().await.unwrap();

    let _ = client
        .post(&endpoint)
        .bearer_auth(&token)
        .header("Mcp-Session-Id", &session_id)
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .json(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
        .send()
        .await
        .unwrap();

    async fn http_call(
        client: &reqwest::Client,
        endpoint: &str,
        token: &str,
        session_id: &str,
        id: u64,
        name: &str,
        arguments: Value,
    ) -> (bool, Value) {
        let resp = client
            .post(endpoint)
            .bearer_auth(token)
            .header("Mcp-Session-Id", session_id)
            .header("Accept", "application/json, text/event-stream")
            .header("Content-Type", "application/json")
            .json(&json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": "tools/call",
                "params": { "name": name, "arguments": arguments }
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), reqwest::StatusCode::OK);
        let body = parse_sse_first_json(&resp.text().await.unwrap());
        if let Some(err) = body.get("error") {
            return (true, err.clone());
        }
        let is_err = body["result"]["isError"].as_bool().unwrap_or(false);
        let txt = body["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let val = serde_json::from_str::<Value>(&txt).unwrap_or_else(|_| json!({ "raw": txt }));
        (is_err, val)
    }

    // Activate Dask + Schedule + Excel profiles dynamically over HTTP
    let (err_act, act_val) = http_call(
        &client,
        &endpoint,
        &token,
        &session_id,
        2,
        "cemp_capabilities_search",
        json!({
            "query": "m11 project controls bundle",
            "enable_profiles": ["dask", "schedule", "excel"]
        }),
    )
    .await;
    assert!(!err_act, "HTTP profile activation failed: {act_val}");
    assert_eq!(act_val["profiles_changed"], true);

    // Connected Journey Step A: M11 DXF -> Structural Model + XLSX + Primavera Schedule + Verify
    let story_a = M11StorySpec {
        story_level: 1,
        elevation_base_m: 0.0,
        elevation_top_m: 3.2,
    };
    let elem_col = M11ElementSpec {
        canonical_id: "M11-COL-1".to_string(),
        role: M11ElementRole::Column,
        story_level: 1,
        start_or_center_m: [0.0, 0.0],
        end_m: None,
        slab_boundary_m: None,
        width_m: 0.4,
        depth_or_thickness_m: 0.4,
        elevation_base_m: None,
        elevation_top_m: None,
        dxf_layer: Some("CEMP_COLUMNS".to_string()),
        dxf_handle: None,
        sap2000_object_name: Some("C_PR14_1".to_string()),
        rfem_object_id: Some(101),
        schedule_activity_id: Some("ACT-COL".to_string()),
        cost_account_id: Some("CA-CONC".to_string()),
        planned_cost_amount: Some("5000.00".to_string()),
        currency: Some("USD".to_string()),
    };
    let m11_prev_params = json!({
        "project_id": project.id,
        "expected_project_revision": project.revision,
        "source_dxf_file": "source_plan.dxf",
        "expected_source_dxf_sha256": cad_sha,
        "dxf_unit_override": "Meters",
        "stories": [story_a],
        "elements": [elem_col],
        "require_dxf_source_match": false,
        "schedule_inputs": null,
        "output_structural_model_file": "journey/structural.json",
        "output_drawing_dxf": "journey/out.dxf",
        "output_entity_map_file": "journey/map.json",
        "output_workbook_xlsx": "journey/m11_wb.xlsx",
        "output_schedule_model_file": "journey/m11_sched.json",
        "output_verification_report_file": "journey/m11_ver.json",
        "output_provenance_chain_file": "journey/m11_prov.json"
    });

    let (err_mp, mp_val) = http_call(
        &client,
        &endpoint,
        &token,
        &session_id,
        3,
        "cemp_m11_workflow_preview",
        m11_prev_params.clone(),
    )
    .await;
    assert!(!err_mp, "HTTP m11 preview failed: {mp_val}");
    let mp_tok = mp_val["approval_token"].as_str().unwrap().to_string();

    let (err_ma, ma_val) = http_call(
        &client,
        &endpoint,
        &token,
        &session_id,
        4,
        "cemp_m11_workflow_apply",
        json!({
            "plan": m11_prev_params,
            "approved": true,
            "approval_token": mp_tok,
            "approval_reference": "PR14-HTTP-M11"
        }),
    )
    .await;
    assert!(!err_ma, "HTTP m11 apply failed: {ma_val}");

    let (err_mv, mv_val) = http_call(
        &client,
        &endpoint,
        &token,
        &session_id,
        5,
        "cemp_m11_workflow_verify",
        json!({
            "project_id": project.id,
            "expected_project_revision": project.revision,
            "source_dxf_file": "source_plan.dxf",
            "structural_model_file": "journey/structural.json",
            "drawing_dxf_file": "journey/out.dxf",
            "entity_map_file": "journey/map.json",
            "workbook_xlsx_file": "journey/m11_wb.xlsx",
            "schedule_model_file": "journey/m11_sched.json",
            "provenance_chain_file": "journey/m11_prov.json",
            "strict_manifest_check": true
        }),
    )
    .await;
    assert!(!err_mv, "HTTP m11 verify failed: {mv_val}");
    assert_eq!(mv_val["all_valid"], true);

    // Connected Journey Step B: Newly wired M11 Project Controls Bundle (6-sheet XLSX + XER + PMXML)
    let model = build_controls_schedule_model(&project.id, project.revision);
    let mut sha_by_path = BTreeMap::new();
    sha_by_path.insert("source_plan.dxf".to_string(), cad_sha.clone());
    let pc_plan = json!({
        "schedule_model": model,
        "links": [
            {
                "link_id": "L-1",
                "source_element_id": "M11-COL-1",
                "source_artifact_path": "source_plan.dxf",
                "source_artifact_sha256": cad_sha,
                "source_revision": project.revision,
                "quantity": "50.0",
                "quantity_unit": "m3",
                "activity_id": "ACT-COL",
                "allocation_fraction": "1.0"
            }
        ],
        "source_context": {
            "current_project_revision": project.revision,
            "expected_artifact_sha256_by_path": sha_by_path
        },
        "rate_metadata": [
            {
                "resource_id": "RES-CONC",
                "rate_effective_date": "2026-11-01",
                "rate_basis_note": "PR14 Ready-Mix Contract Rate"
            }
        ],
        "paths": {
            "schedule_model_rel_path": "controls/schedule.json",
            "workbook_xlsx_rel_path": "controls/project_controls.xlsx",
            "export_xer_rel_path": "controls/schedule.xer",
            "export_pmxml_rel_path": "controls/schedule.xml",
            "lineage_report_rel_path": "controls/lineage.json"
        },
        "expected_cemp_project_id": project.id,
        "expected_cemp_project_revision": project.revision,
        "use_synthetic_test_template": true
    });

    let (err_pcp, pcp_val) = http_call(
        &client,
        &endpoint,
        &token,
        &session_id,
        6,
        "cemp_m11_project_controls_preview",
        pc_plan.clone(),
    )
    .await;
    assert!(!err_pcp, "project controls preview failed: {pcp_val}");
    let pc_tok = pcp_val["approval_token"].as_str().unwrap().to_string();

    let (err_pca, pca_val) = http_call(
        &client,
        &endpoint,
        &token,
        &session_id,
        7,
        "cemp_m11_project_controls_apply",
        json!({
            "plan": pc_plan,
            "approved": true,
            "approval_token": pc_tok
        }),
    )
    .await;
    assert!(!err_pca, "project controls apply failed: {pca_val}");
    assert_eq!(pca_val["verification"]["manifest_all_valid"], true);
    assert_eq!(pca_val["verification"]["pmxml_structurally_verified"], true);
    let m = ArtifactManifest::load_from_file(&ws.join("manifest.json")).unwrap();
    assert!(m
        .artifacts
        .iter()
        .any(|a| a.path == "controls/project_controls.xlsx"));
    assert!(m
        .artifacts
        .iter()
        .any(|a| a.path == "controls/schedule.xer"));

    let _ = shutdown_tx.send(true);
    let _ = server_task.await;
    let _ = fs::remove_dir_all(&ws);
}
