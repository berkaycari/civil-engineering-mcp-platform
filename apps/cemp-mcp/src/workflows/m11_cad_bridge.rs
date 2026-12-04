//! WF-06: Reviewable CAD-to-M11 Structural Interpretation Layer, Continuity Checks,
//! and Revision-2 Impact Invalidation.

use crate::workers::runtime::PersistentWorkerSlot;
use crate::workflows::m11::{
    handle_m11_workflow_apply, handle_m11_workflow_preview, M11ElementRole, M11ElementSpec,
    M11StorySpec, M11WorkflowApplyParams, M11WorkflowPreviewParams,
};
use crate::workflows::sap2000::{
    handle_sap2000_model_apply_with_slot, handle_sap2000_model_preview_with_slot,
    Sap2000ModelApplyParams, Sap2000ModelPreviewParams,
};
use cemp_dxf::cad_model::DxfCadEntityKind;
use cemp_dxf::raw_scan::compute_bytes_sha256;
use cemp_dxf::{
    query_dxf_entities, DxfDrawingUnits, DxfQueryRequest, DxfReadCoverageReport, DxfWorkflow,
};
use cemp_project::manifest::resolve_safe_workspace_path;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ValueOrigin {
    SourceObserved,
    ExplicitlySupplied,
    AssumedScenario,
    Unresolved,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CadLayerMappingRules {
    pub grid_layers: Vec<String>,
    pub column_layers: Vec<String>,
    pub shear_wall_layers: Vec<String>,
    pub beam_layers: Vec<String>,
    pub slab_layers: Vec<String>,
    pub excluded_layers: Vec<String>,
}

impl Default for CadLayerMappingRules {
    fn default() -> Self {
        Self {
            grid_layers: vec!["GRID".to_string(), "AKS".to_string()],
            column_layers: vec![
                "COL".to_string(),
                "CEMP_COLUMNS".to_string(),
                "KOLON".to_string(),
            ],
            shear_wall_layers: vec![
                "WALL".to_string(),
                "CEMP_WALLS".to_string(),
                "PERDE".to_string(),
            ],
            beam_layers: vec![
                "BEAM".to_string(),
                "CEMP_BEAMS".to_string(),
                "KIRIS".to_string(),
            ],
            slab_layers: vec![
                "SLAB".to_string(),
                "CEMP_SLABS".to_string(),
                "DOSEME".to_string(),
            ],
            excluded_layers: vec![
                "ANNO".to_string(),
                "DIM".to_string(),
                "TEXT".to_string(),
                "TITLEBLOCK".to_string(),
            ],
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct CadEngineeringInputs {
    #[serde(default)]
    pub unit_override: Option<String>,
    #[serde(default)]
    pub stories: Vec<M11StorySpec>,
    #[serde(default)]
    pub default_column_width_m: Option<f64>,
    #[serde(default)]
    pub default_column_depth_m: Option<f64>,
    #[serde(default)]
    pub default_beam_width_m: Option<f64>,
    #[serde(default)]
    pub default_beam_depth_m: Option<f64>,
    #[serde(default)]
    pub default_wall_thickness_m: Option<f64>,
    #[serde(default)]
    pub material_grade: Option<String>,
    #[serde(default)]
    pub support_restraint_mode: Option<String>,
    #[serde(default)]
    pub gravity_load_kn_m: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct InterpretedElementCandidate {
    pub canonical_id: String,
    pub role: M11ElementRole,
    pub story_level: u32,
    pub source_sha256: String,
    pub source_handle: String,
    pub source_layer: String,
    pub layout: String,
    pub mapping_rule_id: String,
    pub start_or_center_m: [f64; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_m: Option<[f64; 2]>,
    pub width_m: f64,
    pub depth_or_thickness_m: f64,
    pub geometry_origin: ValueOrigin,
    pub section_origin: ValueOrigin,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ContinuityIssue {
    pub issue_code: String,
    pub severity: String,
    pub story_level: u32,
    pub canonical_id: String,
    pub location_m: [f64; 2],
    pub description: String,
    pub impact: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct BatchedEngineeringQuestion {
    pub field: String,
    pub prompt_tr: String,
    pub prompt_en: String,
    pub blocking_for_solve: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CadInterpretationDraft {
    pub schema_version: String,
    pub source_dxf_file: String,
    pub source_sha256: String,
    pub coverage_report: DxfReadCoverageReport,
    pub candidates: Vec<InterpretedElementCandidate>,
    pub conflicts: Vec<String>,
    pub exclusions: Vec<String>,
    pub unclassified_handles: Vec<String>,
    pub continuity_issues: Vec<ContinuityIssue>,
    pub batched_questions: Vec<BatchedEngineeringQuestion>,
    pub ready_for_materialization: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CadRevisionBridgeDelta {
    pub rev1_sha256: String,
    pub rev2_sha256: String,
    pub changed_canonical_ids: Vec<String>,
    pub added_canonical_ids: Vec<String>,
    pub removed_canonical_ids: Vec<String>,
    pub invalidated_outputs: Vec<String>,
}

fn parse_unit_override(raw: Option<&str>) -> Result<Option<DxfDrawingUnits>, String> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(v) => match v.to_ascii_lowercase().as_str() {
            "mm" | "millimeters" => Ok(Some(DxfDrawingUnits::Millimeters)),
            "cm" | "centimeters" => Ok(Some(DxfDrawingUnits::Centimeters)),
            "m" | "meters" => Ok(Some(DxfDrawingUnits::Meters)),
            other => Err(format!("Unsupported unit_override '{other}'")),
        },
    }
}

fn matches_any_layer(layer: &str, patterns: &[String]) -> bool {
    patterns.iter().any(|p| p.eq_ignore_ascii_case(layer))
}

fn dist2d(a: [f64; 2], b: [f64; 2]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// Interprets a workspace DXF into reviewable structural candidates, continuity diagnostics,
/// and batched missing-input questions before M11 materialization.
pub fn interpret_cad_for_m11(
    workspace: &Path,
    source_dxf_rel: &str,
    rules: &CadLayerMappingRules,
    inputs: &CadEngineeringInputs,
    continuity_tol_m: f64,
) -> Result<CadInterpretationDraft, String> {
    let abs_dxf = resolve_safe_workspace_path(workspace, source_dxf_rel)
        .map_err(|e| format!("Invalid source_dxf_file '{source_dxf_rel}': {e}"))?;
    let bytes = fs::read(&abs_dxf)
        .map_err(|e| format!("Failed to read DXF '{}': {e}", abs_dxf.display()))?;
    let source_sha256 = compute_bytes_sha256(&bytes);
    let coverage = DxfWorkflow::inspect_coverage(&abs_dxf, 8, 5000, None)
        .map_err(|e| format!("DXF coverage inspection failed: {e}"))?;
    let unit_ov = parse_unit_override(inputs.unit_override.as_deref())?;

    let mut questions = Vec::new();
    if coverage.units.is_none() && unit_ov.is_none() {
        questions.push(BatchedEngineeringQuestion {
            field: "unit_override".to_string(),
            prompt_tr: "Çizim birimi belirsiz ($INSUNITS yok); birim belirtin (m / cm / mm).".to_string(),
            prompt_en: "Drawing units are unresolved ($INSUNITS missing); specify unit_override (m / cm / mm).".to_string(),
            blocking_for_solve: true,
        });
    }
    if inputs.stories.is_empty() {
        questions.push(BatchedEngineeringQuestion {
            field: "stories".to_string(),
            prompt_tr: "Kat kotlarını ve yüksekliklerini (M11StorySpec) belirtin.".to_string(),
            prompt_en: "Provide story elevations and story levels (M11StorySpec).".to_string(),
            blocking_for_solve: true,
        });
    }
    if inputs
        .material_grade
        .as_deref()
        .unwrap_or("")
        .trim()
        .is_empty()
    {
        questions.push(BatchedEngineeringQuestion {
            field: "material_grade".to_string(),
            prompt_tr: "Yapısal malzeme sınıfını belirtin (ör. C30 veya S355).".to_string(),
            prompt_en: "Specify structural material grade (e.g., C30 or S355).".to_string(),
            blocking_for_solve: true,
        });
    }
    if inputs
        .support_restraint_mode
        .as_deref()
        .unwrap_or("")
        .trim()
        .is_empty()
    {
        questions.push(BatchedEngineeringQuestion {
            field: "support_restraint_mode".to_string(),
            prompt_tr: "Mesnet koşulunu belirtin (ör. fixed / pinned).".to_string(),
            prompt_en: "Specify base support restraint condition (e.g., fixed / pinned)."
                .to_string(),
            blocking_for_solve: true,
        });
    }
    if inputs.gravity_load_kn_m.is_none() {
        questions.push(BatchedEngineeringQuestion {
            field: "gravity_load_kn_m".to_string(),
            prompt_tr: "Kiriş/döşeme tasarım yüklerini (kN/m) onaylayın.".to_string(),
            prompt_en: "Confirm gravity/live loads (kN/m) for structural analysis.".to_string(),
            blocking_for_solve: true,
        });
    }

    let query_res = query_dxf_entities(
        &abs_dxf,
        &DxfQueryRequest {
            unit_override: unit_ov,
            offset: Some(0),
            limit: Some(1500),
            ..Default::default()
        },
    )
    .map_err(|e| format!("DXF entity query failed: {e}"))?;

    let mut candidates = Vec::new();
    let mut conflicts = Vec::new();
    let mut exclusions = Vec::new();
    let mut unclassified_handles = Vec::new();
    let mut col_idx = 0usize;
    let mut wall_idx = 0usize;
    let mut beam_idx = 0usize;

    let story_levels: Vec<u32> = if inputs.stories.is_empty() {
        vec![1]
    } else {
        inputs.stories.iter().map(|s| s.story_level).collect()
    };

    for ent in &query_res.entities {
        let handle = ent.handle.clone().unwrap_or_else(|| "NOHANDLE".to_string());
        let layer = ent.layer.clone();

        if matches_any_layer(&layer, &rules.excluded_layers)
            || matches_any_layer(&layer, &rules.grid_layers)
        {
            exclusions.push(format!("{layer}:{handle}"));
            continue;
        }

        if matches_any_layer(&layer, &rules.column_layers) {
            let (cx, cy, w, d, sec_origin) = match &ent.kind {
                DxfCadEntityKind::LwPolyline { vertices, .. } if vertices.len() >= 4 => {
                    let min_x = vertices.iter().map(|v| v.x_m).fold(f64::INFINITY, f64::min);
                    let max_x = vertices
                        .iter()
                        .map(|v| v.x_m)
                        .fold(f64::NEG_INFINITY, f64::max);
                    let min_y = vertices.iter().map(|v| v.y_m).fold(f64::INFINITY, f64::min);
                    let max_y = vertices
                        .iter()
                        .map(|v| v.y_m)
                        .fold(f64::NEG_INFINITY, f64::max);
                    (
                        0.5 * (min_x + max_x),
                        0.5 * (min_y + max_y),
                        (max_x - min_x).max(0.1),
                        (max_y - min_y).max(0.1),
                        ValueOrigin::SourceObserved,
                    )
                }
                DxfCadEntityKind::Circle {
                    center, radius_m, ..
                } => (
                    center.x.value(),
                    center.y.value(),
                    radius_m * 2.0,
                    radius_m * 2.0,
                    ValueOrigin::SourceObserved,
                ),
                DxfCadEntityKind::Line { start, end, .. } => {
                    let w = inputs.default_column_width_m.unwrap_or(0.4);
                    let d = inputs.default_column_depth_m.unwrap_or(0.4);
                    let origin = if inputs.default_column_width_m.is_some() {
                        ValueOrigin::ExplicitlySupplied
                    } else {
                        ValueOrigin::Unresolved
                    };
                    (
                        0.5 * (start.x.value() + end.x.value()),
                        0.5 * (start.y.value() + end.y.value()),
                        w,
                        d,
                        origin,
                    )
                }
                _ => {
                    conflicts.push(format!(
                        "Column layer '{layer}' entity {handle} has unsupported geometry."
                    ));
                    continue;
                }
            };
            if sec_origin == ValueOrigin::Unresolved {
                questions.push(BatchedEngineeringQuestion {
                    field: "default_column_width_m".to_string(),
                    prompt_tr: format!("'{handle}' kolonu çizgisel; kolon kesit en/boy ölçüsünü belirtin."),
                    prompt_en: format!("Column '{handle}' lacks closed footprint; supply default_column_width_m/depth_m."),
                    blocking_for_solve: true,
                });
            }
            col_idx += 1;
            for &lvl in &story_levels {
                candidates.push(InterpretedElementCandidate {
                    canonical_id: format!("COL-L{lvl}-{col_idx:03}"),
                    role: M11ElementRole::Column,
                    story_level: lvl,
                    source_sha256: source_sha256.clone(),
                    source_handle: handle.clone(),
                    source_layer: layer.clone(),
                    layout: "Model".to_string(),
                    mapping_rule_id: "RULE_COLUMN_LAYER".to_string(),
                    start_or_center_m: [cx, cy],
                    end_m: None,
                    width_m: w,
                    depth_or_thickness_m: d,
                    geometry_origin: ValueOrigin::SourceObserved,
                    section_origin: sec_origin,
                });
            }
        } else if matches_any_layer(&layer, &rules.beam_layers) {
            if let DxfCadEntityKind::Line { start, end, .. } = &ent.kind {
                if dist2d(
                    [start.x.value(), start.y.value()],
                    [end.x.value(), end.y.value()],
                ) < 1e-4
                {
                    conflicts.push(format!(
                        "Degenerate zero-length beam line at handle {handle}."
                    ));
                    continue;
                }
                let bw = inputs.default_beam_width_m.unwrap_or(0.30);
                let bd = inputs.default_beam_depth_m.unwrap_or(0.50);
                let sec_origin = if inputs.default_beam_width_m.is_some()
                    && inputs.default_beam_depth_m.is_some()
                {
                    ValueOrigin::ExplicitlySupplied
                } else {
                    ValueOrigin::Unresolved
                };
                if sec_origin == ValueOrigin::Unresolved
                    && !questions.iter().any(|q| q.field == "default_beam_width_m")
                {
                    questions.push(BatchedEngineeringQuestion {
                        field: "default_beam_width_m".to_string(),
                        prompt_tr: "Kiriş kesit genişliği ve yüksekliğini belirtin (ör. 0.30x0.50m).".to_string(),
                        prompt_en: "Provide beam cross-section width and depth (default_beam_width_m / default_beam_depth_m).".to_string(),
                        blocking_for_solve: true,
                    });
                }
                beam_idx += 1;
                for &lvl in &story_levels {
                    candidates.push(InterpretedElementCandidate {
                        canonical_id: format!("BM-L{lvl}-{beam_idx:03}"),
                        role: M11ElementRole::Beam,
                        story_level: lvl,
                        source_sha256: source_sha256.clone(),
                        source_handle: handle.clone(),
                        source_layer: layer.clone(),
                        layout: "Model".to_string(),
                        mapping_rule_id: "RULE_BEAM_LAYER".to_string(),
                        start_or_center_m: [start.x.value(), start.y.value()],
                        end_m: Some([end.x.value(), end.y.value()]),
                        width_m: bw,
                        depth_or_thickness_m: bd,
                        geometry_origin: ValueOrigin::SourceObserved,
                        section_origin: sec_origin,
                    });
                }
            } else {
                conflicts.push(format!(
                    "Beam layer '{layer}' entity {handle} must be centerline LINE."
                ));
            }
        } else if matches_any_layer(&layer, &rules.shear_wall_layers) {
            if let DxfCadEntityKind::Line { start, end, .. } = &ent.kind {
                let wt = inputs.default_wall_thickness_m.unwrap_or(0.25);
                wall_idx += 1;
                for &lvl in &story_levels {
                    candidates.push(InterpretedElementCandidate {
                        canonical_id: format!("SW-L{lvl}-{wall_idx:03}"),
                        role: M11ElementRole::ShearWall,
                        story_level: lvl,
                        source_sha256: source_sha256.clone(),
                        source_handle: handle.clone(),
                        source_layer: layer.clone(),
                        layout: "Model".to_string(),
                        mapping_rule_id: "RULE_SHEAR_WALL_LAYER".to_string(),
                        start_or_center_m: [start.x.value(), start.y.value()],
                        end_m: Some([end.x.value(), end.y.value()]),
                        width_m: wt,
                        depth_or_thickness_m: wt,
                        geometry_origin: ValueOrigin::SourceObserved,
                        section_origin: if inputs.default_wall_thickness_m.is_some() {
                            ValueOrigin::ExplicitlySupplied
                        } else {
                            ValueOrigin::AssumedScenario
                        },
                    });
                }
            }
        } else {
            unclassified_handles.push(format!("{layer}:{handle}"));
        }
    }

    // Horizontal & Vertical Continuity Checks
    let mut continuity_issues = Vec::new();
    for &lvl in &story_levels {
        let supports: Vec<[f64; 2]> = candidates
            .iter()
            .filter(|c| {
                c.story_level == lvl
                    && matches!(c.role, M11ElementRole::Column | M11ElementRole::ShearWall)
            })
            .flat_map(|c| {
                let mut pts = vec![c.start_or_center_m];
                if let Some(e) = c.end_m {
                    pts.push(e);
                }
                pts
            })
            .collect();

        for beam in candidates
            .iter()
            .filter(|c| c.story_level == lvl && c.role == M11ElementRole::Beam)
        {
            if let Some(end_pt) = beam.end_m {
                let start_ok = supports
                    .iter()
                    .any(|s| dist2d(*s, beam.start_or_center_m) <= continuity_tol_m);
                let end_ok = supports
                    .iter()
                    .any(|s| dist2d(*s, end_pt) <= continuity_tol_m);
                if !start_ok {
                    continuity_issues.push(ContinuityIssue {
                        issue_code: "DISCONNECTED_BEAM_START".to_string(),
                        severity: "warning".to_string(),
                        story_level: lvl,
                        canonical_id: beam.canonical_id.clone(),
                        location_m: beam.start_or_center_m,
                        description: format!("Beam '{}' start is not within {continuity_tol_m}m of a column/wall support.", beam.canonical_id),
                        impact: "May produce unsupported cantilever or mechanism unless connected to a girder.".to_string(),
                    });
                }
                if !end_ok {
                    continuity_issues.push(ContinuityIssue {
                        issue_code: "DISCONNECTED_BEAM_END".to_string(),
                        severity: "warning".to_string(),
                        story_level: lvl,
                        canonical_id: beam.canonical_id.clone(),
                        location_m: end_pt,
                        description: format!("Beam '{}' end is not within {continuity_tol_m}m of a column/wall support.", beam.canonical_id),
                        impact: "May produce unsupported cantilever or mechanism unless connected to a girder.".to_string(),
                    });
                }
            }
        }
    }

    let ready_for_materialization =
        questions.is_empty() && conflicts.is_empty() && !candidates.is_empty();

    Ok(CadInterpretationDraft {
        schema_version: "cemp.wf06.cad_interpretation.v1".to_string(),
        source_dxf_file: source_dxf_rel.to_string(),
        source_sha256,
        coverage_report: coverage,
        candidates,
        conflicts,
        exclusions,
        unclassified_handles,
        continuity_issues,
        batched_questions: questions,
        ready_for_materialization,
    })
}

/// Converts a reviewed & ready [`CadInterpretationDraft`] into [`M11WorkflowPreviewParams`].
pub fn build_m11_params_from_draft(
    project_id: &str,
    draft: &CadInterpretationDraft,
    inputs: &CadEngineeringInputs,
) -> Result<M11WorkflowPreviewParams, String> {
    if !draft.ready_for_materialization {
        return Err(format!(
            "CAD interpretation draft is not ready for M11 materialization ({} pending questions, {} conflicts).",
            draft.batched_questions.len(),
            draft.conflicts.len()
        ));
    }

    let story_map: BTreeMap<u32, &M11StorySpec> =
        inputs.stories.iter().map(|s| (s.story_level, s)).collect();

    let elements: Vec<M11ElementSpec> = draft
        .candidates
        .iter()
        .map(|c| {
            let story = story_map.get(&c.story_level);
            M11ElementSpec {
                canonical_id: c.canonical_id.clone(),
                role: c.role,
                story_level: c.story_level,
                start_or_center_m: c.start_or_center_m,
                end_m: c.end_m,
                slab_boundary_m: None,
                width_m: c.width_m,
                depth_or_thickness_m: c.depth_or_thickness_m,
                elevation_base_m: story.map(|s| s.elevation_base_m),
                elevation_top_m: story.map(|s| s.elevation_top_m),
                dxf_layer: Some(c.source_layer.clone()),
                dxf_handle: Some(c.source_handle.clone()),
                sap2000_object_name: Some(c.canonical_id.clone()),
                rfem_object_id: None,
                schedule_activity_id: None,
                cost_account_id: None,
                planned_cost_amount: None,
                currency: None,
            }
        })
        .collect();

    Ok(M11WorkflowPreviewParams {
        project_id: Some(project_id.to_string()),
        expected_project_revision: Some(1),
        source_dxf_file: Some(draft.source_dxf_file.clone()),
        expected_source_dxf_sha256: Some(draft.source_sha256.clone()),
        dxf_unit_override: inputs.unit_override.clone(),
        source_structural_model_file: None,
        expected_structural_model_sha256: None,
        stories: inputs.stories.clone(),
        elements,
        continuity_tolerance_m: Some(0.05),
        require_dxf_source_match: false,
        solver_inputs: None,
        schedule_inputs: None,
        output_structural_model_file: Some("m11/extended_model.json".to_string()),
        output_drawing_dxf: Some("m11/checked_plan.dxf".to_string()),
        output_entity_map_file: Some("m11/entity_map.json".to_string()),
        output_workbook_xlsx: None,
        output_schedule_model_file: None,
        output_verification_report_file: Some("m11/verification_report.json".to_string()),
        output_provenance_chain_file: Some("m11/provenance_chain.json".to_string()),
        resume_or_reconcile: false,
    })
}

/// Runs the full reviewed DWG/DXF -> M11 -> SAP2000 worker build pipeline.
pub async fn materialize_cad_to_sap2000_via_m11(
    workspace: &Path,
    slot: &PersistentWorkerSlot,
    project_id: &str,
    draft: &CadInterpretationDraft,
    inputs: &CadEngineeringInputs,
    output_sdb_rel: &str,
    allow_mock_host: bool,
) -> Result<Value, String> {
    let preview_params = build_m11_params_from_draft(project_id, draft, inputs)?;
    let m11_prev =
        handle_m11_workflow_preview(workspace, &preview_params).map_err(|e| e.to_string())?;
    let token = m11_prev.approval_token;

    let m11_apply = handle_m11_workflow_apply(
        workspace,
        &M11WorkflowApplyParams {
            plan: preview_params,
            approved: true,
            approval_token: token,
            approval_reference: Some("wf06-cad-to-sap-bridge".to_string()),
            simulate_interrupt_after_step: None,
        },
    )
    .map_err(|e| e.to_string())?;

    let sap_preview = handle_sap2000_model_preview_with_slot(
        workspace,
        slot,
        &Sap2000ModelPreviewParams {
            model_file: output_sdb_rel.to_string(),
            extended_model_path: Some("m11/extended_model.json".to_string()),
            extended_model_json: None,
            groups: None,
            overwrite: true,
            allow_mock_host,
        },
    )
    .await?;

    let sap_token = sap_preview
        .get("approval_token")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "SAP2000 model preview did not issue approval_token".to_string())?
        .to_string();

    let sap_build = handle_sap2000_model_apply_with_slot(
        workspace,
        slot,
        &Sap2000ModelApplyParams {
            model_file: output_sdb_rel.to_string(),
            extended_model_path: Some("m11/extended_model.json".to_string()),
            extended_model_json: None,
            groups: None,
            overwrite: true,
            allow_mock_host,
            approved: true,
            approval_token: sap_token,
            verify_readback: !allow_mock_host,
            readback_tolerance_m: None,
        },
    )
    .await?;

    Ok(json!({
        "schema_version": "cemp.wf06.cad_to_sap_bridge.v1",
        "source_sha256": draft.source_sha256,
        "m11_apply": m11_apply,
        "sap2000_build": sap_build,
    }))
}

/// Computes which canonical structural elements and downstream outputs are invalidated
/// between two CAD interpretation revisions.
pub fn compute_cad_bridge_revision_delta(
    rev1: &CadInterpretationDraft,
    rev2: &CadInterpretationDraft,
) -> CadRevisionBridgeDelta {
    let map1: BTreeMap<&str, &InterpretedElementCandidate> = rev1
        .candidates
        .iter()
        .map(|c| (c.canonical_id.as_str(), c))
        .collect();
    let map2: BTreeMap<&str, &InterpretedElementCandidate> = rev2
        .candidates
        .iter()
        .map(|c| (c.canonical_id.as_str(), c))
        .collect();

    let mut changed = Vec::new();
    let mut added = Vec::new();
    let mut removed = Vec::new();

    for (id, c2) in &map2 {
        match map1.get(id) {
            None => added.push((*id).to_string()),
            Some(c1) => {
                let geom_changed = dist2d(c1.start_or_center_m, c2.start_or_center_m) > 1e-6
                    || match (c1.end_m, c2.end_m) {
                        (Some(a), Some(b)) => dist2d(a, b) > 1e-6,
                        (None, None) => false,
                        _ => true,
                    }
                    || (c1.width_m - c2.width_m).abs() > 1e-6
                    || (c1.depth_or_thickness_m - c2.depth_or_thickness_m).abs() > 1e-6;
                if geom_changed {
                    changed.push((*id).to_string());
                }
            }
        }
    }
    for id in map1.keys() {
        if !map2.contains_key(id) {
            removed.push((*id).to_string());
        }
    }

    let mut invalidated = Vec::new();
    if !changed.is_empty() || !added.is_empty() || !removed.is_empty() {
        invalidated.push("m11/extended_model.json".to_string());
        invalidated.push("sap2000_analysis_results".to_string());
        invalidated.push("excel_takeoff_and_design_summary".to_string());
    }

    CadRevisionBridgeDelta {
        rev1_sha256: rev1.source_sha256.clone(),
        rev2_sha256: rev2.source_sha256.clone(),
        changed_canonical_ids: changed,
        added_canonical_ids: added,
        removed_canonical_ids: removed,
        invalidated_outputs: invalidated,
    }
}
