use cemp_project::manifest::{
    resolve_safe_workspace_path, AnalysisProvenanceRecord, AnalysisRecordVerification,
    ArtifactManifest, LoadingFactorEntry, ManifestVerificationReport, StaleAnalysisNotice,
    ANALYSIS_PROVENANCE_SCHEMA_VERSION,
};
use cemp_project::{Project, UnitSystemPreset};
use cemp_structural::{
    verify_dynamic_structural_engineering, verify_extended_structural_engineering,
    verify_structural_engineering, ExtendedStructuralModel, StructuralDynamicResultBundle,
    StructuralModel, StructuralResultBundle, StructuralVerificationReport, UnitVerificationSpec,
    VerificationEvidenceContext, VerificationFreshnessReport,
};
use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// Input parameters for the read-only `cemp_structural_verify` workflow tool.
#[derive(Debug, Clone, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StructuralVerifyParams {
    /// Inline 1D structural model JSON. Mutually exclusive with `model_file`, `extended_model`, and `extended_model_file`.
    #[serde(default)]
    pub model: Option<StructuralModel>,
    /// Workspace-relative JSON file path to a serialized `StructuralModel` or `ExtendedStructuralModel`.
    #[serde(default)]
    pub model_file: Option<String>,
    /// Optional inline `ExtendedStructuralModel` JSON (2D surfaces, orthotropic materials, semi-rigid joints, dynamic definitions).
    #[serde(default)]
    pub extended_model: Option<ExtendedStructuralModel>,
    /// Workspace-relative JSON file path to a serialized `ExtendedStructuralModel`.
    #[serde(default)]
    pub extended_model_file: Option<String>,
    /// Inline extracted static SI result bundle JSON. Mutually exclusive with `result_bundle_file`.
    #[serde(default)]
    pub result_bundle: Option<StructuralResultBundle>,
    /// Workspace-relative JSON file path to a serialized `StructuralResultBundle`.
    #[serde(default)]
    pub result_bundle_file: Option<String>,
    /// Optional inline dynamic modal/time-history SI result bundle (`StructuralDynamicResultBundle`).
    #[serde(default)]
    pub dynamic_result_bundle: Option<StructuralDynamicResultBundle>,
    /// Workspace-relative JSON file path to a serialized `StructuralDynamicResultBundle`.
    #[serde(default)]
    pub dynamic_result_bundle_file: Option<String>,
    /// Optional workspace-relative path to `cemp_project.json`.
    #[serde(default)]
    pub project_file: Option<String>,
    /// Optional workspace-relative path to `manifest.json` for SHA-256 and freshness verification.
    #[serde(default)]
    pub manifest_file: Option<String>,
    /// Optional prior verification report (inline) to check freshness against current inputs.
    #[serde(default)]
    pub previous_report: Option<StructuralVerificationReport>,
    /// Optional workspace-relative JSON file path to a prior `StructuralVerificationReport`.
    #[serde(default)]
    pub previous_report_file: Option<String>,
    /// Evidence, provenance, solver execution, and Level 7 review context.
    #[serde(default)]
    pub context: VerificationEvidenceContext,
}

/// Condensed manifest check status included in [`StructuralVerifyToolReport`].
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ManifestVerificationSummary {
    pub all_valid: bool,
    pub total_artifacts: usize,
    pub valid_count: usize,
    pub stale_count: usize,
    pub missing_count: usize,
    pub modified_count: usize,
}

impl From<&ManifestVerificationReport> for ManifestVerificationSummary {
    fn from(report: &ManifestVerificationReport) -> Self {
        Self {
            all_valid: report.is_all_valid,
            total_artifacts: report.items.len(),
            valid_count: report.valid_count,
            stale_count: report.stale_count,
            missing_count: report.missing_count,
            modified_count: report.modified_count,
        }
    }
}

/// Complete output returned by `cemp_structural_verify`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct StructuralVerifyToolReport {
    pub schema_version: String,
    pub read_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_revision: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest_verification: Option<ManifestVerificationSummary>,
    pub report: StructuralVerificationReport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub freshness_against_previous: Option<VerificationFreshnessReport>,
}

fn load_workspace_json<T: DeserializeOwned>(
    workspace: &Path,
    rel_path: &str,
    label: &str,
) -> Result<T, String> {
    let safe_path = resolve_safe_workspace_path(workspace, rel_path)
        .map_err(|e| format!("Invalid {label} path '{rel_path}': {e}"))?;
    let content = fs::read_to_string(&safe_path)
        .map_err(|e| format!("Failed to read {label} '{rel_path}': {e}"))?;
    serde_json::from_str(&content)
        .map_err(|e| format!("Failed to parse {label} JSON '{rel_path}': {e}"))
}

fn resolve_inline_or_file<T: DeserializeOwned>(
    workspace: &Path,
    inline: Option<T>,
    file: Option<&str>,
    label: &str,
) -> Result<Option<T>, String> {
    match (inline, file) {
        (Some(_), Some(_)) => Err(format!(
            "Specify either inline `{label}` or `{label}_file`, not both."
        )),
        (Some(val), None) => Ok(Some(val)),
        (None, Some(path)) => load_workspace_json(workspace, path, label).map(Some),
        (None, None) => Ok(None),
    }
}

fn resolve_structural_model(
    workspace: &Path,
    params: &StructuralVerifyParams,
) -> Result<ExtendedStructuralModel, String> {
    let has_base = params.model.is_some() || params.model_file.is_some();
    let has_ext = params.extended_model.is_some() || params.extended_model_file.is_some();
    if has_base && has_ext {
        return Err(
            "Specify either `model`/`model_file` or `extended_model`/`extended_model_file`, not both."
                .to_string(),
        );
    }

    if let Some(ext) = resolve_inline_or_file(
        workspace,
        params.extended_model.clone(),
        params.extended_model_file.as_deref(),
        "extended_model",
    )? {
        return Ok(ext);
    }

    if let (Some(_), Some(_)) = (&params.model, &params.model_file) {
        return Err("Specify either inline `model` or `model_file`, not both.".to_string());
    }
    if let Some(base) = &params.model {
        return Ok(ExtendedStructuralModel::from_base(base.clone()));
    }
    if let Some(rel_path) = params.model_file.as_deref() {
        return load_workspace_json::<ExtendedStructuralModel>(workspace, rel_path, "model");
    }

    Err("One of `model`, `model_file`, `extended_model`, or `extended_model_file` must be provided.".to_string())
}

fn model_capabilities(ext: &ExtendedStructuralModel) -> (bool, bool) {
    let s = ext.summary();
    let has_extended = s.orthotropic_material_count > 0
        || s.surface_thickness_count > 0
        || s.surface_count > 0
        || s.line_support_count > 0
        || s.semi_rigid_joint_count > 0;
    let has_dynamic = s.nodal_mass_count > 0
        || s.load_to_mass_count > 0
        || s.damping_definition_count > 0
        || s.modal_analysis_setting_count > 0
        || s.accelerogram_count > 0
        || s.time_history_setting_count > 0
        || s.time_history_case_count > 0;
    (has_extended, has_dynamic)
}

fn check_previous_freshness(
    prev: &StructuralVerificationReport,
    ext: &ExtendedStructuralModel,
    is_extended_or_dynamic: bool,
    result_bundle: Option<&StructuralResultBundle>,
    dynamic_result_bundle: Option<&StructuralDynamicResultBundle>,
    project_revision: Option<u64>,
    manifest_all_valid: Option<bool>,
) -> VerificationFreshnessReport {
    let mut freshness = prev.verify_freshness(
        &ext.base,
        result_bundle,
        project_revision,
        manifest_all_valid,
    );

    if is_extended_or_dynamic {
        let current_ext_hash = ext.canonical_sha256().unwrap_or_default();
        let ext_matches =
            !current_ext_hash.is_empty() && current_ext_hash == prev.provenance.model_sha256;
        freshness
            .stale_reasons
            .retain(|r| !r.starts_with("Source model SHA-256 changed:"));
        freshness.model_hash_matches = ext_matches;
        if !ext_matches {
            freshness.stale_reasons.push(format!(
                "Extended structural model SHA-256 changed: verified '{}' vs current '{}'.",
                prev.provenance.model_sha256, current_ext_hash
            ));
        }
    }

    if let Some(prev_dyn_sha) = prev
        .checks
        .iter()
        .find(|c| c.check_id == "CHK-15-DYNAMIC-MODEL-AND-RESULTS")
        .and_then(|c| {
            c.evidence_refs
                .iter()
                .find(|e| e.kind == "dynamic_result_bundle")
        })
        .and_then(|e| e.sha256.as_deref())
    {
        match dynamic_result_bundle {
            Some(cur_dyn) => match cur_dyn.compute_canonical_sha256() {
                Ok(cur_sha) if cur_sha == cur_dyn.canonical_sha256 && cur_sha == prev_dyn_sha => {}
                Ok(cur_sha) => {
                    freshness.result_hash_matches = false;
                    freshness.stale_reasons.push(format!(
                        "Dynamic result bundle SHA-256 changed: verified '{prev_dyn_sha}' vs current '{cur_sha}'."
                    ));
                }
                Err(e) => {
                    freshness.result_hash_matches = false;
                    freshness.stale_reasons.push(format!(
                        "Current dynamic result bundle failed validation: {e}"
                    ));
                }
            },
            None => {
                freshness.result_hash_matches = false;
                freshness.stale_reasons.push(
                    "Previously verified dynamic result bundle is missing from freshness check."
                        .to_string(),
                );
            }
        }
    } else if dynamic_result_bundle.is_some()
        && prev
            .checks
            .iter()
            .any(|c| c.check_id == "CHK-15-DYNAMIC-MODEL-AND-RESULTS")
    {
        freshness.result_hash_matches = false;
        freshness.stale_reasons.push(
            "New dynamic result bundle exists that was not part of the previous verification."
                .to_string(),
        );
    }

    freshness.is_fresh = prev.provenance.evidence_fresh
        && freshness.model_hash_matches
        && freshness.result_hash_matches
        && freshness.revision_matches
        && freshness.manifest_valid;

    freshness
}

fn unit_system_str(preset: UnitSystemPreset) -> &'static str {
    match preset {
        UnitSystemPreset::SiMmN => "SI_MM_N",
        UnitSystemPreset::SiMKn => "SI_M_KN",
    }
}

/// Read-only verification workflow evaluating structural model engineering completeness,
/// solver/result reconciliation, 2D/orthotropic/dynamic checks, provenance, and strict
/// `EngineeringChecked` (Level 7) promotion.
pub fn run_structural_verification_workflow(
    workspace: &Path,
    params: &StructuralVerifyParams,
) -> Result<StructuralVerifyToolReport, String> {
    let ext = resolve_structural_model(workspace, params)?;
    let (has_extended, has_dynamic) = model_capabilities(&ext);

    let result_bundle = resolve_inline_or_file(
        workspace,
        params.result_bundle.clone(),
        params.result_bundle_file.as_deref(),
        "result_bundle",
    )?;

    let dynamic_result_bundle = resolve_inline_or_file(
        workspace,
        params.dynamic_result_bundle.clone(),
        params.dynamic_result_bundle_file.as_deref(),
        "dynamic_result_bundle",
    )?;

    let previous_report = resolve_inline_or_file(
        workspace,
        params.previous_report.clone(),
        params.previous_report_file.as_deref(),
        "previous_report",
    )?;

    let project: Option<Project> = match params.project_file.as_deref() {
        Some(path) => Some(load_workspace_json(workspace, path, "project")?),
        None => None,
    };

    let (manifest_report, manifest_sha256): (Option<ManifestVerificationReport>, Option<String>) =
        match params.manifest_file.as_deref() {
            Some(path) => {
                let manifest: ArtifactManifest = load_workspace_json(workspace, path, "manifest")?;
                let m_sha = manifest
                    .canonical_manifest_sha256()
                    .map_err(|e| format!("Failed to hash manifest '{path}': {e}"))?;
                (Some(manifest.verify_on_disk(workspace)), Some(m_sha))
            }
            None => (None, None),
        };

    let mut context = params.context.clone();
    if let (Some(m_sha), Some(ap)) = (&manifest_sha256, &mut context.analysis_provenance) {
        if ap.expected_manifest_sha256.is_none() {
            ap.expected_manifest_sha256 = Some(m_sha.clone());
        }
    }
    if let Some(proj) = &project {
        if let Some(ctx_pid) = &context.project_id {
            if ctx_pid != &proj.id {
                return Err(format!(
                    "Project ID conflict: context declares '{}' while project file declares '{}'",
                    ctx_pid, proj.id
                ));
            }
        } else {
            context.project_id = Some(proj.id.clone());
        }

        if let Some(ctx_rev) = context.project_revision {
            if ctx_rev != proj.revision {
                return Err(format!(
                    "Project revision conflict: context declares rev {} while project file is at rev {}",
                    ctx_rev, proj.revision
                ));
            }
        } else {
            context.project_revision = Some(proj.revision);
        }

        let spec = context
            .unit_spec
            .get_or_insert_with(UnitVerificationSpec::default);
        if spec.expected_project_unit_system.is_none() {
            spec.expected_project_unit_system = Some(unit_system_str(proj.unit_system).to_string());
        }
    }

    if let (Some(man), Some(solver)) = (&manifest_report, &mut context.solver_evidence) {
        let integrity_ok = man.modified_count == 0 && man.missing_count == 0;
        let freshness_ok = man.stale_count == 0;
        solver.manifest_integrity_valid =
            Some(solver.manifest_integrity_valid.unwrap_or(true) && integrity_ok);
        solver.manifest_freshness_current =
            Some(solver.manifest_freshness_current.unwrap_or(true) && freshness_ok);
    }

    let report = if has_dynamic || dynamic_result_bundle.is_some() {
        verify_dynamic_structural_engineering(
            &ext,
            result_bundle.as_ref(),
            dynamic_result_bundle.as_ref(),
            &context,
        )
    } else if has_extended {
        verify_extended_structural_engineering(&ext, result_bundle.as_ref(), &context)
    } else {
        verify_structural_engineering(&ext.base, result_bundle.as_ref(), &context)
    };

    let is_extended_or_dynamic = has_extended || has_dynamic || dynamic_result_bundle.is_some();
    let manifest_all_valid = manifest_report.as_ref().map(|m| m.is_all_valid);
    let freshness_against_previous = previous_report.as_ref().map(|prev| {
        check_previous_freshness(
            prev,
            &ext,
            is_extended_or_dynamic,
            result_bundle.as_ref(),
            dynamic_result_bundle.as_ref(),
            context.project_revision,
            manifest_all_valid,
        )
    });

    Ok(StructuralVerifyToolReport {
        schema_version: "cemp.structural_verify_tool.v1".to_string(),
        read_only: true,
        project_id: project.as_ref().map(|p| p.id.clone()),
        project_revision: project.as_ref().map(|p| p.revision),
        manifest_verification: manifest_report
            .as_ref()
            .map(ManifestVerificationSummary::from),
        report,
        freshness_against_previous,
    })
}

/// Action supported by the `cemp_rfem_analysis_provenance` tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RfemAnalysisProvenanceAction {
    Create,
    Verify,
    AttachToManifest,
    DetectStale,
}

/// Loading factor entry for MCP provenance tool input/output.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LoadingFactorEntryDto {
    pub load_case_id: u32,
    pub factor: f64,
}

impl From<&LoadingFactorEntry> for LoadingFactorEntryDto {
    fn from(v: &LoadingFactorEntry) -> Self {
        Self {
            load_case_id: v.load_case_id,
            factor: v.factor,
        }
    }
}

impl From<LoadingFactorEntryDto> for LoadingFactorEntry {
    fn from(v: LoadingFactorEntryDto) -> Self {
        Self {
            load_case_id: v.load_case_id,
            factor: v.factor,
        }
    }
}

/// JSON-schema-enabled vendor-neutral DTO for `AnalysisProvenanceRecord`.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AnalysisProvenanceRecordDto {
    pub schema_version: String,
    pub project_id: String,
    pub manifest_sha256: String,
    #[serde(default = "default_solver_name")]
    pub solver_name: String,
    #[serde(alias = "rfem_version")]
    pub solver_version: String,
    #[serde(alias = "dlubal_api_version")]
    pub api_version: String,
    #[serde(alias = "rfem_model_name")]
    pub model_name: String,
    #[serde(alias = "rfem_model_guid")]
    pub model_guid: String,
    pub model_revision: u64,
    pub model_sha256: String,
    pub analysis_id: String,
    pub executed_at: String,
    pub load_case_ids: Vec<u32>,
    pub load_combination_ids: Vec<u32>,
    #[serde(default)]
    pub loading_factors: BTreeMap<String, Vec<LoadingFactorEntryDto>>,
    pub analysis_type: String,
    pub solver_status: String,
    #[serde(default)]
    pub result_units: BTreeMap<String, String>,
    pub result_bundle_sha256: String,
    pub source: String,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub solver_extensions: BTreeMap<String, serde_json::Value>,
    pub record_sha256: String,
}

fn default_solver_name() -> String {
    "Dlubal RFEM".to_string()
}

impl From<&AnalysisProvenanceRecord> for AnalysisProvenanceRecordDto {
    fn from(r: &AnalysisProvenanceRecord) -> Self {
        Self {
            schema_version: r.schema_version.clone(),
            project_id: r.project_id.clone(),
            manifest_sha256: r.manifest_sha256.clone(),
            solver_name: r.solver_name.clone(),
            solver_version: r.solver_version.clone(),
            api_version: r.api_version.clone(),
            model_name: r.model_name.clone(),
            model_guid: r.model_guid.clone(),
            model_revision: r.model_revision,
            model_sha256: r.model_sha256.clone(),
            analysis_id: r.analysis_id.clone(),
            executed_at: r.executed_at.clone(),
            load_case_ids: r.load_case_ids.clone(),
            load_combination_ids: r.load_combination_ids.clone(),
            loading_factors: r
                .loading_factors
                .iter()
                .map(|(k, v)| {
                    (
                        k.clone(),
                        v.iter().map(LoadingFactorEntryDto::from).collect(),
                    )
                })
                .collect(),
            analysis_type: r.analysis_type.clone(),
            solver_status: r.solver_status.clone(),
            result_units: r.result_units.clone(),
            result_bundle_sha256: r.result_bundle_sha256.clone(),
            source: r.source.clone(),
            created_at: r.created_at.clone(),
            solver_extensions: r.solver_extensions.clone(),
            record_sha256: r.record_sha256.clone(),
        }
    }
}

impl From<AnalysisProvenanceRecordDto> for AnalysisProvenanceRecord {
    fn from(r: AnalysisProvenanceRecordDto) -> Self {
        Self {
            schema_version: r.schema_version,
            project_id: r.project_id,
            manifest_sha256: r.manifest_sha256,
            solver_name: r.solver_name,
            solver_version: r.solver_version,
            api_version: r.api_version,
            model_name: r.model_name,
            model_guid: r.model_guid,
            model_revision: r.model_revision,
            model_sha256: r.model_sha256,
            analysis_id: r.analysis_id,
            executed_at: r.executed_at,
            load_case_ids: r.load_case_ids,
            load_combination_ids: r.load_combination_ids,
            loading_factors: r
                .loading_factors
                .into_iter()
                .map(|(k, v)| (k, v.into_iter().map(LoadingFactorEntry::from).collect()))
                .collect(),
            analysis_type: r.analysis_type,
            solver_status: r.solver_status,
            result_units: r.result_units,
            result_bundle_sha256: r.result_bundle_sha256,
            source: r.source,
            created_at: r.created_at,
            solver_extensions: r.solver_extensions,
            record_sha256: r.record_sha256,
        }
    }
}

/// JSON-schema-enabled DTO for `StaleAnalysisNotice`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StaleAnalysisNoticeDto {
    pub analysis_id: String,
    pub recorded_model_revision: u64,
    pub current_project_revision: u64,
    pub is_stale: bool,
    pub record_sha256_valid: bool,
    pub reason: String,
}

impl From<StaleAnalysisNotice> for StaleAnalysisNoticeDto {
    fn from(n: StaleAnalysisNotice) -> Self {
        Self {
            analysis_id: n.analysis_id,
            recorded_model_revision: n.recorded_model_revision,
            current_project_revision: n.current_project_revision,
            is_stale: n.is_stale,
            record_sha256_valid: n.record_sha256_valid,
            reason: n.reason,
        }
    }
}

/// JSON-schema-enabled DTO for `AnalysisRecordVerification`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AnalysisRecordVerificationDto {
    pub analysis_id: String,
    pub valid: bool,
    pub record_sha256_valid: bool,
    pub project_id_matches: bool,
    pub revision_current: bool,
    pub model_sha256_matches: bool,
    pub result_sha256_matches: bool,
    pub manifest_sha256_matches: bool,
    pub failures: Vec<String>,
}

impl From<AnalysisRecordVerification> for AnalysisRecordVerificationDto {
    fn from(v: AnalysisRecordVerification) -> Self {
        Self {
            analysis_id: v.analysis_id,
            valid: v.valid,
            record_sha256_valid: v.record_sha256_valid,
            project_id_matches: v.project_id_matches,
            revision_current: v.revision_current,
            model_sha256_matches: v.model_sha256_matches,
            result_sha256_matches: v.result_sha256_matches,
            manifest_sha256_matches: v.manifest_sha256_matches,
            failures: v.failures,
        }
    }
}

/// Parameters for creating, verifying, attaching, or auditing solver analysis provenance records.
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RfemAnalysisProvenanceParams {
    pub action: RfemAnalysisProvenanceAction,
    #[serde(default)]
    pub project_file: Option<String>,
    #[serde(default)]
    pub manifest_file: Option<String>,
    #[serde(default)]
    pub record: Option<AnalysisProvenanceRecordDto>,
    #[serde(default)]
    pub record_file: Option<String>,
    #[serde(default)]
    pub output_file: Option<String>,
    #[serde(default)]
    pub analysis_id: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub manifest_sha256: Option<String>,
    #[serde(default)]
    pub solver_name: Option<String>,
    #[serde(default, alias = "rfem_version")]
    pub solver_version: Option<String>,
    #[serde(default, alias = "dlubal_api_version")]
    pub api_version: Option<String>,
    #[serde(default, alias = "rfem_model_name")]
    pub model_name: Option<String>,
    #[serde(default, alias = "rfem_model_guid")]
    pub model_guid: Option<String>,
    #[serde(default)]
    pub model_revision: Option<u64>,
    #[serde(default)]
    pub model_sha256: Option<String>,
    #[serde(default)]
    pub executed_at: Option<String>,
    #[serde(default)]
    pub load_case_ids: Vec<u32>,
    #[serde(default)]
    pub load_combination_ids: Vec<u32>,
    #[serde(default)]
    pub loading_factors: BTreeMap<String, Vec<LoadingFactorEntryDto>>,
    #[serde(default)]
    pub analysis_type: Option<String>,
    #[serde(default)]
    pub solver_status: Option<String>,
    #[serde(default)]
    pub result_units: BTreeMap<String, String>,
    #[serde(default)]
    pub result_bundle_sha256: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub solver_extensions: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    pub expected_model_sha256: Option<String>,
    #[serde(default)]
    pub expected_result_sha256: Option<String>,
}

/// Structured output returned by `cemp_rfem_analysis_provenance`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct RfemAnalysisProvenanceReport {
    pub schema_version: String,
    pub action: RfemAnalysisProvenanceAction,
    pub manifest_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record: Option<AnalysisProvenanceRecordDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification: Option<AnalysisRecordVerificationDto>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stale_records: Vec<StaleAnalysisNoticeDto>,
    pub message: String,
}

fn unknown_if_missing(opt: Option<String>) -> String {
    match opt {
        Some(s) if !s.trim().is_empty() => s,
        _ => "UNKNOWN".to_string(),
    }
}

pub fn run_rfem_analysis_provenance_workflow(
    workspace: &Path,
    params: &RfemAnalysisProvenanceParams,
) -> Result<RfemAnalysisProvenanceReport, String> {
    let project: Option<Project> = match params.project_file.as_deref() {
        Some(path) => Some(load_workspace_json(workspace, path, "project")?),
        None => None,
    };

    let manifest_opt: Option<ArtifactManifest> = match params.manifest_file.as_deref() {
        Some(path) => Some(load_workspace_json(workspace, path, "manifest")?),
        None => None,
    };

    let manifest_sha256 = match &manifest_opt {
        Some(m) => Some(
            m.canonical_manifest_sha256()
                .map_err(|e| format!("Failed to hash manifest: {e}"))?,
        ),
        None => params.manifest_sha256.clone(),
    };

    match params.action {
        RfemAnalysisProvenanceAction::Create => {
            let analysis_id = unknown_if_missing(params.analysis_id.clone());
            if analysis_id == "UNKNOWN" {
                return Err(
                    "analysis_id is required when creating an analysis provenance record".into(),
                );
            }
            let project_id = params
                .project_id
                .clone()
                .or_else(|| project.as_ref().map(|p| p.id.clone()))
                .or_else(|| manifest_opt.as_ref().map(|m| m.project_id.clone()))
                .unwrap_or_else(|| "UNKNOWN".to_string());
            let model_revision = params
                .model_revision
                .or_else(|| project.as_ref().map(|p| p.revision))
                .or_else(|| manifest_opt.as_ref().map(|m| m.project_revision))
                .unwrap_or(0);
            let m_sha = unknown_if_missing(manifest_sha256.clone());

            let loading_factors = params
                .loading_factors
                .iter()
                .map(|(k, v)| {
                    (
                        k.clone(),
                        v.iter()
                            .map(|e| LoadingFactorEntry {
                                load_case_id: e.load_case_id,
                                factor: e.factor,
                            })
                            .collect(),
                    )
                })
                .collect();

            let record = AnalysisProvenanceRecord {
                schema_version: ANALYSIS_PROVENANCE_SCHEMA_VERSION.to_string(),
                project_id,
                manifest_sha256: m_sha,
                solver_name: params
                    .solver_name
                    .clone()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| "Dlubal RFEM".to_string()),
                solver_version: unknown_if_missing(params.solver_version.clone()),
                api_version: unknown_if_missing(params.api_version.clone()),
                model_name: unknown_if_missing(params.model_name.clone()),
                model_guid: unknown_if_missing(params.model_guid.clone()),
                model_revision,
                model_sha256: unknown_if_missing(params.model_sha256.clone()),
                analysis_id,
                executed_at: unknown_if_missing(params.executed_at.clone()),
                load_case_ids: params.load_case_ids.clone(),
                load_combination_ids: params.load_combination_ids.clone(),
                loading_factors,
                analysis_type: unknown_if_missing(params.analysis_type.clone()),
                solver_status: unknown_if_missing(params.solver_status.clone()),
                result_units: params.result_units.clone(),
                result_bundle_sha256: unknown_if_missing(params.result_bundle_sha256.clone()),
                source: unknown_if_missing(params.source.clone()),
                created_at: unknown_if_missing(params.created_at.clone()),
                solver_extensions: params.solver_extensions.clone(),
                record_sha256: String::new(),
            }
            .seal()
            .map_err(|e| format!("Failed to seal analysis provenance record: {e}"))?;

            if let Some(out_rel) = params.output_file.as_deref() {
                let out_path = resolve_safe_workspace_path(workspace, out_rel)
                    .map_err(|e| format!("Invalid output_file path '{out_rel}': {e}"))?;
                let json = serde_json::to_string_pretty(&record)
                    .map_err(|e| format!("Failed to serialize analysis provenance record: {e}"))?;
                cemp_project::write_file_atomically(&out_path, json.as_bytes())
                    .map_err(|e| format!("Failed to write analysis provenance record: {e}"))?;
            }

            Ok(RfemAnalysisProvenanceReport {
                schema_version: "cemp.rfem_analysis_provenance_tool.v1".to_string(),
                action: params.action,
                manifest_sha256,
                record: Some(AnalysisProvenanceRecordDto::from(&record)),
                verification: None,
                stale_records: Vec::new(),
                message: "Sealed immutable analysis provenance record.".to_string(),
            })
        }
        RfemAnalysisProvenanceAction::AttachToManifest => {
            let manifest_rel = params
                .manifest_file
                .as_deref()
                .ok_or_else(|| "manifest_file is required for attach_to_manifest".to_string())?;
            if manifest_opt.is_none() {
                return Err("manifest_file could not be loaded".to_string());
            }
            let record: AnalysisProvenanceRecord =
                match (&params.record, params.record_file.as_deref()) {
                    (Some(r), None) => r.clone().into(),
                    (None, Some(path)) => {
                        load_workspace_json(workspace, path, "analysis_provenance")?
                    }
                    _ => return Err(
                        "Provide exactly one of `record` or `record_file` for attach_to_manifest"
                            .to_string(),
                    ),
                };
            let analysis_id = record.analysis_id.clone();

            let manifest_path = resolve_safe_workspace_path(workspace, manifest_rel)
                .map_err(|e| format!("Invalid manifest_file path '{manifest_rel}': {e}"))?;
            let _manifest_lock = cemp_project::acquire_advisory_lock(
                &workspace.join(".cemp").join("manifest.lock"),
                std::time::Duration::from_secs(5),
            )?;
            let mut manifest = ArtifactManifest::load_from_file(&manifest_path)
                .map_err(|e| format!("Failed to reload manifest_file under lock: {e}"))?;
            manifest
                .register_analysis_record(record.clone())
                .map_err(|e| format!("Failed to attach analysis provenance record: {e}"))?;

            let json = serde_json::to_string_pretty(&manifest)
                .map_err(|e| format!("Failed to serialize updated manifest: {e}"))?;
            cemp_project::write_file_atomically(&manifest_path, json.as_bytes())
                .map_err(|e| format!("Failed to commit updated manifest: {e}"))?;

            let updated_sha = manifest
                .canonical_manifest_sha256()
                .map_err(|e| format!("Failed to hash updated manifest: {e}"))?;

            Ok(RfemAnalysisProvenanceReport {
                schema_version: "cemp.rfem_analysis_provenance_tool.v1".to_string(),
                action: params.action,
                manifest_sha256: Some(updated_sha),
                record: Some(AnalysisProvenanceRecordDto::from(&record)),
                verification: None,
                stale_records: Vec::new(),
                message: format!(
                    "Attached analysis provenance record '{analysis_id}' to manifest."
                ),
            })
        }
        RfemAnalysisProvenanceAction::Verify => {
            if let Some(manifest) = &manifest_opt {
                let aid = params
                    .analysis_id
                    .as_deref()
                    .or_else(|| params.record.as_ref().map(|r| r.analysis_id.as_str()))
                    .ok_or_else(|| {
                        "analysis_id (or record.analysis_id) is required when verifying against a manifest"
                            .to_string()
                    })?;
                let verification = manifest.verify_analysis_record(
                    aid,
                    params.expected_model_sha256.as_deref(),
                    params.expected_result_sha256.as_deref(),
                );
                let msg = if verification.valid {
                    format!("Analysis provenance record '{aid}' verified against manifest.")
                } else {
                    format!(
                        "Analysis provenance verification failed for '{aid}': {}",
                        verification.failures.join("; ")
                    )
                };
                return Ok(RfemAnalysisProvenanceReport {
                    schema_version: "cemp.rfem_analysis_provenance_tool.v1".to_string(),
                    action: params.action,
                    manifest_sha256,
                    record: None,
                    verification: Some(AnalysisRecordVerificationDto::from(verification)),
                    stale_records: Vec::new(),
                    message: msg,
                });
            }

            let record: AnalysisProvenanceRecord = match (
                &params.record,
                params.record_file.as_deref(),
            ) {
                (Some(r), None) => r.clone().into(),
                (None, Some(path)) => load_workspace_json(workspace, path, "analysis_provenance")?,
                _ => return Err(
                    "Provide `manifest_file` + `analysis_id` or `record`/`record_file` for verify"
                        .to_string(),
                ),
            };
            let mut failures = Vec::new();
            let record_sha256_valid = match record.verify_record_sha256() {
                Ok(ok) => {
                    if !ok {
                        failures.push("record_sha256 mismatch".to_string());
                    }
                    ok
                }
                Err(e) => {
                    failures.push(format!("record_sha256 computation failed: {e}"));
                    false
                }
            };
            let model_sha256_matches = match params.expected_model_sha256.as_deref() {
                Some(exp) => {
                    let ok = record.model_sha256 == exp;
                    if !ok {
                        failures.push("model_sha256 mismatch".to_string());
                    }
                    ok
                }
                None => true,
            };
            let result_sha256_matches = match params.expected_result_sha256.as_deref() {
                Some(exp) => {
                    let ok = record.result_bundle_sha256 == exp;
                    if !ok {
                        failures.push("result_bundle_sha256 mismatch".to_string());
                    }
                    ok
                }
                None => true,
            };
            let valid = failures.is_empty();
            let verification = AnalysisRecordVerificationDto {
                analysis_id: record.analysis_id.clone(),
                valid,
                record_sha256_valid,
                project_id_matches: true,
                revision_current: true,
                model_sha256_matches,
                result_sha256_matches,
                manifest_sha256_matches: true,
                failures,
            };
            Ok(RfemAnalysisProvenanceReport {
                schema_version: "cemp.rfem_analysis_provenance_tool.v1".to_string(),
                action: params.action,
                manifest_sha256,
                record: Some(AnalysisProvenanceRecordDto::from(&record)),
                verification: Some(verification),
                stale_records: Vec::new(),
                message: if valid {
                    "Standalone analysis provenance record verified.".to_string()
                } else {
                    "Standalone analysis provenance verification failed.".to_string()
                },
            })
        }
        RfemAnalysisProvenanceAction::DetectStale => {
            let manifest = manifest_opt
                .ok_or_else(|| "manifest_file is required for detect_stale".to_string())?;
            let stale_records: Vec<StaleAnalysisNoticeDto> = manifest
                .detect_stale_analysis_records()
                .into_iter()
                .map(StaleAnalysisNoticeDto::from)
                .collect();
            let count = stale_records.len();
            Ok(RfemAnalysisProvenanceReport {
                schema_version: "cemp.rfem_analysis_provenance_tool.v1".to_string(),
                action: params.action,
                manifest_sha256,
                record: None,
                verification: None,
                stale_records,
                message: format!("Detected {count} stale or hash-invalid analysis record(s)."),
            })
        }
    }
}
