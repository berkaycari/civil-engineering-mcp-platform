use cemp_project::manifest::{
    resolve_safe_workspace_path, ArtifactManifest, ManifestVerificationReport,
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
use std::fs;
use std::path::Path;

/// Input parameters for the read-only `cemp_structural_verify` workflow tool.
#[derive(Debug, Clone, Default, Deserialize, Serialize, JsonSchema)]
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
