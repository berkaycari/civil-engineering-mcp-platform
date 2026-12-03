//! Truthful Primavera P6 capability and evidence matrix (`P6-H0`).
//!
//! Separates offline structural validation, executed XML schema validation,
//! live Primavera P6 host import, and live P6 re-export equivalence so neither
//! Desktop introspection nor MCP discovery overstates unverified capabilities.

use crate::export_profile::PrimaveraExportFormat;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Schema version for [`PrimaveraCapabilityMatrix`].
pub const PRIMAVERA_CAPABILITY_MATRIX_SCHEMA_VERSION: &str = "cemp.primavera.capability_matrix.v1";

/// Highest level of verification evidence established for a capability cell.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PrimaveraEvidenceLevel {
    /// Not yet implemented or no verification evidence recorded.
    Unverified,
    /// Verified using CEMP's internal parser, audit, CPM, or self-roundtrip checks only.
    InternalValidation,
    /// Verified against an authoritative Oracle PMXML XSD validator on exact XML bytes.
    XsdValidation,
    /// Verified by an actual witnessed import into the target Primavera P6 host.
    P6HostImport,
    /// Verified end-to-end through target P6 host import, schedule, re-export, and delta comparison.
    P6HostReexportEquivalence,
}

/// Primavera P6 workflow operation covered by the capability matrix.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PrimaveraCapabilityOperation {
    XerReadAudit,
    XerCreateExport,
    XerUpdateExisting,
    PmxmlReadAudit,
    PmxmlCreateExport,
    PmxmlXsdValidate,
    HostScheduleReexport,
}

/// Target Primavera P6 database or exchange mode.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Default,
    Serialize,
    Deserialize,
    JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PrimaveraDatabaseMode {
    #[default]
    OfflineFileExchange,
    StandaloneSqlite,
    OracleDb,
    SqlServer,
    Unknown,
}

/// Single capability cell indexed by format, P6 product/build, database mode, and operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PrimaveraCapabilityCell {
    pub format: Option<PrimaveraExportFormat>,
    pub p6_product: String,
    pub p6_build: String,
    pub database_mode: PrimaveraDatabaseMode,
    pub operation: PrimaveraCapabilityOperation,
    pub entity_scope: String,
    pub evidence_level: PrimaveraEvidenceLevel,
    pub internal_validation_passed: bool,
    pub xsd_validated: bool,
    pub host_import_verified: bool,
    pub host_reexport_verified: bool,
    pub evidence_refs: Vec<String>,
    pub limitations: Vec<String>,
}

/// Machine-readable Primavera capability and evidence matrix consumed by Desktop and MCP.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PrimaveraCapabilityMatrix {
    pub schema_version: String,
    pub cells: Vec<PrimaveraCapabilityCell>,
}

impl PrimaveraCapabilityMatrix {
    /// Returns `true` if any cell records executed, passing XSD validation evidence.
    pub fn has_verified_xsd(&self) -> bool {
        self.cells
            .iter()
            .any(|c| c.xsd_validated && c.evidence_level >= PrimaveraEvidenceLevel::XsdValidation)
    }

    /// Returns `true` if any cell records witnessed P6 host import evidence.
    pub fn has_verified_host_import(&self) -> bool {
        self.cells.iter().any(|c| {
            c.host_import_verified && c.evidence_level >= PrimaveraEvidenceLevel::P6HostImport
        })
    }

    /// Returns `true` if any cell records witnessed P6 host re-export equivalence evidence.
    pub fn has_verified_host_reexport(&self) -> bool {
        self.cells.iter().any(|c| {
            c.host_reexport_verified
                && c.evidence_level >= PrimaveraEvidenceLevel::P6HostReexportEquivalence
        })
    }

    /// Returns `"FULL"` ONLY when both authoritative XSD validation AND P6 host import/re-export
    /// equivalence are recorded in the matrix; otherwise `"PARTIAL"`.
    pub fn desktop_capability_status(&self) -> &'static str {
        if self.has_verified_xsd()
            && self.has_verified_host_import()
            && self.has_verified_host_reexport()
        {
            "FULL"
        } else {
            "PARTIAL"
        }
    }
}

/// Returns the truthful repository-verified Primavera capability matrix for the current build.
pub fn default_primavera_capability_matrix() -> PrimaveraCapabilityMatrix {
    PrimaveraCapabilityMatrix {
        schema_version: PRIMAVERA_CAPABILITY_MATRIX_SCHEMA_VERSION.to_string(),
        cells: vec![
            PrimaveraCapabilityCell {
                format: Some(PrimaveraExportFormat::Xer),
                p6_product: "Oracle Primavera P6 Professional".to_string(),
                p6_build: "15.2 / 23.12 / 25.12.0.54843 (readback)".to_string(),
                database_mode: PrimaveraDatabaseMode::OfflineFileExchange,
                operation: PrimaveraCapabilityOperation::XerReadAudit,
                entity_scope: "PROJECT, PROJWBS, CALENDAR, TASK, TASKPRED, RSRC, RSRCRATE, TASKRSRC, ACCOUNT, CURRTYPE, UMEASURE, ACTVTYPE/ACTVCODE/TASKACTV, UDFTYPE/UDFVALUE".to_string(),
                evidence_level: PrimaveraEvidenceLevel::InternalValidation,
                internal_validation_passed: true,
                xsd_validated: false,
                host_import_verified: false,
                host_reexport_verified: false,
                evidence_refs: vec![
                    "docs/milestones/primavera-p6-interoperability-final-acceptance-m7.8.md".to_string(),
                    "crates/cemp-primavera/tests/interoperability_and_reproducibility_tests.rs".to_string(),
                ],
                limitations: vec![
                    "Read-only XER audit and canonical mapping verified; non-core tables such as PROJCOST preserved in provenance only.".to_string(),
                ],
            },
            PrimaveraCapabilityCell {
                format: Some(PrimaveraExportFormat::Xer),
                p6_product: "Oracle Primavera P6 Professional".to_string(),
                p6_build: "20.12..=25.12 (synthetic profile)".to_string(),
                database_mode: PrimaveraDatabaseMode::OfflineFileExchange,
                operation: PrimaveraCapabilityOperation::XerCreateExport,
                entity_scope: "Single-project canonical export with template isolation and deterministic ID allocation".to_string(),
                evidence_level: PrimaveraEvidenceLevel::InternalValidation,
                internal_validation_passed: true,
                xsd_validated: false,
                host_import_verified: false,
                host_reexport_verified: false,
                evidence_refs: vec![
                    "crates/cemp-primavera/tests/xer_export_tests.rs".to_string(),
                    "crates/cemp-primavera/tests/interoperability_and_reproducibility_tests.rs".to_string(),
                ],
                limitations: vec![
                    "Proprietary P6 XER checksum is NotGeneratedUnverified offline; live P6 GUI/DB import unverified.".to_string(),
                ],
            },
            PrimaveraCapabilityCell {
                format: Some(PrimaveraExportFormat::Xer),
                p6_product: "Oracle Primavera P6 Professional".to_string(),
                p6_build: "25.12.0.54843".to_string(),
                database_mode: PrimaveraDatabaseMode::StandaloneSqlite,
                operation: PrimaveraCapabilityOperation::XerUpdateExisting,
                entity_scope: "Preservation-first patching of existing XER".to_string(),
                evidence_level: PrimaveraEvidenceLevel::Unverified,
                internal_validation_passed: false,
                xsd_validated: false,
                host_import_verified: false,
                host_reexport_verified: false,
                evidence_refs: vec![],
                limitations: vec![
                    "Preservation-first XER patch/apply workflow scheduled for P6-H3; live P6 update unverified.".to_string(),
                ],
            },
            PrimaveraCapabilityCell {
                format: Some(PrimaveraExportFormat::Pmxml),
                p6_product: "Oracle Primavera P6 Professional".to_string(),
                p6_build: "20.12..=25.12 APIBusinessObjects".to_string(),
                database_mode: PrimaveraDatabaseMode::OfflineFileExchange,
                operation: PrimaveraCapabilityOperation::PmxmlCreateExport,
                entity_scope: "Currency, Project, WBS, Calendar, CostAccount, Resource, Activity, Relationship, ResourceAssignment, ActivityCodes, UDFs, Baseline".to_string(),
                evidence_level: PrimaveraEvidenceLevel::InternalValidation,
                internal_validation_passed: true,
                xsd_validated: false,
                host_import_verified: false,
                host_reexport_verified: false,
                evidence_refs: vec![
                    "crates/cemp-primavera/tests/pmxml_export_and_cross_format_tests.rs".to_string(),
                ],
                limitations: vec![
                    "Internal well-formedness and foreign-key checks only; authoritative Oracle p6apibo.xsd validation not executed.".to_string(),
                ],
            },
            PrimaveraCapabilityCell {
                format: Some(PrimaveraExportFormat::Pmxml),
                p6_product: "Oracle Primavera P6 Professional".to_string(),
                p6_build: "25.12.0.54843".to_string(),
                database_mode: PrimaveraDatabaseMode::OfflineFileExchange,
                operation: PrimaveraCapabilityOperation::PmxmlReadAudit,
                entity_scope: "APIBusinessObjects read/audit/inventory and shared-field XER/PMXML parity".to_string(),
                evidence_level: PrimaveraEvidenceLevel::InternalValidation,
                internal_validation_passed: true,
                xsd_validated: false,
                host_import_verified: false,
                host_reexport_verified: false,
                evidence_refs: vec![
                    "crates/cemp-primavera/tests/p6_h2_read_fidelity_and_pmxml_tests.rs".to_string(),
                ],
                limitations: vec![
                    "Bounded offline PMXML ingestion and local XSD execution verified; official copyrighted Oracle p6apibo.xsd not shipped.".to_string(),
                ],
            },
            PrimaveraCapabilityCell {
                format: Some(PrimaveraExportFormat::Pmxml),
                p6_product: "Oracle Primavera P6 Professional".to_string(),
                p6_build: "25.12.0.54843".to_string(),
                database_mode: PrimaveraDatabaseMode::OfflineFileExchange,
                operation: PrimaveraCapabilityOperation::PmxmlXsdValidate,
                entity_scope: "Exact PMXML bytes validated against official Oracle p6apibo.xsd".to_string(),
                evidence_level: PrimaveraEvidenceLevel::Unverified,
                internal_validation_passed: false,
                xsd_validated: false,
                host_import_verified: false,
                host_reexport_verified: false,
                evidence_refs: vec![],
                limitations: vec![
                    "Copyrighted Oracle PMXML XSD bundle is not shipped in repository or P6 Professional desktop install.".to_string(),
                ],
            },
            PrimaveraCapabilityCell {
                format: None,
                p6_product: "Oracle Primavera P6 Professional".to_string(),
                p6_build: "25.12.0.54843".to_string(),
                database_mode: PrimaveraDatabaseMode::StandaloneSqlite,
                operation: PrimaveraCapabilityOperation::HostScheduleReexport,
                entity_scope: "Host import -> P6 schedule -> P6 re-export round-trip".to_string(),
                evidence_level: PrimaveraEvidenceLevel::Unverified,
                internal_validation_passed: false,
                xsd_validated: false,
                host_import_verified: false,
                host_reexport_verified: false,
                evidence_refs: vec![
                    "docs/milestones/primavera-p6-interoperability-final-acceptance-m7.8.md".to_string(),
                ],
                limitations: vec![
                    "Live P6 GUI/database import and re-export round-trip remain unverified without operator host execution.".to_string(),
                ],
            },
        ],
    }
}
