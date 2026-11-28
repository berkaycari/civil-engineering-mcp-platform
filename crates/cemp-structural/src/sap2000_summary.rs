//! Deterministic SAP2000 `.LOG` solver parser and compact UI-friendly
//! analysis summary (`cemp.sap2000.analysis_summary.v1`).

use crate::sap2000_extensions::{
    normalize_sap2000_model_path, Sap2000RawMassSource, Sap2000RawResultsSnapshot,
    Sap2000UnitPreset,
};
use cemp_units::STANDARD_GRAVITY_M_S2;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

pub const SAP2000_ANALYSIS_SUMMARY_SCHEMA_VERSION: &str = "cemp.sap2000.analysis_summary.v1";

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Sap2000ResultsDetailLevel {
    Summary,
    Envelope,
    #[default]
    Full,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000LogSummary {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub equilibrium_equations: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub negative_eigenvalues: Option<u64>,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub errors: Vec<String>,
    #[serde(default)]
    pub mechanisms: Vec<String>,
}

fn parse_first_trailing_u64(line: &str) -> Option<u64> {
    let after_eq = line.split('=').nth(1).unwrap_or(line);
    for tok in after_eq.split(|c: char| !c.is_ascii_digit()) {
        if !tok.is_empty() {
            if let Ok(v) = tok.parse::<u64>() {
                return Some(v);
            }
        }
    }
    None
}

/// Parses a CSI SAP2000 `.LOG` solver output file text into structured warnings, errors,
/// mechanisms, equilibrium equation count, and negative stiffness eigenvalue count.
pub fn parse_sap2000_solver_log(
    log_text: &str,
    log_file: Option<String>,
    log_sha256: Option<String>,
) -> Sap2000LogSummary {
    let mut eq_equations: Option<u64> = None;
    let mut neg_eigen: Option<u64> = None;
    let mut warnings = Vec::new();
    let mut errors = Vec::new();
    let mut mechanisms = Vec::new();

    for raw_line in log_text.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let upper = line.to_ascii_uppercase();
        if upper.contains("NUMBER OF EQUILIBRIUM EQUATIONS") {
            if let Some(v) = parse_first_trailing_u64(line) {
                eq_equations = Some(v);
            }
        } else if upper.contains("NUMBER OF NEGATIVE STIFFNESS EIGENVALUES")
            || upper.contains("NEGATIVE EIGENVALUE")
        {
            if let Some(v) = parse_first_trailing_u64(line) {
                neg_eigen = Some(v);
            }
        }

        if upper.contains("* * * WARNING") || upper.starts_with("WARNING") {
            warnings.push(line.to_string());
        } else if upper.contains("ZERO STIFFNESS")
            || upper.contains("LOST")
            || upper.contains("ILL-CONDITIONED")
            || upper.contains("INSTABILITY")
        {
            warnings.push(line.to_string());
            mechanisms.push(line.to_string());
        } else if upper.contains("* * * ERROR")
            || upper.starts_with("ERROR")
            || upper.contains("ANALYSIS INCOMPLETE")
            || upper.contains("SOLUTION TERMINATED")
        {
            errors.push(line.to_string());
        }
    }

    Sap2000LogSummary {
        log_file: log_file.map(|p| normalize_sap2000_model_path(&p)),
        log_sha256,
        equilibrium_equations: eq_equations,
        negative_eigenvalues: neg_eigen,
        warnings,
        errors,
        mechanisms,
    }
}

/// Reads and parses `<model_file>.LOG` from disk if present, computing its SHA-256 hash.
pub fn parse_sap2000_solver_log_file(model_file: &str) -> Option<Sap2000LogSummary> {
    let normalized = normalize_sap2000_model_path(model_file);
    let model_path = std::path::Path::new(&normalized);
    let log_upper = model_path.with_extension("LOG");
    let log_lower = model_path.with_extension("log");
    let log_path = if log_upper.is_file() {
        log_upper
    } else if log_lower.is_file() {
        log_lower
    } else {
        return None;
    };
    let bytes = std::fs::read(&log_path).ok()?;
    let sha = format!("{:x}", Sha256::digest(&bytes));
    let text = String::from_utf8_lossy(&bytes);
    Some(parse_sap2000_solver_log(
        &text,
        Some(normalize_sap2000_model_path(&log_path.to_string_lossy())),
        Some(sha),
    ))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000TowerEnvelopeSpec {
    pub tower: String,
    #[serde(default)]
    pub group_name: Option<String>,
    #[serde(default)]
    pub joint_names: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000SummaryCaseStatus {
    pub case_name: String,
    pub status_code: i32,
    pub status_label: String,
    pub run_flag: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000MassSummary {
    pub total_structure_mass_kg: f64,
    pub total_added_nodal_mass_kg: f64,
    pub total_mass_kg: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub center_of_mass_m: Option<[f64; 3]>,
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000SolverEquilibriumSummary {
    pub model_file: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sdb_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub equilibrium_equations: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub negative_stiffness_eigenvalues: Option<u64>,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub errors: Vec<String>,
    #[serde(default)]
    pub mechanisms: Vec<String>,
    #[serde(default)]
    pub cases: Vec<Sap2000SummaryCaseStatus>,
    #[serde(default)]
    pub mass_sources: Vec<Sap2000RawMassSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mass_summary: Option<Sap2000MassSummary>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000StaticEquilibriumEntry {
    pub load_case: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub computed_weight_n: Option<f64>,
    pub base_reaction_fx_n: f64,
    pub base_reaction_fy_n: f64,
    pub base_reaction_fz_n: f64,
    pub base_reaction_mx_nm: f64,
    pub base_reaction_my_nm: f64,
    pub base_reaction_mz_nm: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sum_joint_reaction_fz_n: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relative_equilibrium_error: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000ModalSummaryRow {
    pub load_case: String,
    pub mode: i32,
    pub period_s: f64,
    pub frequency_hz: f64,
    pub eigenvalue_rad2_s2: f64,
    pub ux: f64,
    pub uy: f64,
    pub uz: f64,
    pub rx: f64,
    pub ry: f64,
    pub rz: f64,
    pub sum_ux: f64,
    pub sum_uy: f64,
    pub sum_uz: f64,
    pub sum_rx: f64,
    pub sum_ry: f64,
    pub sum_rz: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000StoryTowerEnvelopeRow {
    pub load_case: String,
    pub tower: String,
    pub z_m: f64,
    pub z_mm: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub story_height_m: Option<f64>,
    pub joint_count: usize,
    pub max_abs_ux_m: f64,
    pub max_abs_uy_m: f64,
    pub max_abs_uz_m: f64,
    pub max_abs_ux_mm: f64,
    pub max_abs_uy_mm: f64,
    pub max_abs_uz_mm: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub controlling_joint_ux: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub controlling_joint_uy: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drift_x_m: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drift_y_m: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drift_ratio_x: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drift_ratio_y: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drift_ratio: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub torsional_irregularity_eta_x: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub torsional_irregularity_eta_y: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_abs_acc_x_g: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_abs_acc_y_g: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_abs_acc_z_g: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_abs_acc_x_mm_s2: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_abs_acc_y_mm_s2: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_abs_acc_z_mm_s2: Option<f64>,
    pub is_roof: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000TimeHistoryCaseEnvelope {
    pub load_case: String,
    pub max_base_shear_x_n: f64,
    pub max_base_shear_y_n: f64,
    pub max_base_axial_z_n: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peak_time_base_shear_x_s: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peak_time_base_shear_y_s: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_story_drift_ratio_x: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_story_drift_ratio_y: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_story_drift_ratio: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub controlling_drift_story_z_m: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub controlling_drift_tower: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_roof_abs_acc_x_g: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_roof_abs_acc_y_g: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_roof_abs_acc_x_mm_s2: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_roof_abs_acc_y_mm_s2: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_roof_disp_x_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_roof_disp_y_mm: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000CriticalForcePeak {
    pub element_id: String,
    pub element_kind: String,
    pub component: String,
    pub load_case: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub station_m: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step_num: Option<f64>,
    pub value: f64,
    pub abs_value: f64,
    pub unit: String,
}

const fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000CriticalElementEnvelopes {
    #[serde(default = "default_true")]
    pub included: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub omitted_reason: Option<String>,
    #[serde(default)]
    pub frames: Vec<Sap2000CriticalForcePeak>,
    #[serde(default)]
    pub links: Vec<Sap2000CriticalForcePeak>,
    #[serde(default)]
    pub areas: Vec<Sap2000CriticalForcePeak>,
}

impl Default for Sap2000CriticalElementEnvelopes {
    fn default() -> Self {
        Self {
            included: true,
            omitted_reason: None,
            frames: Vec::new(),
            links: Vec::new(),
            areas: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000RawOutputFileRef {
    pub path: String,
    pub sha256: String,
    pub byte_length: u64,
    pub row_counts: BTreeMap<String, usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sap2000CompactAnalysisSummary {
    pub schema_version: String,
    pub detail_level: Sap2000ResultsDetailLevel,
    #[serde(default = "default_true")]
    pub element_forces_included: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub omitted_sections: Vec<String>,
    pub solver_and_equilibrium: Sap2000SolverEquilibriumSummary,
    #[serde(default)]
    pub self_weight_equilibrium: Vec<Sap2000StaticEquilibriumEntry>,
    #[serde(default)]
    pub modal_table: Vec<Sap2000ModalSummaryRow>,
    #[serde(default)]
    pub story_tower_envelopes: Vec<Sap2000StoryTowerEnvelopeRow>,
    #[serde(default)]
    pub time_history_envelopes: Vec<Sap2000TimeHistoryCaseEnvelope>,
    pub critical_element_envelopes: Sap2000CriticalElementEnvelopes,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_output_file: Option<Sap2000RawOutputFileRef>,
}

#[derive(Debug, Clone)]
pub struct Sap2000SummaryInputContext {
    pub sdb_sha256: Option<String>,
    pub detail_level: Sap2000ResultsDetailLevel,
    pub include_element_forces: bool,
    pub log_summary: Option<Sap2000LogSummary>,
    pub cases: Vec<Sap2000SummaryCaseStatus>,
    pub mass_sources: Vec<Sap2000RawMassSource>,
    pub mass_summary: Option<Sap2000MassSummary>,
    /// Joint coordinates `(x_m, y_m, z_m)` in SI meters keyed by SAP2000 joint name.
    pub joint_coords_m: BTreeMap<String, [f64; 3]>,
    /// Optional tower assignment keyed by SAP2000 joint name.
    pub joint_towers: BTreeMap<String, String>,
    pub top_critical_count: usize,
    pub raw_output_file: Option<Sap2000RawOutputFileRef>,
}

impl Default for Sap2000SummaryInputContext {
    fn default() -> Self {
        Self {
            sdb_sha256: None,
            detail_level: Sap2000ResultsDetailLevel::default(),
            include_element_forces: true,
            log_summary: None,
            cases: Vec::new(),
            mass_sources: Vec::new(),
            mass_summary: None,
            joint_coords_m: BTreeMap::new(),
            joint_towers: BTreeMap::new(),
            top_critical_count: 0,
            raw_output_file: None,
        }
    }
}

fn push_top_peak(
    peaks: &mut BTreeMap<(String, String), Sap2000CriticalForcePeak>,
    candidate: Sap2000CriticalForcePeak,
) {
    let key = (candidate.component.clone(), candidate.element_id.clone());
    match peaks.get(&key) {
        Some(existing) if existing.abs_value >= candidate.abs_value => {}
        _ => {
            peaks.insert(key, candidate);
        }
    }
}

fn collect_top_n_peaks(
    peaks: BTreeMap<(String, String), Sap2000CriticalForcePeak>,
    top_n: usize,
) -> Vec<Sap2000CriticalForcePeak> {
    let mut by_comp: BTreeMap<String, Vec<Sap2000CriticalForcePeak>> = BTreeMap::new();
    for p in peaks.into_values() {
        by_comp.entry(p.component.clone()).or_default().push(p);
    }
    let mut out = Vec::new();
    for (_comp, mut items) in by_comp {
        items.sort_by(|a, b| {
            b.abs_value
                .total_cmp(&a.abs_value)
                .then_with(|| a.element_id.cmp(&b.element_id))
        });
        items.truncate(top_n.max(1));
        out.extend(items);
    }
    out
}

/// Builds a deterministic, UI-ready [`Sap2000CompactAnalysisSummary`] from extracted raw
/// SAP2000 results and optional coordinate/tower/log context.
pub fn build_sap2000_compact_analysis_summary(
    raw: &Sap2000RawResultsSnapshot,
    ctx: &Sap2000SummaryInputContext,
) -> Result<Sap2000CompactAnalysisSummary, String> {
    let preset =
        Sap2000UnitPreset::from_sap2000_eunits_code(raw.present_eunits_code).ok_or_else(|| {
            format!(
                "Unsupported SAP2000 present_eunits_code '{}'",
                raw.present_eunits_code
            )
        })?;
    let f = preset.si_factors();
    let moment_to_nm = f.force_to_n * f.length_to_m;
    let force_per_len_to_nm = f.force_to_n / f.length_to_m;
    let moment_per_len_to_nmm = f.force_to_n;
    let top_n = if ctx.top_critical_count == 0 {
        10
    } else {
        ctx.top_critical_count
    };

    let log = ctx
        .log_summary
        .clone()
        .or_else(|| parse_sap2000_solver_log_file(&raw.model_file));

    let solver_and_equilibrium = Sap2000SolverEquilibriumSummary {
        model_file: normalize_sap2000_model_path(&raw.model_file),
        sdb_sha256: ctx.sdb_sha256.clone(),
        log_file: log.as_ref().and_then(|l| l.log_file.clone()),
        log_sha256: log.as_ref().and_then(|l| l.log_sha256.clone()),
        equilibrium_equations: log.as_ref().and_then(|l| l.equilibrium_equations),
        negative_stiffness_eigenvalues: log.as_ref().and_then(|l| l.negative_eigenvalues),
        warnings: log.as_ref().map(|l| l.warnings.clone()).unwrap_or_default(),
        errors: log.as_ref().map(|l| l.errors.clone()).unwrap_or_default(),
        mechanisms: log
            .as_ref()
            .map(|l| l.mechanisms.clone())
            .unwrap_or_default(),
        cases: ctx.cases.clone(),
        mass_sources: ctx.mass_sources.clone(),
        mass_summary: ctx.mass_summary.clone(),
    };

    // 2. Self-weight / static equilibrium
    let mut joint_react_sum_fz: BTreeMap<&str, f64> = BTreeMap::new();
    for jr in &raw.joint_react_rows {
        if jr.step_type.is_none() || jr.step_num == 0.0 {
            *joint_react_sum_fz
                .entry(jr.load_case.as_str())
                .or_insert(0.0) += jr.f3 * f.force_to_n;
        }
    }

    let computed_weight_n = ctx
        .mass_summary
        .as_ref()
        .map(|m| m.total_mass_kg * STANDARD_GRAVITY_M_S2);
    let mut th_case_names: BTreeSet<String> = BTreeSet::new();
    for br in &raw.base_react_rows {
        let is_th = br.step_type.as_deref().is_some_and(|s| {
            s.eq_ignore_ascii_case("Time") || s.eq_ignore_ascii_case("StepByStep")
        });
        if is_th {
            th_case_names.insert(br.load_case.clone());
        }
    }
    for jd in &raw.joint_displ_rows {
        if jd
            .step_type
            .as_deref()
            .is_some_and(|s| s.eq_ignore_ascii_case("Time") || s.eq_ignore_ascii_case("StepByStep"))
        {
            th_case_names.insert(jd.load_case.clone());
        }
    }

    let mut self_weight_equilibrium = Vec::new();
    for br in &raw.base_react_rows {
        if th_case_names.contains(&br.load_case) {
            continue;
        }
        let fx_n = br.fx * f.force_to_n;
        let fy_n = br.fy * f.force_to_n;
        let fz_n = br.fz * f.force_to_n;
        let sum_jr_fz = joint_react_sum_fz.get(br.load_case.as_str()).copied();
        let rel_err = match computed_weight_n {
            Some(w) if w > 1.0e-9 => Some((fz_n.abs() - w).abs() / w),
            _ => sum_jr_fz.map(|jfz| {
                let denom = fz_n.abs().max(1.0e-9);
                (fz_n - jfz).abs() / denom
            }),
        };
        self_weight_equilibrium.push(Sap2000StaticEquilibriumEntry {
            load_case: br.load_case.clone(),
            computed_weight_n,
            base_reaction_fx_n: fx_n,
            base_reaction_fy_n: fy_n,
            base_reaction_fz_n: fz_n,
            base_reaction_mx_nm: br.mx * moment_to_nm,
            base_reaction_my_nm: br.my * moment_to_nm,
            base_reaction_mz_nm: br.mz * moment_to_nm,
            sum_joint_reaction_fz_n: sum_jr_fz,
            relative_equilibrium_error: rel_err,
        });
    }

    // 3. Modal table
    let modal_table: Vec<Sap2000ModalSummaryRow> = raw
        .modal_period_rows
        .iter()
        .map(|m| Sap2000ModalSummaryRow {
            load_case: m.load_case.clone(),
            mode: m.mode_num,
            period_s: m.period_s,
            frequency_hz: m.frequency_hz,
            eigenvalue_rad2_s2: m.eigen_value,
            ux: m.ux,
            uy: m.uy,
            uz: m.uz,
            rx: m.rx,
            ry: m.ry,
            rz: m.rz,
            sum_ux: m.sum_ux,
            sum_uy: m.sum_uy,
            sum_uz: m.sum_uz,
            sum_rx: m.sum_rx,
            sum_ry: m.sum_ry,
            sum_rz: m.sum_rz,
        })
        .collect();

    // 4. Story / Tower Envelopes + Time-History Envelopes
    let mut joint_acc_peaks: BTreeMap<(&str, &str), [f64; 3]> = BTreeMap::new();
    for ar in &raw.joint_acc_abs_rows {
        let e = joint_acc_peaks
            .entry((ar.load_case.as_str(), ar.joint_name.as_str()))
            .or_insert([0.0; 3]);
        e[0] = e[0].max((ar.u1 * f.length_to_m).abs());
        e[1] = e[1].max((ar.u2 * f.length_to_m).abs());
        e[2] = e[2].max((ar.u3 * f.length_to_m).abs());
    }

    #[derive(Default)]
    struct StoryBucket {
        joints: BTreeSet<String>,
        max_ux_m: f64,
        max_uy_m: f64,
        max_uz_m: f64,
        ctrl_ux: Option<String>,
        ctrl_uy: Option<String>,
        joint_peak_ux: BTreeMap<String, f64>,
        joint_peak_uy: BTreeMap<String, f64>,
        max_acc_mps2: Option<[f64; 3]>,
    }

    let mut story_buckets: BTreeMap<(String, String, i64), StoryBucket> = BTreeMap::new();
    for jd in &raw.joint_displ_rows {
        let Some(coords) = ctx.joint_coords_m.get(&jd.joint_name) else {
            continue;
        };
        let z_mm_key = (coords[2] * 1000.0).round() as i64;
        let tower = ctx
            .joint_towers
            .get(&jd.joint_name)
            .cloned()
            .unwrap_or_else(|| "GLOBAL".to_string());
        let bucket = story_buckets
            .entry((jd.load_case.clone(), tower, z_mm_key))
            .or_default();
        bucket.joints.insert(jd.joint_name.clone());
        let ux = (jd.u1 * f.length_to_m).abs();
        let uy = (jd.u2 * f.length_to_m).abs();
        let uz = (jd.u3 * f.length_to_m).abs();
        if ux >= bucket.max_ux_m {
            bucket.max_ux_m = ux;
            bucket.ctrl_ux = Some(jd.joint_name.clone());
        }
        if uy >= bucket.max_uy_m {
            bucket.max_uy_m = uy;
            bucket.ctrl_uy = Some(jd.joint_name.clone());
        }
        bucket.max_uz_m = bucket.max_uz_m.max(uz);
        let jpx = bucket
            .joint_peak_ux
            .entry(jd.joint_name.clone())
            .or_insert(0.0);
        *jpx = jpx.max(ux);
        let jpy = bucket
            .joint_peak_uy
            .entry(jd.joint_name.clone())
            .or_insert(0.0);
        *jpy = jpy.max(uy);

        if let Some(acc) = joint_acc_peaks.get(&(jd.load_case.as_str(), jd.joint_name.as_str())) {
            let prev = bucket.max_acc_mps2.get_or_insert([0.0; 3]);
            prev[0] = prev[0].max(acc[0]);
            prev[1] = prev[1].max(acc[1]);
            prev[2] = prev[2].max(acc[2]);
        }
    }

    // Group story buckets by (load_case, tower) sorted ascending by z_mm_key to compute inter-story drift.
    let mut by_case_tower: BTreeMap<(String, String), Vec<(i64, StoryBucket)>> = BTreeMap::new();
    for ((lc, tower, z_mm_key), b) in story_buckets {
        by_case_tower
            .entry((lc, tower))
            .or_default()
            .push((z_mm_key, b));
    }

    let mut story_tower_envelopes = Vec::new();
    for ((lc, tower), mut levels) in by_case_tower {
        levels.sort_by_key(|(z_mm, _)| *z_mm);
        let max_idx = levels.len().saturating_sub(1);
        for (idx, (z_mm_key, b)) in levels.iter().enumerate() {
            let z_m = (*z_mm_key as f64) / 1000.0;
            let (story_height_m, drift_x_m, drift_y_m, drift_ratio_x, drift_ratio_y, drift_ratio) =
                if idx > 0 {
                    let (prev_z_mm, prev_b) = &levels[idx - 1];
                    let h = ((z_mm_key - prev_z_mm) as f64) / 1000.0;
                    if h > 1.0e-6 {
                        let dx = (b.max_ux_m - prev_b.max_ux_m).abs();
                        let dy = (b.max_uy_m - prev_b.max_uy_m).abs();
                        let rx = dx / h;
                        let ry = dy / h;
                        (
                            Some(h),
                            Some(dx),
                            Some(dy),
                            Some(rx),
                            Some(ry),
                            Some(rx.max(ry)),
                        )
                    } else {
                        (None, None, None, None, None, None)
                    }
                } else {
                    (None, None, None, None, None, None)
                };

            let avg_ux = if b.joint_peak_ux.is_empty() {
                0.0
            } else {
                b.joint_peak_ux.values().sum::<f64>() / (b.joint_peak_ux.len() as f64)
            };
            let avg_uy = if b.joint_peak_uy.is_empty() {
                0.0
            } else {
                b.joint_peak_uy.values().sum::<f64>() / (b.joint_peak_uy.len() as f64)
            };
            let eta_x = (avg_ux > 1.0e-12).then(|| b.max_ux_m / avg_ux);
            let eta_y = (avg_uy > 1.0e-12).then(|| b.max_uy_m / avg_uy);

            story_tower_envelopes.push(Sap2000StoryTowerEnvelopeRow {
                load_case: lc.clone(),
                tower: tower.clone(),
                z_m,
                z_mm: *z_mm_key as f64,
                story_height_m,
                joint_count: b.joints.len(),
                max_abs_ux_m: b.max_ux_m,
                max_abs_uy_m: b.max_uy_m,
                max_abs_uz_m: b.max_uz_m,
                max_abs_ux_mm: b.max_ux_m * 1000.0,
                max_abs_uy_mm: b.max_uy_m * 1000.0,
                max_abs_uz_mm: b.max_uz_m * 1000.0,
                controlling_joint_ux: b.ctrl_ux.clone(),
                controlling_joint_uy: b.ctrl_uy.clone(),
                drift_x_m,
                drift_y_m,
                drift_ratio_x,
                drift_ratio_y,
                drift_ratio,
                torsional_irregularity_eta_x: eta_x,
                torsional_irregularity_eta_y: eta_y,
                max_abs_acc_x_g: b.max_acc_mps2.map(|a| a[0] / STANDARD_GRAVITY_M_S2),
                max_abs_acc_y_g: b.max_acc_mps2.map(|a| a[1] / STANDARD_GRAVITY_M_S2),
                max_abs_acc_z_g: b.max_acc_mps2.map(|a| a[2] / STANDARD_GRAVITY_M_S2),
                max_abs_acc_x_mm_s2: b.max_acc_mps2.map(|a| a[0] * 1000.0),
                max_abs_acc_y_mm_s2: b.max_acc_mps2.map(|a| a[1] * 1000.0),
                max_abs_acc_z_mm_s2: b.max_acc_mps2.map(|a| a[2] * 1000.0),
                is_roof: idx == max_idx,
            });
        }
    }

    let mut time_history_envelopes = Vec::new();
    for th_case in th_case_names {
        let mut max_vx = 0.0_f64;
        let mut max_vy = 0.0_f64;
        let mut max_vz = 0.0_f64;
        let mut t_vx: Option<f64> = None;
        let mut t_vy: Option<f64> = None;
        for br in raw
            .base_react_rows
            .iter()
            .filter(|r| r.load_case == th_case)
        {
            let fx = (br.fx * f.force_to_n).abs();
            let fy = (br.fy * f.force_to_n).abs();
            let fz = (br.fz * f.force_to_n).abs();
            if fx >= max_vx {
                max_vx = fx;
                t_vx = Some(br.step_num);
            }
            if fy >= max_vy {
                max_vy = fy;
                t_vy = Some(br.step_num);
            }
            max_vz = max_vz.max(fz);
        }

        let mut max_drx: Option<f64> = None;
        let mut max_dry: Option<f64> = None;
        let mut max_dr: Option<f64> = None;
        let mut ctrl_z: Option<f64> = None;
        let mut ctrl_tower: Option<String> = None;
        let mut max_roof_ax: Option<f64> = None;
        let mut max_roof_ay: Option<f64> = None;
        let mut max_roof_dx: Option<f64> = None;
        let mut max_roof_dy: Option<f64> = None;

        for row in story_tower_envelopes
            .iter()
            .filter(|s| s.load_case == th_case)
        {
            if let Some(rx) = row.drift_ratio_x {
                max_drx = Some(max_drx.map_or(rx, |v| v.max(rx)));
            }
            if let Some(ry) = row.drift_ratio_y {
                max_dry = Some(max_dry.map_or(ry, |v| v.max(ry)));
            }
            if let Some(dr) = row.drift_ratio {
                if max_dr.is_none_or(|cur| dr > cur) {
                    max_dr = Some(dr);
                    ctrl_z = Some(row.z_m);
                    ctrl_tower = Some(row.tower.clone());
                }
            }
            if row.is_roof {
                if let Some(ax) = row.max_abs_acc_x_g {
                    max_roof_ax = Some(max_roof_ax.map_or(ax, |v| v.max(ax)));
                }
                if let Some(ay) = row.max_abs_acc_y_g {
                    max_roof_ay = Some(max_roof_ay.map_or(ay, |v| v.max(ay)));
                }
                max_roof_dx =
                    Some(max_roof_dx.map_or(row.max_abs_ux_mm, |v| v.max(row.max_abs_ux_mm)));
                max_roof_dy =
                    Some(max_roof_dy.map_or(row.max_abs_uy_mm, |v| v.max(row.max_abs_uy_mm)));
            }
        }

        // Fall back to direct JointAccAbs peaks if joint coordinates were not available for story grouping.
        if max_roof_ax.is_none() || max_roof_ay.is_none() {
            for ar in raw
                .joint_acc_abs_rows
                .iter()
                .filter(|a| a.load_case == th_case)
            {
                let ax_g = (ar.u1 * f.length_to_m).abs() / STANDARD_GRAVITY_M_S2;
                let ay_g = (ar.u2 * f.length_to_m).abs() / STANDARD_GRAVITY_M_S2;
                max_roof_ax = Some(max_roof_ax.map_or(ax_g, |v| v.max(ax_g)));
                max_roof_ay = Some(max_roof_ay.map_or(ay_g, |v| v.max(ay_g)));
            }
        }

        time_history_envelopes.push(Sap2000TimeHistoryCaseEnvelope {
            load_case: th_case,
            max_base_shear_x_n: max_vx,
            max_base_shear_y_n: max_vy,
            max_base_axial_z_n: max_vz,
            peak_time_base_shear_x_s: t_vx,
            peak_time_base_shear_y_s: t_vy,
            max_story_drift_ratio_x: max_drx,
            max_story_drift_ratio_y: max_dry,
            max_story_drift_ratio: max_dr,
            controlling_drift_story_z_m: ctrl_z,
            controlling_drift_tower: ctrl_tower,
            max_roof_abs_acc_x_g: max_roof_ax,
            max_roof_abs_acc_y_g: max_roof_ay,
            max_roof_abs_acc_x_mm_s2: max_roof_ax.map(|g| g * STANDARD_GRAVITY_M_S2 * 1000.0),
            max_roof_abs_acc_y_mm_s2: max_roof_ay.map(|g| g * STANDARD_GRAVITY_M_S2 * 1000.0),
            max_roof_disp_x_mm: max_roof_dx,
            max_roof_disp_y_mm: max_roof_dy,
        });
    }

    // 5. Critical element / link / area internal force envelopes
    let mut frame_peaks: BTreeMap<(String, String), Sap2000CriticalForcePeak> = BTreeMap::new();
    for fr in &raw.frame_force_rows {
        let sta_m = Some(fr.station * f.length_to_m);
        let step_num = (fr.step_num != 0.0).then_some(fr.step_num);
        for (comp, val, unit) in [
            ("P", fr.p * f.force_to_n, "N"),
            ("V2", fr.v2 * f.force_to_n, "N"),
            ("V3", fr.v3 * f.force_to_n, "N"),
            ("T", fr.t * moment_to_nm, "N*m"),
            ("M2", fr.m2 * moment_to_nm, "N*m"),
            ("M3", fr.m3 * moment_to_nm, "N*m"),
        ] {
            push_top_peak(
                &mut frame_peaks,
                Sap2000CriticalForcePeak {
                    element_id: fr.frame_name.clone(),
                    element_kind: "frame".to_string(),
                    component: comp.to_string(),
                    load_case: fr.load_case.clone(),
                    station_m: sta_m,
                    step_num,
                    value: val,
                    abs_value: val.abs(),
                    unit: unit.to_string(),
                },
            );
        }
    }

    let mut link_peaks: BTreeMap<(String, String), Sap2000CriticalForcePeak> = BTreeMap::new();
    for lk in &raw.link_force_rows {
        let step_num = (lk.step_num != 0.0).then_some(lk.step_num);
        for (comp, val, unit) in [
            ("P", lk.p * f.force_to_n, "N"),
            ("V2", lk.v2 * f.force_to_n, "N"),
            ("V3", lk.v3 * f.force_to_n, "N"),
            ("T", lk.t * moment_to_nm, "N*m"),
            ("M2", lk.m2 * moment_to_nm, "N*m"),
            ("M3", lk.m3 * moment_to_nm, "N*m"),
        ] {
            push_top_peak(
                &mut link_peaks,
                Sap2000CriticalForcePeak {
                    element_id: lk.link_name.clone(),
                    element_kind: "link".to_string(),
                    component: comp.to_string(),
                    load_case: lk.load_case.clone(),
                    station_m: None,
                    step_num,
                    value: val,
                    abs_value: val.abs(),
                    unit: unit.to_string(),
                },
            );
        }
    }

    let mut area_peaks: BTreeMap<(String, String), Sap2000CriticalForcePeak> = BTreeMap::new();
    for ar in &raw.area_force_rows {
        let step_num = (ar.step_num != 0.0).then_some(ar.step_num);
        for (comp, val, unit) in [
            ("F11", ar.f11 * force_per_len_to_nm, "N/m"),
            ("F22", ar.f22 * force_per_len_to_nm, "N/m"),
            ("F12", ar.f12 * force_per_len_to_nm, "N/m"),
            ("M11", ar.m11 * moment_per_len_to_nmm, "N*m/m"),
            ("M22", ar.m22 * moment_per_len_to_nmm, "N*m/m"),
            ("M12", ar.m12 * moment_per_len_to_nmm, "N*m/m"),
            ("V13", ar.v13 * force_per_len_to_nm, "N/m"),
            ("V23", ar.v23 * force_per_len_to_nm, "N/m"),
        ] {
            push_top_peak(
                &mut area_peaks,
                Sap2000CriticalForcePeak {
                    element_id: ar.area_name.clone(),
                    element_kind: "area".to_string(),
                    component: comp.to_string(),
                    load_case: ar.load_case.clone(),
                    station_m: None,
                    step_num,
                    value: val,
                    abs_value: val.abs(),
                    unit: unit.to_string(),
                },
            );
        }
    }

    let omitted_sections = if ctx.include_element_forces {
        Vec::new()
    } else {
        vec![
            "frame_forces".to_string(),
            "area_forces".to_string(),
            "link_forces".to_string(),
            "critical_element_envelopes".to_string(),
        ]
    };
    let critical_element_envelopes = if ctx.include_element_forces {
        Sap2000CriticalElementEnvelopes {
            included: true,
            omitted_reason: None,
            frames: collect_top_n_peaks(frame_peaks, top_n),
            links: collect_top_n_peaks(link_peaks, top_n),
            areas: collect_top_n_peaks(area_peaks, top_n),
        }
    } else {
        Sap2000CriticalElementEnvelopes {
            included: false,
            omitted_reason: Some("Omitted because include_element_forces=false.".to_string()),
            frames: Vec::new(),
            links: Vec::new(),
            areas: Vec::new(),
        }
    };

    Ok(Sap2000CompactAnalysisSummary {
        schema_version: SAP2000_ANALYSIS_SUMMARY_SCHEMA_VERSION.to_string(),
        detail_level: ctx.detail_level,
        element_forces_included: ctx.include_element_forces,
        omitted_sections,
        solver_and_equilibrium,
        self_weight_equilibrium,
        modal_table,
        story_tower_envelopes,
        time_history_envelopes,
        critical_element_envelopes,
        raw_output_file: ctx.raw_output_file.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sap2000_extensions::{
        Sap2000RawAreaForceShellRow, Sap2000RawBaseReactRow, Sap2000RawFrameForceRow,
        Sap2000RawJointAccAbsRow, Sap2000RawJointDisplRow, Sap2000RawJointReactRow,
        Sap2000RawLinkForceRow, Sap2000RawModalPeriodRow,
    };
    use std::collections::BTreeMap;

    #[test]
    fn sap2000_log_parser_and_compact_5_section_summary_work() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "cemp_sap_log_{}_{:?}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&tmp_dir).unwrap();
        let sdb_path = tmp_dir.join("r06_twin.sdb");
        std::fs::write(&sdb_path, b"dummy sdb").unwrap();
        let log_path = tmp_dir.join("r06_twin.LOG");
        std::fs::write(
            &log_path,
            " NUMBER OF EQUILIBRIUM EQUATIONS        =       18036\n\
             NUMBER OF NEGATIVE STIFFNESS EIGENVALUES =          2\n\
            * * * WARNING * * *\n\
            THE STRUCTURE IS UNSTABLE OR ILL-CONDITIONED AT JOINT 2045 RZ\n",
        )
        .unwrap();

        let verbatim = format!(r"\\?\{}", sdb_path.to_string_lossy());
        let parsed = parse_sap2000_solver_log_file(&verbatim).expect("log file parsed");
        assert_eq!(parsed.equilibrium_equations, Some(18036));
        assert_eq!(parsed.negative_eigenvalues, Some(2));
        assert!(parsed.log_sha256.as_ref().is_some_and(|h| h.len() == 64));
        assert!(!parsed.log_file.as_ref().unwrap().starts_with(r"\\?\"));
        assert!(!parsed.warnings.is_empty());
        assert!(!parsed.mechanisms.is_empty());

        let mut coords = BTreeMap::new();
        coords.insert("A0".to_string(), [-1.0, 0.0, 0.0]);
        coords.insert("A1".to_string(), [-1.0, 0.0, 1.0]);
        coords.insert("B0".to_string(), [1.0, 0.0, 0.0]);
        coords.insert("B1".to_string(), [1.0, 0.0, 1.0]);

        let mut towers = BTreeMap::new();
        towers.insert("A0".to_string(), "TowerA".to_string());
        towers.insert("A1".to_string(), "TowerA".to_string());
        towers.insert("B0".to_string(), "TowerB".to_string());
        towers.insert("B1".to_string(), "TowerB".to_string());

        let raw = Sap2000RawResultsSnapshot {
            model_file: verbatim,
            present_eunits_code: 5, // kN, mm, C
            program_version: Some("26.2.0".to_string()),
            oapi_version: Some(2.006),
            joint_displ_rows: vec![
                Sap2000RawJointDisplRow {
                    joint_name: "A0".into(),
                    load_case: "TH-X".into(),
                    step_type: Some("StepByStep".into()),
                    step_num: 0.5,
                    u1: 0.0,
                    u2: 0.0,
                    u3: 0.0,
                    r1: 0.0,
                    r2: 0.0,
                    r3: 0.0,
                },
                Sap2000RawJointDisplRow {
                    joint_name: "A1".into(),
                    load_case: "TH-X".into(),
                    step_type: Some("StepByStep".into()),
                    step_num: 0.5,
                    u1: 10.0, // 10 mm -> drift 0.01/1.0 = 0.01
                    u2: 0.0,
                    u3: 0.0,
                    r1: 0.0,
                    r2: 0.0,
                    r3: 0.0,
                },
            ],
            joint_react_rows: vec![Sap2000RawJointReactRow {
                joint_name: "A0".into(),
                load_case: "DEAD".into(),
                step_type: None,
                step_num: 0.0,
                f1: 0.0,
                f2: 0.0,
                f3: 9.80665, // 9.80665 kN = 1000 kg * g
                m1: 0.0,
                m2: 0.0,
                m3: 0.0,
            }],
            base_react_rows: vec![
                Sap2000RawBaseReactRow {
                    load_case: "DEAD".into(),
                    step_type: None,
                    step_num: 0.0,
                    fx: 0.0,
                    fy: 0.0,
                    fz: 9.80665,
                    mx: 0.0,
                    my: 0.0,
                    mz: 0.0,
                },
                Sap2000RawBaseReactRow {
                    load_case: "TH-X".into(),
                    step_type: Some("StepByStep".into()),
                    step_num: 0.5,
                    fx: -12.5,
                    fy: 0.5,
                    fz: 9.8,
                    mx: 0.0,
                    my: 0.0,
                    mz: 0.0,
                },
            ],
            frame_force_rows: vec![Sap2000RawFrameForceRow {
                frame_name: "C1".into(),
                station: 0.0,
                load_case: "TH-X".into(),
                step_type: Some("StepByStep".into()),
                step_num: 0.5,
                p: -25.0,
                v2: 5.0,
                v3: 1.0,
                t: 0.1,
                m2: 200.0,
                m3: 1500.0,
            }],
            area_force_rows: vec![Sap2000RawAreaForceShellRow {
                area_name: "SH1".into(),
                point_elm: "1".into(),
                load_case: "TH-X".into(),
                step_type: None,
                step_num: 0.5,
                f11: 12.0,
                f22: 3.0,
                f12: 1.0,
                m11: 0.5,
                m22: 0.2,
                m12: 0.1,
                v13: 2.0,
                v23: 1.0,
            }],
            link_force_rows: vec![Sap2000RawLinkForceRow {
                link_name: "L1".into(),
                point_elm: "A1".into(),
                load_case: "TH-X".into(),
                step_type: Some("StepByStep".into()),
                step_num: 0.5,
                p: 8.5,
                v2: 1.2,
                v3: 0.4,
                t: 0.0,
                m2: 100.0,
                m3: 200.0,
            }],
            modal_period_rows: vec![Sap2000RawModalPeriodRow {
                load_case: "MODAL".into(),
                mode_num: 1,
                period_s: 0.45,
                frequency_hz: 2.222,
                circ_freq_rad_s: 13.96,
                eigen_value: 194.9,
                ux: 0.78,
                uy: 0.02,
                uz: 0.0,
                sum_ux: 0.78,
                sum_uy: 0.02,
                sum_uz: 0.0,
                rx: 0.01,
                ry: 0.15,
                rz: 0.05,
                sum_rx: 0.01,
                sum_ry: 0.15,
                sum_rz: 0.05,
            }],
            mode_shape_rows: vec![],
            joint_acc_abs_rows: vec![Sap2000RawJointAccAbsRow {
                joint_name: "A1".into(),
                load_case: "TH-X".into(),
                step_type: Some("StepByStep".into()),
                step_num: 0.5,
                u1: 4903.325, // 0.5 g in mm/s2
                u2: 0.0,
                u3: 0.0,
                r1: 0.0,
                r2: 0.0,
                r3: 0.0,
            }],
        };

        let ctx = Sap2000SummaryInputContext {
            sdb_sha256: Some("a".repeat(64)),
            detail_level: Sap2000ResultsDetailLevel::Summary,
            include_element_forces: true,
            log_summary: Some(parsed),
            cases: vec![Sap2000SummaryCaseStatus {
                case_name: "TH-X".into(),
                status_code: 4,
                status_label: "Finished".into(),
                run_flag: true,
            }],
            mass_sources: vec![],
            mass_summary: Some(Sap2000MassSummary {
                total_structure_mass_kg: 800.0,
                total_added_nodal_mass_kg: 200.0,
                total_mass_kg: 1000.0,
                center_of_mass_m: Some([0.0, 0.0, 0.8]),
                source: "test".into(),
            }),
            joint_coords_m: coords,
            joint_towers: towers,
            top_critical_count: 5,
            raw_output_file: None,
        };

        let summary = build_sap2000_compact_analysis_summary(&raw, &ctx).expect("summary built");
        assert!(summary.element_forces_included);
        assert!(summary.omitted_sections.is_empty());
        assert!(summary.critical_element_envelopes.included);
        assert_eq!(
            summary.schema_version,
            SAP2000_ANALYSIS_SUMMARY_SCHEMA_VERSION
        );
        assert_eq!(
            summary
                .solver_and_equilibrium
                .negative_stiffness_eigenvalues,
            Some(2)
        );
        assert!(
            (summary.self_weight_equilibrium[0]
                .relative_equilibrium_error
                .unwrap())
            .abs()
                < 1e-9
        );
        assert_eq!(summary.modal_table.len(), 1);
        assert!((summary.modal_table[0].sum_ux - 0.78).abs() < 1e-12);
        assert_eq!(summary.time_history_envelopes.len(), 1);
        assert!((summary.time_history_envelopes[0].max_base_shear_x_n - 12_500.0).abs() < 1e-6);
        assert!(
            (summary.time_history_envelopes[0]
                .max_roof_abs_acc_x_g
                .unwrap()
                - 0.5)
                .abs()
                < 1e-6
        );
        assert!(!summary.critical_element_envelopes.frames.is_empty());
        assert!(!summary.critical_element_envelopes.links.is_empty());
        assert!(!summary.critical_element_envelopes.areas.is_empty());

        let mut omitted_ctx = ctx;
        omitted_ctx.include_element_forces = false;
        let omitted_summary =
            build_sap2000_compact_analysis_summary(&raw, &omitted_ctx).expect("omitted summary");
        assert!(!omitted_summary.element_forces_included);
        assert!(!omitted_summary.critical_element_envelopes.included);
        assert!(omitted_summary
            .critical_element_envelopes
            .omitted_reason
            .as_deref()
            .is_some_and(|r| r.contains("include_element_forces=false")));
        assert!(omitted_summary
            .omitted_sections
            .contains(&"critical_element_envelopes".to_string()));
        assert!(omitted_summary.critical_element_envelopes.frames.is_empty());
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
