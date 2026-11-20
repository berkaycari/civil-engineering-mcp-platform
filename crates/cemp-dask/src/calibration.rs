//! Laboratory calibration ingestion and strict provenance-preserving update
//! workflow for DASK `ExtendedStructuralModel` parameters (`H8`).

use crate::error::DaskError;
use crate::extended_mapping::{
    DaskAccelerogramInput, DaskExtendedConversionOptions, DaskJointStiffnessOverride,
    DaskOrthotropicMaterialOverride,
};
use crate::schema::DaskModel;
use crate::validation::validate_dask_model;
use cemp_structural::InputProvenanceStatus;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Input payload updating lab-measured densities, orthotropic balsa properties,
/// semi-rigid joint stiffnesses, or KYH ground motions on a DASK model.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DaskCalibrationUpdateRequest {
    /// Optional measured material/orthotropic overrides keyed by DASK material name (e.g. `"balsa"`).
    #[serde(default)]
    pub orthotropic_materials: BTreeMap<String, DaskOrthotropicMaterialOverride>,
    /// Optional per-part mass updates in grams (`part_id -> (mass_g, provenance)`).
    #[serde(default)]
    pub part_mass_overrides_g: BTreeMap<String, (f64, InputProvenanceStatus)>,
    /// Optional per-hardware mass updates in grams (`hardware_id -> (mass_g, provenance)`).
    #[serde(default)]
    pub hardware_mass_overrides_g: BTreeMap<String, (f64, InputProvenanceStatus)>,
    /// Optional fallback wood density (`kg/m^3`) with explicit provenance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_volume_density_kg_m3: Option<(f64, InputProvenanceStatus)>,
    /// Optional calibrated joint stiffness overrides keyed by DASK joint ID.
    #[serde(default)]
    pub joint_stiffness_overrides: BTreeMap<String, DaskJointStiffnessOverride>,
    /// Optional calibrated viscous damping ratio (`0.0..0.5`) with explicit provenance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub damping_ratio: Option<(f64, InputProvenanceStatus)>,
    /// Optional calibrated `KYH1` accelerogram record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kyh1: Option<DaskAccelerogramInput>,
    /// Optional calibrated `KYH2` accelerogram record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kyh2: Option<DaskAccelerogramInput>,
    /// Optional laboratory source reference note (required when asserting `Measured` entries).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lab_source_reference: Option<String>,
}

/// Provenance audit summary emitted by [`apply_dask_calibration_update`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DaskCalibrationProvenanceSummary {
    pub measured_material_count: usize,
    pub measured_part_mass_count: usize,
    pub measured_joint_stiffness_count: usize,
    pub kyh1_provenance: Option<InputProvenanceStatus>,
    pub kyh2_provenance: Option<InputProvenanceStatus>,
    pub damping_provenance: InputProvenanceStatus,
    pub remaining_uncalibrated_parts: usize,
    pub remaining_uncalibrated_joints: usize,
    pub eligible_for_engineering_checked_when_live_solved: bool,
    pub blocking_reasons: Vec<String>,
}

/// Output of [`apply_dask_calibration_update`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DaskCalibrationUpdateReport {
    pub model_version: String,
    pub project_id: String,
    pub updated_options: DaskExtendedConversionOptions,
    pub provenance_summary: DaskCalibrationProvenanceSummary,
}

fn check_finite_pos(
    val: f64,
    entity: &'static str,
    id: &str,
    field: &str,
) -> Result<(), DaskError> {
    if !val.is_finite() || val <= 0.0 {
        return Err(DaskError::InvalidValue {
            entity,
            id: id.to_string(),
            field: field.to_string(),
            reason: "must be finite and strictly positive".into(),
        });
    }
    Ok(())
}

/// Applies typed laboratory calibration updates while preserving strict
/// `Measured` vs `Estimated`/`Unknown` provenance boundaries.
pub fn apply_dask_calibration_update(
    model: &DaskModel,
    existing: Option<DaskExtendedConversionOptions>,
    update: &DaskCalibrationUpdateRequest,
) -> Result<DaskCalibrationUpdateReport, DaskError> {
    let _ = validate_dask_model(model)?;
    let mut opts = existing.unwrap_or_default();

    for (mat_name, mat) in &update.orthotropic_materials {
        check_finite_pos(mat.e1_pa, "orthotropic_material", mat_name, "e1_pa")?;
        check_finite_pos(mat.e2_pa, "orthotropic_material", mat_name, "e2_pa")?;
        check_finite_pos(mat.g12_pa, "orthotropic_material", mat_name, "g12_pa")?;
        check_finite_pos(
            mat.density_kg_m3,
            "orthotropic_material",
            mat_name,
            "density_kg_m3",
        )?;
        if !mat.nu12.is_finite() || mat.nu12 <= -1.0 || mat.nu12 >= 0.5 {
            return Err(DaskError::InvalidValue {
                entity: "orthotropic_material",
                id: mat_name.clone(),
                field: "nu12".into(),
                reason: "Poisson ratio must be finite and in (-1.0, 0.5)".into(),
            });
        }
        if mat.provenance == InputProvenanceStatus::Measured
            && mat
                .source_reference
                .as_deref()
                .unwrap_or("")
                .trim()
                .is_empty()
            && update
                .lab_source_reference
                .as_deref()
                .unwrap_or("")
                .trim()
                .is_empty()
        {
            return Err(DaskError::InvalidValue {
                entity: "orthotropic_material",
                id: mat_name.clone(),
                field: "source_reference".into(),
                reason: "Measured material provenance requires explicit lab source_reference"
                    .into(),
            });
        }
        opts.orthotropic_materials
            .insert(mat_name.clone(), mat.clone());
    }

    let known_parts: std::collections::BTreeSet<&str> =
        model.parts.iter().map(|p| p.id.as_str()).collect();
    for (part_id, (mass_g, prov)) in &update.part_mass_overrides_g {
        if !known_parts.contains(part_id.as_str()) {
            return Err(DaskError::MissingReference {
                entity: "calibration_update",
                id: part_id.clone(),
                target: "part",
                target_id: part_id.clone(),
            });
        }
        check_finite_pos(*mass_g, "part_mass", part_id, "mass_g")?;
        opts.part_mass_overrides_kg
            .insert(part_id.clone(), (*mass_g / 1000.0, *prov));
    }

    for (hw_id, (mass_g, prov)) in &update.hardware_mass_overrides_g {
        check_finite_pos(*mass_g, "hardware_mass", hw_id, "mass_g")?;
        opts.hardware_mass_overrides_kg
            .insert(hw_id.clone(), (*mass_g / 1000.0, *prov));
    }

    if let Some((rho, prov)) = update.fallback_volume_density_kg_m3 {
        check_finite_pos(rho, "density", "fallback_volume_density_kg_m3", "density")?;
        if prov == InputProvenanceStatus::Measured
            && update
                .lab_source_reference
                .as_deref()
                .unwrap_or("")
                .trim()
                .is_empty()
        {
            return Err(DaskError::InvalidValue {
                entity: "calibration_update",
                id: "fallback_volume_density_kg_m3".into(),
                field: "lab_source_reference".into(),
                reason: "Measured density provenance requires lab_source_reference".into(),
            });
        }
        opts.fallback_volume_density_kg_m3 = Some((rho, prov));
    }

    let known_joints: std::collections::BTreeSet<&str> =
        model.joints.iter().map(|j| j.id.as_str()).collect();
    for (jid, j_ovr) in &update.joint_stiffness_overrides {
        if !known_joints.contains(jid.as_str()) {
            return Err(DaskError::MissingReference {
                entity: "calibration_update",
                id: jid.clone(),
                target: "joint",
                target_id: jid.clone(),
            });
        }
        check_finite_pos(
            j_ovr.rotational_stiffness_nm_rad,
            "joint_stiffness",
            jid,
            "rotational_stiffness_nm_rad",
        )?;
        opts.joint_stiffness_overrides
            .insert(jid.clone(), j_ovr.clone());
    }

    if let Some((zeta, prov)) = update.damping_ratio {
        if !zeta.is_finite() || zeta <= 0.0 || zeta >= 0.5 {
            return Err(DaskError::InvalidValue {
                entity: "calibration_update",
                id: "damping_ratio".into(),
                field: "damping_ratio".into(),
                reason: "damping_ratio must be finite in (0.0, 0.5)".into(),
            });
        }
        opts.damping_ratio = zeta;
        opts.damping_provenance = prov;
    }

    if let Some(kyh1) = &update.kyh1 {
        check_finite_pos(kyh1.dt_s, "kyh1", &kyh1.name, "dt_s")?;
        if kyh1.values.is_empty() || kyh1.values.iter().any(|v| !v.is_finite()) {
            return Err(DaskError::InvalidValue {
                entity: "kyh1",
                id: kyh1.name.clone(),
                field: "values".into(),
                reason: "accelerogram values must be non-empty finite numbers".into(),
            });
        }
        opts.kyh1 = Some(kyh1.clone());
    }

    if let Some(kyh2) = &update.kyh2 {
        check_finite_pos(kyh2.dt_s, "kyh2", &kyh2.name, "dt_s")?;
        if kyh2.values.is_empty() || kyh2.values.iter().any(|v| !v.is_finite()) {
            return Err(DaskError::InvalidValue {
                entity: "kyh2",
                id: kyh2.name.clone(),
                field: "values".into(),
                reason: "accelerogram values must be non-empty finite numbers".into(),
            });
        }
        opts.kyh2 = Some(kyh2.clone());
    }

    let measured_material_count = opts
        .orthotropic_materials
        .values()
        .filter(|m| m.provenance == InputProvenanceStatus::Measured)
        .count();
    let measured_part_mass_count = opts
        .part_mass_overrides_kg
        .values()
        .filter(|(_, p)| *p == InputProvenanceStatus::Measured)
        .count();
    let measured_joint_stiffness_count = opts
        .joint_stiffness_overrides
        .values()
        .filter(|j| j.provenance == InputProvenanceStatus::Measured)
        .count();

    let remaining_uncalibrated_parts = model
        .parts
        .iter()
        .filter(|p| {
            let override_measured = opts
                .part_mass_overrides_kg
                .get(&p.id)
                .is_some_and(|(_, prov)| *prov == InputProvenanceStatus::Measured);
            let native_measured = p.mass.basis.eq_ignore_ascii_case("measured");
            !(override_measured || native_measured)
        })
        .count();

    let remaining_uncalibrated_joints = model
        .joints
        .iter()
        .filter(|j| {
            !opts
                .joint_stiffness_overrides
                .get(&j.id)
                .is_some_and(|ovr| ovr.provenance == InputProvenanceStatus::Measured)
        })
        .count();

    let mut blocking_reasons = Vec::new();
    if measured_material_count == 0 {
        blocking_reasons.push("Missing measured orthotropic balsa material coupon tests".into());
    }
    if remaining_uncalibrated_parts > 0 {
        blocking_reasons.push(format!(
            "{remaining_uncalibrated_parts} structural parts still use estimated/unknown mass"
        ));
    }
    if remaining_uncalibrated_joints > 0 {
        blocking_reasons.push(format!(
            "{remaining_uncalibrated_joints} joints still use uncalibrated rotational/axial stiffness"
        ));
    }
    if opts
        .kyh1
        .as_ref()
        .is_none_or(|k| k.provenance != InputProvenanceStatus::Measured)
        || opts
            .kyh2
            .as_ref()
            .is_none_or(|k| k.provenance != InputProvenanceStatus::Measured)
    {
        blocking_reasons
            .push("KYH1/KYH2 measured specification accelerograms are incomplete".into());
    }

    let eligible = blocking_reasons.is_empty();

    Ok(DaskCalibrationUpdateReport {
        model_version: model.version.clone(),
        project_id: model.project_id.clone(),
        updated_options: opts.clone(),
        provenance_summary: DaskCalibrationProvenanceSummary {
            measured_material_count,
            measured_part_mass_count,
            measured_joint_stiffness_count,
            kyh1_provenance: opts.kyh1.as_ref().map(|k| k.provenance),
            kyh2_provenance: opts.kyh2.as_ref().map(|k| k.provenance),
            damping_provenance: opts.damping_provenance,
            remaining_uncalibrated_parts,
            remaining_uncalibrated_joints,
            eligible_for_engineering_checked_when_live_solved: eligible,
            blocking_reasons,
        },
    })
}
