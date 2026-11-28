//! Cross-artifact M6.7.6 provenance chain tying DASK `engineering-v1` sources,
//! mapped `ExtendedStructuralModel`, reversible `DaskEntityIdMap`, Excel quantity
//! schedules (`.xlsx`), AutoCAD drawings (`.dxf`/`.dwg`), RFEM static and dynamic
//! result bundles, and `StructuralVerificationReport` to a single project revision
//! and cryptographic SHA-256 manifest.

use crate::error::DaskError;
use crate::extended_mapping::DaskExtendedConversionResult;
use crate::id_map::{DaskEntityIdMap, DaskEntityKind};
use cemp_project::manifest::{
    normalize_rel_path_str, resolve_safe_workspace_path, ArtifactManifest, ArtifactType,
};
use cemp_project::{
    sha256_workspace_file_safe, CrossArtifactNode, CrossArtifactProvenanceChain, Project,
};
use cemp_structural::{
    verify_dynamic_structural_engineering, CheckStatus, ExtendedStructuralModel,
    InputProvenanceStatus, MaterialConstitutiveModel, StructuralDynamicResultBundle,
    StructuralResultBundle, StructuralVerificationReport, VerificationEvidenceContext,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub const DASK_PROVENANCE_CHAIN_SCHEMA_VERSION: &str = "cemp.dask.provenance_chain.v1";

/// Workspace-relative artifact paths bound into a single DASK revision provenance chain.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DaskWorkflowArtifactPaths {
    pub dask_source_rel_path: String,
    pub extended_model_rel_path: String,
    pub entity_id_map_rel_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub excel_schedule_rel_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub autocad_drawing_rel_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rfem_static_results_rel_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rfem_dynamic_results_rel_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sap2000_model_rel_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sap2000_static_results_rel_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sap2000_dynamic_results_rel_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification_report_rel_path: Option<String>,
}

/// Cryptographic SHA-256 record linking every cross-discipline artifact in one workflow revision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DaskCrossArtifactProvenanceBundle {
    pub schema_version: String,
    pub project_id: String,
    pub project_revision: u64,
    pub dask_source_rel_path: String,
    pub dask_source_sha256: String,
    pub extended_model_rel_path: String,
    pub extended_model_sha256: String,
    pub entity_id_map_rel_path: String,
    pub entity_id_map_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub excel_schedule_rel_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub excel_schedule_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub autocad_drawing_rel_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub autocad_drawing_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rfem_static_results_rel_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rfem_static_results_canonical_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rfem_dynamic_results_rel_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rfem_dynamic_results_canonical_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sap2000_model_rel_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sap2000_model_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sap2000_static_results_rel_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sap2000_static_results_canonical_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sap2000_dynamic_results_rel_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sap2000_dynamic_results_canonical_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification_report_rel_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification_report_sha256: Option<String>,
    pub manifest_canonical_hash: String,
}

impl DaskCrossArtifactProvenanceBundle {
    /// Converts this DASK revision provenance bundle into a vendor-neutral
    /// [`cemp_project::CrossArtifactProvenanceChain`] DAG reusing `cemp_project` verification.
    pub fn to_cross_artifact_chain(
        &self,
        workspace: &Path,
        project: &Project,
        manifest: &ArtifactManifest,
    ) -> Result<CrossArtifactProvenanceChain, DaskError> {
        let ext_file_sha =
            sha256_file_safe(workspace, &self.extended_model_rel_path, "extended_model")?.1;
        let map_file_sha =
            sha256_file_safe(workspace, &self.entity_id_map_rel_path, "entity_id_map")?.1;
        let mut nodes = vec![
            CrossArtifactNode {
                role: "dask_source".into(),
                artifact_type: ArtifactType::MetadataJson,
                rel_path: self.dask_source_rel_path.clone(),
                sha256: self.dask_source_sha256.clone(),
                parent_roles: Vec::new(),
                source_revision: Some(self.project_revision),
            },
            CrossArtifactNode {
                role: "entity_id_map".into(),
                artifact_type: ArtifactType::MetadataJson,
                rel_path: self.entity_id_map_rel_path.clone(),
                sha256: map_file_sha,
                parent_roles: vec!["dask_source".into()],
                source_revision: Some(self.project_revision),
            },
            CrossArtifactNode {
                role: "extended_structural_model".into(),
                artifact_type: ArtifactType::MetadataJson,
                rel_path: self.extended_model_rel_path.clone(),
                sha256: ext_file_sha,
                parent_roles: vec!["dask_source".into(), "entity_id_map".into()],
                source_revision: Some(self.project_revision),
            },
        ];
        if let (Some(rel), Some(sha)) = (
            self.excel_schedule_rel_path.as_deref(),
            self.excel_schedule_sha256.as_deref(),
        ) {
            nodes.push(CrossArtifactNode {
                role: "excel_schedule".into(),
                artifact_type: ArtifactType::ScheduleXlsx,
                rel_path: rel.to_string(),
                sha256: sha.to_string(),
                parent_roles: vec!["dask_source".into()],
                source_revision: Some(self.project_revision),
            });
        }
        if let (Some(rel), Some(sha)) = (
            self.autocad_drawing_rel_path.as_deref(),
            self.autocad_drawing_sha256.as_deref(),
        ) {
            nodes.push(CrossArtifactNode {
                role: "autocad_drawing".into(),
                artifact_type: ArtifactType::DrawingDxf,
                rel_path: rel.to_string(),
                sha256: sha.to_string(),
                parent_roles: vec!["dask_source".into()],
                source_revision: Some(self.project_revision),
            });
        }
        if let Some(rel) = self.rfem_static_results_rel_path.as_deref() {
            let static_file_sha = sha256_file_safe(workspace, rel, "rfem_static_results")?.1;
            nodes.push(CrossArtifactNode {
                role: "rfem_static_results".into(),
                artifact_type: ArtifactType::AnalysisResultJson,
                rel_path: rel.to_string(),
                sha256: static_file_sha,
                parent_roles: vec!["extended_structural_model".into()],
                source_revision: Some(self.project_revision),
            });
        }
        if let Some(rel) = self.rfem_dynamic_results_rel_path.as_deref() {
            let dyn_file_sha = sha256_file_safe(workspace, rel, "rfem_dynamic_results")?.1;
            nodes.push(CrossArtifactNode {
                role: "rfem_dynamic_results".into(),
                artifact_type: ArtifactType::AnalysisResultJson,
                rel_path: rel.to_string(),
                sha256: dyn_file_sha,
                parent_roles: vec!["extended_structural_model".into()],
                source_revision: Some(self.project_revision),
            });
        }
        if let (Some(rel), Some(sha)) = (
            self.sap2000_model_rel_path.as_deref(),
            self.sap2000_model_sha256.as_deref(),
        ) {
            nodes.push(CrossArtifactNode {
                role: "sap2000_model".into(),
                artifact_type: ArtifactType::ModelSdb,
                rel_path: rel.to_string(),
                sha256: sha.to_string(),
                parent_roles: vec!["extended_structural_model".into()],
                source_revision: Some(self.project_revision),
            });
        }
        let sap_parent_role = if self.sap2000_model_rel_path.is_some() {
            "sap2000_model"
        } else {
            "extended_structural_model"
        };
        if let Some(rel) = self.sap2000_static_results_rel_path.as_deref() {
            let static_file_sha = sha256_file_safe(workspace, rel, "sap2000_static_results")?.1;
            nodes.push(CrossArtifactNode {
                role: "sap2000_static_results".into(),
                artifact_type: ArtifactType::AnalysisResultJson,
                rel_path: rel.to_string(),
                sha256: static_file_sha,
                parent_roles: vec![sap_parent_role.into()],
                source_revision: Some(self.project_revision),
            });
        }
        if let Some(rel) = self.sap2000_dynamic_results_rel_path.as_deref() {
            let dyn_file_sha = sha256_file_safe(workspace, rel, "sap2000_dynamic_results")?.1;
            nodes.push(CrossArtifactNode {
                role: "sap2000_dynamic_results".into(),
                artifact_type: ArtifactType::AnalysisResultJson,
                rel_path: rel.to_string(),
                sha256: dyn_file_sha,
                parent_roles: vec![sap_parent_role.into()],
                source_revision: Some(self.project_revision),
            });
        }
        if let Some(rel) = self.verification_report_rel_path.as_deref() {
            let ver_file_sha = sha256_file_safe(workspace, rel, "verification_report")?.1;
            nodes.push(CrossArtifactNode {
                role: "verification_report".into(),
                artifact_type: ArtifactType::MetadataJson,
                rel_path: rel.to_string(),
                sha256: ver_file_sha,
                parent_roles: vec!["extended_structural_model".into()],
                source_revision: Some(self.project_revision),
            });
        }
        let mut meta = BTreeMap::new();
        meta.insert("domain".into(), "dask-competition".into());
        meta.insert(
            "extended_model_canonical_sha256".into(),
            self.extended_model_sha256.clone(),
        );
        meta.insert(
            "entity_id_map_canonical_sha256".into(),
            self.entity_id_map_sha256.clone(),
        );
        Ok(CrossArtifactProvenanceChain::new(
            project, manifest, nodes, meta,
        ))
    }
}

/// Result of fail-closed verification of a DASK cross-artifact provenance chain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DaskCrossArtifactVerificationReport {
    pub all_valid: bool,
    pub project_id: String,
    pub project_revision: u64,
    pub manifest_all_valid: bool,
    pub checks_passed: Vec<String>,
    pub failures: Vec<String>,
}

fn sha256_file_safe(
    workspace: &Path,
    rel_path: &str,
    label: &str,
) -> Result<(String, String), DaskError> {
    sha256_workspace_file_safe(workspace, rel_path).map_err(|e| DaskError::InvalidValue {
        entity: "artifact_path",
        id: label.into(),
        field: "path".into(),
        reason: e.to_string(),
    })
}

fn load_workspace_json<T: serde::de::DeserializeOwned>(
    workspace: &Path,
    rel_path: &str,
    label: &str,
) -> Result<(String, T), DaskError> {
    let norm = normalize_rel_path_str(rel_path).map_err(|e| DaskError::InvalidValue {
        entity: "artifact_path",
        id: label.into(),
        field: "path".into(),
        reason: e.to_string(),
    })?;
    let abs =
        resolve_safe_workspace_path(workspace, &norm).map_err(|e| DaskError::InvalidValue {
            entity: "artifact_path",
            id: label.into(),
            field: "path".into(),
            reason: e.to_string(),
        })?;
    let content = fs::read_to_string(&abs)
        .map_err(|e| DaskError::Io(format!("read {label} ({norm}): {e}")))?;
    let parsed = serde_json::from_str(&content)
        .map_err(|e| DaskError::JsonParse(format!("parse {label} ({norm}): {e}")))?;
    Ok((norm, parsed))
}

/// Evaluates [`verify_dynamic_structural_engineering`] on a DASK M6.7.5 conversion output,
/// merging DASK provenance records and unsupported entity notices into the evidence context.
pub fn verify_dask_extended_workflow(
    converted: &DaskExtendedConversionResult,
    static_bundle: Option<&StructuralResultBundle>,
    dynamic_bundle: Option<&StructuralDynamicResultBundle>,
    base_context: &VerificationEvidenceContext,
) -> StructuralVerificationReport {
    let mut ctx = base_context.clone();
    for rec in &converted.provenance_records {
        ctx.provenance_records.push(rec.clone());
    }
    for iso in &converted.extended_model.base.materials {
        let already_declared = ctx.material_constitutive_specs.iter().any(|s| match s {
            MaterialConstitutiveModel::Isotropic { material_id } => *material_id == iso.id,
            MaterialConstitutiveModel::Orthotropic { material_id, .. } => *material_id == iso.id,
        });
        if already_declared {
            continue;
        }
        let ortho_by_id = converted
            .entity_id_map
            .get_cemp_id(DaskEntityKind::OrthotropicMaterial, &iso.name)
            .and_then(|oid| {
                converted
                    .extended_model
                    .orthotropic_materials
                    .iter()
                    .find(|o| o.id == oid)
            });
        let ortho_match = ortho_by_id.or_else(|| {
            converted
                .extended_model
                .orthotropic_materials
                .iter()
                .find(|o| o.name == iso.name || o.name == format!("{}_orthotropic", iso.name))
        });
        if let Some(ortho) = ortho_match {
            let effective_status = ortho
                .property_provenance
                .as_ref()
                .map(|pp| pp.worst_status())
                .unwrap_or_else(|| ortho.provenance.unwrap_or(InputProvenanceStatus::Unknown));
            ctx.material_constitutive_specs
                .push(MaterialConstitutiveModel::Orthotropic {
                    material_id: iso.id,
                    e1_pa: Some(ortho.e1.value()),
                    e2_pa: Some(ortho.e2.value()),
                    e3_pa: ortho.e3.map(|v| v.value()),
                    nu12: Some(ortho.nu12.value()),
                    nu13: ortho.nu13.map(|v| v.value()),
                    nu23: ortho.nu23.map(|v| v.value()),
                    g12_pa: Some(ortho.g12.value()),
                    g13_pa: ortho.g13.map(|v| v.value()),
                    g23_pa: ortho.g23.map(|v| v.value()),
                    source_status: effective_status,
                    property_provenance: ortho.property_provenance.clone(),
                });
        }
    }
    for notice in &converted.unsupported_notices {
        ctx.unsupported_entities.push(notice.clone());
    }
    verify_dynamic_structural_engineering(
        &converted.extended_model,
        static_bundle,
        dynamic_bundle,
        &ctx,
    )
}

/// Verifies consistency across DASK source, `ExtendedStructuralModel`, `DaskEntityIdMap`,
/// Excel schedule, AutoCAD DXF/DWG drawing, RFEM static & dynamic result bundles, and
/// `StructuralVerificationReport`, then registers all files in `manifest` under the same
/// `project.id` and `project.revision`.
pub fn verify_and_register_dask_workflow_artifacts(
    workspace: &Path,
    project: &Project,
    manifest: &mut ArtifactManifest,
    converted: &DaskExtendedConversionResult,
    paths: &DaskWorkflowArtifactPaths,
) -> Result<DaskCrossArtifactProvenanceBundle, DaskError> {
    if manifest.project_id != project.id || manifest.project_revision != project.revision {
        return Err(DaskError::InvalidValue {
            entity: "manifest",
            id: manifest.project_id.clone(),
            field: "project_revision".into(),
            reason: format!(
                "manifest ({}, rev {}) does not match project ({}, rev {})",
                manifest.project_id, manifest.project_revision, project.id, project.revision
            ),
        });
    }

    let (dask_norm, dask_file_sha) =
        sha256_file_safe(workspace, &paths.dask_source_rel_path, "dask_source")?;
    if dask_file_sha != converted.intermediate_model.source_sha256 {
        return Err(DaskError::InvalidValue {
            entity: "dask_source",
            id: dask_norm,
            field: "sha256".into(),
            reason: format!(
                "disk file SHA-256 '{dask_file_sha}' differs from converted intermediate source_sha256 '{}'",
                converted.intermediate_model.source_sha256
            ),
        });
    }

    let expected_ext_sha =
        converted
            .extended_model
            .canonical_sha256()
            .map_err(|e| DaskError::InvalidValue {
                entity: "extended_model",
                id: converted.intermediate_model.project_id.clone(),
                field: "canonical_sha256".into(),
                reason: e,
            })?;
    let (ext_norm, disk_ext): (String, ExtendedStructuralModel) =
        load_workspace_json(workspace, &paths.extended_model_rel_path, "extended_model")?;
    let disk_ext_sha = disk_ext
        .canonical_sha256()
        .map_err(|e| DaskError::InvalidValue {
            entity: "extended_model",
            id: ext_norm.clone(),
            field: "canonical_sha256".into(),
            reason: e,
        })?;
    if disk_ext_sha != expected_ext_sha {
        return Err(DaskError::InvalidValue {
            entity: "extended_model",
            id: ext_norm,
            field: "canonical_sha256".into(),
            reason: format!(
                "disk model SHA-256 '{disk_ext_sha}' does not match converted model SHA-256 '{expected_ext_sha}'"
            ),
        });
    }

    let expected_map_sha = converted.entity_id_map.canonical_sha256()?;
    let (map_norm, mut disk_map): (String, DaskEntityIdMap) =
        load_workspace_json(workspace, &paths.entity_id_map_rel_path, "entity_id_map")?;
    disk_map.reindex()?;
    let disk_map_sha = disk_map.canonical_sha256()?;
    if disk_map_sha != expected_map_sha {
        return Err(DaskError::InvalidValue {
            entity: "entity_id_map",
            id: map_norm,
            field: "canonical_sha256".into(),
            reason: format!(
                "disk entity_id_map SHA-256 '{disk_map_sha}' does not match expected '{expected_map_sha}'"
            ),
        });
    }

    manifest
        .add_artifact_from_file(workspace, &dask_norm, ArtifactType::MetadataJson)
        .map_err(|e| DaskError::Io(e.to_string()))?;
    manifest
        .add_artifact_from_file(workspace, &ext_norm, ArtifactType::MetadataJson)
        .map_err(|e| DaskError::Io(e.to_string()))?;
    manifest
        .add_artifact_from_file(workspace, &map_norm, ArtifactType::MetadataJson)
        .map_err(|e| DaskError::Io(e.to_string()))?;

    let (excel_rel, excel_sha) = if let Some(rel) = paths.excel_schedule_rel_path.as_deref() {
        let (norm, sha) = sha256_file_safe(workspace, rel, "excel_schedule")?;
        manifest
            .add_artifact_from_file(workspace, &norm, ArtifactType::ScheduleXlsx)
            .map_err(|e| DaskError::Io(e.to_string()))?;
        (Some(norm), Some(sha))
    } else {
        (None, None)
    };

    let (cad_rel, cad_sha) = if let Some(rel) = paths.autocad_drawing_rel_path.as_deref() {
        let (norm, sha) = sha256_file_safe(workspace, rel, "autocad_drawing")?;
        manifest
            .add_artifact_from_file(workspace, &norm, ArtifactType::DrawingDxf)
            .map_err(|e| DaskError::Io(e.to_string()))?;
        (Some(norm), Some(sha))
    } else {
        (None, None)
    };

    let (static_rel, static_sha) = if let Some(rel) = paths.rfem_static_results_rel_path.as_deref()
    {
        let (norm, bundle): (String, StructuralResultBundle) =
            load_workspace_json(workspace, rel, "rfem_static_results")?;
        let computed_sha = validate_static_bundle_link(project, &norm, &bundle)?;
        manifest
            .add_artifact_from_file(workspace, &norm, ArtifactType::AnalysisResultJson)
            .map_err(|e| DaskError::Io(e.to_string()))?;
        (Some(norm), Some(computed_sha))
    } else {
        (None, None)
    };

    let (dyn_rel, dyn_sha) = if let Some(rel) = paths.rfem_dynamic_results_rel_path.as_deref() {
        let (norm, bundle): (String, StructuralDynamicResultBundle) =
            load_workspace_json(workspace, rel, "rfem_dynamic_results")?;
        validate_dynamic_bundle_link(project, &norm, &expected_ext_sha, None, &bundle)?;
        manifest
            .add_artifact_from_file(workspace, &norm, ArtifactType::AnalysisResultJson)
            .map_err(|e| DaskError::Io(e.to_string()))?;
        (Some(norm), Some(bundle.canonical_sha256))
    } else {
        (None, None)
    };

    let (sap_model_rel, sap_model_sha) = if let Some(rel) = paths.sap2000_model_rel_path.as_deref()
    {
        let (norm, sha) = sha256_file_safe(workspace, rel, "sap2000_model")?;
        manifest
            .add_artifact_from_file(workspace, &norm, ArtifactType::ModelSdb)
            .map_err(|e| DaskError::Io(e.to_string()))?;
        (Some(norm), Some(sha))
    } else {
        (None, None)
    };

    let (sap_static_rel, sap_static_sha) = if let Some(rel) =
        paths.sap2000_static_results_rel_path.as_deref()
    {
        let (norm, bundle): (String, StructuralResultBundle) =
            load_workspace_json(workspace, rel, "sap2000_static_results")?;
        let computed_sha = validate_static_bundle_link(project, &norm, &bundle)?;
        if let (Some(model_sha), Some(source_id)) = (
            sap_model_sha.as_deref(),
            bundle.result_set.source.model_id.as_deref(),
        ) {
            if source_id != model_sha && source_id != expected_ext_sha {
                return Err(DaskError::InvalidValue {
                        entity: "sap2000_static_results",
                        id: norm,
                        field: "source.model_id".into(),
                        reason: format!(
                            "SAP2000 static bundle source model_id '{source_id}' does not match SAP2000 .sdb '{model_sha}'"
                        ),
                    });
            }
        }
        manifest
            .add_artifact_from_file(workspace, &norm, ArtifactType::AnalysisResultJson)
            .map_err(|e| DaskError::Io(e.to_string()))?;
        (Some(norm), Some(computed_sha))
    } else {
        (None, None)
    };

    let (sap_dyn_rel, sap_dyn_sha) =
        if let Some(rel) = paths.sap2000_dynamic_results_rel_path.as_deref() {
            let (norm, bundle): (String, StructuralDynamicResultBundle) =
                load_workspace_json(workspace, rel, "sap2000_dynamic_results")?;
            validate_dynamic_bundle_link(
                project,
                &norm,
                &expected_ext_sha,
                sap_model_sha.as_deref(),
                &bundle,
            )?;
            manifest
                .add_artifact_from_file(workspace, &norm, ArtifactType::AnalysisResultJson)
                .map_err(|e| DaskError::Io(e.to_string()))?;
            (Some(norm), Some(bundle.canonical_sha256))
        } else {
            (None, None)
        };

    let (ver_rel, ver_sha) = if let Some(rel) = paths.verification_report_rel_path.as_deref() {
        let (norm, report): (String, StructuralVerificationReport) =
            load_workspace_json(workspace, rel, "verification_report")?;
        validate_verification_report_link(
            project,
            &norm,
            &expected_ext_sha,
            static_sha.as_deref().or(sap_static_sha.as_deref()),
            dyn_sha.as_deref().or(sap_dyn_sha.as_deref()),
            &report,
        )?;
        manifest
            .add_artifact_from_file(workspace, &norm, ArtifactType::MetadataJson)
            .map_err(|e| DaskError::Io(e.to_string()))?;
        (Some(norm), Some(report.report_sha256))
    } else {
        (None, None)
    };

    Ok(DaskCrossArtifactProvenanceBundle {
        schema_version: DASK_PROVENANCE_CHAIN_SCHEMA_VERSION.to_string(),
        project_id: project.id.clone(),
        project_revision: project.revision,
        dask_source_rel_path: dask_norm,
        dask_source_sha256: dask_file_sha,
        extended_model_rel_path: ext_norm,
        extended_model_sha256: expected_ext_sha,
        entity_id_map_rel_path: map_norm,
        entity_id_map_sha256: expected_map_sha,
        excel_schedule_rel_path: excel_rel,
        excel_schedule_sha256: excel_sha,
        autocad_drawing_rel_path: cad_rel,
        autocad_drawing_sha256: cad_sha,
        rfem_static_results_rel_path: static_rel,
        rfem_static_results_canonical_sha256: static_sha,
        rfem_dynamic_results_rel_path: dyn_rel,
        rfem_dynamic_results_canonical_sha256: dyn_sha,
        sap2000_model_rel_path: sap_model_rel,
        sap2000_model_sha256: sap_model_sha,
        sap2000_static_results_rel_path: sap_static_rel,
        sap2000_static_results_canonical_sha256: sap_static_sha,
        sap2000_dynamic_results_rel_path: sap_dyn_rel,
        sap2000_dynamic_results_canonical_sha256: sap_dyn_sha,
        verification_report_rel_path: ver_rel,
        verification_report_sha256: ver_sha,
        manifest_canonical_hash: manifest.canonical_hash(),
    })
}

/// Read-only verification of all cross-discipline DASK artifacts on disk against
/// `project`, `manifest`, and `bundle`. Fails closed on any drift, stale revision,
/// tamper, or unlinked SHA-256 mismatch.
pub fn verify_dask_cross_artifact_provenance(
    workspace: &Path,
    project: &Project,
    manifest: &ArtifactManifest,
    bundle: &DaskCrossArtifactProvenanceBundle,
) -> DaskCrossArtifactVerificationReport {
    let mut checks_passed = Vec::new();
    let mut failures = Vec::new();

    if bundle.project_id != project.id || bundle.project_revision != project.revision {
        failures.push(format!(
            "Provenance bundle ({}, rev {}) does not match project ({}, rev {})",
            bundle.project_id, bundle.project_revision, project.id, project.revision
        ));
    } else {
        checks_passed.push("project_identity_and_revision_match".into());
    }

    if manifest.project_id != project.id || manifest.project_revision != project.revision {
        failures.push(format!(
            "Manifest ({}, rev {}) does not match project ({}, rev {})",
            manifest.project_id, manifest.project_revision, project.id, project.revision
        ));
    }

    if manifest.canonical_hash() != bundle.manifest_canonical_hash {
        failures.push(format!(
            "Manifest canonical hash drifted: recorded '{}' vs current '{}'",
            bundle.manifest_canonical_hash,
            manifest.canonical_hash()
        ));
    } else {
        checks_passed.push("manifest_canonical_hash_match".into());
    }

    let man_report = manifest.verify_on_disk(workspace);
    if !man_report.is_all_valid {
        failures.push(format!(
            "Manifest on-disk verification failed: valid={}, modified={}, missing={}, stale={}",
            man_report.valid_count,
            man_report.modified_count,
            man_report.missing_count,
            man_report.stale_count
        ));
    } else {
        checks_passed.push("manifest_on_disk_sha256_and_freshness_valid".into());
    }

    for entry in &manifest.artifacts {
        if entry.source_revision != project.revision {
            failures.push(format!(
                "Artifact '{}' carries stale source_revision {} != project revision {}",
                entry.path, entry.source_revision, project.revision
            ));
        }
    }

    match sha256_file_safe(workspace, &bundle.dask_source_rel_path, "dask_source") {
        Ok((_, sha)) if sha == bundle.dask_source_sha256 => {
            checks_passed.push("dask_source_sha256_verified".into());
        }
        Ok((_, sha)) => failures.push(format!(
            "DASK source SHA-256 drifted: recorded '{}' vs disk '{sha}'",
            bundle.dask_source_sha256
        )),
        Err(e) => failures.push(format!("DASK source verification error: {e}")),
    }

    match load_workspace_json::<ExtendedStructuralModel>(
        workspace,
        &bundle.extended_model_rel_path,
        "extended_model",
    ) {
        Ok((_, ext)) => match ext.canonical_sha256() {
            Ok(sha) if sha == bundle.extended_model_sha256 => {
                if let Err(e) = ext.validate() {
                    failures.push(format!("ExtendedStructuralModel validation failed: {e}"));
                } else {
                    checks_passed.push("extended_model_canonical_sha256_verified".into());
                }
            }
            Ok(sha) => failures.push(format!(
                "ExtendedStructuralModel canonical SHA-256 drifted: recorded '{}' vs disk '{sha}'",
                bundle.extended_model_sha256
            )),
            Err(e) => failures.push(format!("ExtendedStructuralModel hash error: {e}")),
        },
        Err(e) => failures.push(format!("ExtendedStructuralModel load error: {e}")),
    }

    match load_workspace_json::<DaskEntityIdMap>(
        workspace,
        &bundle.entity_id_map_rel_path,
        "entity_id_map",
    ) {
        Ok((_, mut map)) => match map.reindex().and_then(|()| map.canonical_sha256()) {
            Ok(sha) if sha == bundle.entity_id_map_sha256 => {
                checks_passed.push("entity_id_map_canonical_sha256_verified".into());
            }
            Ok(sha) => failures.push(format!(
                "DaskEntityIdMap SHA-256 drifted: recorded '{}' vs disk '{sha}'",
                bundle.entity_id_map_sha256
            )),
            Err(e) => failures.push(format!("DaskEntityIdMap verification error: {e}")),
        },
        Err(e) => failures.push(format!("DaskEntityIdMap load error: {e}")),
    }

    if let (Some(rel), Some(expected)) = (
        bundle.excel_schedule_rel_path.as_deref(),
        bundle.excel_schedule_sha256.as_deref(),
    ) {
        match sha256_file_safe(workspace, rel, "excel_schedule") {
            Ok((_, sha)) if sha == expected => {
                checks_passed.push("excel_schedule_sha256_verified".into());
            }
            Ok((_, sha)) => failures.push(format!(
                "Excel artifact '{rel}' SHA-256 drifted: expected '{expected}' vs '{sha}'"
            )),
            Err(e) => failures.push(format!("Excel verification error: {e}")),
        }
    }

    if let (Some(rel), Some(expected)) = (
        bundle.autocad_drawing_rel_path.as_deref(),
        bundle.autocad_drawing_sha256.as_deref(),
    ) {
        match sha256_file_safe(workspace, rel, "autocad_drawing") {
            Ok((_, sha)) if sha == expected => {
                checks_passed.push("autocad_drawing_sha256_verified".into());
            }
            Ok((_, sha)) => failures.push(format!(
                "AutoCAD artifact '{rel}' SHA-256 drifted: expected '{expected}' vs '{sha}'"
            )),
            Err(e) => failures.push(format!("AutoCAD verification error: {e}")),
        }
    }

    if let (Some(rel), Some(expected)) = (
        bundle.rfem_static_results_rel_path.as_deref(),
        bundle.rfem_static_results_canonical_sha256.as_deref(),
    ) {
        match load_workspace_json::<StructuralResultBundle>(workspace, rel, "rfem_static_results")
            .and_then(|(norm, sb)| validate_static_bundle_link(project, &norm, &sb))
        {
            Ok(sha) if sha == expected => {
                checks_passed.push("rfem_static_results_verified".into());
            }
            Ok(sha) => failures.push(format!(
                "RFEM static results SHA-256 drifted: expected '{expected}' vs '{sha}'"
            )),
            Err(e) => failures.push(format!("RFEM static results verification error: {e}")),
        }
    }

    if let (Some(rel), Some(expected)) = (
        bundle.rfem_dynamic_results_rel_path.as_deref(),
        bundle.rfem_dynamic_results_canonical_sha256.as_deref(),
    ) {
        match load_workspace_json::<StructuralDynamicResultBundle>(
            workspace,
            rel,
            "rfem_dynamic_results",
        )
        .and_then(|(norm, db)| {
            validate_dynamic_bundle_link(project, &norm, &bundle.extended_model_sha256, None, &db)?;
            Ok(db.canonical_sha256)
        }) {
            Ok(sha) if sha == expected => {
                checks_passed.push("rfem_dynamic_results_verified".into());
            }
            Ok(sha) => failures.push(format!(
                "RFEM dynamic results SHA-256 drifted: expected '{expected}' vs '{sha}'"
            )),
            Err(e) => failures.push(format!("RFEM dynamic results verification error: {e}")),
        }
    }

    if let (Some(rel), Some(expected)) = (
        bundle.sap2000_model_rel_path.as_deref(),
        bundle.sap2000_model_sha256.as_deref(),
    ) {
        match sha256_file_safe(workspace, rel, "sap2000_model") {
            Ok((_, sha)) if sha == expected => {
                checks_passed.push("sap2000_model_sha256_verified".into());
            }
            Ok((_, sha)) => failures.push(format!(
                "SAP2000 model '{rel}' SHA-256 drifted: expected '{expected}' vs '{sha}'"
            )),
            Err(e) => failures.push(format!("SAP2000 model verification error: {e}")),
        }
    }

    if let (Some(rel), Some(expected)) = (
        bundle.sap2000_static_results_rel_path.as_deref(),
        bundle.sap2000_static_results_canonical_sha256.as_deref(),
    ) {
        match load_workspace_json::<StructuralResultBundle>(
            workspace,
            rel,
            "sap2000_static_results",
        )
        .and_then(|(norm, sb)| validate_static_bundle_link(project, &norm, &sb))
        {
            Ok(sha) if sha == expected => {
                checks_passed.push("sap2000_static_results_verified".into());
            }
            Ok(sha) => failures.push(format!(
                "SAP2000 static results SHA-256 drifted: expected '{expected}' vs '{sha}'"
            )),
            Err(e) => failures.push(format!("SAP2000 static results verification error: {e}")),
        }
    }

    if let (Some(rel), Some(expected)) = (
        bundle.sap2000_dynamic_results_rel_path.as_deref(),
        bundle.sap2000_dynamic_results_canonical_sha256.as_deref(),
    ) {
        match load_workspace_json::<StructuralDynamicResultBundle>(
            workspace,
            rel,
            "sap2000_dynamic_results",
        )
        .and_then(|(norm, db)| {
            validate_dynamic_bundle_link(
                project,
                &norm,
                &bundle.extended_model_sha256,
                bundle.sap2000_model_sha256.as_deref(),
                &db,
            )?;
            Ok(db.canonical_sha256)
        }) {
            Ok(sha) if sha == expected => {
                checks_passed.push("sap2000_dynamic_results_verified".into());
            }
            Ok(sha) => failures.push(format!(
                "SAP2000 dynamic results SHA-256 drifted: expected '{expected}' vs '{sha}'"
            )),
            Err(e) => failures.push(format!("SAP2000 dynamic results verification error: {e}")),
        }
    }

    if let (Some(rel), Some(expected)) = (
        bundle.verification_report_rel_path.as_deref(),
        bundle.verification_report_sha256.as_deref(),
    ) {
        match load_workspace_json::<StructuralVerificationReport>(
            workspace,
            rel,
            "verification_report",
        )
        .and_then(|(norm, report)| {
            validate_verification_report_link(
                project,
                &norm,
                &bundle.extended_model_sha256,
                bundle
                    .rfem_static_results_canonical_sha256
                    .as_deref()
                    .or(bundle.sap2000_static_results_canonical_sha256.as_deref()),
                bundle
                    .rfem_dynamic_results_canonical_sha256
                    .as_deref()
                    .or(bundle.sap2000_dynamic_results_canonical_sha256.as_deref()),
                &report,
            )?;
            Ok(report.report_sha256)
        }) {
            Ok(sha) if sha == expected => {
                checks_passed.push("verification_report_verified".into());
            }
            Ok(sha) => failures.push(format!(
                "Verification report SHA-256 drifted: expected '{expected}' vs '{sha}'"
            )),
            Err(e) => failures.push(format!("Verification report error: {e}")),
        }
    }

    DaskCrossArtifactVerificationReport {
        all_valid: failures.is_empty(),
        project_id: project.id.clone(),
        project_revision: project.revision,
        manifest_all_valid: man_report.is_all_valid,
        checks_passed,
        failures,
    }
}

fn validate_static_bundle_link(
    project: &Project,
    norm: &str,
    bundle: &StructuralResultBundle,
) -> Result<String, DaskError> {
    let recomputed = bundle
        .canonical_sha256()
        .map_err(|e| DaskError::InvalidValue {
            entity: "rfem_static_results",
            id: norm.to_string(),
            field: "canonical_sha256".into(),
            reason: e.to_string(),
        })?;
    if bundle.project_id.as_deref() != Some(project.id.as_str()) {
        return Err(DaskError::InvalidValue {
            entity: "rfem_static_results",
            id: norm.to_string(),
            field: "project_id".into(),
            reason: format!(
                "bundle project_id '{:?}' does not match project '{}'",
                bundle.project_id, project.id
            ),
        });
    }
    if bundle.project_revision != Some(project.revision) {
        return Err(DaskError::InvalidValue {
            entity: "rfem_static_results",
            id: norm.to_string(),
            field: "project_revision".into(),
            reason: format!(
                "bundle project_revision {:?} does not match project revision {}",
                bundle.project_revision, project.revision
            ),
        });
    }
    Ok(recomputed)
}

fn validate_dynamic_bundle_link(
    project: &Project,
    norm: &str,
    expected_ext_sha: &str,
    alternate_model_sha: Option<&str>,
    bundle: &StructuralDynamicResultBundle,
) -> Result<(), DaskError> {
    let recomputed = bundle
        .compute_canonical_sha256()
        .map_err(|e| DaskError::InvalidValue {
            entity: "rfem_dynamic_results",
            id: norm.to_string(),
            field: "canonical_sha256".into(),
            reason: e.to_string(),
        })?;
    if recomputed != bundle.canonical_sha256 {
        return Err(DaskError::InvalidValue {
            entity: "rfem_dynamic_results",
            id: norm.to_string(),
            field: "canonical_sha256".into(),
            reason: format!(
                "stored SHA-256 '{}' does not match recomputed '{recomputed}'",
                bundle.canonical_sha256
            ),
        });
    }
    if bundle.project_id.as_deref() != Some(project.id.as_str()) {
        return Err(DaskError::InvalidValue {
            entity: "rfem_dynamic_results",
            id: norm.to_string(),
            field: "project_id".into(),
            reason: format!(
                "bundle project_id '{:?}' does not match project '{}'",
                bundle.project_id, project.id
            ),
        });
    }
    if bundle.project_revision != Some(project.revision) {
        return Err(DaskError::InvalidValue {
            entity: "rfem_dynamic_results",
            id: norm.to_string(),
            field: "project_revision".into(),
            reason: format!(
                "bundle project_revision {:?} does not match project revision {}",
                bundle.project_revision, project.revision
            ),
        });
    }
    let matches_model = bundle.model_sha256.as_deref() == Some(expected_ext_sha)
        || (alternate_model_sha.is_some() && bundle.model_sha256.as_deref() == alternate_model_sha);
    if !matches_model {
        return Err(DaskError::InvalidValue {
            entity: "dynamic_results",
            id: norm.to_string(),
            field: "model_sha256".into(),
            reason: format!(
                "dynamic bundle model_sha256 '{:?}' does not match model '{expected_ext_sha}' or solver model '{alternate_model_sha:?}'",
                bundle.model_sha256
            ),
        });
    }
    Ok(())
}

fn validate_verification_report_link(
    project: &Project,
    norm: &str,
    expected_ext_sha: &str,
    static_sha: Option<&str>,
    dyn_sha: Option<&str>,
    report: &StructuralVerificationReport,
) -> Result<(), DaskError> {
    if report.provenance.project_id.as_deref() != Some(project.id.as_str()) {
        return Err(DaskError::InvalidValue {
            entity: "verification_report",
            id: norm.to_string(),
            field: "project_id".into(),
            reason: format!(
                "report project_id '{:?}' does not match project '{}'",
                report.provenance.project_id, project.id
            ),
        });
    }
    if report.provenance.project_revision != Some(project.revision) {
        return Err(DaskError::InvalidValue {
            entity: "verification_report",
            id: norm.to_string(),
            field: "project_revision".into(),
            reason: format!(
                "report project_revision {:?} does not match project revision {}",
                report.provenance.project_revision, project.revision
            ),
        });
    }
    if report.provenance.model_sha256 != expected_ext_sha {
        return Err(DaskError::InvalidValue {
            entity: "verification_report",
            id: norm.to_string(),
            field: "model_sha256".into(),
            reason: format!(
                "report model_sha256 '{}' does not match model '{expected_ext_sha}'",
                report.provenance.model_sha256
            ),
        });
    }
    if let Some(st_sha) = static_sha {
        if report.provenance.result_bundle_sha256.as_deref() != Some(st_sha) {
            return Err(DaskError::InvalidValue {
                entity: "verification_report",
                id: norm.to_string(),
                field: "result_bundle_sha256".into(),
                reason: format!(
                    "report static result SHA-256 '{:?}' does not match '{st_sha}'",
                    report.provenance.result_bundle_sha256
                ),
            });
        }
    }
    if let Some(dy_sha) = dyn_sha {
        let chk15_sha = report
            .checks
            .iter()
            .find(|c| c.check_id == "CHK-15-DYNAMIC-MODEL-AND-RESULTS")
            .and_then(|c| {
                c.evidence_refs
                    .iter()
                    .find(|e| e.kind == "dynamic_result_bundle")
            })
            .and_then(|e| e.sha256.as_deref());
        if chk15_sha != Some(dy_sha) {
            return Err(DaskError::InvalidValue {
                entity: "verification_report",
                id: norm.to_string(),
                field: "dynamic_result_bundle_sha256".into(),
                reason: format!(
                    "report CHK-15 dynamic bundle SHA-256 '{chk15_sha:?}' does not match '{dy_sha}'"
                ),
            });
        }
    }
    // Sanity check that an EngineeringChecked report cannot carry failing CHK-15.
    if report.promotion.promoted_to_engineering_checked
        && report
            .checks
            .iter()
            .any(|c| c.mandatory_for_level7 && c.status == CheckStatus::Fail)
    {
        return Err(DaskError::InvalidValue {
            entity: "verification_report",
            id: norm.to_string(),
            field: "promotion".into(),
            reason: "report claims promoted_to_engineering_checked despite mandatory check failure"
                .into(),
        });
    }
    Ok(())
}
