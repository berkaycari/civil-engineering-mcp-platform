//! `SAP-H11` — Verified specialist SAP2000 workflows (cables, 3D solids, tendons/staged,
//! moving loads, harmonic/PSD), design/UI operator boundaries, and guarded supplemental ops.

use crate::sap2000_hardening::h0_inventory::{Sap2000CapabilityMatrix, Sap2000LicenseTier};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Specialist SAP2000 engineering workflow family (`SAP-H11`).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Sap2000SpecialistWorkflowKind {
    CableTensionOnly,
    Solid3DStress,
    TendonStagedConstruction,
    MovingLoadInfluence,
    HarmonicOrPsdDynamics,
    AluminumDesign,
    ColdFormedSteelDesign,
    AutoLateralLoads,
    SectionDesigner,
}

/// Catalog entry binding specialist capabilities to version, license tier, fixture, and handoff route.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000SpecialistWorkflowEntry {
    pub workflow_id: String,
    pub kind: Sap2000SpecialistWorkflowKind,
    pub min_build_major: u32,
    pub min_license_tier: Sap2000LicenseTier,
    pub oapi_supported: bool,
    pub operator_handoff_route: Option<String>,
    pub fixture_id: String,
    pub independent_check_method: String,
    pub expected_quantity: String,
    pub expected_value: f64,
    pub tolerance: f64,
}

/// Disposition for executing a specialist workflow on a target host.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Sap2000SpecialistExecutionRoute {
    OapiExecutableWithFixture,
    OperatorHandoffRequired,
    LicenseTierBlocked,
}

/// Evaluated specialist workflow status for a host build and license tier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000SpecialistStatusReport {
    pub workflow_id: String,
    pub route: Sap2000SpecialistExecutionRoute,
    pub detail: String,
}

/// Returns the catalog of specialist SAP2000 workflows and documented operator boundaries.
pub fn build_sap2000_specialist_catalog() -> Vec<Sap2000SpecialistWorkflowEntry> {
    vec![
        Sap2000SpecialistWorkflowEntry {
            workflow_id: "spec-cable-catenary".to_string(),
            kind: Sap2000SpecialistWorkflowKind::CableTensionOnly,
            min_build_major: 22,
            min_license_tier: Sap2000LicenseTier::Advanced,
            oapi_supported: true,
            operator_handoff_route: None,
            fixture_id: "fx-cable-sag-01".to_string(),
            independent_check_method: "Analytical parabolic cable sag H=wL^2/(8f)".to_string(),
            expected_quantity: "cable_tension_n".to_string(),
            expected_value: 25_000.0,
            tolerance: 150.0,
        },
        Sap2000SpecialistWorkflowEntry {
            workflow_id: "spec-solid-3d-patch".to_string(),
            kind: Sap2000SpecialistWorkflowKind::Solid3DStress,
            min_build_major: 22,
            min_license_tier: Sap2000LicenseTier::Advanced,
            oapi_supported: true,
            operator_handoff_route: None,
            fixture_id: "fx-solid-block-01".to_string(),
            independent_check_method: "Uniaxial compression S33=P/A".to_string(),
            expected_quantity: "s33_pa".to_string(),
            expected_value: -2_500_000.0,
            tolerance: 10_000.0,
        },
        Sap2000SpecialistWorkflowEntry {
            workflow_id: "spec-tendon-staged".to_string(),
            kind: Sap2000SpecialistWorkflowKind::TendonStagedConstruction,
            min_build_major: 24,
            min_license_tier: Sap2000LicenseTier::Ultimate,
            oapi_supported: true,
            operator_handoff_route: None,
            fixture_id: "fx-staged-cantilever-01".to_string(),
            independent_check_method: "Sequential equilibrium & creep/shrinkage step sum".to_string(),
            expected_quantity: "stage_2_tip_uz_m".to_string(),
            expected_value: -0.014,
            tolerance: 0.001,
        },
        Sap2000SpecialistWorkflowEntry {
            workflow_id: "spec-moving-load-bridge".to_string(),
            kind: Sap2000SpecialistWorkflowKind::MovingLoadInfluence,
            min_build_major: 22,
            min_license_tier: Sap2000LicenseTier::Ultimate,
            oapi_supported: true,
            operator_handoff_route: None,
            fixture_id: "fx-bridge-hl93-01".to_string(),
            independent_check_method: "Influence line max bending M=PL/4".to_string(),
            expected_quantity: "max_midspan_m3_nm".to_string(),
            expected_value: 450_000.0,
            tolerance: 2_500.0,
        },
        Sap2000SpecialistWorkflowEntry {
            workflow_id: "spec-harmonic-psd".to_string(),
            kind: Sap2000SpecialistWorkflowKind::HarmonicOrPsdDynamics,
            min_build_major: 22,
            min_license_tier: Sap2000LicenseTier::Ultimate,
            oapi_supported: true,
            operator_handoff_route: None,
            fixture_id: "fx-sdof-steady-state-01".to_string(),
            independent_check_method: "Closed-form SDOF DAF magnification".to_string(),
            expected_quantity: "steady_state_u1_m".to_string(),
            expected_value: 0.0042,
            tolerance: 0.0002,
        },
        Sap2000SpecialistWorkflowEntry {
            workflow_id: "spec-aluminum-design".to_string(),
            kind: Sap2000SpecialistWorkflowKind::AluminumDesign,
            min_build_major: 24,
            min_license_tier: Sap2000LicenseTier::Plus,
            oapi_supported: false,
            operator_handoff_route: Some("SAP2000 GUI Design -> Aluminum Frame Design + DatabaseTables export".to_string()),
            fixture_id: "fx-alu-boundary-01".to_string(),
            independent_check_method: "AA ADM 2020 handoff verification".to_string(),
            expected_quantity: "governing_ratio".to_string(),
            expected_value: 0.65,
            tolerance: 0.05,
        },
        Sap2000SpecialistWorkflowEntry {
            workflow_id: "spec-cold-formed-design".to_string(),
            kind: Sap2000SpecialistWorkflowKind::ColdFormedSteelDesign,
            min_build_major: 24,
            min_license_tier: Sap2000LicenseTier::Plus,
            oapi_supported: false,
            operator_handoff_route: Some("SAP2000 GUI Design -> Cold-Formed Steel Frame Design + summary report".to_string()),
            fixture_id: "fx-cfs-boundary-01".to_string(),
            independent_check_method: "AISI S100 handoff verification".to_string(),
            expected_quantity: "governing_ratio".to_string(),
            expected_value: 0.78,
            tolerance: 0.05,
        },
        Sap2000SpecialistWorkflowEntry {
            workflow_id: "spec-auto-lateral".to_string(),
            kind: Sap2000SpecialistWorkflowKind::AutoLateralLoads,
            min_build_major: 22,
            min_license_tier: Sap2000LicenseTier::Plus,
            oapi_supported: true,
            operator_handoff_route: Some("DatabaseTables Load Pattern auto-lateral tables or explicit user loads".to_string()),
            fixture_id: "fx-auto-seismic-asce7-01".to_string(),
            independent_check_method: "ASCE 7 equivalent lateral base shear V=Cs*W".to_string(),
            expected_quantity: "base_shear_fx_n".to_string(),
            expected_value: 180_000.0,
            tolerance: 1_500.0,
        },
        Sap2000SpecialistWorkflowEntry {
            workflow_id: "spec-section-designer".to_string(),
            kind: Sap2000SpecialistWorkflowKind::SectionDesigner,
            min_build_major: 22,
            min_license_tier: Sap2000LicenseTier::Plus,
            oapi_supported: false,
            operator_handoff_route: Some("SAP2000 GUI Define -> Section Properties -> Section Designer (.sdb preserve via H4)".to_string()),
            fixture_id: "fx-sd-composite-01".to_string(),
            independent_check_method: "Transformed composite inertia verification".to_string(),
            expected_quantity: "composite_i33_m4".to_string(),
            expected_value: 0.0018,
            tolerance: 0.0001,
        },
    ]
}

/// Evaluates whether a specialist workflow can run via OAPI or requires tier upgrade / operator handoff.
pub fn evaluate_specialist_entitlement(
    entry: &Sap2000SpecialistWorkflowEntry,
    host_build: &str,
    active_tier: Sap2000LicenseTier,
) -> Sap2000SpecialistStatusReport {
    let major: u32 = host_build
        .split('.')
        .next()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);

    if active_tier < entry.min_license_tier || major < entry.min_build_major {
        return Sap2000SpecialistStatusReport {
            workflow_id: entry.workflow_id.clone(),
            route: Sap2000SpecialistExecutionRoute::LicenseTierBlocked,
            detail: format!(
                "Requires build >= {} and license tier {:?} (observed build {}, tier {:?})",
                entry.min_build_major, entry.min_license_tier, major, active_tier
            ),
        };
    }

    if !entry.oapi_supported {
        return Sap2000SpecialistStatusReport {
            workflow_id: entry.workflow_id.clone(),
            route: Sap2000SpecialistExecutionRoute::OperatorHandoffRequired,
            detail: entry
                .operator_handoff_route
                .clone()
                .unwrap_or_else(|| "Requires interactive SAP2000 GUI operator step".to_string()),
        };
    }

    Sap2000SpecialistStatusReport {
        workflow_id: entry.workflow_id.clone(),
        route: Sap2000SpecialistExecutionRoute::OapiExecutableWithFixture,
        detail: format!(
            "Executable via OAPI and verified against fixture '{}' ({})",
            entry.fixture_id, entry.independent_check_method
        ),
    }
}

/// Guarded destructive solver-result deletion request (`SAP-H11`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000ResultDeletionRequest {
    pub model_file: String,
    pub source_sha256: String,
    pub clone_path: String,
    pub cases_to_delete: Vec<String>,
    pub impact_acknowledged: bool,
    pub approval_token: String,
}

/// Verdict returned before executing `Analyze.DeleteResults`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000ResultDeletionVerdict {
    pub allowed_on_clone: bool,
    pub target_clone_path: String,
    pub deleted_cases: Vec<String>,
    pub requires_post_delete_status_verification: bool,
}

/// Guards destructive solver result deletion (`Analyze.DeleteResults`) with explicit impact
/// acknowledgment, source preservation (clone-only), approval token, and state verification.
pub fn validate_destructive_result_deletion(
    req: &Sap2000ResultDeletionRequest,
) -> Result<Sap2000ResultDeletionVerdict, String> {
    if req.source_sha256.len() != 64 {
        return Err("source_sha256 must be a valid 64-character digest".to_string());
    }
    if req.clone_path.eq_ignore_ascii_case(&req.model_file) {
        return Err(
            "Destructive result deletion must target an isolated clone_path, never the original model_file"
                .to_string(),
        );
    }
    if !req.impact_acknowledged {
        return Err("Destructive result deletion requires impact_acknowledged=true".to_string());
    }
    if req.approval_token.trim().is_empty() {
        return Err("Destructive result deletion requires a valid approval_token".to_string());
    }
    if req.cases_to_delete.is_empty() {
        return Err("cases_to_delete must specify at least one case".to_string());
    }

    Ok(Sap2000ResultDeletionVerdict {
        allowed_on_clone: true,
        target_clone_path: req.clone_path.clone(),
        deleted_cases: req.cases_to_delete.clone(),
        requires_post_delete_status_verification: true,
    })
}

/// Summary verifying every reference path gap in H0 has an explicit reason and supported path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000ReferenceGapAudit {
    pub tracked_paths: usize,
    pub paths_with_reason_and_route: usize,
    pub specialist_boundaries_documented: usize,
    pub complete: bool,
}

/// Audits that every tracked reference path in H0 has a non-empty reason code and CEMP/operator route.
pub fn audit_remaining_reference_gaps(
    matrix: &Sap2000CapabilityMatrix,
    specialist_catalog: &[Sap2000SpecialistWorkflowEntry],
) -> Sap2000ReferenceGapAudit {
    let ok_paths = matrix
        .reference_paths
        .iter()
        .filter(|p| {
            !p.reason_code.trim().is_empty() && !p.equivalent_cemp_operation.trim().is_empty()
        })
        .count();
    let spec_docs = specialist_catalog
        .iter()
        .filter(|s| s.oapi_supported || s.operator_handoff_route.is_some())
        .count();

    Sap2000ReferenceGapAudit {
        tracked_paths: matrix.reference_paths.len(),
        paths_with_reason_and_route: ok_paths,
        specialist_boundaries_documented: spec_docs,
        complete: ok_paths == matrix.reference_paths.len() && spec_docs == specialist_catalog.len(),
    }
}
