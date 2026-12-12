//! Mass/stock reconciliation, competition rule auditing, and R-version diffing for DASK models (`H8`).

use crate::error::DaskError;
use crate::schema::{DaskModel, DaskSchemaVersion};
use crate::validation::validate_dask_model;
use cemp_structural::InputProvenanceStatus;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// DASK 2026 competition net mass threshold (1,000 g limit; 1,000-1,300 g penalty; >1,300 g DQ).
pub const DASK_NET_MASS_LIMIT_G: f64 = 1_000.0;
pub const DASK_NET_MASS_DQ_LIMIT_G: f64 = 1_300.0;
pub const DASK_MAX_FULL_RODS: usize = 300;
pub const DASK_MAX_FULL_SHEETS: usize = 40;
pub const DASK_BASE_MARGIN_MIN_MM: f64 = 25.0;
pub const DASK_WALL_MIN_SPAN_MM: f64 = 30.0;
pub const DASK_WALL_MAX_SPAN_MM: f64 = 70.0;

/// Options controlling nominal/measured density & adhesive reconciliation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DaskMassReconciliationOptions {
    /// Low/nominal/high balsa density assumption (`kg/m^3`) when measured weights are absent.
    #[serde(default = "default_low_density_kg_m3")]
    pub low_density_kg_m3: f64,
    #[serde(default = "default_nominal_density_kg_m3")]
    pub nominal_density_kg_m3: f64,
    #[serde(default = "default_high_density_kg_m3")]
    pub high_density_kg_m3: f64,
    /// Optional explicit measured balsa density override (`kg/m^3`) backed by lab sample provenance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measured_density_kg_m3: Option<f64>,
    /// Adhesive allowance per `36 mm^2` contact zone (grams).
    #[serde(default = "default_adhesive_per_36mm2_g")]
    pub adhesive_per_36mm2_g: f64,
    /// Fixed glue reserve + label allowance in grams.
    #[serde(default = "default_glue_reserve_g")]
    pub glue_reserve_g: f64,
    #[serde(default = "default_label_allowance_g")]
    pub label_allowance_g: f64,
    /// Saw/blade kerf loss per cut (`mm`).
    #[serde(default = "default_kerf_mm")]
    pub kerf_mm: f64,
}

fn default_low_density_kg_m3() -> f64 {
    120.0
}
fn default_nominal_density_kg_m3() -> f64 {
    160.0
}
fn default_high_density_kg_m3() -> f64 {
    220.0
}
fn default_adhesive_per_36mm2_g() -> f64 {
    0.01
}
fn default_glue_reserve_g() -> f64 {
    5.0
}
fn default_label_allowance_g() -> f64 {
    5.0
}
fn default_kerf_mm() -> f64 {
    1.5
}

impl Default for DaskMassReconciliationOptions {
    fn default() -> Self {
        Self {
            low_density_kg_m3: default_low_density_kg_m3(),
            nominal_density_kg_m3: default_nominal_density_kg_m3(),
            high_density_kg_m3: default_high_density_kg_m3(),
            measured_density_kg_m3: None,
            adhesive_per_36mm2_g: default_adhesive_per_36mm2_g(),
            glue_reserve_g: default_glue_reserve_g(),
            label_allowance_g: default_label_allowance_g(),
            kerf_mm: default_kerf_mm(),
        }
    }
}

/// Net mass bracket classification per DASK 2026 §5.12.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DaskMassComplianceBand {
    WithinLimit,
    PenaltyBand,
    DisqualifiedOver1300g,
}

/// Summary of `wallAssemblies` splice/continuity audit (`WALL-ASSEMBLY`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DaskWallAssemblyAudit {
    pub id: String,
    pub continuity_basis: String,
    pub part_count: usize,
    pub splice_joint_count: usize,
    pub has_joint_approval: bool,
    pub status: String,
}

/// Audit of `engineering-v1` `1.4.0` `designRelations` rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DaskDesignRelationsAudit {
    pub schema_version: String,
    pub total_relations: usize,
    pub applicable_relations: usize,
    pub families: Vec<String>,
    pub unresolved_references: Vec<String>,
}

/// Competition geometric/rule finding emitted without fabricated approvals.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DaskCompetitionRuleCheck {
    pub rule_id: String,
    pub status: String,
    pub detail: String,
}

/// Complete deterministic DASK mass, stock, and rule-compliance reconciliation report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DaskMassAndStockReport {
    pub schema_version: String,
    pub model_version: String,
    pub project_id: String,
    pub alternative_id: String,
    pub mass_provenance: InputProvenanceStatus,
    pub rod_count: usize,
    pub wall_panel_count: usize,
    pub gusset_panel_count: usize,
    pub total_rod_length_mm: f64,
    pub total_rod_volume_mm3: f64,
    pub total_panel_area_mm2: f64,
    pub total_panel_volume_mm3: f64,
    pub rod_mass_nominal_g: f64,
    pub panel_mass_nominal_g: f64,
    pub adhesive_and_reserves_g: f64,
    pub nominal_density_used_kg_m3: f64,
    pub joint_allowance_g: f64,
    pub glue_reserve_g: f64,
    pub label_allowance_g: f64,
    pub stock_estimate_method: String,
    pub net_mass_low_g: f64,
    pub net_mass_nominal_g: f64,
    pub net_mass_high_g: f64,
    pub nominal_compliance_band: DaskMassComplianceBand,
    pub high_estimate_compliance_band: DaskMassComplianceBand,
    pub estimated_full_rods_required: usize,
    pub max_full_rods_allowed: usize,
    pub estimated_full_sheets_required: usize,
    pub max_full_sheets_allowed: usize,
    pub stock_within_limits: bool,
    pub measured_part_count: usize,
    pub estimated_or_unknown_part_count: usize,
    pub wall_assembly_audits: Vec<DaskWallAssemblyAudit>,
    pub design_relations_audit: DaskDesignRelationsAudit,
    pub rule_checks: Vec<DaskCompetitionRuleCheck>,
    pub eligible_for_engineering_checked: bool,
}

/// Column or shear-wall difference detected between two DASK revisions (e.g., `R04` vs `R05`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DaskLayoutDeltaItem {
    pub element_id: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidate_summary: Option<String>,
    pub delta_type: String,
}

/// Quantitative comparison between a baseline (`R04`) and candidate (`R05`) DASK model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DaskRevisionComparisonReport {
    pub baseline_version: String,
    pub candidate_version: String,
    pub baseline_part_count: usize,
    pub candidate_part_count: usize,
    pub baseline_node_count: usize,
    pub candidate_node_count: usize,
    pub baseline_rod_length_mm: f64,
    pub candidate_rod_length_mm: f64,
    pub rod_length_delta_mm: f64,
    pub baseline_panel_area_mm2: f64,
    pub candidate_panel_area_mm2: f64,
    pub panel_area_delta_mm2: f64,
    pub baseline_net_mass_nominal_g: f64,
    pub candidate_net_mass_nominal_g: f64,
    pub net_mass_delta_g: f64,
    pub moved_or_changed_column_lines: Vec<DaskLayoutDeltaItem>,
    pub moved_or_changed_walls: Vec<DaskLayoutDeltaItem>,
}

fn validate_opts(opts: &DaskMassReconciliationOptions) -> Result<(), DaskError> {
    for (name, v) in [
        ("low_density_kg_m3", opts.low_density_kg_m3),
        ("nominal_density_kg_m3", opts.nominal_density_kg_m3),
        ("high_density_kg_m3", opts.high_density_kg_m3),
    ] {
        if !v.is_finite() || v <= 0.0 {
            return Err(DaskError::InvalidValue {
                entity: "reconciliation_options",
                id: name.into(),
                field: name.into(),
                reason: "must be finite and > 0".into(),
            });
        }
    }
    if opts.low_density_kg_m3 > opts.nominal_density_kg_m3
        || opts.nominal_density_kg_m3 > opts.high_density_kg_m3
    {
        return Err(DaskError::InvalidValue {
            entity: "reconciliation_options",
            id: "density_envelope".into(),
            field: "density".into(),
            reason: "must satisfy low <= nominal <= high".into(),
        });
    }
    if let Some(m) = opts.measured_density_kg_m3 {
        if !m.is_finite() || m <= 0.0 {
            return Err(DaskError::InvalidValue {
                entity: "reconciliation_options",
                id: "measured_density_kg_m3".into(),
                field: "measured_density_kg_m3".into(),
                reason: "must be finite and > 0".into(),
            });
        }
    }
    for (field, value) in [
        ("adhesive_per_36mm2_g", opts.adhesive_per_36mm2_g),
        ("glue_reserve_g", opts.glue_reserve_g),
        ("label_allowance_g", opts.label_allowance_g),
    ] {
        if !value.is_finite() || value < 0.0 {
            return Err(DaskError::InvalidValue {
                entity: "reconciliation_options",
                id: field.into(),
                field: field.into(),
                reason: "must be finite and >= 0".into(),
            });
        }
    }
    if !opts.kerf_mm.is_finite() || opts.kerf_mm < 0.0 {
        return Err(DaskError::InvalidValue {
            entity: "reconciliation_options",
            id: "kerf_mm".into(),
            field: "kerf_mm".into(),
            reason: "must be finite and >= 0".into(),
        });
    }
    Ok(())
}

fn classify_mass_band(mass_g: f64) -> DaskMassComplianceBand {
    if mass_g <= DASK_NET_MASS_LIMIT_G {
        DaskMassComplianceBand::WithinLimit
    } else if mass_g <= DASK_NET_MASS_DQ_LIMIT_G {
        DaskMassComplianceBand::PenaltyBand
    } else {
        DaskMassComplianceBand::DisqualifiedOver1300g
    }
}

fn polygon_area_3d_mm2(pts: &[[f64; 3]]) -> f64 {
    if pts.len() < 3 {
        return 0.0;
    }
    let p0 = pts[0];
    let mut sum = [0.0_f64; 3];
    for w in pts[1..].windows(2) {
        let a = [w[0][0] - p0[0], w[0][1] - p0[1], w[0][2] - p0[2]];
        let b = [w[1][0] - p0[0], w[1][1] - p0[1], w[1][2] - p0[2]];
        sum[0] += a[1] * b[2] - a[2] * b[1];
        sum[1] += a[2] * b[0] - a[0] * b[2];
        sum[2] += a[0] * b[1] - a[1] * b[0];
    }
    0.5 * (sum[0] * sum[0] + sum[1] * sum[1] + sum[2] * sum[2]).sqrt()
}

fn cross_sec_area_mm2(model: &DaskModel, section_id: Option<&str>) -> f64 {
    if let Some(sid) = section_id {
        if let Some(sec) = model.sections.iter().find(|s| s.id == sid) {
            return sec.breadth_mm * sec.depth_mm;
        }
    }
    36.0
}

fn audit_design_relations(
    model: &DaskModel,
    schema_version: DaskSchemaVersion,
) -> DaskDesignRelationsAudit {
    let part_ids: BTreeSet<&str> = model.parts.iter().map(|p| p.id.as_str()).collect();
    let col_ids: BTreeSet<&str> = model.column_lines.iter().map(|c| c.id.as_str()).collect();
    let joint_ids: BTreeSet<&str> = model.joints.iter().map(|j| j.id.as_str()).collect();
    let level_ids: BTreeSet<&str> = model.levels.iter().map(|l| l.id.as_str()).collect();

    let relations = model.design_relations.as_deref().unwrap_or(&[]);
    let mut applicable = 0usize;
    let mut families = BTreeSet::new();
    let mut unresolved = Vec::new();

    for rel in relations {
        if rel.applicable {
            applicable += 1;
        }
        families.insert(rel.family.clone());
        for pid in &rel.scope.part_ids {
            if !part_ids.contains(pid.as_str()) {
                unresolved.push(format!("{}: missing part '{}'", rel.id, pid));
            }
        }
        for cid in &rel.scope.column_line_ids {
            if !col_ids.contains(cid.as_str()) {
                unresolved.push(format!("{}: missing columnLine '{}'", rel.id, cid));
            }
        }
        for jid in &rel.scope.joint_ids {
            if !joint_ids.contains(jid.as_str()) {
                unresolved.push(format!("{}: missing joint '{}'", rel.id, jid));
            }
        }
        for lid in &rel.scope.level_ids {
            if !level_ids.contains(lid.as_str()) {
                unresolved.push(format!("{}: missing level '{}'", rel.id, lid));
            }
        }
    }

    DaskDesignRelationsAudit {
        schema_version: schema_version.as_str().to_string(),
        total_relations: relations.len(),
        applicable_relations: applicable,
        families: families.into_iter().collect(),
        unresolved_references: unresolved,
    }
}

/// Reconciles geometry-derived masses, balsa stocks (`300` rods, `40` sheets),
/// `wallAssemblies`, `designRelations`, and DASK 2026 competition rules.
pub fn reconcile_dask_mass_and_stock(
    model: &DaskModel,
    options: Option<&DaskMassReconciliationOptions>,
) -> Result<DaskMassAndStockReport, DaskError> {
    let schema_version = validate_dask_model(model)?;
    let opts = options.cloned().unwrap_or_default();
    validate_opts(&opts)?;

    let node_pos: BTreeMap<&str, [f64; 3]> = model
        .nodes
        .iter()
        .map(|n| (n.id.as_str(), n.position))
        .collect();

    let mut rod_count = 0usize;
    let mut wall_panel_count = 0usize;
    let mut gusset_panel_count = 0usize;
    let mut total_rod_length_mm = 0.0_f64;
    let mut total_rod_volume_mm3 = 0.0_f64;
    let mut total_panel_area_mm2 = 0.0_f64;
    let mut total_panel_volume_mm3 = 0.0_f64;
    let mut measured_part_count = 0usize;
    let mut estimated_or_unknown_part_count = 0usize;
    let mut bad_wall_spans = Vec::new();
    let mut bad_section_dims = Vec::new();

    for sec in &model.sections {
        if sec.material.eq_ignore_ascii_case("balsa")
            && ((sec.breadth_mm - 6.0).abs() > 1e-6 || (sec.depth_mm - 6.0).abs() > 1e-6)
        {
            bad_section_dims.push(format!(
                "{} ({}x{} mm)",
                sec.id, sec.breadth_mm, sec.depth_mm
            ));
        }
    }

    for part in &model.parts {
        if part.mass.basis.eq_ignore_ascii_case("measured")
            && part.mass.low_g.is_some()
            && part.mass.high_g.is_some()
        {
            measured_part_count += 1;
        } else {
            estimated_or_unknown_part_count += 1;
        }

        if part.kind == "rod" {
            rod_count += 1;
            let len_mm = match part.cut_length_mm {
                Some(l) if l > 0.0 => l,
                _ => {
                    let a = node_pos[part.node_a.as_deref().unwrap_or("")];
                    let b = node_pos[part.node_b.as_deref().unwrap_or("")];
                    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
                }
            };
            let area = cross_sec_area_mm2(model, part.section_id.as_deref());
            total_rod_length_mm += len_mm;
            total_rod_volume_mm3 += len_mm * area;
        } else {
            if part.role == "wall" {
                wall_panel_count += 1;
            } else {
                gusset_panel_count += 1;
            }
            let pts: Vec<[f64; 3]> = part
                .polygon_node_ids
                .iter()
                .filter_map(|id| node_pos.get(id.as_str()).copied())
                .collect();
            let area = polygon_area_3d_mm2(&pts);
            let t_mm = part.thickness_mm.unwrap_or(3.0);
            total_panel_area_mm2 += area;
            total_panel_volume_mm3 += area * t_mm;

            if part.role == "wall" && !pts.is_empty() {
                let min_x = pts.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
                let max_x = pts.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max);
                let min_y = pts.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
                let max_y = pts.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
                let plan_span = (max_x - min_x).hypot(max_y - min_y);
                if !(DASK_WALL_MIN_SPAN_MM - 1e-6..=DASK_WALL_MAX_SPAN_MM + 1e-6)
                    .contains(&plan_span)
                {
                    bad_wall_spans.push(format!("{} ({plan_span:.2} mm)", part.id));
                }
            }
        }
    }

    // `1 kg/m^3 = 1e-6 g/mm^3`
    let total_vol_mm3 = total_rod_volume_mm3 + total_panel_volume_mm3;
    let nominal_rho = opts
        .measured_density_kg_m3
        .unwrap_or(opts.nominal_density_kg_m3);
    let rod_mass_nominal_g = total_rod_volume_mm3 * nominal_rho * 1.0e-6;
    let panel_mass_nominal_g = total_panel_volume_mm3 * nominal_rho * 1.0e-6;
    let contact_count = model.joints.len().max(1) as f64;
    let adhesive_nom_g =
        contact_count * opts.adhesive_per_36mm2_g + opts.glue_reserve_g + opts.label_allowance_g;

    let net_mass_low_g =
        total_vol_mm3 * opts.low_density_kg_m3.min(nominal_rho) * 1.0e-6 + adhesive_nom_g * 0.5;
    let net_mass_nominal_g = rod_mass_nominal_g + panel_mass_nominal_g + adhesive_nom_g;
    let net_mass_high_g =
        total_vol_mm3 * opts.high_density_kg_m3.max(nominal_rho) * 1.0e-6 + adhesive_nom_g * 1.5;
    if !net_mass_high_g.is_finite() {
        return Err(DaskError::InvalidValue {
            entity: "reconciliation",
            id: model.project_id.clone(),
            field: "net_mass_high_g".into(),
            reason: "non-finite mass".into(),
        });
    }

    let rod_effective_len = total_rod_length_mm + (rod_count as f64) * opts.kerf_mm;
    let estimated_full_rods_required = ((rod_effective_len / 980.0).ceil() as usize).max(1);
    let estimated_full_sheets_required =
        (((total_panel_area_mm2 / 88_000.0).ceil()) as usize).max(1);
    let stock_within_limits = estimated_full_rods_required <= DASK_MAX_FULL_RODS
        && estimated_full_sheets_required <= DASK_MAX_FULL_SHEETS;

    let mass_provenance =
        if opts.measured_density_kg_m3.is_some() && estimated_or_unknown_part_count == 0 {
            InputProvenanceStatus::Measured
        } else {
            InputProvenanceStatus::Estimated
        };

    let wall_assembly_audits: Vec<DaskWallAssemblyAudit> = model
        .wall_assemblies
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .map(|wa| {
            let approved = wa.joint_approval.is_some()
                && !wa.continuity_basis.eq_ignore_ascii_case("geometric-only");
            DaskWallAssemblyAudit {
                id: wa.id.clone(),
                continuity_basis: wa.continuity_basis.clone(),
                part_count: wa.part_ids.len(),
                splice_joint_count: wa.splice_joint_ids.len(),
                has_joint_approval: wa.joint_approval.is_some(),
                status: if approved {
                    "APPROVED".into()
                } else {
                    "HUMAN_VALIDATION_REQUIRED".into()
                },
            }
        })
        .collect();

    let design_relations_audit = audit_design_relations(model, schema_version);

    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for n in &model.nodes {
        min_x = min_x.min(n.position[0]);
        max_x = max_x.max(n.position[0]);
        min_y = min_y.min(n.position[1]);
        max_y = max_y.max(n.position[1]);
    }
    let half_base = 250.0;
    let min_margin = [
        half_base - max_x.abs(),
        half_base - min_x.abs(),
        half_base - max_y.abs(),
        half_base - min_y.abs(),
    ]
    .into_iter()
    .fold(f64::INFINITY, f64::min);

    let mut rule_checks = vec![
        DaskCompetitionRuleCheck {
            rule_id: "DASK-MASS-1000G".into(),
            status: match classify_mass_band(net_mass_nominal_g) {
                DaskMassComplianceBand::WithinLimit => "PASS".into(),
                DaskMassComplianceBand::PenaltyBand => "WARNING_PENALTY_BAND".into(),
                DaskMassComplianceBand::DisqualifiedOver1300g => "FAIL_DQ".into(),
            },
            detail: format!(
                "Nominal net mass {net_mass_nominal_g:.2} g (range {net_mass_low_g:.2}..{net_mass_high_g:.2} g) vs 1,000 g limit"
            ),
        },
        DaskCompetitionRuleCheck {
            rule_id: "DASK-STOCK-300R-40S".into(),
            status: if stock_within_limits { "ESTIMATE_WITHIN_LIMITS" } else { "ESTIMATE_OVER_LIMITS" }.into(),
            detail: format!(
                "Estimated {estimated_full_rods_required}/{DASK_MAX_FULL_RODS} rods, {estimated_full_sheets_required}/{DASK_MAX_FULL_SHEETS} sheets"
            ),
        },
        DaskCompetitionRuleCheck {
            rule_id: "DASK-BASE-25MM-MARGIN".into(),
            status: if min_margin >= DASK_BASE_MARGIN_MIN_MM - 1e-6 {
                "PASS".into()
            } else {
                "FAIL".into()
            },
            detail: format!(
                "Minimum XY margin inside 500x500 mm base plate is {min_margin:.2} mm (required >= 25.00 mm)"
            ),
        },
        DaskCompetitionRuleCheck {
            rule_id: "DASK-WALL-SPAN-30-70MM".into(),
            status: if bad_wall_spans.is_empty() {
                "PASS".into()
            } else {
                "FAIL".into()
            },
            detail: if bad_wall_spans.is_empty() {
                format!("All {wall_panel_count} wall panels span within 30..70 mm")
            } else {
                format!("Out-of-range wall spans: {}", bad_wall_spans.join(", "))
            },
        },
        DaskCompetitionRuleCheck {
            rule_id: "DASK-SECTION-6X6".into(),
            status: if bad_section_dims.is_empty() {
                "PASS".into()
            } else {
                "FAIL".into()
            },
            detail: if bad_section_dims.is_empty() {
                "All balsa rod sections satisfy 6x6 mm rule".into()
            } else {
                format!("Non-conforming sections: {}", bad_section_dims.join(", "))
            },
        },
        DaskCompetitionRuleCheck {
            rule_id: "DASK-LAB-PROVENANCE".into(),
            status: if mass_provenance == InputProvenanceStatus::Measured {
                "MEASURED".into()
            } else {
                "ESTIMATED_ONLY_BLOCKED_FROM_CERTIFICATION".into()
            },
            detail: format!(
                "{measured_part_count} measured part(s), {estimated_or_unknown_part_count} estimated/unknown part(s); never auto-promoted"
            ),
        },
    ];

    if wall_assembly_audits.iter().any(|w| w.status != "APPROVED") {
        rule_checks.push(DaskCompetitionRuleCheck {
            rule_id: "DASK-WALL-ASSEMBLY-SPLICE".into(),
            status: "HUMAN_VALIDATION_REQUIRED".into(),
            detail: "One or more wallAssemblies use 'geometric-only' continuity without approved joint capacity".into(),
        });
    }

    Ok(DaskMassAndStockReport {
        schema_version: schema_version.as_str().to_string(),
        model_version: model.version.clone(),
        project_id: model.project_id.clone(),
        alternative_id: model.alternative_id.clone(),
        mass_provenance,
        rod_count,
        wall_panel_count,
        gusset_panel_count,
        total_rod_length_mm,
        total_rod_volume_mm3,
        total_panel_area_mm2,
        total_panel_volume_mm3,
        rod_mass_nominal_g,
        panel_mass_nominal_g,
        adhesive_and_reserves_g: adhesive_nom_g,
        nominal_density_used_kg_m3: nominal_rho,
        joint_allowance_g: contact_count * opts.adhesive_per_36mm2_g,
        glue_reserve_g: opts.glue_reserve_g,
        label_allowance_g: opts.label_allowance_g,
        stock_estimate_method: "aggregate length with kerf / 980 mm and area / 88000 mm2, minimum one each. No placement verified.".into(),
        net_mass_low_g,
        net_mass_nominal_g,
        net_mass_high_g,
        nominal_compliance_band: classify_mass_band(net_mass_nominal_g),
        high_estimate_compliance_band: classify_mass_band(net_mass_high_g),
        estimated_full_rods_required,
        max_full_rods_allowed: DASK_MAX_FULL_RODS,
        estimated_full_sheets_required,
        max_full_sheets_allowed: DASK_MAX_FULL_SHEETS,
        stock_within_limits,
        measured_part_count,
        estimated_or_unknown_part_count,
        wall_assembly_audits,
        design_relations_audit,
        rule_checks,
        eligible_for_engineering_checked: false,
    })
}

fn summarize_column_lines(model: &DaskModel) -> BTreeMap<String, (f64, f64, usize)> {
    let nodes: BTreeMap<&str, [f64; 3]> = model
        .nodes
        .iter()
        .map(|n| (n.id.as_str(), n.position))
        .collect();
    let parts: BTreeMap<&str, &crate::schema::DaskPart> =
        model.parts.iter().map(|p| (p.id.as_str(), p)).collect();
    let mut out = BTreeMap::new();
    for cl in &model.column_lines {
        if let Some(first_pid) = cl.part_ids.first() {
            if let Some(p) = parts.get(first_pid.as_str()) {
                if let Some(na) = p.node_a.as_deref().and_then(|k| nodes.get(k)) {
                    out.insert(cl.id.clone(), (na[0], na[1], cl.part_ids.len()));
                }
            }
        }
    }
    out
}

fn summarize_walls(model: &DaskModel) -> BTreeMap<String, (f64, f64, f64, f64)> {
    let nodes: BTreeMap<&str, [f64; 3]> = model
        .nodes
        .iter()
        .map(|n| (n.id.as_str(), n.position))
        .collect();
    let mut out = BTreeMap::new();
    for p in &model.parts {
        if p.role == "wall" && !p.polygon_node_ids.is_empty() {
            let pts: Vec<[f64; 3]> = p
                .polygon_node_ids
                .iter()
                .filter_map(|k| nodes.get(k.as_str()).copied())
                .collect();
            let min_x = pts.iter().map(|q| q[0]).fold(f64::INFINITY, f64::min);
            let max_x = pts.iter().map(|q| q[0]).fold(f64::NEG_INFINITY, f64::max);
            let min_y = pts.iter().map(|q| q[1]).fold(f64::INFINITY, f64::min);
            let max_y = pts.iter().map(|q| q[1]).fold(f64::NEG_INFINITY, f64::max);
            out.insert(p.id.clone(), (min_x, max_x, min_y, max_y));
        }
    }
    out
}

/// Compares two validated DASK models (e.g., `R04` vs `R05`) highlighting moved
/// columns, relocated shear walls, length/area changes, and net mass deltas.
pub fn compare_dask_models(
    baseline: &DaskModel,
    candidate: &DaskModel,
) -> Result<DaskRevisionComparisonReport, DaskError> {
    let b_rec = reconcile_dask_mass_and_stock(baseline, None)?;
    let c_rec = reconcile_dask_mass_and_stock(candidate, None)?;

    let b_cols = summarize_column_lines(baseline);
    let c_cols = summarize_column_lines(candidate);
    let all_col_ids: BTreeSet<&String> = b_cols.keys().chain(c_cols.keys()).collect();
    let mut moved_cols = Vec::new();
    for id in all_col_ids {
        match (b_cols.get(id), c_cols.get(id)) {
            (Some(b), Some(c)) => {
                if (b.0 - c.0).abs() > 1e-3 || (b.1 - c.1).abs() > 1e-3 || b.2 != c.2 {
                    moved_cols.push(DaskLayoutDeltaItem {
                        element_id: id.clone(),
                        kind: "columnLine".into(),
                        baseline_summary: Some(format!(
                            "xy=({:.2}, {:.2}), parts={}",
                            b.0, b.1, b.2
                        )),
                        candidate_summary: Some(format!(
                            "xy=({:.2}, {:.2}), parts={}",
                            c.0, c.1, c.2
                        )),
                        delta_type: "relocated_or_changed".into(),
                    });
                }
            }
            (Some(b), None) => moved_cols.push(DaskLayoutDeltaItem {
                element_id: id.clone(),
                kind: "columnLine".into(),
                baseline_summary: Some(format!("xy=({:.2}, {:.2}), parts={}", b.0, b.1, b.2)),
                candidate_summary: None,
                delta_type: "removed".into(),
            }),
            (None, Some(c)) => moved_cols.push(DaskLayoutDeltaItem {
                element_id: id.clone(),
                kind: "columnLine".into(),
                baseline_summary: None,
                candidate_summary: Some(format!("xy=({:.2}, {:.2}), parts={}", c.0, c.1, c.2)),
                delta_type: "added".into(),
            }),
            (None, None) => {}
        }
    }

    let b_walls = summarize_walls(baseline);
    let c_walls = summarize_walls(candidate);
    let all_wall_ids: BTreeSet<&String> = b_walls.keys().chain(c_walls.keys()).collect();
    let mut moved_walls = Vec::new();
    for id in all_wall_ids {
        match (b_walls.get(id), c_walls.get(id)) {
            (Some(b), Some(c)) => {
                if (b.0 - c.0).abs() > 1e-3
                    || (b.1 - c.1).abs() > 1e-3
                    || (b.2 - c.2).abs() > 1e-3
                    || (b.3 - c.3).abs() > 1e-3
                {
                    moved_walls.push(DaskLayoutDeltaItem {
                        element_id: id.clone(),
                        kind: "wall".into(),
                        baseline_summary: Some(format!(
                            "x=[{:.2}..{:.2}], y=[{:.2}..{:.2}]",
                            b.0, b.1, b.2, b.3
                        )),
                        candidate_summary: Some(format!(
                            "x=[{:.2}..{:.2}], y=[{:.2}..{:.2}]",
                            c.0, c.1, c.2, c.3
                        )),
                        delta_type: "relocated_or_resized".into(),
                    });
                }
            }
            (Some(b), None) => moved_walls.push(DaskLayoutDeltaItem {
                element_id: id.clone(),
                kind: "wall".into(),
                baseline_summary: Some(format!(
                    "x=[{:.2}..{:.2}], y=[{:.2}..{:.2}]",
                    b.0, b.1, b.2, b.3
                )),
                candidate_summary: None,
                delta_type: "removed".into(),
            }),
            (None, Some(c)) => moved_walls.push(DaskLayoutDeltaItem {
                element_id: id.clone(),
                kind: "wall".into(),
                baseline_summary: None,
                candidate_summary: Some(format!(
                    "x=[{:.2}..{:.2}], y=[{:.2}..{:.2}]",
                    c.0, c.1, c.2, c.3
                )),
                delta_type: "added".into(),
            }),
            (None, None) => {}
        }
    }

    Ok(DaskRevisionComparisonReport {
        baseline_version: baseline.version.clone(),
        candidate_version: candidate.version.clone(),
        baseline_part_count: baseline.parts.len(),
        candidate_part_count: candidate.parts.len(),
        baseline_node_count: baseline.nodes.len(),
        candidate_node_count: candidate.nodes.len(),
        baseline_rod_length_mm: b_rec.total_rod_length_mm,
        candidate_rod_length_mm: c_rec.total_rod_length_mm,
        rod_length_delta_mm: c_rec.total_rod_length_mm - b_rec.total_rod_length_mm,
        baseline_panel_area_mm2: b_rec.total_panel_area_mm2,
        candidate_panel_area_mm2: c_rec.total_panel_area_mm2,
        panel_area_delta_mm2: c_rec.total_panel_area_mm2 - b_rec.total_panel_area_mm2,
        baseline_net_mass_nominal_g: b_rec.net_mass_nominal_g,
        candidate_net_mass_nominal_g: c_rec.net_mass_nominal_g,
        net_mass_delta_g: c_rec.net_mass_nominal_g - b_rec.net_mass_nominal_g,
        moved_or_changed_column_lines: moved_cols,
        moved_or_changed_walls: moved_walls,
    })
}
