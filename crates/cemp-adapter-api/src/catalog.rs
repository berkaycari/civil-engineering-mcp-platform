//! Shared MCP profile, risk classification, and capability catalog contracts (`H7` / `MCP-002`).
//!
//! Pure data contracts shared between `cemp-adapter-api` and `apps/cemp-mcp` so profile
//! governance, risk classification, operation descriptors, and token-budget metrics remain
//! deterministic and decoupled from MCP transport details.

use crate::{PermissionScope, VerificationLevel};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Selective domain profile gating active MCP `tools/list` exposure (`CEMP_MCP_PROFILES`).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum McpProfile {
    Core,
    Cad,
    Excel,
    Rfem,
    Sap2000,
    Schedule,
    Python,
    Dask,
    Blender,
}

impl McpProfile {
    /// Ordered canonical list of CEMP MCP profiles.
    pub const ALL: [Self; 9] = [
        Self::Core,
        Self::Cad,
        Self::Excel,
        Self::Rfem,
        Self::Sap2000,
        Self::Schedule,
        Self::Python,
        Self::Dask,
        Self::Blender,
    ];

    /// Returns the complete profile set.
    pub fn all_set() -> BTreeSet<Self> {
        Self::ALL.into_iter().collect()
    }

    /// Returns the canonical snake_case identifier for this profile.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Core => "core",
            Self::Cad => "cad",
            Self::Excel => "excel",
            Self::Rfem => "rfem",
            Self::Sap2000 => "sap2000",
            Self::Schedule => "schedule",
            Self::Python => "python",
            Self::Dask => "dask",
            Self::Blender => "blender",
        }
    }

    /// Parses a canonical profile name or recognized domain alias.
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "core" | "project" | "system" => Ok(Self::Core),
            "cad" | "dxf" | "autocad" | "drafting" => Ok(Self::Cad),
            "excel" | "xlsx" | "workbook" | "spreadsheet" => Ok(Self::Excel),
            "rfem" | "rfem6" | "structural" | "dlubal" => Ok(Self::Rfem),
            "sap2000" | "sap" | "csi" => Ok(Self::Sap2000),
            "schedule" | "scheduling" | "primavera" | "p6" | "xer" | "pmxml" => Ok(Self::Schedule),
            "python" | "py" | "scientific" | "parametric" => Ok(Self::Python),
            "dask" | "competition" => Ok(Self::Dask),
            "blender" => Ok(Self::Blender),
            other => Err(format!(
                "unknown MCP profile '{other}'; expected one of: core, cad, excel, rfem, sap2000, schedule, python, dask, blender"
            )),
        }
    }

    /// Parses a comma-, semicolon-, or whitespace-separated list of profiles.
    ///
    /// Special tokens:
    /// - `"all"`, `"*"`, or `"full"` -> all profiles
    /// - `"minimal"` or `"discovery"` -> `{Core}`
    pub fn parse_profile_list(raw: &str) -> Result<BTreeSet<Self>, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(
                "profile list cannot be empty; specify profile names or 'all' / 'minimal'".into(),
            );
        }

        let lower = trimmed.to_ascii_lowercase();
        if matches!(lower.as_str(), "all" | "*" | "full") {
            return Ok(Self::all_set());
        }
        if matches!(lower.as_str(), "minimal" | "discovery") {
            return Ok(BTreeSet::from([Self::Core]));
        }

        let mut selected = BTreeSet::new();
        for token in trimmed
            .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let token_lower = token.to_ascii_lowercase();
            match token_lower.as_str() {
                "all" | "*" | "full" => return Ok(Self::all_set()),
                "minimal" | "discovery" => {
                    selected.insert(Self::Core);
                }
                _ => {
                    selected.insert(Self::parse(&token_lower)?);
                }
            }
        }

        if selected.is_empty() {
            return Err(
                "profile list resolved to no valid profiles; specify profile names or 'all'".into(),
            );
        }
        Ok(selected)
    }
}

/// High-level safety and authorization classification for an MCP tool or sub-operation.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ToolRiskClass {
    ReadOnly,
    PreviewCompute,
    ApprovedMutation,
    ApprovedAnalysis,
    ManifestExport,
}

impl ToolRiskClass {
    /// Short roadmap risk code (`RO`, `PRV`, `MUT`, `ANL`, `EXP`).
    pub const fn code(self) -> &'static str {
        match self {
            Self::ReadOnly => "RO",
            Self::PreviewCompute => "PRV",
            Self::ApprovedMutation => "MUT",
            Self::ApprovedAnalysis => "ANL",
            Self::ManifestExport => "EXP",
        }
    }

    /// Parses a risk class name or short code (`RO`, `PRV`, `MUT`, `ANL`, `EXP`).
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "ro" | "read_only" | "readonly" => Ok(Self::ReadOnly),
            "prv" | "preview" | "preview_compute" => Ok(Self::PreviewCompute),
            "mut" | "mutation" | "approved_mutation" | "apply" => Ok(Self::ApprovedMutation),
            "anl" | "analysis" | "approved_analysis" => Ok(Self::ApprovedAnalysis),
            "exp" | "export" | "manifest_export" | "deliverable_export" => Ok(Self::ManifestExport),
            other => Err(format!(
                "unknown tool risk class '{other}'; expected one of: read_only (RO), preview_compute (PRV), approved_mutation (MUT), approved_analysis (ANL), manifest_export (EXP)"
            )),
        }
    }

    /// Maps the risk class to its default CEMP [`PermissionScope`].
    pub const fn default_permission_scope(self) -> PermissionScope {
        match self {
            Self::ReadOnly => PermissionScope::ReadOnly,
            Self::PreviewCompute => PermissionScope::MutationPreview,
            Self::ApprovedMutation => PermissionScope::MutationApply,
            Self::ApprovedAnalysis => PermissionScope::AnalysisRun,
            Self::ManifestExport => PermissionScope::DeliverableExport,
        }
    }
}

/// Parses a [`PermissionScope`] filter token cleanly.
pub fn parse_permission_scope(raw: &str) -> Result<PermissionScope, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "read_only" | "readonly" | "ro" => Ok(PermissionScope::ReadOnly),
        "mutation_preview" | "preview" | "prv" => Ok(PermissionScope::MutationPreview),
        "mutation_apply" | "apply" | "mut" => Ok(PermissionScope::MutationApply),
        "destructive" => Ok(PermissionScope::Destructive),
        "analysis_run" | "analysis" | "anl" => Ok(PermissionScope::AnalysisRun),
        "deliverable_export" | "export" | "exp" => Ok(PermissionScope::DeliverableExport),
        other => Err(format!(
            "unknown permission scope '{other}'; expected read_only, mutation_preview, mutation_apply, destructive, analysis_run, or deliverable_export"
        )),
    }
}

/// A single discrete engineering operation indexed under a consolidated MCP tool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OperationDescriptor {
    pub operation_id: String,
    pub tool_name: String,
    pub action_selector: String,
    pub summary: String,
    pub permission_scope: PermissionScope,
    pub risk_class: ToolRiskClass,
    pub tags: Vec<String>,
}

/// Catalog metadata for a consolidated top-level MCP tool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ToolCatalogMetadata {
    pub tool_name: String,
    pub profile: McpProfile,
    pub domain: String,
    pub always_loaded: bool,
    pub permission_scope: PermissionScope,
    pub risk_class: ToolRiskClass,
    pub risk_code: String,
    pub requires_approval: bool,
    pub requires_preview_token: bool,
    pub registers_manifest_artifact: bool,
    pub max_verification_level: VerificationLevel,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paired_tool: Option<String>,
    pub summary: String,
    pub preconditions: Vec<String>,
    pub tags: Vec<String>,
    pub operations: Vec<OperationDescriptor>,
}

/// Per-profile tool and operation inventory summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProfileSummary {
    pub profile: McpProfile,
    pub active: bool,
    pub tool_count: usize,
    pub operation_count: usize,
    pub tool_names: Vec<String>,
}

/// Deterministic schema byte and estimated token budget metrics for `ListTools` exposure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProfileTokenBudgetMetrics {
    pub active_tool_count: usize,
    pub total_catalog_tool_count: usize,
    pub total_operation_count: usize,
    pub active_schema_json_bytes: usize,
    pub full_catalog_schema_json_bytes: usize,
    pub estimated_active_schema_tokens: usize,
    pub estimated_full_catalog_schema_tokens: usize,
    pub schema_token_reduction_percent: u8,
}

impl ProfileTokenBudgetMetrics {
    /// Computes deterministic token estimates using `bytes.div_ceil(4)` from serialized `ListTools` schemas.
    pub fn from_byte_sizes(
        active_tool_count: usize,
        total_catalog_tool_count: usize,
        total_operation_count: usize,
        active_schema_json_bytes: usize,
        full_catalog_schema_json_bytes: usize,
    ) -> Self {
        let estimated_active_schema_tokens = active_schema_json_bytes.div_ceil(4);
        let estimated_full_catalog_schema_tokens = full_catalog_schema_json_bytes.div_ceil(4);
        let schema_token_reduction_percent = if estimated_full_catalog_schema_tokens > 0
            && estimated_full_catalog_schema_tokens >= estimated_active_schema_tokens
        {
            let saved = estimated_full_catalog_schema_tokens - estimated_active_schema_tokens;
            ((saved * 100) / estimated_full_catalog_schema_tokens).min(100) as u8
        } else {
            0
        };
        Self {
            active_tool_count,
            total_catalog_tool_count,
            total_operation_count,
            active_schema_json_bytes,
            full_catalog_schema_json_bytes,
            estimated_active_schema_tokens,
            estimated_full_catalog_schema_tokens,
            schema_token_reduction_percent,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_parsing_supports_aliases_special_tokens_and_rejects_unknown() {
        assert_eq!(McpProfile::parse("core").unwrap(), McpProfile::Core);
        assert_eq!(McpProfile::parse("dxf").unwrap(), McpProfile::Cad);
        assert_eq!(McpProfile::parse("autocad").unwrap(), McpProfile::Cad);
        assert_eq!(
            McpProfile::parse("primavera").unwrap(),
            McpProfile::Schedule
        );
        assert_eq!(McpProfile::parse("scientific").unwrap(), McpProfile::Python);
        assert_eq!(McpProfile::parse("structural").unwrap(), McpProfile::Rfem);
        assert!(McpProfile::parse("unknown_domain").is_err());

        assert_eq!(
            McpProfile::parse_profile_list("all").unwrap(),
            McpProfile::all_set()
        );
        assert_eq!(
            McpProfile::parse_profile_list("minimal").unwrap(),
            BTreeSet::from([McpProfile::Core])
        );
        assert_eq!(
            McpProfile::parse_profile_list("core, cad; rfem").unwrap(),
            BTreeSet::from([McpProfile::Core, McpProfile::Cad, McpProfile::Rfem])
        );
        assert!(McpProfile::parse_profile_list("   ").is_err());
        assert!(McpProfile::parse_profile_list("core, bogus").is_err());
    }

    #[test]
    fn risk_class_codes_and_token_budget_metrics_are_deterministic() {
        assert_eq!(ToolRiskClass::ReadOnly.code(), "RO");
        assert_eq!(ToolRiskClass::PreviewCompute.code(), "PRV");
        assert_eq!(ToolRiskClass::ApprovedMutation.code(), "MUT");
        assert_eq!(ToolRiskClass::ApprovedAnalysis.code(), "ANL");
        assert_eq!(ToolRiskClass::ManifestExport.code(), "EXP");
        assert_eq!(
            ToolRiskClass::parse("MUT").unwrap(),
            ToolRiskClass::ApprovedMutation
        );
        assert!(ToolRiskClass::parse("invalid").is_err());

        let metrics = ProfileTokenBudgetMetrics::from_byte_sizes(5, 61, 326, 4_000, 80_000);
        assert_eq!(metrics.estimated_active_schema_tokens, 1_000);
        assert_eq!(metrics.estimated_full_catalog_schema_tokens, 20_000);
        assert_eq!(metrics.schema_token_reduction_percent, 95);
    }
}
