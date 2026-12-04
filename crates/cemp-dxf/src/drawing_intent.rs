//! Typed civil/structural drawing intent recipes and isolated-copy revision verification (`WF-03`).
//!
//! Composes `civil2d`, `mutation`, `coverage`, and `analysis` so Turkish/English drawing
//! requests validate required engineering parameters, write deliverables or isolated revisions,
//! reopen the saved DXF, and independently verify untouched entities, units, and QA status.

use crate::analysis::{
    audit_dxf_drawing_preflight_and_completeness, summarize_dxf_layer_and_entity_quantities,
    DxfLayerQuantitySummaryReport, DxfPreflightReport,
};
use crate::civil2d::{
    apply_dxf_civil2d, preview_dxf_civil2d, Civil2dWorkflowRequest, DxfCivil2dApplyReport,
    DxfCivil2dApplyRequest, DxfCivil2dPreviewRequest, FoundationAndFootingPlanDraftRequest,
    RebarAnnotationAndBarScheduleRequest, StructuralGridGenerateRequest,
    StructuralPlanElementsDraftRequest,
};
use crate::coverage::{analyze_dxf_read_coverage, DxfReadCoverageReport};
use crate::error::DxfError;
use crate::mutation::{
    apply_dxf_batch, preview_dxf_batch, DxfBatchApplyReport, DxfBatchApplyRequest,
    DxfBatchPreviewRequest, DxfBatchPreviewResponse, DxfMutationOp,
};
use crate::query::{query_dxf_entities, DxfQueryRequest};
use crate::raw_scan::compute_bytes_sha256;
use crate::units::DxfDrawingUnits;
use crate::writer::{DxfExportOptions, DxfPolylineEncoding, DxfWriter};
use cemp_geometry::GeometryModel;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MissingDrawingInputItem {
    pub field: String,
    pub prompt_tr: String,
    pub prompt_en: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DrawingIntentPreflight {
    pub ready: bool,
    pub missing_inputs: Vec<MissingDrawingInputItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DrawingDeliverableIntent {
    pub project_id: Option<String>,
    pub project_revision: Option<u64>,
    pub units: Option<DxfDrawingUnits>,
    pub grid: Option<StructuralGridGenerateRequest>,
    pub foundation: Option<FoundationAndFootingPlanDraftRequest>,
    pub framing: Option<StructuralPlanElementsDraftRequest>,
    pub rebar_schedule: Option<RebarAnnotationAndBarScheduleRequest>,
    pub standard_label: Option<String>,
    pub level_label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckedDrawingDeliverableReport {
    pub schema_version: String,
    pub output_path: String,
    pub output_sha256: String,
    pub units: DxfDrawingUnits,
    pub standard_label: String,
    pub level_label: String,
    pub steps_applied: Vec<DxfCivil2dApplyReport>,
    pub reopened_coverage: DxfReadCoverageReport,
    pub quantity_summary: DxfLayerQuantitySummaryReport,
    pub preflight_qa: DxfPreflightReport,
    pub readback_verified: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IsolatedRevisionPreview {
    pub schema_version: String,
    pub source_path: String,
    pub source_sha256: String,
    pub target_handles: Vec<String>,
    pub target_layers: Vec<String>,
    pub untouched_entity_count: usize,
    pub batch_preview: DxfBatchPreviewResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IsolatedRevisionApplyReport {
    pub schema_version: String,
    pub source_path: String,
    pub output_path: String,
    pub source_sha256_before: String,
    pub source_sha256_after: String,
    pub source_preserved_unchanged: bool,
    pub output_sha256: String,
    pub units_preserved: bool,
    pub untouched_entities_preserved: bool,
    pub expected_untouched_count: usize,
    pub observed_untouched_count: usize,
    pub batch_apply: DxfBatchApplyReport,
    pub reopened_coverage: DxfReadCoverageReport,
}

/// Validates required engineering parameters for a drawing intent before drafting.
pub fn validate_drawing_intent_inputs(intent: &DrawingDeliverableIntent) -> DrawingIntentPreflight {
    let mut missing = Vec::new();
    if intent.units.is_none() {
        missing.push(MissingDrawingInputItem {
            field: "units".to_string(),
            prompt_tr: "Çizim birimini belirtin (ör. Millimeters veya Meters).".to_string(),
            prompt_en: "Specify drawing units (e.g., Millimeters or Meters).".to_string(),
        });
    }
    if intent.grid.is_none()
        && intent.foundation.is_none()
        && intent.framing.is_none()
        && intent.rebar_schedule.is_none()
    {
        missing.push(MissingDrawingInputItem {
            field: "geometry_intent".to_string(),
            prompt_tr: "En az bir aks, temel, kalıp planı veya donatı tablosu tanımı verin."
                .to_string(),
            prompt_en: "Provide at least one grid, foundation, framing, or rebar schedule spec."
                .to_string(),
        });
    }
    if let Some(grid) = &intent.grid {
        if grid.x_axes.is_empty() || grid.y_axes.is_empty() {
            missing.push(MissingDrawingInputItem {
                field: "grid.x_axes / grid.y_axes".to_string(),
                prompt_tr: "Hem X hem Y yönü aks koordinatlarını belirtin.".to_string(),
                prompt_en: "Provide both X and Y grid axis coordinates.".to_string(),
            });
        }
    }
    if intent
        .standard_label
        .as_deref()
        .unwrap_or("")
        .trim()
        .is_empty()
    {
        missing.push(MissingDrawingInputItem {
            field: "standard_label".to_string(),
            prompt_tr: "Çizim/tasarım standardını belirtin (ör. TBDY-2018 / TS-500).".to_string(),
            prompt_en: "Specify drawing/design standard (e.g., TBDY-2018 / TS-500).".to_string(),
        });
    }
    if intent
        .level_label
        .as_deref()
        .unwrap_or("")
        .trim()
        .is_empty()
    {
        missing.push(MissingDrawingInputItem {
            field: "level_label".to_string(),
            prompt_tr: "Plan kotunu/kat bilgisini belirtin (ör. -1.50m Temel Kotu).".to_string(),
            prompt_en: "Specify level/story elevation (e.g., -1.50m Foundation Level).".to_string(),
        });
    }

    DrawingIntentPreflight {
        ready: missing.is_empty(),
        missing_inputs: missing,
    }
}

/// Generates a checked 2D structural/foundation DXF deliverable from typed intent,
/// then reopens and verifies coverage, quantities, units, and QA status.
pub fn execute_checked_drawing_deliverable(
    workspace: &Path,
    output_dxf_path: &Path,
    intent: &DrawingDeliverableIntent,
) -> Result<CheckedDrawingDeliverableReport, DxfError> {
    let preflight = validate_drawing_intent_inputs(intent);
    if !preflight.ready {
        let fields: Vec<&str> = preflight
            .missing_inputs
            .iter()
            .map(|m| m.field.as_str())
            .collect();
        return Err(DxfError::MutationError(format!(
            "Drawing intent missing required engineering inputs: {}",
            fields.join(", ")
        )));
    }

    let units = intent.units.expect("validated above");
    if let Some(parent) = output_dxf_path.parent() {
        fs::create_dir_all(parent).map_err(|e| DxfError::ExportError(e.to_string()))?;
    }

    // Seed clean empty DXF with explicit INSUNITS
    let empty_model = GeometryModel::new();
    DxfWriter::write_to_file(
        &empty_model,
        output_dxf_path,
        &DxfExportOptions {
            units,
            polyline_encoding: DxfPolylineEncoding::Lightweight,
        },
    )?;

    let mut workflows: Vec<Civil2dWorkflowRequest> = Vec::new();
    if let Some(g) = &intent.grid {
        workflows.push(Civil2dWorkflowRequest::StructuralGridGenerate(g.clone()));
    }
    if let Some(f) = &intent.foundation {
        workflows.push(Civil2dWorkflowRequest::FoundationAndFootingPlanDraft(
            f.clone(),
        ));
    }
    if let Some(fr) = &intent.framing {
        workflows.push(Civil2dWorkflowRequest::StructuralPlanElementsDraft(
            fr.clone(),
        ));
    }
    if let Some(rb) = &intent.rebar_schedule {
        workflows.push(Civil2dWorkflowRequest::RebarAnnotationAndBarSchedule(
            rb.clone(),
        ));
    }

    let mut steps_applied = Vec::new();
    for wf in workflows {
        let preview = preview_dxf_civil2d(
            output_dxf_path,
            &DxfCivil2dPreviewRequest {
                unit_override: Some(units),
                project_id: intent.project_id.clone(),
                project_revision: intent.project_revision,
                chunk_size: None,
                request: wf.clone(),
            },
        )?;
        let applied = apply_dxf_civil2d(
            output_dxf_path,
            Some(workspace),
            &DxfCivil2dApplyRequest {
                unit_override: Some(units),
                project_id: intent.project_id.clone(),
                project_revision: intent.project_revision,
                chunk_size: None,
                expected_source_fingerprint: preview.batch_preview.source_fingerprint,
                preview_token: preview.batch_preview.preview_token,
                approved: true,
                approval_reference: "wf03-checked-deliverable".to_string(),
                output_path: Some(output_dxf_path.to_string_lossy().to_string()),
                request: wf,
            },
        )?;
        steps_applied.push(applied);
    }

    // Reopen saved file independently and verify
    let out_bytes = fs::read(output_dxf_path)
        .map_err(|e| DxfError::ParseError(format!("Reopen failed: {e}")))?;
    let output_sha256 = compute_bytes_sha256(&out_bytes);
    let reopened_coverage =
        analyze_dxf_read_coverage(&out_bytes, output_dxf_path.parent(), 8, 5000, None)?;
    let quantity_summary =
        summarize_dxf_layer_and_entity_quantities(output_dxf_path, Some(units), &[], None, true)?;
    let preflight_qa =
        audit_dxf_drawing_preflight_and_completeness(output_dxf_path, Some(units), &[], None, 500)?;

    let readback_verified = reopened_coverage.reconciles()
        && reopened_coverage.total_discovered > 0
        && reopened_coverage.units == Some(units);

    Ok(CheckedDrawingDeliverableReport {
        schema_version: "cemp.wf03.checked_deliverable.v1".to_string(),
        output_path: output_dxf_path.to_string_lossy().to_string(),
        output_sha256,
        units,
        standard_label: intent.standard_label.clone().unwrap_or_default(),
        level_label: intent.level_label.clone().unwrap_or_default(),
        steps_applied,
        reopened_coverage,
        quantity_summary,
        preflight_qa,
        readback_verified,
    })
}

/// Previews targeted edits on an existing DXF without modifying the source file,
/// binding source SHA-256 and counting untouched entities.
pub fn preview_isolated_drawing_revision(
    source_path: &Path,
    target_handles: &[String],
    target_layers: &[String],
    operations: Vec<DxfMutationOp>,
    project_id: Option<String>,
    project_revision: Option<u64>,
    unit_override: Option<DxfDrawingUnits>,
) -> Result<IsolatedRevisionPreview, DxfError> {
    let bytes = fs::read(source_path)
        .map_err(|e| DxfError::ParseError(format!("Failed to read source DXF: {e}")))?;
    let source_sha256 = compute_bytes_sha256(&bytes);

    let all_entities = query_dxf_entities(
        source_path,
        &DxfQueryRequest {
            offset: Some(0),
            limit: Some(1000),
            unit_override,
            ..Default::default()
        },
    )?;

    let target_handle_set: BTreeSet<String> = target_handles
        .iter()
        .map(|h| h.to_ascii_uppercase())
        .collect();
    let target_layer_set: BTreeSet<String> = target_layers
        .iter()
        .map(|l| l.to_ascii_lowercase())
        .collect();

    let untouched_entity_count = all_entities
        .entities
        .iter()
        .filter(|e| {
            e.handle
                .as_deref()
                .is_none_or(|h| !target_handle_set.contains(&h.to_ascii_uppercase()))
                && !target_layer_set.contains(&e.layer.to_ascii_lowercase())
        })
        .count();

    let batch_preview = preview_dxf_batch(
        source_path,
        &DxfBatchPreviewRequest {
            unit_override,
            project_id,
            project_revision,
            chunk_size: None,
            operations,
        },
    )?;

    Ok(IsolatedRevisionPreview {
        schema_version: "cemp.wf03.isolated_revision_preview.v1".to_string(),
        source_path: source_path.to_string_lossy().to_string(),
        source_sha256,
        target_handles: target_handles.to_vec(),
        target_layers: target_layers.to_vec(),
        untouched_entity_count,
        batch_preview,
    })
}

/// Applies a previewed revision to an isolated output DXF copy, rejecting stale source
/// revisions and verifying source preservation + untouched entity counts upon reopen.
#[allow(clippy::too_many_arguments)]
pub fn apply_isolated_drawing_revision(
    workspace: &Path,
    preview: &IsolatedRevisionPreview,
    source_path: &Path,
    output_path: &Path,
    operations: Vec<DxfMutationOp>,
    approved: bool,
    approval_reference: &str,
    project_id: Option<String>,
    project_revision: Option<u64>,
    unit_override: Option<DxfDrawingUnits>,
) -> Result<IsolatedRevisionApplyReport, DxfError> {
    if source_path == output_path {
        return Err(DxfError::MutationError(
            "Isolated drawing revision requires output_path distinct from source_path.".to_string(),
        ));
    }
    let current_bytes = fs::read(source_path)
        .map_err(|e| DxfError::ParseError(format!("Failed to read source DXF: {e}")))?;
    let current_sha = compute_bytes_sha256(&current_bytes);
    if current_sha != preview.source_sha256 {
        return Err(DxfError::MutationError(format!(
            "Stale source DXF detected: preview sha256 '{}' differs from current '{}'.",
            preview.source_sha256, current_sha
        )));
    }

    let batch_apply = apply_dxf_batch(
        source_path,
        Some(workspace),
        &DxfBatchApplyRequest {
            unit_override,
            project_id,
            project_revision,
            chunk_size: None,
            expected_source_fingerprint: preview.batch_preview.source_fingerprint.clone(),
            preview_token: preview.batch_preview.preview_token.clone(),
            approved,
            approval_reference: approval_reference.to_string(),
            output_path: Some(output_path.to_string_lossy().to_string()),
            fail_on_chunk_index: None,
            operations,
        },
    )?;

    let source_bytes_after = fs::read(source_path)
        .map_err(|e| DxfError::ParseError(format!("Failed to re-read source DXF: {e}")))?;
    let source_sha256_after = compute_bytes_sha256(&source_bytes_after);
    let source_preserved_unchanged = source_sha256_after == preview.source_sha256;

    let out_bytes = fs::read(output_path)
        .map_err(|e| DxfError::ParseError(format!("Failed to reopen output DXF: {e}")))?;
    let output_sha256 = compute_bytes_sha256(&out_bytes);
    let reopened_coverage =
        analyze_dxf_read_coverage(&out_bytes, output_path.parent(), 8, 5000, None)?;

    let out_entities = query_dxf_entities(
        output_path,
        &DxfQueryRequest {
            offset: Some(0),
            limit: Some(1000),
            unit_override,
            ..Default::default()
        },
    )?;

    let target_handle_set: BTreeSet<String> = preview
        .target_handles
        .iter()
        .map(|h| h.to_ascii_uppercase())
        .collect();
    let target_layer_set: BTreeSet<String> = preview
        .target_layers
        .iter()
        .map(|l| l.to_ascii_lowercase())
        .collect();

    let observed_untouched_count = out_entities
        .entities
        .iter()
        .filter(|e| {
            e.handle
                .as_deref()
                .is_none_or(|h| !target_handle_set.contains(&h.to_ascii_uppercase()))
                && !target_layer_set.contains(&e.layer.to_ascii_lowercase())
        })
        .count();

    let units_preserved = reopened_coverage.units == Some(preview.batch_preview.source_units);
    let untouched_entities_preserved = observed_untouched_count == preview.untouched_entity_count;

    Ok(IsolatedRevisionApplyReport {
        schema_version: "cemp.wf03.isolated_revision_apply.v1".to_string(),
        source_path: source_path.to_string_lossy().to_string(),
        output_path: output_path.to_string_lossy().to_string(),
        source_sha256_before: preview.source_sha256.clone(),
        source_sha256_after,
        source_preserved_unchanged,
        output_sha256,
        units_preserved,
        untouched_entities_preserved,
        expected_untouched_count: preview.untouched_entity_count,
        observed_untouched_count,
        batch_apply,
        reopened_coverage,
    })
}
