use cemp_project::manifest::{resolve_safe_workspace_path, ArtifactManifest, ManifestVerificationReport};
use cemp_project::{Project, UnitSystemPreset};
use cemp_structural::{
    verify_structural_engineering, StructuralModel, StructuralResultBundle,
    StructuralVerificationReport, UnitVerificationSpec, VerificationEvidenceContext,
    VerificationFreshnessReport,
};
use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

pub const STRUCTURAL_VERIFY_TOOL_SCHEMA_VERSION: &str = "cemp.mcp.structural_verify.v1";

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct StructuralVerifyParams {
    /// Inline structural model JSON. Mutually exclusive with `model_file`.
    #[serde(default)]
    pub model: Option<StructuralModel>,
    /// Workspace-relative JSON file path to a serialized `StructuralModel`.
    #[serde(default)]
    pub model_file: Option<String>,
    /// Inline extracted SI result bundle JSON. Mutually exclusive with `result_bundle_file`.
    #[serde(default)]
    pub result_bundle: Option<StructuralResultBundle>,
    /// Workspace-relative JSON file path to a serialized `StructuralResultBundle`.
    #[serde(default)]
    pub result_bundle_file: Option<String>,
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

fn unit_system_str(preset: UnitSystemPreset) -> &'static str {
    match preset {
        UnitSystemPreset::SiMmN => "SI_MM_N",
        UnitSystemPreset::SiMKn => "SI_M_KN",
    }
}

/// Read-only verification workflow evaluating structural model engineering completeness,
/// solver/result reconciliation, provenance, and strict `EngineeringChecked` (Level 7) promotion.
pub fn run_structural_verification_workflow(
    workspace: &Path,
    params: &StructuralVerifyParams,
) -> Result<StructuralVerifyToolReport, String> {
    let model = resolve_inline_or_file(
        workspace,
        params.model.clone(),
        params.model_file.as_deref(),
        "model",
    )?
    .ok_or_else(|| "Either `model` or `model_file` must be provided.".to_string())?;

    let result_bundle = resolve_inline_or_file(
        workspace,
        params.result_bundle.clone(),
        params.result_bundle_file.as_deref(),
        "result_bundle",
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

    let manifest_report: Option<ManifestVerificationReport> = match params.manifest_file.as_deref()
    {
        Some(path) => {
            let manifest: ArtifactManifest = load_workspace_json(workspace, path, "manifest")?;
            Some(manifest.verify_on_disk(workspace))
        }
        None => None,
    };

    let mut context = params.context.clone();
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
        solver.manifest_integrity_valid = Some(
            solver
                .manifest_integrity_valid
                .unwrap_or(true)
                && integrity_ok,
        );
        solver.manifest_freshness_current = Some(
            solver
                .manifest_freshness_current
                .unwrap_or(true)
                && freshness_ok,
        );
    }

    let report = verify_structural_engineering(&model, result_bundle.as_ref(), &context);

    let manifest_all_valid = manifest_report.as_ref().map(|m| m.is_all_valid);
    let freshness_against_previous = previous_report.as_ref().map(|prev| {
        prev.verify_freshness(
            &model,
            result_bundle.as_ref(),
            context.project_revision,
            manifest_all_valid,
        )
    });

    Ok(StructuralVerifyToolReport {
        schema_version: STRUCTURAL_VERIFY_TOOL_SCHEMA_VERSION.to_string(),
        read_only: true,
        project_id: context.project_id,
        project_revision: context.project_revision,
        manifest_verification: manifest_report.as_ref().map(ManifestVerificationSummary::from),
        report,
        freshness_against_previous,
    })
}