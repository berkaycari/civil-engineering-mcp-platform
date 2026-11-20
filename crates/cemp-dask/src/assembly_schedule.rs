//! Deterministic DASK 1,139-part workshop cut-pack and bottom-up structural
//! assembly schedule generator feeding CEMP M7 CPM (`cemp-schedule`) (`H8`).

use crate::error::DaskError;
use crate::schema::{DaskModel, DaskPart};
use crate::validation::validate_dask_model;
use cemp_schedule::{
    calculate_schedule, Activity, ActivityId, ActivityStatus, ActivityType, Calendar, CalendarId,
    CalendarType, CempRevisionBinding, CostAmount, CurrencyCode, Dependency, DependencyId,
    LagCalendarBasis, PercentComplete, PercentCompleteType, Project, ProjectId, RelationshipType,
    ScheduleAuthorityStatus, ScheduleCalculationResult, ScheduleDateTime, ScheduleDuration,
    ScheduleMode, ScheduleModel, SignedDuration, TimeOfDay, TimeZoneId, WbsElement, WbsId,
    WorkingInterval, WorkingWeek, SCHEDULE_MODEL_SCHEMA_VERSION,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Configurable workshop assembly rates (exact integer minutes -> exact M7 seconds).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DaskAssemblyScheduleOptions {
    #[serde(default = "default_kitting_minutes")]
    pub kitting_duration_minutes: i64,
    #[serde(default = "default_column_minutes")]
    pub column_install_minutes: i64,
    #[serde(default = "default_beam_minutes")]
    pub beam_or_brace_install_minutes: i64,
    #[serde(default = "default_wall_minutes")]
    pub shear_wall_install_minutes: i64,
    #[serde(default = "default_gusset_minutes")]
    pub gusset_install_minutes: i64,
    #[serde(default = "default_bridge_minutes")]
    pub bridge_member_install_minutes: i64,
    #[serde(default = "default_glue_cure_minutes")]
    pub inter_story_cure_minutes: i64,
    #[serde(default = "default_project_code")]
    pub project_code: String,
}

fn default_kitting_minutes() -> i64 {
    30
}
fn default_column_minutes() -> i64 {
    6
}
fn default_beam_minutes() -> i64 {
    4
}
fn default_wall_minutes() -> i64 {
    15
}
fn default_gusset_minutes() -> i64 {
    8
}
fn default_bridge_minutes() -> i64 {
    5
}
fn default_glue_cure_minutes() -> i64 {
    20
}
fn default_project_code() -> String {
    "DASK-2026-ASM".to_string()
}

impl Default for DaskAssemblyScheduleOptions {
    fn default() -> Self {
        Self {
            kitting_duration_minutes: default_kitting_minutes(),
            column_install_minutes: default_column_minutes(),
            beam_or_brace_install_minutes: default_beam_minutes(),
            shear_wall_install_minutes: default_wall_minutes(),
            gusset_install_minutes: default_gusset_minutes(),
            bridge_member_install_minutes: default_bridge_minutes(),
            inter_story_cure_minutes: default_glue_cure_minutes(),
            project_code: default_project_code(),
        }
    }
}

/// Summary and deterministic M7 CPM output for DASK fabrication & assembly.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaskAssemblyScheduleReport {
    pub model_version: String,
    pub dask_part_count: usize,
    pub wbs_count: usize,
    pub activity_count: usize,
    pub dependency_count: usize,
    pub total_duration_seconds: i64,
    pub total_duration_hours: f64,
    pub critical_path_activity_ids: Vec<String>,
    pub critical_path_count: usize,
    pub role_activity_counts: BTreeMap<String, usize>,
    pub schedule_model: ScheduleModel,
    pub calculation_result: ScheduleCalculationResult,
}

fn sanitize_id_token(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn part_duration_minutes(part: &DaskPart, opts: &DaskAssemblyScheduleOptions) -> i64 {
    if part.id.starts_with("KP") {
        opts.bridge_member_install_minutes
    } else {
        match part.role.as_str() {
            "column" => opts.column_install_minutes,
            "wall" => opts.shear_wall_install_minutes,
            "gusset" => opts.gusset_install_minutes,
            _ => opts.beam_or_brace_install_minutes,
        }
    }
    .max(1)
}

fn part_wbs_level(part: &DaskPart) -> i64 {
    part.level_range.map_or(0, |lr| lr[0].max(0))
}

/// Converts every DASK physical part + workshop cut-pack & curing gates into a
/// validated M7 `ScheduleModel` and executes deterministic CPM scheduling.
pub fn build_dask_assembly_schedule(
    model: &DaskModel,
    options: Option<&DaskAssemblyScheduleOptions>,
) -> Result<DaskAssemblyScheduleReport, DaskError> {
    let _ = validate_dask_model(model)?;
    let opts = options.cloned().unwrap_or_default();

    let pid =
        ProjectId::new(format!("DASK-ASM-{}", sanitize_id_token(&model.version))).map_err(|e| {
            DaskError::InvalidValue {
                entity: "schedule_project",
                id: model.version.clone(),
                field: "project_id".into(),
                reason: e.to_string(),
            }
        })?;
    let cal_id = CalendarId::new("CAL-WORKSHOP-7D").expect("valid calendar id");
    let usd = CurrencyCode::new("USD").expect("valid currency code");
    let tz = TimeZoneId::new("Europe/Istanbul").expect("valid timezone");

    let shift_a = WorkingInterval::new(TimeOfDay::hm(8, 0).unwrap(), TimeOfDay::hm(20, 0).unwrap());
    let calendar = Calendar {
        calendar_id: cal_id.clone(),
        project_id: pid.clone(),
        name: "Workshop Assembly Shift (12h/7d)".to_string(),
        calendar_type: CalendarType::Project,
        time_zone: tz.clone(),
        default_working_week: WorkingWeek::seven_day(vec![shift_a]),
        holidays: vec![],
        exceptions: vec![],
        adapter_extensions: BTreeMap::new(),
    };

    let project = Project {
        project_id: pid.clone(),
        project_code: opts.project_code.clone(),
        name: format!(
            "DASK {} {} Workshop Assembly",
            model.project_id, model.version
        ),
        description: Some(
            "Deterministic bottom-up cut-pack and 1,139-part balsa assembly CPM schedule".into(),
        ),
        project_start: ScheduleDateTime::date(2026, 11, 21),
        planned_project_finish: None,
        data_date: ScheduleDateTime::date(2026, 11, 21),
        default_calendar_id: Some(cal_id.clone()),
        base_currency: usd.clone(),
        time_zone: Some(tz),
        schedule_mode: ScheduleMode::ForwardFromStart,
        adapter_extensions: BTreeMap::new(),
    };

    let wbs_root = WbsId::new("WBS-DASK-ROOT").unwrap();
    let wbs_kit = WbsId::new("WBS-WORKSHOP-KIT").unwrap();
    let mut wbs = vec![
        WbsElement {
            wbs_id: wbs_root.clone(),
            project_id: pid.clone(),
            wbs_code: "1".into(),
            name: format!("Orgu Avlu {} Assembly", model.version),
            parent_wbs_id: None,
            display_order: 1,
            description: None,
            adapter_extensions: BTreeMap::new(),
        },
        WbsElement {
            wbs_id: wbs_kit.clone(),
            project_id: pid.clone(),
            wbs_code: "1.0".into(),
            name: "Workshop Stock Cut-Pack & Weighing".into(),
            parent_wbs_id: Some(wbs_root.clone()),
            display_order: 2,
            description: None,
            adapter_extensions: BTreeMap::new(),
        },
    ];

    let max_level = model
        .levels
        .iter()
        .map(|l| l.index as i64)
        .max()
        .unwrap_or(20);

    let mut level_wbs: BTreeMap<i64, WbsId> = BTreeMap::new();
    for lvl in 0..=max_level {
        let wid = WbsId::new(format!("WBS-L{lvl:02}")).unwrap();
        wbs.push(WbsElement {
            wbs_id: wid.clone(),
            project_id: pid.clone(),
            wbs_code: format!("1.{}", lvl + 1),
            name: if lvl == max_level {
                "Roof & Upper Bridges".into()
            } else {
                format!("Story L{lvl:02}")
            },
            parent_wbs_id: Some(wbs_root.clone()),
            display_order: (lvl as u32) + 3,
            description: None,
            adapter_extensions: BTreeMap::new(),
        });
        level_wbs.insert(lvl, wid);
    }

    let mut activities = Vec::with_capacity(model.parts.len() + (max_level as usize) + 3);
    let make_act = |id_str: String,
                    code: String,
                    name: String,
                    wbs_id: WbsId,
                    atype: ActivityType,
                    minutes: i64|
     -> Activity {
        let dur = if minutes <= 0 {
            ScheduleDuration::ZERO
        } else {
            ScheduleDuration::from_minutes(minutes).unwrap()
        };
        Activity {
            activity_id: ActivityId::new(id_str).unwrap(),
            project_id: pid.clone(),
            activity_code: code,
            name,
            description: None,
            wbs_id: Some(wbs_id),
            activity_type: atype,
            original_duration: dur,
            remaining_duration: Some(dur),
            actual_duration: None,
            planned_start: None,
            planned_finish: None,
            actual_start: None,
            actual_finish: None,
            percent_complete: Some(PercentComplete::ZERO),
            percent_complete_type: PercentCompleteType::Duration,
            calendar_id: Some(cal_id.clone()),
            budgeted_cost: CostAmount::known_zero(usd.clone()),
            actual_cost: CostAmount::known_zero(usd.clone()),
            remaining_cost: CostAmount::known_zero(usd.clone()),
            cost_account_id: None,
            status: ActivityStatus::NotStarted,
            source_provenance: None,
            adapter_extensions: BTreeMap::new(),
        }
    };

    let kit_id = ActivityId::new("ACT-WORKSHOP-KIT").unwrap();
    activities.push(make_act(
        "ACT-WORKSHOP-KIT".into(),
        "KIT000".into(),
        "Cut-pack balsa rods/sheets & lab weighing prep".into(),
        wbs_kit,
        ActivityType::TaskDependent,
        opts.kitting_duration_minutes.max(1),
    ));

    let mut part_act_map: BTreeMap<String, ActivityId> = BTreeMap::new();
    let mut part_levels: BTreeMap<String, (i64, i64)> = BTreeMap::new();
    let mut role_activity_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut level_columns: BTreeMap<i64, Vec<ActivityId>> = BTreeMap::new();
    let mut level_framing: BTreeMap<i64, Vec<(ActivityId, i64)>> = BTreeMap::new();

    // Map splice gussets to the splice level (max start level of their joint's columns)
    // so gusset -> level gate remains strictly acyclic with P01 -> P02 -> gusset.
    let part_by_id: BTreeMap<&str, &DaskPart> =
        model.parts.iter().map(|p| (p.id.as_str(), p)).collect();
    let mut gusset_splice_level: BTreeMap<String, i64> = BTreeMap::new();
    for j in &model.joints {
        if j.kind == "column-splice" {
            let max_col_start = j
                .part_ids
                .iter()
                .filter_map(|pid| part_by_id.get(pid.as_str()))
                .filter(|p| p.role == "column")
                .map(|p| part_wbs_level(p).clamp(0, max_level))
                .max()
                .unwrap_or(0);
            for pid_str in &j.part_ids {
                if part_by_id
                    .get(pid_str.as_str())
                    .is_some_and(|p| p.role == "gusset")
                {
                    gusset_splice_level.insert(pid_str.clone(), max_col_start);
                }
            }
        }
    }

    for (idx, part) in model.parts.iter().enumerate() {
        let raw_start = part_wbs_level(part).clamp(0, max_level);
        let start_lvl = gusset_splice_level
            .get(&part.id)
            .copied()
            .unwrap_or(raw_start)
            .clamp(0, max_level);
        let end_lvl = part
            .level_range
            .map_or(start_lvl, |lr| lr[1].clamp(start_lvl, max_level));
        let wid = level_wbs[&start_lvl].clone();
        let aid_str = format!("ACT-{}", sanitize_id_token(&part.id));
        let mins = part_duration_minutes(part, &opts);
        let act = make_act(
            aid_str.clone(),
            format!("P{:04}", idx + 1),
            format!("Assemble {} ({})", part.id, part.role),
            wid,
            ActivityType::TaskDependent,
            mins,
        );
        let aid = act.activity_id.clone();
        part_act_map.insert(part.id.clone(), aid.clone());
        part_levels.insert(part.id.clone(), (start_lvl, end_lvl));
        *role_activity_counts.entry(part.role.clone()).or_insert(0) += 1;

        if part.role == "column" {
            level_columns.entry(start_lvl).or_default().push(aid);
        } else {
            level_framing
                .entry(start_lvl)
                .or_default()
                .push((aid, end_lvl));
        }
        activities.push(act);
    }

    let mut level_cure_gates: BTreeMap<i64, ActivityId> = BTreeMap::new();
    for lvl in 0..=max_level {
        let wid = level_wbs[&lvl].clone();
        let gid_str = format!("ACT-L{lvl:02}-CURE-GATE");
        let gate = make_act(
            gid_str.clone(),
            format!("GATE{lvl:02}"),
            format!("Story L{lvl:02} adhesive cure & plumbness check"),
            wid,
            ActivityType::TaskDependent,
            opts.inter_story_cure_minutes.max(1),
        );
        level_cure_gates.insert(lvl, gate.activity_id.clone());
        activities.push(gate);
    }

    let finish_id = ActivityId::new("ACT-MODEL-COMPLETE").unwrap();
    activities.push(make_act(
        "ACT-MODEL-COMPLETE".into(),
        "FIN999".into(),
        "Full Maket Assembly Complete & Mass Verification".into(),
        wbs_root,
        ActivityType::FinishMilestone,
        0,
    ));

    let mut dependencies = Vec::new();
    let mut dep_idx = 0usize;
    let mut seen_edges: BTreeSet<(String, String)> = BTreeSet::new();
    let mut push_dep = |pred: &ActivityId, succ: &ActivityId| {
        if pred == succ {
            return;
        }
        let key = (pred.as_str().to_string(), succ.as_str().to_string());
        if seen_edges.insert(key) {
            dep_idx += 1;
            dependencies.push(Dependency {
                dependency_id: DependencyId::new(format!("DEP-{dep_idx:05}")).unwrap(),
                project_id: pid.clone(),
                predecessor_activity_id: pred.clone(),
                successor_activity_id: succ.clone(),
                relationship_type: RelationshipType::Fs,
                lag: SignedDuration::ZERO,
                lag_calendar_basis: LagCalendarBasis::ProjectDefaultCalendar,
                adapter_extensions: BTreeMap::new(),
            });
        }
    };

    // Level-to-level DAG: prevents O(N^2) edge explosion while enforcing bottom-up order.
    for lvl in 0..=max_level {
        let gate = &level_cure_gates[&lvl];
        let prev_gate = if lvl == 0 {
            &kit_id
        } else {
            &level_cure_gates[&(lvl - 1)]
        };

        let cols = level_columns.get(&lvl).map(Vec::as_slice).unwrap_or(&[]);
        let framing = level_framing.get(&lvl).map(Vec::as_slice).unwrap_or(&[]);

        for c in cols {
            push_dep(prev_gate, c);
            push_dep(c, gate);
        }
        for (f, end_lvl) in framing {
            push_dep(prev_gate, f);
            if let Some(first_col) = cols.first() {
                push_dep(first_col, f);
            }
            let target_gate = &level_cure_gates[&(*end_lvl).max(lvl)];
            push_dep(f, target_gate);
        }
        push_dep(prev_gate, gate);
    }

    // Column splice sequence: P01 -> P02, and splice gussets after both column halves.
    for cl in &model.column_lines {
        for win in cl.part_ids.windows(2) {
            if let (Some(a), Some(b)) = (part_act_map.get(&win[0]), part_act_map.get(&win[1])) {
                push_dep(a, b);
            }
        }
    }
    for j in &model.joints {
        if j.kind == "column-splice" {
            let mut cols_in_joint = Vec::new();
            let mut gussets = Vec::new();
            for pid_str in &j.part_ids {
                if let Some(p) = part_by_id.get(pid_str.as_str()) {
                    if let Some(aid) = part_act_map.get(pid_str) {
                        if p.role == "gusset" {
                            gussets.push((pid_str, aid));
                        } else {
                            cols_in_joint.push((pid_str, aid));
                        }
                    }
                }
            }
            for (g_id, g_aid) in gussets {
                let g_start = part_levels.get(g_id).map_or(0, |v| v.0);
                for (c_id, c_aid) in &cols_in_joint {
                    let c_start = part_levels.get(*c_id).map_or(0, |v| v.0);
                    if c_start <= g_start {
                        push_dep(c_aid, g_aid);
                    }
                }
            }
        }
    }

    push_dep(&level_cure_gates[&max_level], &finish_id);

    let schedule_model = ScheduleModel {
        schema_version: SCHEDULE_MODEL_SCHEMA_VERSION.to_string(),
        project,
        wbs,
        activities,
        dependencies,
        calendars: vec![calendar],
        resources: vec![],
        resource_assignments: vec![],
        cost_accounts: vec![],
        exchange_rates: vec![],
        constraints: vec![],
        calculation_results: None,
        revision: CempRevisionBinding {
            cemp_project_id: None,
            cemp_project_revision: None,
            schedule_revision: 1,
            model_sha256: None,
            source_artifacts: vec![],
            export_artifacts: vec![],
        },
        authority_status: ScheduleAuthorityStatus::Draft,
        adapter_extensions: BTreeMap::new(),
    };

    let calc_output = calculate_schedule(&schedule_model).map_err(|e| DaskError::InvalidValue {
        entity: "assembly_schedule",
        id: model.version.clone(),
        field: "cpm".into(),
        reason: e.to_string(),
    })?;
    let calc = calc_output.result;
    let total_duration_seconds = calc.metadata.calculated_project_finish.ticks()
        - calc.metadata.calculated_project_start.ticks();
    let critical_path_activity_ids: Vec<String> = calc
        .critical_paths
        .first()
        .map(|cp| {
            cp.activity_ids
                .iter()
                .map(|a| a.as_str().to_string())
                .collect()
        })
        .unwrap_or_default();

    let mut finalized_model = schedule_model;
    finalized_model.calculation_results = Some(calc.clone());

    Ok(DaskAssemblyScheduleReport {
        model_version: model.version.clone(),
        dask_part_count: model.parts.len(),
        wbs_count: finalized_model.wbs.len(),
        activity_count: finalized_model.activities.len(),
        dependency_count: finalized_model.dependencies.len(),
        total_duration_seconds,
        total_duration_hours: (total_duration_seconds as f64) / 3600.0,
        critical_path_count: critical_path_activity_ids.len(),
        critical_path_activity_ids,
        role_activity_counts,
        schedule_model: finalized_model,
        calculation_result: calc,
    })
}
