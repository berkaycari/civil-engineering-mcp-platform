//! `SAP-H6` — Typed analysis case definitions, dependency DAG ordering, license tier
//! enforcement, and distinct solver outcome classification.

use crate::sap2000_hardening::h0_inventory::Sap2000LicenseTier;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Supported SAP2000 analysis case types (`SAP-H6`).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Sap2000CaseKind {
    StaticLinear,
    ModalEigen,
    ModalRitz,
    ResponseSpectrum,
    TimeHistoryLinearModal,
    TimeHistoryLinearDirect,
    Buckling,
    StaticNonlinearPushover,
    TimeHistoryNonlinearDirect,
}

/// Nonlinear static/pushover load vs displacement control mode.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Sap2000NonlinearControlMode {
    ForceControlled,
    DisplacementControlled {
        monitor_joint: String,
        monitor_dof: String,
        target_disp_m: f64,
    },
}

/// Typed native SAP2000 analysis case definition (`SAP-H6`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000CaseDefinitionSpec {
    pub case_name: String,
    pub kind: Sap2000CaseKind,
    #[serde(default)]
    pub prerequisites: Vec<String>,
    #[serde(default)]
    pub load_patterns_and_scales: BTreeMap<String, f64>,
    #[serde(default)]
    pub direction_axis: Option<String>,
    #[serde(default)]
    pub gravity_scale_mps2: Option<f64>,
    #[serde(default)]
    pub damping_ratio: Option<f64>,
    #[serde(default)]
    pub modal_combination: Option<String>,
    #[serde(default)]
    pub directional_combination: Option<String>,
    #[serde(default)]
    pub time_step_s: Option<f64>,
    #[serde(default)]
    pub num_steps: Option<u32>,
    #[serde(default)]
    pub convergence_tol: Option<f64>,
    #[serde(default)]
    pub max_iterations: Option<u32>,
    #[serde(default)]
    pub nonlinear_control: Option<Sap2000NonlinearControlMode>,
    #[serde(default)]
    pub p_delta_enabled: bool,
    pub target_build: String,
    pub oapi_version: String,
}

impl Sap2000CaseDefinitionSpec {
    /// Validates finite numerical settings, positive step sizes, and physical damping bounds.
    pub fn validate(&self) -> Result<(), String> {
        if self.case_name.trim().is_empty() {
            return Err("case_name must be non-empty".to_string());
        }
        for (pat, scale) in &self.load_patterns_and_scales {
            if pat.trim().is_empty() || !scale.is_finite() {
                return Err(format!(
                    "Case '{}' has invalid load pattern/scale '{}'",
                    self.case_name, pat
                ));
            }
        }
        if let Some(d) = self.damping_ratio {
            if !d.is_finite() || !(0.0..1.0).contains(&d) {
                return Err(format!(
                    "Case '{}' damping_ratio {d} must be in [0, 1)",
                    self.case_name
                ));
            }
        }
        if let Some(dt) = self.time_step_s {
            if !dt.is_finite() || dt <= 0.0 {
                return Err(format!(
                    "Case '{}' time_step_s must be finite > 0",
                    self.case_name
                ));
            }
        }
        if let Some(tol) = self.convergence_tol {
            if !tol.is_finite() || tol <= 0.0 {
                return Err(format!(
                    "Case '{}' convergence_tol must be finite > 0",
                    self.case_name
                ));
            }
        }
        if let Some(Sap2000NonlinearControlMode::DisplacementControlled {
            monitor_joint,
            target_disp_m,
            ..
        }) = &self.nonlinear_control
        {
            if monitor_joint.trim().is_empty()
                || !target_disp_m.is_finite()
                || *target_disp_m == 0.0
            {
                return Err(format!(
                    "Case '{}' displacement control requires non-empty joint and non-zero finite target_disp_m",
                    self.case_name
                ));
            }
        }
        Ok(())
    }
}

/// Returns the minimum CSI SAP2000 license tier required for a case kind.
pub fn required_license_tier_for_case(kind: Sap2000CaseKind) -> Sap2000LicenseTier {
    match kind {
        Sap2000CaseKind::StaticLinear | Sap2000CaseKind::ModalEigen => Sap2000LicenseTier::Basic,
        Sap2000CaseKind::ModalRitz
        | Sap2000CaseKind::ResponseSpectrum
        | Sap2000CaseKind::TimeHistoryLinearModal
        | Sap2000CaseKind::TimeHistoryLinearDirect => Sap2000LicenseTier::Plus,
        Sap2000CaseKind::Buckling | Sap2000CaseKind::StaticNonlinearPushover => {
            Sap2000LicenseTier::Advanced
        }
        Sap2000CaseKind::TimeHistoryNonlinearDirect => Sap2000LicenseTier::Ultimate,
    }
}

/// Checks whether the host's active license tier entitles every requested case.
pub fn check_case_license_entitlement(
    active_tier: Sap2000LicenseTier,
    cases: &[Sap2000CaseDefinitionSpec],
) -> Result<(), String> {
    for c in cases {
        let needed = required_license_tier_for_case(c.kind);
        if active_tier < needed {
            return Err(format!(
                "Case '{}' ({:?}) requires {:?} tier, but host reports {:?}",
                c.case_name, c.kind, needed, active_tier
            ));
        }
    }
    Ok(())
}

/// Resolves deterministic topological execution order across case prerequisites,
/// failing on missing prerequisites or dependency cycles.
pub fn resolve_case_execution_order(
    cases: &[Sap2000CaseDefinitionSpec],
) -> Result<Vec<String>, String> {
    let mut by_name: BTreeMap<&str, &Sap2000CaseDefinitionSpec> = BTreeMap::new();
    for c in cases {
        c.validate()?;
        if by_name.insert(c.case_name.as_str(), c).is_some() {
            return Err(format!("Duplicate analysis case '{}'", c.case_name));
        }
    }

    let mut indegree: BTreeMap<&str, usize> = BTreeMap::new();
    let mut dependents: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for c in cases {
        indegree.entry(c.case_name.as_str()).or_insert(0);
        for prereq in &c.prerequisites {
            if !by_name.contains_key(prereq.as_str()) {
                return Err(format!(
                    "Case '{}' depends on missing prerequisite case '{}'",
                    c.case_name, prereq
                ));
            }
            *indegree.entry(c.case_name.as_str()).or_insert(0) += 1;
            dependents
                .entry(prereq.as_str())
                .or_default()
                .push(c.case_name.as_str());
        }
    }

    let mut queue: VecDeque<&str> = indegree
        .iter()
        .filter(|(_, &deg)| deg == 0)
        .map(|(&name, _)| name)
        .collect();
    let mut order = Vec::with_capacity(cases.len());
    let mut visited = BTreeSet::new();

    while let Some(cur) = queue.pop_front() {
        if !visited.insert(cur) {
            continue;
        }
        order.push(cur.to_string());
        if let Some(children) = dependents.get(cur) {
            let mut sorted_children = children.clone();
            sorted_children.sort_unstable();
            for ch in sorted_children {
                if let Some(deg) = indegree.get_mut(ch) {
                    *deg = deg.saturating_sub(1);
                    if *deg == 0 {
                        queue.push_back(ch);
                    }
                }
            }
        }
    }

    if order.len() != cases.len() {
        return Err("Cyclic prerequisite dependency detected among analysis cases".to_string());
    }
    Ok(order)
}

/// Distinct solver outcome taxonomy (`SAP-H6`).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Sap2000SolveOutcomeKind {
    CompletedClean,
    CompletedWithWarnings,
    UnconvergedIncrements,
    NumericalInstability,
    FailedMissingInput,
}

/// Diagnostic solve outcome classification report (`SAP-H6`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000SolveOutcomeReport {
    pub case_name: String,
    pub outcome: Sap2000SolveOutcomeKind,
    pub attempted_steps: u32,
    pub converged_steps: u32,
    pub negative_eigenvalues: usize,
    pub mechanisms: Vec<String>,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
    pub eligible_for_design: bool,
}

/// Classifies native solver diagnostics into distinct outcome categories so unconverged,
/// unstable, missing-input, and warning-bearing runs are never conflated.
#[allow(clippy::too_many_arguments)]
pub fn classify_solve_outcome(
    case_name: &str,
    status_code: i32,
    attempted_steps: u32,
    converged_steps: u32,
    negative_eigenvalues: usize,
    mechanisms: &[String],
    warnings: &[String],
    errors: &[String],
) -> Sap2000SolveOutcomeReport {
    let err_joined = errors.join(" ").to_ascii_lowercase();
    let outcome = if !mechanisms.is_empty()
        || negative_eigenvalues > 0
        || err_joined.contains("instability")
        || err_joined.contains("singular")
    {
        Sap2000SolveOutcomeKind::NumericalInstability
    } else if err_joined.contains("missing")
        || err_joined.contains("not found")
        || err_joined.contains("undefined")
    {
        Sap2000SolveOutcomeKind::FailedMissingInput
    } else if converged_steps < attempted_steps || !errors.is_empty() || status_code != 4 {
        Sap2000SolveOutcomeKind::UnconvergedIncrements
    } else if !warnings.is_empty() {
        Sap2000SolveOutcomeKind::CompletedWithWarnings
    } else {
        Sap2000SolveOutcomeKind::CompletedClean
    };

    let eligible_for_design = matches!(
        outcome,
        Sap2000SolveOutcomeKind::CompletedClean | Sap2000SolveOutcomeKind::CompletedWithWarnings
    );

    Sap2000SolveOutcomeReport {
        case_name: case_name.to_string(),
        outcome,
        attempted_steps,
        converged_steps,
        negative_eigenvalues,
        mechanisms: mechanisms.to_vec(),
        warnings: warnings.to_vec(),
        errors: errors.to_vec(),
        eligible_for_design,
    }
}
