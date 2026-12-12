//! H8 DASK competition orchestration MCP tool workflows (`cemp_dask_*`).

use crate::tools::load_project_and_manifest;
use cemp_dask::{
    apply_dask_calibration_update, build_dask_assembly_schedule, compare_dask_models,
    parse_and_convert_dask_file, parse_and_convert_dask_str, reconcile_dask_mass_and_stock,
    verify_and_register_dask_workflow_artifacts, verify_dask_cross_artifact_provenance,
    DaskAssemblyScheduleOptions, DaskCalibrationUpdateReport, DaskCalibrationUpdateRequest,
    DaskConversionOutput, DaskCrossArtifactProvenanceBundle, DaskCrossArtifactVerificationReport,
    DaskExtendedConversionOptions, DaskExtendedMappingSummary, DaskMassAndStockReport,
    DaskMassReconciliationOptions, DaskModel, DaskRevisionComparisonReport,
    DaskWorkflowArtifactPaths,
};
use cemp_project::acquire_advisory_lock;
use cemp_project::manifest::{resolve_safe_workspace_path, ArtifactType};
use cemp_project::security::write_file_atomically;
use cemp_structural::ExtendedStructuralModel;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::time::Duration;

fn load_dask_model_and_conversion(
    workspace: &Path,
    model_file: Option<&str>,
    model_json: Option<&str>,
) -> Result<(DaskModel, DaskConversionOutput), String> {
    match (model_file, model_json) {
        (Some(path), None) => {
            let resolved =
                resolve_safe_workspace_path(workspace, path).map_err(|e| e.to_string())?;
            let raw = fs::read_to_string(&resolved)
                .map_err(|e| format!("failed to read DASK model '{}': {e}", resolved.display()))?;
            let model: DaskModel =
                serde_json::from_str(&raw).map_err(|e| format!("invalid DASK model JSON: {e}"))?;
            let conv = parse_and_convert_dask_file(&resolved).map_err(|e| e.to_string())?;
            Ok((model, conv))
        }
        (None, Some(raw)) => {
            let model: DaskModel =
                serde_json::from_str(raw).map_err(|e| format!("invalid DASK model JSON: {e}"))?;
            let conv = parse_and_convert_dask_str(raw).map_err(|e| e.to_string())?;
            Ok((model, conv))
        }
        (Some(_), Some(_)) => Err("provide either 'model_file' or 'model_json', not both".into()),
        (None, None) => Err("must provide either 'model_file' or 'model_json'".into()),
    }
}

fn load_dask_model_only(
    workspace: &Path,
    model_file: Option<&str>,
    model_json: Option<&str>,
) -> Result<DaskModel, String> {
    let raw = match (model_file, model_json) {
        (Some(path), None) => {
            let resolved =
                resolve_safe_workspace_path(workspace, path).map_err(|e| e.to_string())?;
            fs::read_to_string(&resolved)
                .map_err(|e| format!("failed to read DASK model '{}': {e}", resolved.display()))?
        }
        (None, Some(raw)) => raw.to_string(),
        (Some(_), Some(_)) => {
            return Err("provide either 'model_file' or 'model_json', not both".into())
        }
        (None, None) => return Err("must provide either 'model_file' or 'model_json'".into()),
    };
    serde_json::from_str::<DaskModel>(&raw).map_err(|e| format!("invalid DASK model JSON: {e}"))
}

fn write_workspace_json_atomic<T: Serialize>(
    workspace: &Path,
    rel_path: &str,
    value: &T,
) -> Result<String, String> {
    let target = resolve_safe_workspace_path(workspace, rel_path).map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    write_file_atomically(&target, format!("{json}\n").as_bytes()).map_err(|e| e.to_string())?;
    Ok(rel_path.to_string())
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DaskInspectAndValidateParams {
    /// Workspace-relative path to DASK `engineering-v1` (`1.0.0..=1.4.0`) model JSON.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_file: Option<String>,
    /// Inline DASK model JSON (alternative to `model_file`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_json: Option<String>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DaskInspectAndValidateReport {
    pub schema_version: String,
    pub model_version: String,
    pub project_id: String,
    pub alternative_id: String,
    pub track: String,
    pub completeness: String,
    pub level_count: usize,
    pub node_count: usize,
    pub part_count: usize,
    pub column_line_count: usize,
    pub joint_count: usize,
    pub stock_count: usize,
    pub reconciliation: DaskMassAndStockReport,
    pub diagnostic_count: usize,
    pub diagnostics_sample: Vec<String>,
}

pub fn handle_dask_inspect_and_validate(
    workspace: &Path,
    params: &DaskInspectAndValidateParams,
) -> Result<DaskInspectAndValidateReport, String> {
    let (model, conv) = load_dask_model_and_conversion(
        workspace,
        params.model_file.as_deref(),
        params.model_json.as_deref(),
    )?;
    let rec = reconcile_dask_mass_and_stock(&model, None).map_err(|e| e.to_string())?;
    let diagnostics_sample: Vec<String> = conv
        .diagnostics
        .iter()
        .take(25)
        .map(|d| format!("[{}] {}: {}", d.severity, d.code, d.message))
        .collect();

    Ok(DaskInspectAndValidateReport {
        schema_version: rec.schema_version.clone(),
        model_version: model.version,
        project_id: model.project_id,
        alternative_id: model.alternative_id,
        track: model.track,
        completeness: format!("{:?}", conv.completeness),
        level_count: model.levels.len(),
        node_count: model.nodes.len(),
        part_count: model.parts.len(),
        column_line_count: model.column_lines.len(),
        joint_count: model.joints.len(),
        stock_count: model.stocks.len(),
        reconciliation: rec,
        diagnostic_count: conv.diagnostics.len(),
        diagnostics_sample,
    })
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DaskConvertExtendedParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_json: Option<String>,
    /// Optional workspace path to serialized `DaskExtendedConversionOptions` JSON.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calibration_options_file: Option<String>,
    /// Optional inline `DaskExtendedConversionOptions`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calibration_options: Option<DaskExtendedConversionOptions>,
    /// Optional workspace output path for serialized `ExtendedStructuralModel` (recommended for large models).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_extended_model_file: Option<String>,
    /// Optional workspace output path for serialized `DaskEntityIdMap`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_entity_id_map_file: Option<String>,
    /// Include inline `ExtendedStructuralModel` in MCP response (defaults to `false`).
    #[serde(default)]
    pub include_inline_model: bool,
    /// When `true` and project/manifest exist, register written files in `manifest.json`.
    #[serde(default)]
    pub register_manifest: bool,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DaskConvertExtendedReport {
    pub model_version: String,
    pub canonical_extended_model_sha256: String,
    pub canonical_id_map_sha256: String,
    pub summary: DaskExtendedMappingSummary,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub continuity_diagnostics_sample: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_extended_model_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_entity_id_map_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extended_model: Option<ExtendedStructuralModel>,
}

pub fn handle_dask_convert_extended(
    workspace: &Path,
    params: &DaskConvertExtendedParams,
) -> Result<DaskConvertExtendedReport, String> {
    let options = match (
        params.calibration_options_file.as_deref(),
        params.calibration_options.as_ref(),
    ) {
        (Some(_), Some(_)) => {
            return Err(
                "provide either 'calibration_options_file' or 'calibration_options', not both"
                    .into(),
            )
        }
        (Some(rel), None) => {
            let p = resolve_safe_workspace_path(workspace, rel).map_err(|e| e.to_string())?;
            let raw = fs::read_to_string(&p).map_err(|e| {
                format!("failed to read calibration options '{}': {e}", p.display())
            })?;
            serde_json::from_str::<DaskExtendedConversionOptions>(&raw)
                .map_err(|e| format!("invalid calibration options JSON: {e}"))?
        }
        (None, Some(opts)) => opts.clone(),
        (None, None) => DaskExtendedConversionOptions::default(),
    };

    let (model, res) = match (params.model_file.as_deref(), params.model_json.as_deref()) {
        (Some(path), None) => {
            let resolved =
                resolve_safe_workspace_path(workspace, path).map_err(|e| e.to_string())?;
            let raw = fs::read_to_string(&resolved).map_err(|e| e.to_string())?;
            let model: DaskModel = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
            let res = cemp_dask::parse_and_convert_dask_to_extended_file(&resolved, &options)
                .map_err(|e| e.to_string())?;
            (model, res)
        }
        (None, Some(raw)) => {
            let model: DaskModel = serde_json::from_str(raw).map_err(|e| e.to_string())?;
            let res = cemp_dask::parse_and_convert_dask_to_extended_str(raw, &options)
                .map_err(|e| e.to_string())?;
            (model, res)
        }
        _ => return Err("provide exactly one of 'model_file' or 'model_json'".into()),
    };

    let ext_sha = res
        .extended_model
        .canonical_sha256()
        .map_err(|e| e.to_string())?;
    let mut id_map = res.entity_id_map.clone();
    id_map.reindex().map_err(|e| e.to_string())?;
    let id_map_sha = id_map.canonical_sha256().map_err(|e| e.to_string())?;

    let mut out_ext_rel = None;
    if let Some(rel) = params.output_extended_model_file.as_deref() {
        out_ext_rel = Some(write_workspace_json_atomic(
            workspace,
            rel,
            &res.extended_model,
        )?);
    }

    let mut out_map_rel = None;
    if let Some(rel) = params.output_entity_id_map_file.as_deref() {
        out_map_rel = Some(write_workspace_json_atomic(workspace, rel, &id_map)?);
    }

    if params.register_manifest {
        let lock_dir = workspace.join(".cemp");
        fs::create_dir_all(&lock_dir).map_err(|e| e.to_string())?;
        let _lock = acquire_advisory_lock(&lock_dir.join("manifest.lock"), Duration::from_secs(5))?;
        let (_project, maybe_manifest) = load_project_and_manifest(workspace)?;
        if let Some(mut manifest) = maybe_manifest {
            if let Some(rel) = out_ext_rel.as_deref() {
                manifest
                    .add_artifact_from_file(workspace, rel, ArtifactType::MetadataJson)
                    .map_err(|e| e.to_string())?;
            }
            if let Some(rel) = out_map_rel.as_deref() {
                manifest
                    .add_artifact_from_file(workspace, rel, ArtifactType::MetadataJson)
                    .map_err(|e| e.to_string())?;
            }
            write_workspace_json_atomic(workspace, "manifest.json", &manifest)?;
        }
    }

    let continuity_diagnostics_sample: Vec<String> = res
        .diagnostics
        .iter()
        .filter(|d| {
            d.code == "COLUMN_STORY_CONTINUITY_GAP" || d.code == "FACE_OFFSET_GLUE_LINKS_GENERATED"
        })
        .take(25)
        .map(|d| format!("[{}] {}: {}", d.severity, d.code, d.message))
        .collect();

    Ok(DaskConvertExtendedReport {
        model_version: model.version,
        canonical_extended_model_sha256: ext_sha,
        canonical_id_map_sha256: id_map_sha,
        summary: res.summary,
        continuity_diagnostics_sample,
        output_extended_model_file: out_ext_rel,
        output_entity_id_map_file: out_map_rel,
        extended_model: if params.include_inline_model {
            Some(res.extended_model)
        } else {
            None
        },
    })
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DaskReconcileMassAndStockParams {
    /// Opt in to a placement plan for homogeneous rods and rectangular panels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stock_sizes: Option<cemp_dask::stock::StockSizes>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_json: Option<String>,
    /// Optional workspace baseline DASK JSON (e.g., `R04`) for column/shear-wall layout comparison.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_model_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<DaskMassReconciliationOptions>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DaskReconcileMassAndStockToolReport {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<cemp_dask::stock::Layout>,
    pub reconciliation: DaskMassAndStockReport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comparison_vs_baseline: Option<DaskRevisionComparisonReport>,
}

pub fn handle_dask_reconcile_mass_and_stock(
    workspace: &Path,
    params: &DaskReconcileMassAndStockParams,
) -> Result<DaskReconcileMassAndStockToolReport, String> {
    let model = load_dask_model_only(
        workspace,
        params.model_file.as_deref(),
        params.model_json.as_deref(),
    )?;
    let reconciliation = reconcile_dask_mass_and_stock(&model, params.options.as_ref())
        .map_err(|e| e.to_string())?;

    let comparison_vs_baseline = if let Some(base_rel) = params.baseline_model_file.as_deref() {
        let base_model = load_dask_model_only(workspace, Some(base_rel), None)?;
        Some(compare_dask_models(&base_model, &model).map_err(|e| e.to_string())?)
    } else {
        None
    };

    let layout = params
        .stock_sizes
        .clone()
        .map(|stock| {
            cemp_dask::stock::plan(
                &model,
                stock,
                params.options.clone().unwrap_or_default().kerf_mm,
            )
        })
        .transpose()?;
    Ok(DaskReconcileMassAndStockToolReport {
        layout,
        reconciliation,
        comparison_vs_baseline,
    })
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DaskCalibrationUpdateParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_json: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub existing_options_file: Option<String>,
    pub update: DaskCalibrationUpdateRequest,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_options_file: Option<String>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DaskCalibrationUpdateToolReport {
    pub report: DaskCalibrationUpdateReport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_options_file: Option<String>,
}

pub fn handle_dask_calibration_update(
    workspace: &Path,
    params: &DaskCalibrationUpdateParams,
) -> Result<DaskCalibrationUpdateToolReport, String> {
    let model = load_dask_model_only(
        workspace,
        params.model_file.as_deref(),
        params.model_json.as_deref(),
    )?;
    let existing = if let Some(rel) = params.existing_options_file.as_deref() {
        let p = resolve_safe_workspace_path(workspace, rel).map_err(|e| e.to_string())?;
        let raw = fs::read_to_string(&p).map_err(|e| e.to_string())?;
        Some(
            serde_json::from_str::<DaskExtendedConversionOptions>(&raw)
                .map_err(|e| e.to_string())?,
        )
    } else {
        None
    };

    let report = apply_dask_calibration_update(&model, existing, &params.update)
        .map_err(|e| e.to_string())?;
    let output_options_file = if let Some(rel) = params.output_options_file.as_deref() {
        Some(write_workspace_json_atomic(
            workspace,
            rel,
            &report.updated_options,
        )?)
    } else {
        None
    };

    Ok(DaskCalibrationUpdateToolReport {
        report,
        output_options_file,
    })
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DaskAssemblyScheduleParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_json: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<DaskAssemblyScheduleOptions>,
    /// Optional workspace output file for the generated M7 `ScheduleModel` JSON.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_schedule_model_file: Option<String>,
    /// Include full inline `ScheduleModel` in response (default `false`).
    #[serde(default)]
    pub include_inline_schedule_model: bool,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DaskAssemblyScheduleToolReport {
    pub model_version: String,
    pub dask_part_count: usize,
    pub wbs_count: usize,
    pub activity_count: usize,
    pub dependency_count: usize,
    pub total_duration_seconds: i64,
    pub total_duration_hours: f64,
    pub critical_path_count: usize,
    pub critical_path_sample: Vec<String>,
    pub role_activity_counts: std::collections::BTreeMap<String, usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_schedule_model_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_model: Option<cemp_schedule::ScheduleModel>,
}

pub fn handle_dask_assembly_schedule(
    workspace: &Path,
    params: &DaskAssemblyScheduleParams,
) -> Result<DaskAssemblyScheduleToolReport, String> {
    let model = load_dask_model_only(
        workspace,
        params.model_file.as_deref(),
        params.model_json.as_deref(),
    )?;
    let res =
        build_dask_assembly_schedule(&model, params.options.as_ref()).map_err(|e| e.to_string())?;

    let output_schedule_model_file = if let Some(rel) = params.output_schedule_model_file.as_deref()
    {
        Some(write_workspace_json_atomic(
            workspace,
            rel,
            &res.schedule_model,
        )?)
    } else {
        None
    };

    Ok(DaskAssemblyScheduleToolReport {
        model_version: res.model_version,
        dask_part_count: res.dask_part_count,
        wbs_count: res.wbs_count,
        activity_count: res.activity_count,
        dependency_count: res.dependency_count,
        total_duration_seconds: res.total_duration_seconds,
        total_duration_hours: res.total_duration_hours,
        critical_path_count: res.critical_path_count,
        critical_path_sample: res
            .critical_path_activity_ids
            .into_iter()
            .take(30)
            .collect(),
        role_activity_counts: res.role_activity_counts,
        output_schedule_model_file,
        schedule_model: if params.include_inline_schedule_model {
            Some(res.schedule_model)
        } else {
            None
        },
    })
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DaskCrossArtifactVerifyParams {
    /// Register artifacts into `manifest.json` and build a new `DaskCrossArtifactProvenanceBundle`.
    #[serde(default)]
    pub register_artifacts: bool,
    /// Workspace artifact paths required when `register_artifacts=true`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paths: Option<DaskWorkflowArtifactPaths>,
    /// Existing provenance bundle file path used for read-only verification (`register_artifacts=false`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundle_file: Option<String>,
    /// Optional workspace path where the verified `DaskCrossArtifactProvenanceBundle` JSON is saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_bundle_file: Option<String>,
    /// Optional `DaskExtendedConversionOptions` JSON used to validate conversion binding.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calibration_options_file: Option<String>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DaskCrossArtifactVerifyToolReport {
    pub bundle: DaskCrossArtifactProvenanceBundle,
    pub verification_report: DaskCrossArtifactVerificationReport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_bundle_file: Option<String>,
}

pub fn handle_dask_cross_artifact_verify(
    workspace: &Path,
    params: &DaskCrossArtifactVerifyParams,
) -> Result<DaskCrossArtifactVerifyToolReport, String> {
    let options = if let Some(rel) = params.calibration_options_file.as_deref() {
        let p = resolve_safe_workspace_path(workspace, rel).map_err(|e| e.to_string())?;
        let raw = fs::read_to_string(&p).map_err(|e| e.to_string())?;
        serde_json::from_str::<DaskExtendedConversionOptions>(&raw).map_err(|e| e.to_string())?
    } else {
        DaskExtendedConversionOptions::default()
    };

    let (project, manifest, bundle) = if params.register_artifacts {
        let paths = params
            .paths
            .as_ref()
            .ok_or_else(|| "'paths' is required when register_artifacts=true".to_string())?;
        let dask_path = resolve_safe_workspace_path(workspace, &paths.dask_source_rel_path)
            .map_err(|e| e.to_string())?;
        let ext_res = cemp_dask::parse_and_convert_dask_to_extended_file(&dask_path, &options)
            .map_err(|e| e.to_string())?;

        let lock_dir = workspace.join(".cemp");
        fs::create_dir_all(&lock_dir).map_err(|e| e.to_string())?;
        let _lock = acquire_advisory_lock(&lock_dir.join("manifest.lock"), Duration::from_secs(5))?;
        let (maybe_project, maybe_manifest) = load_project_and_manifest(workspace)?;
        let project = maybe_project.ok_or_else(|| {
            "cemp_project.json not found in workspace; initialize project first".to_string()
        })?;
        let mut manifest = maybe_manifest.ok_or_else(|| {
            "manifest.json not found in workspace; initialize project first".to_string()
        })?;
        let b = verify_and_register_dask_workflow_artifacts(
            workspace,
            &project,
            &mut manifest,
            &ext_res,
            paths,
        )
        .map_err(|e| e.to_string())?;
        write_workspace_json_atomic(workspace, "manifest.json", &manifest)?;
        (project, manifest, b)
    } else {
        let (maybe_project, maybe_manifest) = load_project_and_manifest(workspace)?;
        let project = maybe_project.ok_or_else(|| {
            "cemp_project.json not found in workspace; initialize project first".to_string()
        })?;
        let manifest = maybe_manifest.ok_or_else(|| {
            "manifest.json not found in workspace; initialize project first".to_string()
        })?;
        let rel = params
            .bundle_file
            .as_deref()
            .ok_or_else(|| "'bundle_file' is required when register_artifacts=false".to_string())?;
        let p = resolve_safe_workspace_path(workspace, rel).map_err(|e| e.to_string())?;
        let raw = fs::read_to_string(&p).map_err(|e| e.to_string())?;
        let b = serde_json::from_str::<DaskCrossArtifactProvenanceBundle>(&raw)
            .map_err(|e| format!("invalid provenance bundle JSON: {e}"))?;
        (project, manifest, b)
    };

    let verification_report =
        verify_dask_cross_artifact_provenance(workspace, &project, &manifest, &bundle);

    let output_bundle_file = if let Some(rel) = params.output_bundle_file.as_deref() {
        Some(write_workspace_json_atomic(workspace, rel, &bundle)?)
    } else {
        None
    };

    Ok(DaskCrossArtifactVerifyToolReport {
        bundle,
        verification_report,
        output_bundle_file,
    })
}
