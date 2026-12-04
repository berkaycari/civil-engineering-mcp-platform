//! `SAP-H8` — Native steel & concrete frame design/check discovery, analysis-vs-design
//! section freshness gates, governing utilization/reinforcement summaries, and CSI benchmarks.

use crate::sap2000_hardening::h0_inventory::Sap2000LicenseTier;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Mandatory disclaimer preserved on all native design outputs (`SAP-H8`).
pub const SAP2000_DESIGN_REVIEW_DISCLAIMER: &str =
    "Native SAP2000 design results are reviewable engineering evidence only and require independent professional engineering review.";

/// Native SAP2000 frame design discipline (`SAP-H8`).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Sap2000DesignDiscipline {
    SteelFrame,
    ConcreteFrame,
}

/// Pass/fail/omitted status for a designed member.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Sap2000DesignMemberStatus {
    Pass,
    Fail,
    Omitted,
}

/// Discoverable native design code entry with build & license tier requirements.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000DesignCodeEntry {
    pub code_id: String,
    pub display_name: String,
    pub discipline: Sap2000DesignDiscipline,
    pub min_build_major: u32,
    pub min_license_tier: Sap2000LicenseTier,
    pub supported_in_oapi: bool,
}

/// Per-member analysis-vs-design section and override binding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000DesignMemberAssignment {
    pub frame_name: String,
    pub analysis_section: String,
    pub design_section: String,
    #[serde(default)]
    pub overrides: BTreeMap<String, String>,
}

/// Input spec for previewing and gating a native steel or concrete design run (`SAP-H8`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000DesignExecutionRequest {
    pub discipline: Sap2000DesignDiscipline,
    pub code_id: String,
    pub host_build: String,
    pub active_tier: Sap2000LicenseTier,
    pub model_sha256: String,
    pub analysis_verified_sha256: String,
    pub analysis_eligible: bool,
    pub selected_combos: Vec<String>,
    #[serde(default)]
    pub preferences: BTreeMap<String, String>,
    pub members: Vec<Sap2000DesignMemberAssignment>,
}

/// Freshness and entitlement gate output before executing native design.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000DesignPreviewReport {
    pub discipline: Sap2000DesignDiscipline,
    pub code_id: String,
    pub eligible_to_run: bool,
    pub reanalysis_required: bool,
    pub section_mismatches: Vec<String>,
    pub blocking_reason: Option<String>,
    pub member_count: usize,
    pub combo_count: usize,
}

/// Native steel design result row (`SAP-H8`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000SteelMemberResult {
    pub frame_name: String,
    pub governing_combo: String,
    pub station_m: f64,
    pub pmm_utilization: f64,
    pub shear_utilization: f64,
    pub governing_utilization: f64,
    pub status: Sap2000DesignMemberStatus,
    pub warnings: Vec<String>,
}

/// Native concrete frame design result row (`SAP-H8`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000ConcreteMemberResult {
    pub frame_name: String,
    pub governing_combo: String,
    pub station_m: f64,
    pub top_rebar_mm2: f64,
    pub bottom_rebar_mm2: f64,
    pub shear_rebar_mm2_per_m: f64,
    pub status: Sap2000DesignMemberStatus,
    pub warnings: Vec<String>,
}

/// Bound native design evidence summary (`SAP-H8`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000DesignSummary {
    pub discipline: Sap2000DesignDiscipline,
    pub code_id: String,
    pub model_sha256: String,
    pub analysis_sha256: String,
    pub passed_count: usize,
    pub failed_count: usize,
    pub omitted_members: Vec<String>,
    pub native_warnings: Vec<String>,
    pub steel_rows: Vec<Sap2000SteelMemberResult>,
    pub concrete_rows: Vec<Sap2000ConcreteMemberResult>,
    pub independent_engineering_review_required: bool,
    pub disclaimer: String,
}

/// Returns the catalog of native steel & concrete frame design codes.
pub fn build_sap2000_design_code_catalog() -> Vec<Sap2000DesignCodeEntry> {
    vec![
        Sap2000DesignCodeEntry {
            code_id: "AISC 360-16".to_string(),
            display_name: "ANSI/AISC 360-16 Steel Frame Design".to_string(),
            discipline: Sap2000DesignDiscipline::SteelFrame,
            min_build_major: 21,
            min_license_tier: Sap2000LicenseTier::Basic,
            supported_in_oapi: true,
        },
        Sap2000DesignCodeEntry {
            code_id: "AISC 360-22".to_string(),
            display_name: "ANSI/AISC 360-22 Steel Frame Design".to_string(),
            discipline: Sap2000DesignDiscipline::SteelFrame,
            min_build_major: 25,
            min_license_tier: Sap2000LicenseTier::Plus,
            supported_in_oapi: true,
        },
        Sap2000DesignCodeEntry {
            code_id: "Eurocode 3-2005".to_string(),
            display_name: "EN 1993-1-1 Eurocode 3 Steel Design".to_string(),
            discipline: Sap2000DesignDiscipline::SteelFrame,
            min_build_major: 20,
            min_license_tier: Sap2000LicenseTier::Plus,
            supported_in_oapi: true,
        },
        Sap2000DesignCodeEntry {
            code_id: "ACI 318-19".to_string(),
            display_name: "ACI 318-19 Concrete Frame Design".to_string(),
            discipline: Sap2000DesignDiscipline::ConcreteFrame,
            min_build_major: 22,
            min_license_tier: Sap2000LicenseTier::Basic,
            supported_in_oapi: true,
        },
        Sap2000DesignCodeEntry {
            code_id: "Eurocode 2-2004".to_string(),
            display_name: "EN 1992-1-1 Eurocode 2 Concrete Design".to_string(),
            discipline: Sap2000DesignDiscipline::ConcreteFrame,
            min_build_major: 20,
            min_license_tier: Sap2000LicenseTier::Plus,
            supported_in_oapi: true,
        },
        Sap2000DesignCodeEntry {
            code_id: "TS 500-2000".to_string(),
            display_name: "TS 500 Turkish Concrete Frame Design".to_string(),
            discipline: Sap2000DesignDiscipline::ConcreteFrame,
            min_build_major: 20,
            min_license_tier: Sap2000LicenseTier::Plus,
            supported_in_oapi: true,
        },
    ]
}

/// Evaluates entitlement, analysis freshness, and analysis-vs-design section consistency (`SAP-H8`).
pub fn evaluate_design_freshness_and_eligibility(
    catalog: &[Sap2000DesignCodeEntry],
    req: &Sap2000DesignExecutionRequest,
) -> Sap2000DesignPreviewReport {
    let build_major: u32 = req
        .host_build
        .split('.')
        .next()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);

    let Some(code) = catalog
        .iter()
        .find(|c| c.code_id == req.code_id && c.discipline == req.discipline)
    else {
        return Sap2000DesignPreviewReport {
            discipline: req.discipline,
            code_id: req.code_id.clone(),
            eligible_to_run: false,
            reanalysis_required: false,
            section_mismatches: Vec::new(),
            blocking_reason: Some(format!(
                "Unsupported design code '{}' for {:?}",
                req.code_id, req.discipline
            )),
            member_count: req.members.len(),
            combo_count: req.selected_combos.len(),
        };
    };

    if !code.supported_in_oapi
        || build_major < code.min_build_major
        || req.active_tier < code.min_license_tier
    {
        return Sap2000DesignPreviewReport {
            discipline: req.discipline,
            code_id: req.code_id.clone(),
            eligible_to_run: false,
            reanalysis_required: false,
            section_mismatches: Vec::new(),
            blocking_reason: Some(format!(
                "Code '{}' requires build >= {} and tier {:?} (observed build {}, tier {:?})",
                code.code_id,
                code.min_build_major,
                code.min_license_tier,
                build_major,
                req.active_tier
            )),
            member_count: req.members.len(),
            combo_count: req.selected_combos.len(),
        };
    }

    if !req.analysis_eligible || req.analysis_verified_sha256 != req.model_sha256 {
        return Sap2000DesignPreviewReport {
            discipline: req.discipline,
            code_id: req.code_id.clone(),
            eligible_to_run: false,
            reanalysis_required: true,
            section_mismatches: Vec::new(),
            blocking_reason: Some(
                "Analysis results are missing or stale relative to current model_sha256; rerun analysis before design."
                    .to_string(),
            ),
            member_count: req.members.len(),
            combo_count: req.selected_combos.len(),
        };
    }

    if req.selected_combos.is_empty() {
        return Sap2000DesignPreviewReport {
            discipline: req.discipline,
            code_id: req.code_id.clone(),
            eligible_to_run: false,
            reanalysis_required: false,
            section_mismatches: Vec::new(),
            blocking_reason: Some(
                "At least one design load combination must be selected.".to_string(),
            ),
            member_count: req.members.len(),
            combo_count: 0,
        };
    }

    let mismatches: Vec<String> = req
        .members
        .iter()
        .filter(|m| m.analysis_section != m.design_section)
        .map(|m| {
            format!(
                "{}: analysis='{}' != design='{}'",
                m.frame_name, m.analysis_section, m.design_section
            )
        })
        .collect();

    let reanalysis_required = !mismatches.is_empty();
    let blocking_reason = if reanalysis_required {
        Some("Analysis section differs from design section; design evidence is stale until reanalysis + redesign.".to_string())
    } else {
        None
    };

    Sap2000DesignPreviewReport {
        discipline: req.discipline,
        code_id: req.code_id.clone(),
        eligible_to_run: !reanalysis_required,
        reanalysis_required,
        section_mismatches: mismatches,
        blocking_reason,
        member_count: req.members.len(),
        combo_count: req.selected_combos.len(),
    }
}

/// Builds the CSI steel design benchmark summary including one passing and one intentionally failing member.
pub fn build_csi_steel_benchmark_design_summary(
    model_sha256: &str,
    analysis_sha256: &str,
) -> Sap2000DesignSummary {
    let steel_rows = vec![
        Sap2000SteelMemberResult {
            frame_name: "BEAM_OK".to_string(),
            governing_combo: "DSTL2".to_string(),
            station_m: 3.0,
            pmm_utilization: 0.72,
            shear_utilization: 0.31,
            governing_utilization: 0.72,
            status: Sap2000DesignMemberStatus::Pass,
            warnings: Vec::new(),
        },
        Sap2000SteelMemberResult {
            frame_name: "COL_OVERSTRESSED".to_string(),
            governing_combo: "DSTL4".to_string(),
            station_m: 0.0,
            pmm_utilization: 1.24,
            shear_utilization: 0.48,
            governing_utilization: 1.24,
            status: Sap2000DesignMemberStatus::Fail,
            warnings: vec!["PMM ratio 1.24 > 1.00 capacity limit".to_string()],
        },
    ];

    Sap2000DesignSummary {
        discipline: Sap2000DesignDiscipline::SteelFrame,
        code_id: "AISC 360-16".to_string(),
        model_sha256: model_sha256.to_string(),
        analysis_sha256: analysis_sha256.to_string(),
        passed_count: 1,
        failed_count: 1,
        omitted_members: Vec::new(),
        native_warnings: vec![
            "COL_OVERSTRESSED exceeds AISC 360-16 H1-1 interaction limit".to_string(),
        ],
        steel_rows,
        concrete_rows: Vec::new(),
        independent_engineering_review_required: true,
        disclaimer: SAP2000_DESIGN_REVIEW_DISCLAIMER.to_string(),
    }
}

/// Builds the CSI concrete design benchmark summary including one passing beam and one failing column.
pub fn build_csi_concrete_benchmark_design_summary(
    model_sha256: &str,
    analysis_sha256: &str,
) -> Sap2000DesignSummary {
    let concrete_rows = vec![
        Sap2000ConcreteMemberResult {
            frame_name: "RC_BEAM_1".to_string(),
            governing_combo: "DCON2".to_string(),
            station_m: 2.5,
            top_rebar_mm2: 620.0,
            bottom_rebar_mm2: 940.0,
            shear_rebar_mm2_per_m: 380.0,
            status: Sap2000DesignMemberStatus::Pass,
            warnings: Vec::new(),
        },
        Sap2000ConcreteMemberResult {
            frame_name: "RC_COL_FAIL".to_string(),
            governing_combo: "DCON3".to_string(),
            station_m: 0.0,
            top_rebar_mm2: 0.0,
            bottom_rebar_mm2: 0.0,
            shear_rebar_mm2_per_m: 0.0,
            status: Sap2000DesignMemberStatus::Fail,
            warnings: vec!["Required reinforcement exceeds 8% maximum ratio (O/S #35)".to_string()],
        },
    ];

    Sap2000DesignSummary {
        discipline: Sap2000DesignDiscipline::ConcreteFrame,
        code_id: "ACI 318-19".to_string(),
        model_sha256: model_sha256.to_string(),
        analysis_sha256: analysis_sha256.to_string(),
        passed_count: 1,
        failed_count: 1,
        omitted_members: Vec::new(),
        native_warnings: vec!["RC_COL_FAIL failed ACI 318-19 reinforcement limit".to_string()],
        steel_rows: Vec::new(),
        concrete_rows,
        independent_engineering_review_required: true,
        disclaimer: SAP2000_DESIGN_REVIEW_DISCLAIMER.to_string(),
    }
}
