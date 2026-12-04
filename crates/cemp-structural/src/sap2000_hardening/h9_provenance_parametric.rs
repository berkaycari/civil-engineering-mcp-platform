//! `SAP-H9` — M11 canonical ID lineage, cross-solver alignment, typed DASK/general recipes
//! with quality gates, and bounded read-only-baseline parametric SAP2000 comparisons.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Existing CEMP bounded parameter sensitivity contract linked by parametric sweeps.
pub const SAP2000_SENSITIVITY_CONTRACT_ID: &str = "cemp.scientific.parameter_sensitivity_sweep.v1";

/// Canonical M11 cross-application entity identity mapping DXF, WBS, Excel, and SAP2000 (`SAP-H9`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000M11EntityLink {
    pub canonical_m11_id: String,
    pub dxf_handle: String,
    pub wbs_code: String,
    pub excel_row_ref: String,
    pub sap2000_object_id: String,
    pub sap2000_element_ids: Vec<String>,
}

/// Snapshot of an M11 + SAP2000 + Excel project revision.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000M11RevisionLineage {
    pub project_id: String,
    pub revision_id: String,
    pub model_sha256: String,
    pub excel_workbook_sha256: String,
    pub links: Vec<Sap2000M11EntityLink>,
    pub critical_metrics: BTreeMap<String, f64>,
    pub result_provenance_sha256: Option<String>,
}

/// Revision-impact reconciliation across two M11/SAP2000 project revisions (`SAP-H9`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000M11RevisionImpactReport {
    pub project_id: String,
    pub from_revision: String,
    pub to_revision: String,
    pub reconciled_entity_count: usize,
    pub missing_in_to_revision: Vec<String>,
    pub dependent_results_stale: bool,
    pub changed_metrics_abs: BTreeMap<String, f64>,
    pub blocked_reason: Option<String>,
}

/// Reconciles M11 canonical IDs and propagates stale-result detection between two revisions.
pub fn reconcile_m11_two_revisions(
    rev1: &Sap2000M11RevisionLineage,
    rev2: &Sap2000M11RevisionLineage,
    changed_m11_ids: &[String],
) -> Result<Sap2000M11RevisionImpactReport, String> {
    if rev1.project_id != rev2.project_id {
        return Err(format!(
            "Project ID mismatch: '{}' vs '{}'",
            rev1.project_id, rev2.project_id
        ));
    }
    let ids1: BTreeSet<&str> = rev1
        .links
        .iter()
        .map(|l| l.canonical_m11_id.as_str())
        .collect();
    let ids2: BTreeSet<&str> = rev2
        .links
        .iter()
        .map(|l| l.canonical_m11_id.as_str())
        .collect();

    let reconciled_entity_count = ids1.intersection(&ids2).count();
    let missing_in_to_revision: Vec<String> =
        ids1.difference(&ids2).map(|s| (*s).to_string()).collect();

    let mut changed_metrics_abs = BTreeMap::new();
    for (k, v1) in &rev1.critical_metrics {
        if let Some(v2) = rev2.critical_metrics.get(k) {
            if !v1.is_finite() || !v2.is_finite() {
                return Err(format!("Non-finite critical metric '{k}'"));
            }
            changed_metrics_abs.insert(k.clone(), (v2 - v1).abs());
        }
    }

    let model_changed = rev1.model_sha256 != rev2.model_sha256 || !changed_m11_ids.is_empty();
    let dependent_results_stale = model_changed
        && rev2.result_provenance_sha256.as_deref() == rev1.result_provenance_sha256.as_deref()
        && rev2.result_provenance_sha256.is_some();

    let blocked_reason = if dependent_results_stale {
        Some(
            "Source model changed while retaining old result provenance; reanalysis required."
                .to_string(),
        )
    } else {
        None
    };

    Ok(Sap2000M11RevisionImpactReport {
        project_id: rev1.project_id.clone(),
        from_revision: rev1.revision_id.clone(),
        to_revision: rev2.revision_id.clone(),
        reconciled_entity_count,
        missing_in_to_revision,
        dependent_results_stale,
        changed_metrics_abs,
        blocked_reason,
    })
}

/// Cross-solver pre-comparison alignment checklist (`SAP-H9`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000CrossSolverAlignmentCheck {
    pub units_aligned: bool,
    pub member_axes_aligned: bool,
    pub loads_aligned: bool,
    pub mesh_aligned: bool,
    pub material_aligned: bool,
    pub releases_aligned: bool,
    pub formulation_aligned: bool,
    pub reference_value: f64,
    pub sap2000_value: f64,
    pub rel_tol: f64,
    pub min_repro_artifact_ref: String,
}

impl Sap2000CrossSolverAlignmentCheck {
    /// Evaluates alignment preconditions before reporting cross-solver numerical parity.
    pub fn evaluate(&self) -> Result<(bool, f64, Option<String>), String> {
        if !self.reference_value.is_finite()
            || !self.sap2000_value.is_finite()
            || !self.rel_tol.is_finite()
            || self.rel_tol <= 0.0
        {
            return Err("Cross-solver values and rel_tol must be finite".to_string());
        }
        let all_aligned = self.units_aligned
            && self.member_axes_aligned
            && self.loads_aligned
            && self.mesh_aligned
            && self.material_aligned
            && self.releases_aligned
            && self.formulation_aligned;
        if !all_aligned {
            return Ok((
                false,
                f64::NAN,
                Some(format!(
                    "Unaligned formulation/axes/mesh before cross-solver comparison; inspect '{}'",
                    self.min_repro_artifact_ref
                )),
            ));
        }
        let denom = self.reference_value.abs().max(1e-12);
        let rel_dev = (self.sap2000_value - self.reference_value).abs() / denom;
        let passed = rel_dev <= self.rel_tol;
        let note = if passed {
            None
        } else {
            Some(format!(
                "Cross-solver deviation {rel_dev:.5} exceeds rel_tol {:.5}; repro '{}'",
                self.rel_tol, self.min_repro_artifact_ref
            ))
        };
        Ok((passed, rel_dev, note))
    }
}

/// Recipe kind distinguishing DASK calibration workflows from general structures.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Sap2000RecipeKind {
    DaskCalibration,
    GeneralStructure,
}

/// Typed engineering workflow recipe with physical material & accelerogram quality gates (`SAP-H9`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000WorkflowRecipe {
    pub recipe_id: String,
    pub kind: Sap2000RecipeKind,
    pub stages: Vec<String>,
    pub material_elastic_modulus_pa: f64,
    pub material_density_kg_m3: f64,
    pub accelerogram_dt_s: Option<f64>,
    pub accelerogram_sample_count: Option<usize>,
    pub human_review_signed_by: Option<String>,
}

impl Sap2000WorkflowRecipe {
    /// Enforces material and accelerogram input quality gates prior to solver dispatch.
    pub fn check_quality_gates(&self) -> Result<(), String> {
        if !self.material_elastic_modulus_pa.is_finite()
            || self.material_elastic_modulus_pa <= 0.0
            || !self.material_density_kg_m3.is_finite()
            || self.material_density_kg_m3 <= 0.0
        {
            return Err(format!(
                "Recipe '{}' failed physical material quality gate (E={}, rho={})",
                self.recipe_id, self.material_elastic_modulus_pa, self.material_density_kg_m3
            ));
        }
        if let Some(dt) = self.accelerogram_dt_s {
            let count = self.accelerogram_sample_count.unwrap_or(0);
            if !dt.is_finite() || dt <= 0.0 || dt > 0.05 || count < 10 {
                return Err(format!(
                    "Recipe '{}' failed accelerogram quality gate (dt={dt}, samples={count})",
                    self.recipe_id
                ));
            }
        }
        Ok(())
    }
}

/// Verified native metrics collected from an isolated SAP2000 parametric variant job.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000ParametricMetrics {
    pub total_mass_kg: f64,
    pub period_t1_s: f64,
    pub max_displacement_m: f64,
    pub base_shear_n: f64,
}

/// Bounded parametric variant input derived from a locked baseline revision (`SAP-H9`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000ParametricVariantInput {
    pub variant_id: String,
    pub label: String,
    pub parameter_diffs: BTreeMap<String, String>,
    pub isolated_model_sha256: String,
    pub observed_baseline_sha256_after: String,
    pub solve_completed: bool,
    pub metrics: Option<Sap2000ParametricMetrics>,
    pub failure_reason: Option<String>,
}

/// Ranked completed parametric variant row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000RankedVariantRow {
    pub rank: usize,
    pub variant_id: String,
    pub label: String,
    pub parameter_diffs: BTreeMap<String, String>,
    pub isolated_model_sha256: String,
    pub metrics: Sap2000ParametricMetrics,
    pub delta_disp_vs_baseline_m: f64,
}

/// Unranked failed or incomplete variant entry reported transparently (`SAP-H9`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000UnrankedFailedVariant {
    pub variant_id: String,
    pub label: String,
    pub parameter_diffs: BTreeMap<String, String>,
    pub isolated_model_sha256: String,
    pub failure_reason: String,
}

/// Bounded parametric comparison report anchored to one unchanged read-only baseline (`SAP-H9`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000ParametricComparisonReport {
    pub comparison_id: String,
    pub sensitivity_contract_id: String,
    pub baseline_revision_id: String,
    pub baseline_sha256: String,
    pub baseline_unchanged: bool,
    pub baseline_metrics: Sap2000ParametricMetrics,
    pub ranked_variants: Vec<Sap2000RankedVariantRow>,
    pub failed_variants: Vec<Sap2000UnrankedFailedVariant>,
}

/// Compares verified isolated SAP2000 variants against a locked read-only baseline,
/// rejecting baseline tampering and reporting failed variants without ranking them.
pub fn evaluate_parametric_comparison(
    comparison_id: impl Into<String>,
    baseline_revision_id: impl Into<String>,
    baseline_sha256: impl Into<String>,
    baseline_metrics: Sap2000ParametricMetrics,
    variants: &[Sap2000ParametricVariantInput],
) -> Result<Sap2000ParametricComparisonReport, String> {
    let base_sha = baseline_sha256.into();
    if base_sha.len() != 64 {
        return Err("baseline_sha256 must be a 64-char hex digest".to_string());
    }

    let mut completed_rows = Vec::new();
    let mut failed_variants = Vec::new();

    for v in variants {
        if v.observed_baseline_sha256_after != base_sha {
            return Err(format!(
                "Baseline hash mutated during variant '{}' (expected {}, observed {})",
                v.variant_id, base_sha, v.observed_baseline_sha256_after
            ));
        }
        if !v.solve_completed || v.metrics.is_none() {
            failed_variants.push(Sap2000UnrankedFailedVariant {
                variant_id: v.variant_id.clone(),
                label: v.label.clone(),
                parameter_diffs: v.parameter_diffs.clone(),
                isolated_model_sha256: v.isolated_model_sha256.clone(),
                failure_reason: v
                    .failure_reason
                    .clone()
                    .unwrap_or_else(|| "Solve failed or produced incomplete metrics".to_string()),
            });
            continue;
        }
        let m = v.metrics.clone().unwrap();
        if ![
            m.total_mass_kg,
            m.period_t1_s,
            m.max_displacement_m,
            m.base_shear_n,
        ]
        .iter()
        .all(|val| val.is_finite())
        {
            failed_variants.push(Sap2000UnrankedFailedVariant {
                variant_id: v.variant_id.clone(),
                label: v.label.clone(),
                parameter_diffs: v.parameter_diffs.clone(),
                isolated_model_sha256: v.isolated_model_sha256.clone(),
                failure_reason: "Non-finite metric observed in variant output".to_string(),
            });
            continue;
        }
        completed_rows.push((v, m));
    }

    completed_rows.sort_by(|a, b| {
        a.1.max_displacement_m
            .abs()
            .total_cmp(&b.1.max_displacement_m.abs())
            .then_with(|| a.0.variant_id.cmp(&b.0.variant_id))
    });

    let ranked_variants = completed_rows
        .into_iter()
        .enumerate()
        .map(|(idx, (v, m))| Sap2000RankedVariantRow {
            rank: idx + 1,
            variant_id: v.variant_id.clone(),
            label: v.label.clone(),
            parameter_diffs: v.parameter_diffs.clone(),
            isolated_model_sha256: v.isolated_model_sha256.clone(),
            delta_disp_vs_baseline_m: m.max_displacement_m - baseline_metrics.max_displacement_m,
            metrics: m,
        })
        .collect();

    Ok(Sap2000ParametricComparisonReport {
        comparison_id: comparison_id.into(),
        sensitivity_contract_id: SAP2000_SENSITIVITY_CONTRACT_ID.to_string(),
        baseline_revision_id: baseline_revision_id.into(),
        baseline_sha256: base_sha,
        baseline_unchanged: true,
        baseline_metrics,
        ranked_variants,
        failed_variants,
    })
}
