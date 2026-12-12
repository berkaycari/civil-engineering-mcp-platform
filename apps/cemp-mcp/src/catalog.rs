//! Consolidated CEMP MCP tool catalog, profile governance, and dynamic capability discovery (`H7` / `MCP-002`).
//!
//! Indexes top-level MCP tools and their discrete sub-operations across CEMP profiles, provides
//! `cemp_capabilities_search` and `cemp_capability_describe`, and tracks exact schema byte/token
//! budgets for `CEMP_MCP_PROFILES` selective `ListTools` exposure.

use crate::CempServer;
use cemp_adapter_api::{
    parse_permission_scope, McpProfile, OperationDescriptor, PermissionScope, ProfileSummary,
    ProfileTokenBudgetMetrics, ToolCatalogMetadata, ToolRiskClass, VerificationLevel,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// Environment variable configuring initially active MCP profiles (CSV, `"all"`, or `"minimal"`).
pub const ENV_MCP_PROFILES: &str = "CEMP_MCP_PROFILES";

/// Tools kept unconditionally visible in `ListTools` regardless of active profile selection.
pub const ALWAYS_LOADED_TOOLS: [&str; 3] = [
    "cemp_system_info",
    "cemp_capabilities_search",
    "cemp_capability_describe",
];

const fn default_true() -> bool {
    true
}

/// Resolves initially active profiles from [`ENV_MCP_PROFILES`], defaulting to all profiles when unset or blank.
pub fn resolve_initial_profiles_from_env() -> Result<BTreeSet<McpProfile>, String> {
    match std::env::var(ENV_MCP_PROFILES) {
        Ok(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                Ok(McpProfile::all_set())
            } else {
                McpProfile::parse_profile_list(trimmed)
            }
        }
        Err(_) => Ok(McpProfile::all_set()),
    }
}

/// Returns `true` when `tool_name` belongs to [`ALWAYS_LOADED_TOOLS`].
pub fn is_always_loaded_tool(tool_name: &str) -> bool {
    ALWAYS_LOADED_TOOLS.contains(&tool_name)
}

/// Returns `true` if `tool_name` should be exposed in `ListTools` and callable under `active_profiles`.
pub fn is_tool_active_for_profiles(
    tool_name: &str,
    active_profiles: &BTreeSet<McpProfile>,
    catalog: &[ToolCatalogMetadata],
) -> bool {
    if is_always_loaded_tool(tool_name) {
        return true;
    }
    catalog
        .iter()
        .find(|meta| meta.tool_name == tool_name)
        .is_some_and(|meta| meta.always_loaded || active_profiles.contains(&meta.profile))
}

/// Input parameters for `cemp_capabilities_search`.
#[derive(Debug, Clone, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CapabilitiesSearchParams {
    /// Optional space- or comma-separated keyword query matched across tool names, domains, summaries, tags, and indexed sub-operations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    /// Optional profile filter (`core`, `cad`, `excel`, `rfem`, `sap2000`, `schedule`, `python`, `dask`, `blender`, or domain alias).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    /// Optional domain filter substring (e.g., `dxf`, `autocad`, `excel`, `rfem`, `structural`, `sap2000`, `schedule`, `python`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
    /// Optional risk class filter (`RO`/`read_only`, `PRV`/`preview_compute`, `MUT`/`approved_mutation`, `ANL`/`approved_analysis`, `EXP`/`manifest_export`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub risk_class: Option<String>,
    /// Optional permission scope filter (`read_only`, `mutation_preview`, `mutation_apply`, `analysis_run`, `deliverable_export`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_scope: Option<String>,
    /// When `true`, filters results to tools currently active in `ListTools`.
    #[serde(default)]
    pub active_only: bool,
    /// Include matching discrete sub-operations in each result entry (default `true`).
    #[serde(default = "default_true")]
    pub include_operations: bool,
    /// Maximum number of matched tools returned (`1..=100`, default `25`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
    /// Replace active MCP profiles for this session (`all`, `minimal`, profile names, or empty `[]` for discovery-only). Triggers `notifications/tools/list_changed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set_profiles: Option<Vec<String>>,
    /// Enable additional MCP profiles in this session. Triggers `notifications/tools/list_changed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enable_profiles: Option<Vec<String>>,
    /// Disable specific MCP profiles in this session. Triggers `notifications/tools/list_changed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disable_profiles: Option<Vec<String>>,
    /// Automatically enable the profile of every matched tool in this session. Triggers `notifications/tools/list_changed`.
    #[serde(default)]
    pub activate_matched_profiles: bool,
}

/// Primary execution backend mode for an indexed MCP tool or operation (`PR-09`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionMode {
    FileEngine,
    NativeHost,
    PlanOnly,
    OperatorHandoff,
    HybridFileOrNative,
    ExternalMcp,
}

/// Actionable runtime availability state surfaced to the agent (`PR-09`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OperationAvailabilityStatus {
    Ready,
    DisabledProfile,
    UnavailableWorker,
    UnsupportedOperation,
    MissingVendorHost,
    StaleApproval,
    OperatorStep,
}

/// Runtime operation availability, prerequisite, and smallest next-step summary (`PR-09`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OperationAvailabilitySummary {
    pub execution_mode: ExecutionMode,
    pub status: OperationAvailabilityStatus,
    pub host_inventory_detected: bool,
    pub worker_binary_available: bool,
    pub profile_active: bool,
    pub supported_formats: Vec<String>,
    pub backend_requirement: String,
    #[serde(default)]
    pub missing_prerequisites: Vec<String>,
    pub next_step: String,
}

/// Matched tool entry returned by `cemp_capabilities_search`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ToolSearchResultItem {
    pub tool_name: String,
    pub profile: McpProfile,
    pub domain: String,
    pub active: bool,
    pub always_loaded: bool,
    pub risk_code: String,
    pub risk_class: ToolRiskClass,
    pub permission_scope: PermissionScope,
    pub requires_approval: bool,
    pub requires_preview_token: bool,
    pub registers_manifest_artifact: bool,
    pub max_verification_level: VerificationLevel,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paired_tool: Option<String>,
    pub summary: String,
    pub preconditions: Vec<String>,
    pub tags: Vec<String>,
    pub total_operation_count: usize,
    pub matched_operations: Vec<OperationDescriptor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub availability: Option<OperationAvailabilitySummary>,
}

/// Response returned by `cemp_capabilities_search`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CapabilitiesSearchReport {
    pub schema_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    pub active_profiles: Vec<McpProfile>,
    pub profiles_changed: bool,
    pub matched_tool_count: usize,
    pub returned_tool_count: usize,
    pub truncated: bool,
    pub total_catalog_tools: usize,
    pub total_catalog_operations: usize,
    pub token_budget: ProfileTokenBudgetMetrics,
    pub profile_summaries: Vec<ProfileSummary>,
    pub tools: Vec<ToolSearchResultItem>,
}

/// Input parameters for `cemp_capability_describe`.
#[derive(Debug, Clone, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CapabilityDescribeParams {
    /// Exact MCP tool name (e.g., `cemp_rfem_model_preview`). Optional if `operation_id` is provided.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    /// Exact discrete sub-operation identifier (e.g., `CHK-15-DYNAMIC-MODEL-AND-RESULTS` or `insert_block`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
    /// Include the live JSON Schema (`input_schema`) generated from the Rust parameter struct (default `true`).
    #[serde(default = "default_true")]
    pub include_schema: bool,
    /// Automatically enable the resolved tool's profile in this session when currently inactive.
    #[serde(default)]
    pub enable_profile: bool,
}

/// Detailed capability and JSON Schema report returned by `cemp_capability_describe`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CapabilityDescribeReport {
    pub schema_version: String,
    pub tool: ToolCatalogMetadata,
    pub active: bool,
    pub profile_enabled_now: bool,
    pub active_profiles: Vec<McpProfile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focused_operation: Option<OperationDescriptor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub schema_json_bytes: usize,
    pub estimated_schema_tokens: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_schema: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_schema: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub availability: Option<OperationAvailabilitySummary>,
}

fn parse_profile_vec(items: &[String], field_name: &str) -> Result<BTreeSet<McpProfile>, String> {
    let mut set = BTreeSet::new();
    for raw in items {
        let parsed = McpProfile::parse_profile_list(raw)
            .map_err(|err| format!("invalid profile entry in '{field_name}': {err}"))?;
        set.extend(parsed);
    }
    Ok(set)
}

/// Computes actual serialized `Tool` schema byte and estimated token budgets for `active_profiles`.
pub fn compute_token_budget(
    all_tools: &[rmcp::model::Tool],
    active_profiles: &BTreeSet<McpProfile>,
    catalog: &[ToolCatalogMetadata],
) -> ProfileTokenBudgetMetrics {
    let total_operation_count: usize = catalog.iter().map(|t| t.operations.len()).sum();
    let mut active_tool_count = 0usize;
    let mut active_bytes = 0usize;
    let mut full_bytes = 0usize;

    for tool in all_tools {
        let tool_bytes = serde_json::to_vec(tool).map(|b| b.len()).unwrap_or(0);
        full_bytes = full_bytes.saturating_add(tool_bytes);
        if is_tool_active_for_profiles(&tool.name, active_profiles, catalog) {
            active_tool_count += 1;
            active_bytes = active_bytes.saturating_add(tool_bytes);
        }
    }

    ProfileTokenBudgetMetrics::from_byte_sizes(
        active_tool_count,
        all_tools.len(),
        total_operation_count,
        active_bytes,
        full_bytes,
    )
}

/// Summarizes tool and sub-operation counts across all 8 [`McpProfile`] values.
pub fn build_profile_summaries(
    catalog: &[ToolCatalogMetadata],
    active_profiles: &BTreeSet<McpProfile>,
) -> Vec<ProfileSummary> {
    McpProfile::ALL
        .into_iter()
        .map(|profile| {
            let mut tool_names = Vec::new();
            let mut operation_count = 0usize;
            for entry in catalog.iter().filter(|m| m.profile == profile) {
                tool_names.push(entry.tool_name.clone());
                operation_count += entry.operations.len();
            }
            ProfileSummary {
                profile,
                active: active_profiles.contains(&profile),
                tool_count: tool_names.len(),
                operation_count,
                tool_names,
            }
        })
        .collect()
}

fn normalize_search_token(raw: &str) -> String {
    let folded = cemp_adapter_api::fold_turkish_ascii(raw);
    let clean = folded
        .trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-')
        .to_string();
    match clean.as_str() {
        "layers" | "katman" | "katmanlar" => "layer".into(),
        "lines" | "cizgi" | "aks" | "akslar" => "line".into(),
        "columns" | "kolon" | "kolonlar" | "kolonlari" => "column".into(),
        "beams" | "kiris" | "kirisler" | "kirisleri" => "beam".into(),
        "perde" | "perdeler" => "shear_wall".into(),
        "temel" | "temeller" | "radye" => "foundation".into(),
        "revisions" | "revizyon" => "revision".into(),
        "layouts" | "pafta" | "paftada" => "layout".into(),
        "polylines" => "polyline".into(),
        "dimensions" | "olcu" | "olculer" | "olculerle" => "dimension".into(),
        "blocks" | "blok" | "bloklar" => "block".into(),
        "entities" | "nesne" | "nesneler" => "entity".into(),
        "drawings" | "cizim" | "cizimler" => "drawing".into(),
        "areas" | "alan" | "doseme" => "area".into(),
        "grids" => "grid".into(),
        "duplicates" => "duplicate".into(),
        "clouds" => "cloud".into(),
        "exports" | "disa" => "export".into(),
        "renames" => "rename".into(),
        "merges" => "merge".into(),
        "trims" => "trim".into(),
        "compares" | "karsilastir" => "compare".into(),
        "generates" | "olustur" | "ciz" => "generate".into(),
        "measures" | "olc" | "metraj" | "say" => "measure".into(),
        "kesit" | "kesitler" | "kesitini" => "section".into(),
        "tablo" | "tablosu" | "tablosunu" => "table".into(),
        "celik" => "steel".into(),
        "betonarme" => "concrete".into(),
        "tasarim" => "design".into(),
        "analiz" => "analysis".into(),
        "referans" | "referanslar" | "referanslari" => "xref".into(),
        "duzenle" | "degistir" => "edit".into(),
        "oku" | "incele" => "inspect".into(),
        "cizelge" | "program" | "takvim" | "is_programi" => "schedule".into(),
        "dinamik" => "dynamic".into(),
        "grafik" | "chart" => "chart".into(),
        "workbook" | "calisma" => "workbook".into(),
        "dogrula" | "kontrol" => "verify".into(),
        "donati" => "rebar".into(),
        "miktar" | "kesif" => "quantity".into(),
        _ => clean,
    }
}

fn is_search_stopword(tok: &str) -> bool {
    matches!(
        tok,
        "a" | "an"
            | "the"
            | "two"
            | "all"
            | "to"
            | "in"
            | "on"
            | "of"
            | "for"
            | "and"
            | "or"
            | "with"
            | "from"
            | "into"
            | "by"
            | "bir"
            | "iki"
            | "tum"
            | "ve"
    )
}

fn tokenize_query(query: Option<&str>) -> Vec<String> {
    let Some(q) = query else {
        return Vec::new();
    };
    let raw: Vec<String> = q
        .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
        .map(normalize_search_token)
        .filter(|t| !t.is_empty())
        .collect();
    let filtered: Vec<String> = raw
        .iter()
        .filter(|t| !is_search_stopword(t))
        .cloned()
        .collect();
    if filtered.is_empty() {
        raw
    } else {
        filtered
    }
}

fn contains_token(haystack_lower: &str, token: &str) -> bool {
    if haystack_lower.contains(token) {
        return true;
    }
    match token {
        "foundation" => haystack_lower.contains("temel") || haystack_lower.contains("baseline"),
        _ => false,
    }
}

fn score_tool_and_ops(
    meta: &ToolCatalogMetadata,
    tokens: &[String],
) -> Option<(i64, Vec<OperationDescriptor>)> {
    if tokens.is_empty() {
        return Some((1, meta.operations.clone()));
    }

    let tool_name_l = meta.tool_name.to_ascii_lowercase();
    let domain_l = meta.domain.to_ascii_lowercase();
    let summary_l = meta.summary.to_ascii_lowercase();
    let profile_l = meta.profile.as_str().to_ascii_lowercase();
    let tags_l: Vec<String> = meta.tags.iter().map(|t| t.to_ascii_lowercase()).collect();

    let op_blobs: Vec<String> = meta
        .operations
        .iter()
        .map(|op| {
            format!(
                "{} {} {} {}",
                op.operation_id.to_ascii_lowercase(),
                op.action_selector.to_ascii_lowercase(),
                op.summary.to_ascii_lowercase(),
                op.tags
                    .iter()
                    .map(|t| t.to_ascii_lowercase())
                    .collect::<Vec<_>>()
                    .join(" ")
            )
        })
        .collect();

    let mut total_score = 0i64;
    for tok in tokens {
        let mut tok_score = 0i64;
        if tool_name_l == *tok {
            tok_score += 1000;
        } else if contains_token(&tool_name_l, tok) {
            tok_score += 120;
        }
        if domain_l == *tok || profile_l == *tok {
            tok_score += 90;
        } else if contains_token(&domain_l, tok) {
            tok_score += 45;
        }
        if tags_l.iter().any(|t| t == tok) {
            tok_score += 75;
        } else if tags_l.iter().any(|t| contains_token(t, tok)) {
            tok_score += 35;
        }
        if contains_token(&summary_l, tok) {
            tok_score += 25;
        }

        let mut op_hits = 0i64;
        for (idx, op) in meta.operations.iter().enumerate() {
            if op.operation_id.eq_ignore_ascii_case(tok)
                || op.action_selector.eq_ignore_ascii_case(tok)
            {
                op_hits += 300;
            } else if op.tags.iter().any(|t| t.eq_ignore_ascii_case(tok)) {
                op_hits += 45;
            } else if contains_token(&op_blobs[idx], tok) {
                op_hits += 20;
            }
        }
        if tok_score == 0 && op_hits == 0 {
            return None;
        }
        total_score += tok_score + op_hits;
    }

    // Align preview vs apply tie-breaking with user intent ("export" -> deliverable apply tool;
    // general design/mutation queries -> safe preview tool first).
    let wants_export = tokens.iter().any(|t| t == "export");
    if wants_export && meta.registers_manifest_artifact {
        total_score += 15;
    } else if !wants_export && meta.risk_class == ToolRiskClass::PreviewCompute {
        total_score += 5;
    }

    let mut scored_ops: Vec<(i64, usize, &OperationDescriptor)> = meta
        .operations
        .iter()
        .enumerate()
        .filter_map(|(idx, op)| {
            let blob = &op_blobs[idx];
            let hit_count: usize = tokens
                .iter()
                .filter(|tok| contains_token(blob, tok))
                .count();
            if hit_count == 0 {
                return None;
            }
            let exact_tags: i64 = tokens
                .iter()
                .filter(|tok| op.tags.iter().any(|t| t.eq_ignore_ascii_case(tok)))
                .count() as i64;
            Some(((hit_count as i64) * 100 + exact_tags * 20, idx, op))
        })
        .collect();
    scored_ops.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));

    let ops_out = if scored_ops.is_empty() {
        meta.operations.clone()
    } else {
        scored_ops
            .into_iter()
            .map(|(_, _, op)| op.clone())
            .collect()
    };

    Some((total_score, ops_out))
}

struct HostRuntimeInventorySnapshot {
    autocad_installed: bool,
    autocad_worker_available: bool,
    sap2000_installed: bool,
    sap2000_worker_available: bool,
    excel_installed: bool,
    p6_installed: bool,
    rfem_installed: bool,
    python_available: bool,
    blender_launcher_configured: bool,
}

impl HostRuntimeInventorySnapshot {
    fn collect(workspace: &std::path::Path) -> Self {
        let sys = crate::tools::detect_system_info(&crate::tools::SystemEnvironment, workspace);
        let python_cfg = crate::workflows::python_runtime::resolve_default_python_config(workspace);
        Self {
            autocad_installed: sys.autocad_installed,
            autocad_worker_available: crate::workers::autocad::locate_autocad_worker_exe()
                .is_some(),
            sap2000_installed: sys.sap2000_installed,
            sap2000_worker_available: crate::workers::sap2000::locate_sap2000_worker_exe()
                .is_some(),
            excel_installed: sys.excel_installed,
            p6_installed: sys.primavera_installed,
            rfem_installed: sys.rfem_installed,
            python_available: python_cfg.allow_execution
                && python_cfg.worker_root.join("run_worker.py").is_file(),
            blender_launcher_configured: crate::workflows::blender::configured_launcher(
                workspace, None,
            )
            .is_ok(),
        }
    }
}

fn evaluate_tool_availability(
    meta: &ToolCatalogMetadata,
    active_profiles: &BTreeSet<McpProfile>,
    inv: &HostRuntimeInventorySnapshot,
) -> OperationAvailabilitySummary {
    let profile_active =
        is_tool_active_for_profiles(&meta.tool_name, active_profiles, std::slice::from_ref(meta));
    let tool = meta.tool_name.as_str();

    let (execution_mode, host_detected, worker_ok, formats, backend_req): (
        ExecutionMode,
        bool,
        bool,
        Vec<&str>,
        &str,
    ) = if tool.starts_with("cemp_autocad_") {
        (
            ExecutionMode::NativeHost,
            inv.autocad_installed,
            inv.autocad_worker_available,
            vec!["DWG", "PDF", "DXF"],
            "Windows AutoCAD 2027 (R26.0) + Cemp.AutoCad.Worker.exe",
        )
    } else if tool.starts_with("cemp_dxf_") {
        (
            ExecutionMode::FileEngine,
            true,
            true,
            vec!["DXF", "XLSX", "JSON"],
            "Headless Rust cemp-dxf engine (no CAD host required)",
        )
    } else if tool == "cemp_sap2000_mesh_and_loads" {
        (
            ExecutionMode::PlanOnly,
            inv.sap2000_installed,
            inv.sap2000_worker_available,
            vec!["JSON", "SDB"],
            "Typed topology audit & mesh refinement plan (apply via variant/model tools)",
        )
    } else if tool.starts_with("cemp_sap2000_") {
        (
            ExecutionMode::NativeHost,
            inv.sap2000_installed,
            inv.sap2000_worker_available,
            vec!["SDB", "CSV", "JSON"],
            "Windows CSI SAP2000 v26 OAPI + Cemp.Sap2000.Worker.exe",
        )
    } else if tool == "cemp_excel_com_recalculate" {
        (
            ExecutionMode::NativeHost,
            inv.excel_installed,
            inv.python_available,
            vec!["XLSX", "PDF"],
            "Windows Microsoft Excel COM + Python worker",
        )
    } else if tool.starts_with("cemp_excel_") {
        (
            ExecutionMode::HybridFileOrNative,
            inv.excel_installed,
            true,
            vec!["XLSX", "JSON"],
            "Headless Rust cemp-excel / openpyxl (Excel COM optional for recalc/PDF)",
        )
    } else if tool.starts_with("cemp_schedule_") {
        if tool == "cemp_schedule_roundtrip_verify" {
            (
                ExecutionMode::OperatorHandoff,
                inv.p6_installed,
                true,
                vec!["XER", "PMXML"],
                "Primavera P6 Professional GUI operator import/schedule/re-export + CEMP comparator",
            )
        } else {
            (
                ExecutionMode::FileEngine,
                inv.p6_installed,
                true,
                vec!["XER", "PMXML", "XLSX", "PDF"],
                "Headless Rust cemp-primavera & cemp-schedule CPM engine",
            )
        }
    } else if tool.starts_with("cemp_rfem_") {
        (
            ExecutionMode::NativeHost,
            inv.rfem_installed,
            inv.python_available,
            vec!["RF6", "JSON"],
            "Dlubal RFEM 6 gRPC + Python RFEM worker",
        )
    } else if tool == "cemp_blender_scene_inspect" {
        (
            ExecutionMode::ExternalMcp,
            false,
            inv.blender_launcher_configured,
            vec!["BLEND"],
            "Blender 5.1+ with the Blender Lab add-on and local MCP runtime",
        )
    } else if tool.starts_with("cemp_python_") {
        (
            ExecutionMode::NativeHost,
            inv.python_available,
            inv.python_available,
            vec!["JSON"],
            "Isolated Python 3.12/3.13 runtime",
        )
    } else {
        (
            ExecutionMode::FileEngine,
            true,
            true,
            vec!["JSON"],
            "Built-in CEMP Rust runtime",
        )
    };

    let mut missing = Vec::new();
    if !profile_active {
        missing.push(format!("profile:{}", meta.profile.as_str()));
    }
    if !worker_ok {
        missing.push(if execution_mode == ExecutionMode::ExternalMcp {
            "blender_mcp_launcher".to_string()
        } else {
            "worker_executable".to_string()
        });
    }
    if execution_mode == ExecutionMode::NativeHost && !host_detected {
        missing.push(format!("vendor_host:{}", meta.domain));
    }

    let (status, next_step) = if !profile_active {
        (
            OperationAvailabilityStatus::DisabledProfile,
            format!(
                "Call cemp_capabilities_search with enable_profiles=[\"{}\"] to activate this tool.",
                meta.profile.as_str()
            ),
        )
    } else if !worker_ok {
        (
            OperationAvailabilityStatus::UnavailableWorker,
            if execution_mode == ExecutionMode::ExternalMcp {
                "Use the bundled Blender MCP runtime in CEMP Desktop for Windows x64."
            } else {
                "Verify packaged worker binaries or build the required CEMP worker runtime."
            }
            .to_string(),
        )
    } else if execution_mode == ExecutionMode::ExternalMcp {
        (
            OperationAvailabilityStatus::Ready,
            "Open Blender and start its MCP add-on before inspecting the scene.".to_string(),
        )
    } else if execution_mode == ExecutionMode::NativeHost && !host_detected {
        (
            OperationAvailabilityStatus::MissingVendorHost,
            format!(
                "Install or launch the target host application ({backend_req}); file-based alternatives may be available."
            ),
        )
    } else if execution_mode == ExecutionMode::OperatorHandoff {
        (
            OperationAvailabilityStatus::OperatorStep,
            "Generate the reviewed XER/PMXML handoff artifact, then run P6 Professional import/schedule/re-export and verify.".to_string(),
        )
    } else if meta.requires_preview_token {
        let preview_hint = meta
            .paired_tool
            .as_deref()
            .unwrap_or("the matching *_preview tool");
        (
            OperationAvailabilityStatus::Ready,
            format!(
                "Call {preview_hint} first to obtain a source-bound preview_token and user approval before apply."
            ),
        )
    } else {
        (
            OperationAvailabilityStatus::Ready,
            format!("Ready to invoke {} directly.", meta.tool_name),
        )
    };

    OperationAvailabilitySummary {
        execution_mode,
        status,
        host_inventory_detected: host_detected,
        worker_binary_available: worker_ok,
        profile_active,
        supported_formats: formats.into_iter().map(str::to_string).collect(),
        backend_requirement: backend_req.to_string(),
        missing_prerequisites: missing,
        next_step,
    }
}

/// Searches the platform capability catalog, optionally mutating active session profiles.
pub fn handle_capabilities_search(
    server: &CempServer,
    params: &CapabilitiesSearchParams,
) -> Result<CapabilitiesSearchReport, String> {
    let limit = params.limit.unwrap_or(25);
    if limit == 0 || limit > 100 {
        return Err("limit must be between 1 and 100".into());
    }

    let profile_filter = params
        .profile
        .as_deref()
        .map(McpProfile::parse)
        .transpose()?;
    let risk_filter = params
        .risk_class
        .as_deref()
        .map(ToolRiskClass::parse)
        .transpose()?;
    let scope_filter = params
        .permission_scope
        .as_deref()
        .map(parse_permission_scope)
        .transpose()?;
    let domain_filter = params
        .domain
        .as_deref()
        .map(|d| d.trim().to_ascii_lowercase())
        .filter(|d| !d.is_empty());

    let parsed_set = params
        .set_profiles
        .as_deref()
        .map(|items| parse_profile_vec(items, "set_profiles"))
        .transpose()?;
    let parsed_enable = params
        .enable_profiles
        .as_deref()
        .map(|items| parse_profile_vec(items, "enable_profiles"))
        .transpose()?;
    let parsed_disable = params
        .disable_profiles
        .as_deref()
        .map(|items| parse_profile_vec(items, "disable_profiles"))
        .transpose()?;

    let mut profiles_changed = false;
    if let Some(target_set) = parsed_set {
        if server.set_active_profiles(target_set) {
            profiles_changed = true;
        }
    }
    if let Some(enable_set) = parsed_enable {
        if server.enable_profiles(enable_set) {
            profiles_changed = true;
        }
    }
    if let Some(disable_set) = parsed_disable {
        if server.disable_profiles(disable_set) {
            profiles_changed = true;
        }
    }

    let catalog = server.catalog();
    let current_profiles = server.active_profiles();
    let tokens = tokenize_query(params.query.as_deref());

    let mut scored_matches: Vec<(i64, &ToolCatalogMetadata, Vec<OperationDescriptor>)> = Vec::new();
    for meta in catalog {
        if let Some(pf) = profile_filter {
            if meta.profile != pf {
                continue;
            }
        }
        if let Some(ref df) = domain_filter {
            if !meta.domain.to_ascii_lowercase().contains(df) {
                continue;
            }
        }
        if let Some(rf) = risk_filter {
            if meta.risk_class != rf {
                continue;
            }
        }
        if let Some(sf) = scope_filter {
            if meta.permission_scope != sf {
                continue;
            }
        }
        if params.active_only
            && !is_tool_active_for_profiles(&meta.tool_name, &current_profiles, catalog)
        {
            continue;
        }

        if let Some((score, matched_ops)) = score_tool_and_ops(meta, &tokens) {
            scored_matches.push((score, meta, matched_ops));
        }
    }

    scored_matches.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.tool_name.cmp(&b.1.tool_name))
    });

    let matched_tool_count = scored_matches.len();
    let truncated = matched_tool_count > limit;

    if params.activate_matched_profiles {
        let to_enable: BTreeSet<McpProfile> =
            scored_matches.iter().map(|(_, m, _)| m.profile).collect();
        if server.enable_profiles(to_enable) {
            profiles_changed = true;
        }
    }

    let final_profiles = server.active_profiles();
    let all_router_tools = server.tool_router.list_all();
    let token_budget = compute_token_budget(&all_router_tools, &final_profiles, catalog);
    let profile_summaries = build_profile_summaries(catalog, &final_profiles);
    let total_catalog_operations: usize = catalog.iter().map(|m| m.operations.len()).sum();
    let inv = HostRuntimeInventorySnapshot::collect(&server.workspace);

    let tools = scored_matches
        .into_iter()
        .take(limit)
        .map(|(_, meta, matched_ops)| {
            let availability = evaluate_tool_availability(meta, &final_profiles, &inv);
            ToolSearchResultItem {
                tool_name: meta.tool_name.clone(),
                profile: meta.profile,
                domain: meta.domain.clone(),
                active: is_tool_active_for_profiles(&meta.tool_name, &final_profiles, catalog),
                always_loaded: meta.always_loaded,
                risk_code: meta.risk_code.clone(),
                risk_class: meta.risk_class,
                permission_scope: meta.permission_scope,
                requires_approval: meta.requires_approval,
                requires_preview_token: meta.requires_preview_token,
                registers_manifest_artifact: meta.registers_manifest_artifact,
                max_verification_level: meta.max_verification_level,
                paired_tool: meta.paired_tool.clone(),
                summary: meta.summary.clone(),
                preconditions: meta.preconditions.clone(),
                tags: meta.tags.clone(),
                total_operation_count: meta.operations.len(),
                matched_operations: if params.include_operations {
                    matched_ops
                } else {
                    Vec::new()
                },
                availability: Some(availability),
            }
        })
        .collect::<Vec<_>>();

    Ok(CapabilitiesSearchReport {
        schema_version: "cemp.mcp.capabilities_search.v1".to_string(),
        query: params.query.clone(),
        active_profiles: final_profiles.into_iter().collect(),
        profiles_changed,
        matched_tool_count,
        returned_tool_count: tools.len(),
        truncated,
        total_catalog_tools: catalog.len(),
        total_catalog_operations,
        token_budget,
        profile_summaries,
        tools,
    })
}

/// Describes a single MCP tool or indexed sub-operation together with its strict JSON Schema.
pub fn handle_capability_describe(
    server: &CempServer,
    params: &CapabilityDescribeParams,
) -> Result<CapabilityDescribeReport, String> {
    let tool_q = params
        .tool_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let op_q = params
        .operation_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if tool_q.is_none() && op_q.is_none() {
        return Err("specify at least one of 'tool_name' or 'operation_id'".into());
    }

    let catalog = server.catalog();
    let (meta, focused_operation) = match (tool_q, op_q) {
        (Some(tname), Some(oid)) => {
            let meta = catalog
                .iter()
                .find(|m| m.tool_name == tname)
                .ok_or_else(|| format!("unknown MCP tool '{tname}'"))?;
            let op = meta
                .operations
                .iter()
                .find(|o| o.operation_id == oid)
                .cloned()
                .ok_or_else(|| {
                    format!("operation '{oid}' is not registered under tool '{tname}'")
                })?;
            (meta, Some(op))
        }
        (Some(tname), None) => {
            let meta = catalog
                .iter()
                .find(|m| m.tool_name == tname)
                .ok_or_else(|| format!("unknown MCP tool '{tname}'"))?;
            (meta, None)
        }
        (None, Some(oid)) => {
            let mut found: Option<(&ToolCatalogMetadata, OperationDescriptor)> = None;
            for meta in catalog {
                if let Some(op) = meta.operations.iter().find(|o| o.operation_id == oid) {
                    found = Some((meta, op.clone()));
                    break;
                }
            }
            let (meta, op) =
                found.ok_or_else(|| format!("unknown operation_id '{oid}' in CEMP catalog"))?;
            (meta, Some(op))
        }
        (None, None) => unreachable!(),
    };

    let mut profile_enabled_now = false;
    if params.enable_profile && server.enable_profiles([meta.profile]) {
        profile_enabled_now = true;
    }

    let active_profiles = server.active_profiles();
    let router_tool = server
        .tool_router
        .map
        .get(meta.tool_name.as_str())
        .map(|route| route.attr.clone())
        .ok_or_else(|| {
            format!(
                "catalog/router mismatch: tool '{}' missing from ToolRouter",
                meta.tool_name
            )
        })?;

    let schema_value = Value::Object((*router_tool.input_schema).clone());
    let schema_json_bytes = serde_json::to_vec(&schema_value)
        .map(|v| v.len())
        .unwrap_or(0);
    let estimated_schema_tokens = schema_json_bytes.div_ceil(4);

    let inv = HostRuntimeInventorySnapshot::collect(&server.workspace);
    let availability = evaluate_tool_availability(meta, &active_profiles, &inv);

    Ok(CapabilityDescribeReport {
        schema_version: "cemp.mcp.capability_describe.v1".to_string(),
        tool: meta.clone(),
        active: is_tool_active_for_profiles(&meta.tool_name, &active_profiles, catalog),
        profile_enabled_now,
        active_profiles: active_profiles.into_iter().collect(),
        focused_operation,
        description: router_tool.description.map(|d| d.into_owned()),
        schema_json_bytes,
        estimated_schema_tokens,
        input_schema: if params.include_schema {
            Some(schema_value)
        } else {
            None
        },
        output_schema: crate::structured_output::output_schema_for_tool(&meta.tool_name),
        availability: Some(availability),
    })
}

struct ToolSpecSeed<'a> {
    tool_name: &'a str,
    profile: McpProfile,
    domain: &'a str,
    always_loaded: bool,
    risk_class: ToolRiskClass,
    permission_scope: Option<PermissionScope>,
    requires_approval: bool,
    requires_preview_token: bool,
    registers_manifest_artifact: bool,
    max_verification_level: VerificationLevel,
    paired_tool: Option<&'a str>,
    summary: &'a str,
    preconditions: &'a [&'a str],
    tags: &'a [&'a str],
    operations: Vec<OperationDescriptor>,
}

fn make_tool_meta(seed: ToolSpecSeed<'_>) -> ToolCatalogMetadata {
    let permission_scope = seed
        .permission_scope
        .unwrap_or_else(|| seed.risk_class.default_permission_scope());
    ToolCatalogMetadata {
        tool_name: seed.tool_name.to_string(),
        profile: seed.profile,
        domain: seed.domain.to_string(),
        always_loaded: seed.always_loaded,
        permission_scope,
        risk_class: seed.risk_class,
        risk_code: seed.risk_class.code().to_string(),
        requires_approval: seed.requires_approval,
        requires_preview_token: seed.requires_preview_token,
        registers_manifest_artifact: seed.registers_manifest_artifact,
        max_verification_level: seed.max_verification_level,
        paired_tool: seed.paired_tool.map(str::to_string),
        summary: seed.summary.to_string(),
        preconditions: seed
            .preconditions
            .iter()
            .map(|s| (*s).to_string())
            .collect(),
        tags: seed.tags.iter().map(|s| (*s).to_string()).collect(),
        operations: seed.operations,
    }
}

fn op(
    tool_name: &str,
    operation_id: &str,
    action_selector: &str,
    summary: &str,
    risk_class: ToolRiskClass,
    tags: &[&str],
) -> OperationDescriptor {
    OperationDescriptor {
        operation_id: operation_id.to_string(),
        tool_name: tool_name.to_string(),
        action_selector: action_selector.to_string(),
        summary: summary.to_string(),
        permission_scope: risk_class.default_permission_scope(),
        risk_class,
        tags: tags.iter().map(|s| (*s).to_string()).collect(),
    }
}

fn op_list(
    tool_name: &str,
    risk_class: ToolRiskClass,
    entries: &[(&str, &str, &str, &[&str])],
) -> Vec<OperationDescriptor> {
    entries
        .iter()
        .map(|(id, selector, summary, tags)| op(tool_name, id, selector, summary, risk_class, tags))
        .collect()
}

const DXF_MUTATION_OP_SPECS: [(&str, &str, &str); 70] = [
    (
        "create_layer",
        "op=create_layer",
        "Create a new DXF layer with optional visual properties",
    ),
    (
        "set_layer_properties",
        "op=set_layer_properties",
        "Update existing DXF layer color, linetype, lineweight, frozen/locked/off state",
    ),
    (
        "create_line",
        "op=create_line",
        "Create a 3D-ready LINE entity in SI meters",
    ),
    (
        "create_circle",
        "op=create_circle",
        "Create a CIRCLE entity in SI meters",
    ),
    (
        "create_arc",
        "op=create_arc",
        "Create an ARC entity with center, radius, and radian angles",
    ),
    (
        "create_lwpolyline",
        "op=create_lwpolyline",
        "Create an LWPOLYLINE with optional vertex bulges",
    ),
    (
        "insert_block",
        "op=insert_block",
        "Insert a BLOCK reference with scale, rotation, and attributes",
    ),
    (
        "create_text",
        "op=create_text",
        "Create a TEXT annotation entity in SI meters",
    ),
    (
        "create_dimension",
        "op=create_dimension",
        "Create a linear/aligned/radial/diameter/angular/ordinate DIMENSION",
    ),
    (
        "move",
        "op=move",
        "Translate handle-addressed entities by a delta vector in meters",
    ),
    (
        "copy",
        "op=copy",
        "Duplicate handle-addressed entities by a delta vector with optional target layer",
    ),
    (
        "rotate",
        "op=rotate",
        "Rotate handle-addressed entities around a 3D base point in degrees",
    ),
    (
        "scale",
        "op=scale",
        "Scale handle-addressed entities uniformly around a base point",
    ),
    (
        "mirror",
        "op=mirror",
        "Mirror handle-addressed entities across a 2-point axis",
    ),
    (
        "offset",
        "op=offset",
        "Offset LINE/CIRCLE/ARC/LWPOLYLINE entities by a signed distance in meters",
    ),
    (
        "erase",
        "op=erase",
        "Delete handle-addressed entities from the DXF document",
    ),
    (
        "set_properties",
        "op=set_properties",
        "Reassign layer or ACI color index on handle-addressed entities",
    ),
    (
        "create_point_or_divide",
        "op=create_point_or_divide",
        "Create POINT markers explicitly or divide/measure curves into points or tangent-aligned block inserts",
    ),
    (
        "create_ellipse",
        "op=create_ellipse",
        "Create a closed or elliptical-arc ELLIPSE entity in SI meters",
    ),
    (
        "create_spline",
        "op=create_spline",
        "Create a 2D NURBS SPLINE entity from fit points or control points",
    ),
    (
        "create_ray_or_xline",
        "op=create_ray_or_xline",
        "Create a semi-infinite RAY or infinite construction XLINE entity",
    ),
    (
        "create_donut_or_solid2d",
        "op=create_donut_or_solid2d",
        "Create a closed ring DONUT polyline or filled 2D SOLID quad/triangle",
    ),
    (
        "trim_curves",
        "op=trim_curves",
        "Trim 2D curve operands against cutting edge handles using a pick point",
    ),
    (
        "extend_curves",
        "op=extend_curves",
        "Extend 2D open curve endpoints to meet boundary edge handles",
    ),
    (
        "fillet_curves",
        "op=fillet_curves",
        "Fillet two 2D curves with a tangent arc of radius >= 0 (radius=0 creates sharp corner)",
    ),
    (
        "chamfer_curves",
        "op=chamfer_curves",
        "Bevel/chamfer two intersecting or extendible lines with explicit distances",
    ),
    (
        "join_curves",
        "op=join_curves",
        "Join connected open LINE/ARC/LWPOLYLINE segments into continuous polylines within fuzz tolerance",
    ),
    (
        "break_or_split_curve",
        "op=break_or_split_curve",
        "Break or split a 2D curve at one point or between two break points",
    ),
    (
        "explode_entities",
        "op=explode_entities",
        "Explode LWPOLYLINE, SOLID, or INSERT entities into atomic primitives with optional attribute-to-text conversion",
    ),
    (
        "polyline_edit_vertices",
        "op=polyline_edit_vertices",
        "Edit LWPOLYLINE vertices, bulges, closure, constant width, reverse order, or RDP simplify",
    ),
    (
        "array_entities",
        "op=array_entities",
        "Generate rectangular grid or polar radial arrays of handle-addressed DXF entities",
    ),
    (
        "overkill_and_snap_endpoints",
        "op=overkill_and_snap_endpoints",
        "Deduplicate, merge collinear overlaps, and snap micro-gaps across 2D geometry",
    ),
    (
        "units_and_limits_configure",
        "op=units_and_limits_configure",
        "Configure DXF $INSUNITS, $MEASUREMENT, linear/angular formats/precisions, and $LIMMIN/$LIMMAX/$LIMCHECK",
    ),
    (
        "sysvars_set",
        "op=sysvars_set",
        "Set whitelisted drafting header system variables (LTSCALE, DIMSCALE, TEXTSIZE, ORTHOMODE, OSMODE, etc.)",
    ),
    (
        "layer_rename",
        "op=layer_rename",
        "Rename a DXF layer and cascade entity/hatch/block/raw references (protecting 0 and DEFPOINTS)",
    ),
    (
        "layer_merge",
        "op=layer_merge",
        "Merge source DXF layers into target_layer and optionally remove merged layers",
    ),
    (
        "layer_clone_and_set_current",
        "op=layer_clone_and_set_current",
        "Clone an existing layer, set $CLAYER current, or safely delete an empty unreferenced layer",
    ),
    (
        "layer_state_manage",
        "op=layer_state_manage",
        "List, save, restore, or delete named layer states persisted in DXF XRecord objects",
    ),
    (
        "linetype_load_and_list",
        "op=linetype_load_and_list",
        "Load standard ISO/ACADISO linetypes (CENTER, DASHED, HIDDEN, DOT, DASHDOT, PHANTOM) into DXF LTYPE table",
    ),
    (
        "textstyle_manage",
        "op=textstyle_manage",
        "List, create/update, or activate DXF TEXTSTYLE definitions with font, height, width factor, and oblique angle",
    ),
    (
        "dimstyle_and_tablestyle_manage",
        "op=dimstyle_and_tablestyle_manage",
        "List, create/update, or activate DXF DIMSTYLE definitions (plus read-only mleaderstyle/tablestyle listing)",
    ),
    (
        "block_define",
        "op=block_define",
        "Define a DXF BLOCK with base point, source/inline entities, and ATTDEF attribute definitions",
    ),
    (
        "block_rename_or_replace",
        "op=block_rename_or_replace",
        "Rename a DXF block definition or swap INSERT references with optional orphan block purge",
    ),
    (
        "block_attribute_edit_or_sync",
        "op=block_attribute_edit_or_sync",
        "Edit INSERT ATTRIB tag values by handle and/or run ATTSYNC from block ATTDEF definitions",
    ),
    (
        "wblock_export",
        "op=wblock_export",
        "Export a DXF block definition or handle selection to an atomic workspace-contained DXF file",
    ),
    (
        "xref_attach_or_detach",
        "op=xref_attach_or_detach",
        "External XREF attach/overlay/detach (requires LIVE_AUTOCAD_DOTNET; fails closed in headless DXF)",
    ),
    (
        "xref_reload_unload_repath",
        "op=xref_reload_unload_repath",
        "External XREF reload/unload/repath/bind (requires LIVE_AUTOCAD_DOTNET; fails closed in headless DXF)",
    ),
    (
        "modify_where",
        "op=modify_where",
        "QSELECT + CHPROP/ERASE atomic bulk edit by selection filter with stale-context digest guard",
    ),
    (
        "create_wipeout",
        "op=create_wipeout",
        "Create a polygonal WIPEOUT mask boundary on a DXF layer",
    ),
    (
        "create_revision_cloud",
        "op=create_revision_cloud",
        "Create a CCW bulged revision cloud polyline with optional delta tag annotation",
    ),
    (
        "text_replace_and_normalize",
        "op=text_replace_and_normalize",
        "Bulk text find/replace, MTEXT inline formatting strip, and whitespace normalization (dimensions refused by default)",
    ),
    (
        "text_edit_and_mask",
        "op=text_edit_and_mask",
        "Edit TEXT/MTEXT height, width, rotation, style, justification, and background mask",
    ),
    (
        "create_dimension_extended",
        "op=create_dimension_extended",
        "Create angular_3point, angular_2line, ordinate_x/ordinate_y, or arc_length (live AutoCAD) dimension",
    ),
    (
        "create_dimension_chain_or_baseline",
        "op=create_dimension_chain_or_baseline",
        "Create chain, baseline, chain_with_overall, or polyline_exterior_auto stacked dimension series",
    ),
    (
        "create_leader_or_mleader",
        "op=create_leader_or_mleader",
        "Create a LEADER or MLEADER callout with landing point and text or block content",
    ),
    (
        "edit_mleader",
        "op=edit_mleader",
        "Edit native MLEADER arrows/text/landing (requires LIVE_AUTOCAD_DOTNET; fails closed in headless DXF)",
    ),
    (
        "create_table",
        "op=create_table",
        "Create a structured schedule table with title, headers, rows, and column widths",
    ),
    (
        "edit_table_cells",
        "op=edit_table_cells",
        "Edit native ACAD_TABLE cell values, row insert/delete, and merges (requires LIVE_AUTOCAD_DOTNET)",
    ),
    (
        "create_hatch",
        "op=create_hatch",
        "Create a HATCH entity from closed outer boundaries and inner islands",
    ),
    (
        "edit_hatch",
        "op=edit_hatch",
        "Modify HATCH pattern, scale, angle, origin, style, or associativity",
    ),
    (
        "hatch_boundary_reconstruct_or_edit",
        "op=hatch_boundary_reconstruct_or_edit",
        "Reconstruct closed boundary polylines from a hatch or add/remove hatch boundary loops",
    ),
    (
        "boundary_trace",
        "op=boundary_trace",
        "Trace closed watertight loops enclosing seed points via planar half-edge arrangement (BPOLY)",
    ),
    (
        "manage_draw_order_and_frames",
        "op=manage_draw_order_and_frames",
        "Reorder entity draw order (move_to_top/bottom/above/below, standardize hatches/annotations) or set WIPEOUTFRAME",
    ),
    (
        "layout_lifecycle",
        "op=layout_lifecycle",
        "Create, copy, rename, delete, or activate PaperSpace Layout tabs while protecting Model and the last PaperSpace tab",
    ),
    (
        "layout_reorder_and_page_setup",
        "op=layout_reorder_and_page_setup",
        "Reorder PaperSpace TabOrder and configure validated plot device, canonical media, CTB/STB stylesheet, orientation, and plot area (LIVE_AUTOCAD_DOTNET)",
    ),
    (
        "viewport_create",
        "op=viewport_create",
        "Create an active PaperSpace Viewport with scaled model center, twist angle, lock flag, and per-viewport layer freezes",
    ),
    (
        "viewport_inspect_scale_lock",
        "op=viewport_inspect_scale_lock",
        "Inspect PaperSpace viewports and update standard/custom scale, center, twist, frozen layers, and DisplayLocked state with readback",
    ),
    (
        "named_view_manage",
        "op=named_view_manage",
        "List, save, restore, or delete 2D WCS ModelSpace ViewTableRecord named views with optional LayerState",
    ),
    (
        "change_space",
        "op=change_space",
        "Transfer entities between ModelSpace and PaperSpace through a calibrated Viewport similarity transform (CHSPACE)",
    ),
    (
        "batch_plot_multi_layout_pdf",
        "op=batch_plot_multi_layout_pdf",
        "Plot selected/all PaperSpace layouts in TabOrder to verified workspace PDFs and optional merged multi-page PDF (LIVE_AUTOCAD_DOTNET)",
    ),
];

const AUTOCAD_H3_EDIT_OP_SPECS: [(&str, &str, &str); 51] = [
    (
        "create_layer",
        "op=create_layer",
        "Create a new AutoCAD layer with ACI color, linetype, lineweight, and flags",
    ),
    (
        "set_layer_properties",
        "op=set_layer_properties",
        "Update existing AutoCAD layer visual/frozen/locked/off properties",
    ),
    (
        "create_line",
        "op=create_line",
        "Create a LINE entity in model space",
    ),
    (
        "create_circle",
        "op=create_circle",
        "Create a CIRCLE entity in model space",
    ),
    (
        "create_arc",
        "op=create_arc",
        "Create an ARC entity with radian angles",
    ),
    (
        "create_lwpolyline",
        "op=create_lwpolyline",
        "Create an LWPOLYLINE entity with vertex bulges",
    ),
    (
        "insert_block",
        "op=insert_block",
        "Insert an existing BLOCK definition with attributes, scale, and rotation",
    ),
    (
        "create_text",
        "op=create_text",
        "Create a single-line DBText annotation",
    ),
    (
        "create_mtext",
        "op=create_mtext",
        "Create a multi-line MText annotation",
    ),
    (
        "create_dimension",
        "op=create_dimension",
        "Create and recompute an AutoCAD DIMENSION entity",
    ),
    (
        "move",
        "op=move",
        "Translate handle-addressed AutoCAD entities",
    ),
    ("copy", "op=copy", "Copy handle-addressed AutoCAD entities"),
    (
        "rotate",
        "op=rotate",
        "Rotate handle-addressed AutoCAD entities",
    ),
    (
        "scale",
        "op=scale",
        "Scale handle-addressed AutoCAD entities",
    ),
    (
        "mirror",
        "op=mirror",
        "Mirror handle-addressed AutoCAD entities",
    ),
    (
        "offset",
        "op=offset",
        "Offset handle-addressed LINE/CIRCLE/ARC/LWPOLYLINE entities",
    ),
    (
        "erase",
        "op=erase",
        "Erase handle-addressed AutoCAD entities",
    ),
    (
        "set_properties",
        "op=set_properties",
        "Modify layer, color, linetype, or lineweight on handle-addressed entities",
    ),
    (
        "create_point_or_divide",
        "op=create_point_or_divide",
        "Create DBPoint markers explicitly or divide/measure curves into DBPoint or tangent-aligned BlockReference placements",
    ),
    (
        "create_ellipse",
        "op=create_ellipse",
        "Create a closed or elliptical-arc AutoCAD Ellipse entity",
    ),
    (
        "create_spline",
        "op=create_spline",
        "Create a NURBS AutoCAD Spline entity from fit points or control points",
    ),
    (
        "create_ray_or_xline",
        "op=create_ray_or_xline",
        "Create an AutoCAD Ray or construction Xline entity",
    ),
    (
        "create_donut_or_solid2d",
        "op=create_donut_or_solid2d",
        "Create a thick-arc donut Polyline or filled 2D Solid quad/triangle",
    ),
    (
        "create_region_2d",
        "op=create_region_2d",
        "Create a planar AutoCAD Region with optional Boolean island subtraction",
    ),
    (
        "trim_curves",
        "op=trim_curves",
        "Trim AutoCAD 2D curves against cutting edges using a pick point",
    ),
    (
        "extend_curves",
        "op=extend_curves",
        "Extend AutoCAD 2D curve endpoints to boundary edges",
    ),
    (
        "fillet_curves",
        "op=fillet_curves",
        "Fillet two AutoCAD curves with tangent arc radius >= 0 (sharp corner when radius = 0)",
    ),
    (
        "chamfer_curves",
        "op=chamfer_curves",
        "Chamfer two AutoCAD lines with explicit bevel distances",
    ),
    (
        "join_curves",
        "op=join_curves",
        "Join connected AutoCAD curves into continuous polylines within fuzz tolerance",
    ),
    (
        "break_or_split_curve",
        "op=break_or_split_curve",
        "Break or split an AutoCAD curve at one or two points",
    ),
    (
        "explode_entities",
        "op=explode_entities",
        "Explode Polyline, Solid, Region, or BlockReference entities into primitives",
    ),
    (
        "polyline_edit_vertices",
        "op=polyline_edit_vertices",
        "Edit AutoCAD Polyline vertices, bulges, closure, constant width, reverse order, or RDP simplify",
    ),
    (
        "array_entities",
        "op=array_entities",
        "Create rectangular or polar arrays of handle-addressed AutoCAD entities",
    ),
    (
        "overkill_and_snap_endpoints",
        "op=overkill_and_snap_endpoints",
        "Clean duplicate curves, merge collinear overlaps, and snap micro-gaps cleanly",
    ),
    (
        "modify_where",
        "op=modify_where",
        "Select AutoCAD entities via QSELECT predicate filter with SHA-256 stale guard and CHPROP/erase atomically",
    ),
    (
        "create_wipeout",
        "op=create_wipeout",
        "Create an AutoCAD Wipeout masking polygon with optional frame toggle and draw order placement",
    ),
    (
        "create_revision_cloud",
        "op=create_revision_cloud",
        "Create a CCW bulged revision cloud polyline with optional revision delta triangle and tag",
    ),
    (
        "text_replace_and_normalize",
        "op=text_replace_and_normalize",
        "Find/replace, strip MText inline formatting, and normalize whitespace safely without forging dimension text",
    ),
    (
        "text_edit_and_mask",
        "op=text_edit_and_mask",
        "Edit DBText/MText value, height, width, style, justification, and MText background wipeout mask",
    ),
    (
        "create_dimension_extended",
        "op=create_dimension_extended",
        "Create angular_3point, angular_2line, ordinate_x, ordinate_y, or arc_length dimension entities",
    ),
    (
        "create_dimension_chain_or_baseline",
        "op=create_dimension_chain_or_baseline",
        "Create continuous, baseline, chain_with_overall, or exterior polyline dimension series",
    ),
    (
        "create_leader_or_mleader",
        "op=create_leader_or_mleader",
        "Create Leader or MLeader multi-arrow callouts with MText/block content",
    ),
    (
        "edit_mleader",
        "op=edit_mleader",
        "Update MLeader text, landing position, and add or remove leader lines",
    ),
    (
        "create_table",
        "op=create_table",
        "Create native AutoCAD Table entity with title, headers, rows, column widths, and merges",
    ),
    (
        "edit_table_cells",
        "op=edit_table_cells",
        "Patch native AutoCAD Table cells, insert/delete rows, and merge cell ranges",
    ),
    (
        "create_hatch",
        "op=create_hatch",
        "Create associative AutoCAD Hatch with scale/angle ordered before pattern and outer/island loops",
    ),
    (
        "edit_hatch",
        "op=edit_hatch",
        "Modify AutoCAD Hatch pattern, scale, angle, style, origin, and associativity",
    ),
    (
        "hatch_boundary_reconstruct_or_edit",
        "op=hatch_boundary_reconstruct_or_edit",
        "Reconstruct closed boundary entities from an AutoCAD Hatch or add/remove loops",
    ),
    (
        "boundary_trace",
        "op=boundary_trace",
        "Trace closed watertight loops around seed points (BPOLY) into closed Polyline entities",
    ),
    (
        "manage_draw_order_and_frames",
        "op=manage_draw_order_and_frames",
        "Reorder DrawOrderTable (hatches back, annotations front, above/below) and set WIPEOUTFRAME",
    ),
    (
        "create_extruded_solid_3d",
        "op=create_extruded_solid_3d",
        "Author a bounded closed-profile extruded 3DSOLID (WCS/UCS) with analytic volume readback",
    ),
];

const AUTOCAD_DOC_ACTIONS: [(&str, &str, &str); 17] = [
    (
        "open",
        "action=open",
        "Open a workspace-contained DWG file in the active AutoCAD session",
    ),
    (
        "save",
        "action=save",
        "Atomically back up and save the active AutoCAD document",
    ),
    (
        "save_as",
        "action=save_as",
        "Save the active AutoCAD drawing to a workspace-contained path",
    ),
    (
        "configure_layout",
        "action=configure_layout",
        "Configure PaperSpace layout plot device and media",
    ),
    (
        "plot_pdf",
        "action=plot_pdf",
        "Plot active layout to a verified PDF deliverable via PlotEngine",
    ),
    (
        "purge",
        "action=purge",
        "Purge unreferenced definitions inside a bounded AutoCAD transaction",
    ),
    (
        "audit",
        "action=audit",
        "Run DWG AUDIT integrity check and parse .adt diagnostics",
    ),
    (
        "inspect_xrefs",
        "action=inspect_xrefs",
        "Inspect external XREF attachments and status",
    ),
    (
        "summary_info_inspect",
        "action=summary_info_inspect",
        "Inspect DWG SummaryInfo metadata, custom properties, timestamps, and DWG format version",
    ),
    (
        "summary_info_set",
        "action=summary_info_set",
        "Set typed DWG SummaryInfo standard fields and bounded custom properties",
    ),
    (
        "units_and_limits_configure",
        "action=units_and_limits_configure",
        "Configure INSUNITS, MEASUREMENT, LUNITS/LUPREC, AUNITS/AUPREC, LIMMIN/LIMMAX, and LIMCHECK",
    ),
    (
        "sysvars_inspect_and_set",
        "action=sysvars_inspect_and_set",
        "Inspect or set whitelisted drafting system variables (LTSCALE, PSLTSCALE, MSLTSCALE, DIMSCALE, OSMODE, etc.)",
    ),
    (
        "extents_and_limits_inspect",
        "action=extents_and_limits_inspect",
        "Inspect drawing extents, core cluster bounds, per-layer bounding boxes, configured limits, and IQR spatial outliers",
    ),
    (
        "create_from_template",
        "action=create_from_template",
        "Create a new verified DWG drawing from a template or SI structural/civil preset",
    ),
    (
        "recover_and_verify",
        "action=recover_and_verify",
        "Run non-destructive recovery on a separate DWG copy while verifying source SHA-256 remains untouched",
    ),
    (
        "named_view_manage",
        "action=named_view_manage",
        "List, save, restore to active ModelSpace view, or delete 2D WCS named views in ViewTable with optional LayerState",
    ),
    (
        "checkpoint_manage",
        "action=checkpoint_manage",
        "Create, list, and restore (restore_as_copy or restore_in_place with mandatory pre-restore backup) SHA-256-verified drawing checkpoints",
    ),
];

const AUTOCAD_LAYER_STYLE_OP_SPECS: [(&str, &str, &str); 7] = [
    (
        "layer_rename",
        "op=layer_rename",
        "Safely rename a layer across symbol table and references while protecting 0 and DEFPOINTS",
    ),
    (
        "layer_merge",
        "op=layer_merge",
        "Merge source layers across ModelSpace, PaperSpace, and BlockTableRecords into target_layer",
    ),
    (
        "layer_clone_and_set_current",
        "op=layer_clone_and_set_current",
        "Clone an existing layer, set CLAYER current, or delete an unreferenced non-protected layer",
    ),
    (
        "layer_state_manage",
        "op=layer_state_manage",
        "List, save, restore, or delete named AutoCAD LayerStateManager snapshots",
    ),
    (
        "linetype_load_and_list",
        "op=linetype_load_and_list",
        "List LinetypeTable entries and load standard ISO/acadiso or custom workspace .lin linetypes",
    ),
    (
        "textstyle_manage",
        "op=textstyle_manage",
        "List, create/update, or activate AutoCAD TextStyleTableRecord fonts and proportions",
    ),
    (
        "dimstyle_and_tablestyle_manage",
        "op=dimstyle_and_tablestyle_manage",
        "List, create/update, or activate DimStyle, MLeaderStyle, and TableStyle standards",
    ),
];

const AUTOCAD_BLOCK_XREF_OP_SPECS: [(&str, &str, &str); 7] = [
    (
        "block_define",
        "op=block_define",
        "Create a BlockTableRecord from handles or inline entities plus ATTDEF attribute definitions with cycle protection",
    ),
    (
        "block_rename_or_replace",
        "op=block_rename_or_replace",
        "Rename a BlockTableRecord definition or swap BlockReference targets across spaces",
    ),
    (
        "block_attribute_edit_or_sync",
        "op=block_attribute_edit_or_sync",
        "Edit AttributeReference tag values on BlockReferences and synchronize ATTSYNC attribute definitions",
    ),
    (
        "set_dynamic_block_property",
        "op=set_dynamic_block_property",
        "Update DynamicBlockReferenceProperty values with unit, type, read-only, and allowed-value validation plus readback",
    ),
    (
        "wblock_export",
        "op=wblock_export",
        "Export a block definition or selection set to an independent workspace DWG/DXF via Database.Wblock",
    ),
    (
        "xref_attach_or_detach",
        "op=xref_attach_or_detach",
        "Attach, overlay, or detach external DWG XREFs with cycle and workspace containment checks",
    ),
    (
        "xref_reload_unload_repath",
        "op=xref_reload_unload_repath",
        "Reload, unload, repath-and-reload, or bind (Bind/Insert) external XREF definitions",
    ),
];

const AUTOCAD_LAYOUT_VIEWPORT_OP_SPECS: [(&str, &str, &str); 6] = [
    (
        "layout_lifecycle",
        "op=layout_lifecycle",
        "Create, copy, rename, delete, or activate PaperSpace Layout tabs (Model and last PaperSpace tab protected)",
    ),
    (
        "layout_reorder_and_page_setup",
        "op=layout_reorder_and_page_setup",
        "Reorder TabOrder and apply PlotSettingsValidator device, canonical media with suggestions, CTB/STB stylesheet, orientation, and plot area",
    ),
    (
        "viewport_create",
        "op=viewport_create",
        "Create PaperSpace Viewport on a target layout with standard/custom scale, twist angle, lock flag, and frozen layers",
    ),
    (
        "viewport_inspect_scale_lock",
        "op=viewport_inspect_scale_lock",
        "Inspect viewports or safely unlock/edit scale, center, twist, frozen layers, and re-lock with readback",
    ),
    (
        "change_space",
        "op=change_space",
        "Transfer entities between ModelSpace and PaperSpace through a calibrated Viewport transform (model_to_paper / paper_to_model)",
    ),
    (
        "batch_plot_multi_layout_pdf",
        "op=batch_plot_multi_layout_pdf",
        "Plot selected/all PaperSpace layouts to verified workspace PDFs (checking %PDF- signature and /MediaBox mm) and optional merged PDF",
    ),
];

const RFEM_EXPORT_FORMATS: [(&str, &str, &str); 8] = [
    (
        "ifc",
        "export_format=ifc",
        "Export RFEM 6 structural model to IFC",
    ),
    (
        "gltf",
        "export_format=gltf",
        "Export RFEM 6 3D mesh geometry to glTF",
    ),
    (
        "glb",
        "export_format=glb",
        "Export RFEM 6 3D mesh geometry to binary GLB",
    ),
    (
        "csv",
        "export_format=csv",
        "Export RFEM 6 table output to CSV",
    ),
    (
        "xlsx",
        "export_format=xlsx",
        "Export RFEM 6 table output to XLSX",
    ),
    (
        "printout_pdf",
        "export_format=printout_pdf",
        "Export RFEM 6 printout report to PDF",
    ),
    (
        "printout_html",
        "export_format=printout_html",
        "Export RFEM 6 printout report to HTML",
    ),
    (
        "printout_rtf",
        "export_format=printout_rtf",
        "Export RFEM 6 printout report to RTF",
    ),
];

/// Builds the complete authoritative catalog of all 61 consolidated CEMP MCP tools.
pub fn build_platform_tool_catalog() -> Vec<ToolCatalogMetadata> {
    let mut catalog = Vec::with_capacity(61);

    // -------------------------------------------------------------------------
    // Profile: Core (5 tools; 3 always loaded)
    // -------------------------------------------------------------------------
    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_system_info",
        profile: McpProfile::Core,
        domain: "core",
        always_loaded: true,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: None,
        summary: "Inspect host and toolchain detection and process-local approval signing availability without exposing credentials.",
        preconditions: &["Pass empty arguments object `{}`."],
        tags: &["core", "system", "host", "discovery", "health", "autocad", "rfem", "excel", "primavera", "sap2000"],
        operations: op_list("cemp_system_info", ToolRiskClass::ReadOnly, &[
            ("core.system_info.host_probe", "call", "Probe local OS, drives, and installed CAD/CAE/schedule binaries", &["system", "host", "probe"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_capabilities_search",
        profile: McpProfile::Core,
        domain: "core",
        always_loaded: true,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::ContractVerified,
        paired_tool: Some("cemp_capability_describe"),
        summary: "Search all 61 CEMP tools and >240 engineering sub-operations, inspect profile token budgets, and switch active MCP profiles.",
        preconditions: &["Optional filters validate strictly against known profiles, risk classes, and permission scopes."],
        tags: &["core", "discovery", "search", "profiles", "catalog", "tokens"],
        operations: op_list("cemp_capabilities_search", ToolRiskClass::ReadOnly, &[
            ("core.capabilities.search", "query", "Search tools and sub-operations across all CEMP profiles", &["search", "discovery"]),
            ("core.profiles.switch", "set_profiles/enable_profiles/disable_profiles", "Switch or toggle active CEMP_MCP_PROFILES and emit list_changed", &["profiles", "list_changed"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_capability_describe",
        profile: McpProfile::Core,
        domain: "core",
        always_loaded: true,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::ContractVerified,
        paired_tool: Some("cemp_capabilities_search"),
        summary: "Inspect full metadata, preconditions, risk class, and strict JSON Schema for any CEMP tool or sub-operation, optionally enabling its profile.",
        preconditions: &["Provide `tool_name` and/or `operation_id`."],
        tags: &["core", "discovery", "describe", "schema", "profiles"],
        operations: op_list("cemp_capability_describe", ToolRiskClass::ReadOnly, &[
            ("core.capability.describe", "tool_name/operation_id", "Return catalog metadata, focused sub-operation, and live JSON Schema", &["describe", "schema"]),
            ("core.capability.enable_profile", "enable_profile=true", "Activate the owning profile for the described tool", &["profiles", "list_changed"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_project_init",
        profile: McpProfile::Core,
        domain: "project",
        always_loaded: false,
        risk_class: ToolRiskClass::ApprovedMutation,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_manifest_verify"),
        summary: "Atomically initialize canonical `cemp_project.json` (rev 1) and `manifest.json` with overwrite protection.",
        preconditions: &["Workspace must not already contain `cemp_project.json` or `manifest.json`."],
        tags: &["core", "project", "init", "manifest", "units"],
        operations: op_list("cemp_project_init", ToolRiskClass::ApprovedMutation, &[
            ("core.project.init_si_mm_n", "unit_preset=SI_MM_N", "Initialize project with millimeter/Newton/MPa preset", &["project", "si_mm_n"]),
            ("core.project.init_si_m_kn", "unit_preset=SI_M_KN", "Initialize project with meter/kilonewton/kPa preset", &["project", "si_m_kn"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_manifest_verify",
        profile: McpProfile::Core,
        domain: "project",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_project_init"),
        summary: "Verify SHA-256 cryptographic integrity and revision staleness of all registered workspace artifacts.",
        preconditions: &["`manifest.json` (or specified manifest file) must exist inside workspace."],
        tags: &["core", "manifest", "verify", "sha256", "integrity", "stale"],
        operations: op_list("cemp_manifest_verify", ToolRiskClass::ReadOnly, &[
            ("core.manifest.verify_integrity", "manifest_file", "Recompute on-disk SHA-256 digests against manifest entries", &["manifest", "sha256"]),
            ("core.manifest.verify_freshness", "manifest_file", "Detect stale artifacts and analysis provenance records", &["manifest", "stale"]),
        ]),
    }));

    // -------------------------------------------------------------------------
    // Profile: Cad — Headless DXF & Quantity Takeoff (8 tools)
    // -------------------------------------------------------------------------
    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_dxf_inspect",
        profile: McpProfile::Cad,
        domain: "dxf",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_dxf_query_entities"),
        summary: "Inspect DXF units, layers and entity counts. Preserve unsupported warnings and group them by type, layer and reason with sample handles.",
        preconditions: &["DXF path must remain strictly inside workspace containment."],
        tags: &["cad", "dxf", "inspect", "layers", "units", "dask"],
        operations: op_list("cemp_dxf_inspect", ToolRiskClass::ReadOnly, &[
            ("dxf.inspect.strict", "policy=strict", "Inspect DXF and fail on unsupported entities", &["dxf", "strict"]),
            ("dxf.inspect.permissive", "policy=permissive", "Inspect DXF and emit explicit unsupported-entity warnings", &["dxf", "permissive"]),
            ("dxf.inspect.layer_filter", "layer", "Inspect entity inventory restricted to a single layer", &["dxf", "layer"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_dxf_workflow",
        profile: McpProfile::Cad,
        domain: "dxf",
        always_loaded: false,
        risk_class: ToolRiskClass::ApprovedMutation,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: true,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_dxf_inspect"),
        summary: "Import, unit-normalize, validate, export, and reopen-verify planar DXF geometry with manifest registration.",
        preconditions: &["Set `overwrite=true` to replace an existing target DXF."],
        tags: &["cad", "dxf", "export", "roundtrip", "manifest"],
        operations: op_list("cemp_dxf_workflow", ToolRiskClass::ApprovedMutation, &[
            ("dxf.workflow.validate_export", "output_file", "Validate planar geometry, write DXF atomically, and reopen-verify", &["dxf", "export"]),
            ("dxf.workflow.unit_convert", "export_units", "Convert drawing coordinates to target export DXF units", &["dxf", "units"]),
        ]),
    }));

    let qty_ops = |tool: &str, risk: ToolRiskClass, mode: &str| {
        op_list(
            tool,
            risk,
            &[
                (
                    &format!("dxf.quantity.{mode}.direct_length"),
                    "operation.type=direct_geometry,measurement=Length",
                    "Takeoff total entity length in meters",
                    &["quantity", "length"],
                ),
                (
                    &format!("dxf.quantity.{mode}.direct_area"),
                    "operation.type=direct_geometry,measurement=Area",
                    "Takeoff closed polyline/circle area in m2",
                    &["quantity", "area"],
                ),
                (
                    &format!("dxf.quantity.{mode}.direct_perimeter"),
                    "operation.type=direct_geometry,measurement=Perimeter",
                    "Takeoff closed polyline perimeter in meters",
                    &["quantity", "perimeter"],
                ),
                (
                    &format!("dxf.quantity.{mode}.direct_circumference"),
                    "operation.type=direct_geometry,measurement=Circumference",
                    "Takeoff circle circumference in meters",
                    &["quantity", "circumference"],
                ),
                (
                    &format!("dxf.quantity.{mode}.concrete_from_area"),
                    "operation.type=concrete_from_area",
                    "Compute volume V = A * thickness_m from closed area",
                    &["quantity", "volume"],
                ),
                (
                    &format!("dxf.quantity.{mode}.reconcile_totals"),
                    "expected_totals",
                    "Reconcile computed takeoff totals against independent expected totals",
                    &["quantity", "reconcile"],
                ),
            ],
        )
    };

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_dxf_quantity_preview",
        profile: McpProfile::Cad,
        domain: "dxf",
        always_loaded: false,
        risk_class: ToolRiskClass::PreviewCompute,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_dxf_quantity_apply"),
        summary: "Read-only DXF-to-Excel quantity takeoff preview with layer recipes, reconciliation, and HMAC preview token.",
        preconditions: &["Requires explicit `selected_layers` and typed `recipes`."],
        tags: &["cad", "dxf", "excel", "quantity", "takeoff", "preview"],
        operations: qty_ops("cemp_dxf_quantity_preview", ToolRiskClass::PreviewCompute, "preview"),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_dxf_quantity_apply",
        profile: McpProfile::Cad,
        domain: "dxf",
        always_loaded: false,
        risk_class: ToolRiskClass::ApprovedMutation,
        permission_scope: None,
        requires_approval: true,
        requires_preview_token: true,
        registers_manifest_artifact: true,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_dxf_quantity_preview"),
        summary: "Transactional DXF quantity takeoff write to XLSX after preview token verification, single-use nonce consumption, and readback.",
        preconditions: &["Requires `approved=true` and single-use HMAC `preview_token` from `cemp_dxf_quantity_preview`."],
        tags: &["cad", "dxf", "excel", "quantity", "takeoff", "apply", "manifest"],
        operations: qty_ops("cemp_dxf_quantity_apply", ToolRiskClass::ApprovedMutation, "apply"),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_dxf_query_entities",
        profile: McpProfile::Cad,
        domain: "dxf",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_dxf_batch_preview"),
        summary: "Paginated, filtered read-only query of large DXF drawings (layer, entity type, handle, 3D bbox, property filters).",
        preconditions: &["Supports drawings with 37K+ entities (`Pafta.dxf`) without overflowing IPC limits."],
        tags: &["cad", "dxf", "query", "pagination", "bbox", "text", "blocks", "dask"],
        operations: op_list("cemp_dxf_query_entities", ToolRiskClass::ReadOnly, &[
            ("dxf.query.by_layer", "layer/layers", "Filter DXF entities by single or multiple layer names", &["dxf", "layer"]),
            ("dxf.query.by_entity_type", "entity_types", "Filter DXF entities by LINE/CIRCLE/ARC/LWPOLYLINE/TEXT/MTEXT/INSERT/DIMENSION/HATCH/SPLINE/ELLIPSE/3DFACE", &["dxf", "types"]),
            ("dxf.query.by_bbox", "bbox", "Filter DXF entities intersecting a 2D/3D SI meter bounding box", &["dxf", "bbox"]),
            ("dxf.query.by_handles", "handles", "Look up exact DXF entities by hexadecimal handle", &["dxf", "handles"]),
            ("dxf.query.by_properties", "property_filters", "Filter by text substring, block name, ACI color, hatch pattern, or closed flag", &["dxf", "properties"]),
            ("dxf.query.paginated", "offset/limit", "Stream large DXF drawings across bounded offset/limit pages", &["dxf", "pagination"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_dxf_blocks_and_text_inspect",
        profile: McpProfile::Cad,
        domain: "dxf",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_dxf_query_entities"),
        summary: "Inspect DXF layer visual properties, block definitions, cyclic nesting diagnostics, and annotation/hatch counts.",
        preconditions: &["Workspace-contained DXF input."],
        tags: &["cad", "dxf", "blocks", "text", "annotations", "layers", "hatch", "dask"],
        operations: op_list("cemp_dxf_blocks_and_text_inspect", ToolRiskClass::ReadOnly, &[
            ("dxf.blocks_text.layers_visual", "layer_offset/layer_limit", "Inspect layer color, linetype, lineweight, on/frozen/locked state", &["layers"]),
            ("dxf.blocks_text.block_definitions", "block_offset/block_limit", "Inspect BLOCK definitions, attributes, and XREF flags", &["blocks"]),
            ("dxf.blocks_text.cycle_detection", "include_block_entities", "Detect cyclic nested block references cleanly", &["blocks", "cycles"]),
            ("dxf.blocks_text.annotation_counts", "layer", "Count TEXT, MTEXT, DIMENSION, INSERT, and HATCH annotations", &["text", "dimensions"]),
        ]),
    }));

    let dxf_batch_ops =
        |tool: &str, risk: ToolRiskClass, prefix: &str| -> Vec<OperationDescriptor> {
            DXF_MUTATION_OP_SPECS
                .iter()
                .map(|(variant, selector, desc)| {
                    op(
                        tool,
                        &format!("dxf.batch.{prefix}.{variant}"),
                        selector,
                        desc,
                        risk,
                        &["dxf", "batch", variant],
                    )
                })
                .collect()
        };

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_dxf_batch_preview",
        profile: McpProfile::Cad,
        domain: "dxf",
        always_loaded: false,
        risk_class: ToolRiskClass::PreviewCompute,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_dxf_batch_apply"),
        summary: "Validate a headless DXF batch mutation plan across 32 typed `DxfMutationOp` operations and issue a single-use HMAC token.",
        preconditions: &["Coordinates and distances in SI meters; operations validated against `DxfMutationOp` tagged union."],
        tags: &["cad", "dxf", "batch", "mutation", "preview", "blocks", "text", "dimensions"],
        operations: dxf_batch_ops("cemp_dxf_batch_preview", ToolRiskClass::PreviewCompute, "preview"),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_dxf_batch_apply",
        profile: McpProfile::Cad,
        domain: "dxf",
        always_loaded: false,
        risk_class: ToolRiskClass::ApprovedMutation,
        permission_scope: None,
        requires_approval: true,
        requires_preview_token: true,
        registers_manifest_artifact: true,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_dxf_batch_preview"),
        summary: "Execute approved headless DXF batch mutations in verified chunks with single-use nonce consumption and readback.",
        preconditions: &["Requires `approved=true`, `approval_reference`, matching `expected_source_fingerprint`, and `preview_token`."],
        tags: &["cad", "dxf", "batch", "mutation", "apply", "manifest"],
        operations: dxf_batch_ops("cemp_dxf_batch_apply", ToolRiskClass::ApprovedMutation, "apply"),
    }));

    // -------------------------------------------------------------------------
    // Profile: Cad — Live AutoCAD 2027 (11 tools)
    // -------------------------------------------------------------------------
    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_autocad_status",
        profile: McpProfile::Cad,
        domain: "autocad",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_autocad_drawing_inspect"),
        summary: "Query AutoCAD 2027 .NET worker health, running AutoCAD instances, and open DWG documents.",
        preconditions: &["Live bridge requires Windows x86_64 host with AutoCAD plugin loaded."],
        tags: &["cad", "autocad", "status", "health", "instances", "documents"],
        operations: op_list("cemp_autocad_status", ToolRiskClass::ReadOnly, &[
            ("autocad.status.worker_health", "cemp-autocad", "Inspect C# worker shim health and protocol v1.1 status", &["autocad", "health"]),
            ("autocad.status.list_instances", "autocad.instance.list", "Discover live AutoCAD 2027 PIDs and named pipe bridges", &["autocad", "instances"]),
            ("autocad.status.list_documents", "autocad.document.list", "List open DWG documents, INSUNITS, DBMOD, and quiescence", &["autocad", "documents"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_autocad_drawing_inspect",
        profile: McpProfile::Cad,
        domain: "autocad",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_autocad_query_entities"),
        summary: "Bounded read-only inspection of active AutoCAD drawing planar geometry in SI meters with entity count reconciliation.",
        preconditions: &["Provide `unit_override` if drawing `INSUNITS=0`."],
        tags: &["cad", "autocad", "inspect", "geometry", "units"],
        operations: op_list("cemp_autocad_drawing_inspect", ToolRiskClass::ReadOnly, &[
            ("autocad.drawing.inspect_active", "document_id=None", "Inspect active AutoCAD drawing entities and drawing_state_digest", &["autocad", "inspect"]),
            ("autocad.drawing.inspect_paginated", "page_size/continuation_token", "Page through large AutoCAD drawings deterministically", &["autocad", "pagination"]),
            ("autocad.drawing.inspect_layers", "layers", "Read AutoCAD layer table visual and lock states", &["autocad", "layers"]),
        ]),
    }));

    let acad_m5_ops = |tool: &str, risk: ToolRiskClass, mode: &str| {
        op_list(
            tool,
            risk,
            &[
                (
                    &format!("autocad.m5.{mode}.create_layer"),
                    "batch.layers",
                    "Create layer in AutoCAD drawing",
                    &["autocad", "layer"],
                ),
                (
                    &format!("autocad.m5.{mode}.create_line"),
                    "batch.lines",
                    "Create LINE in AutoCAD drawing",
                    &["autocad", "line"],
                ),
                (
                    &format!("autocad.m5.{mode}.create_circle"),
                    "batch.circles",
                    "Create CIRCLE in AutoCAD drawing",
                    &["autocad", "circle"],
                ),
                (
                    &format!("autocad.m5.{mode}.create_arc"),
                    "batch.arcs",
                    "Create ARC in AutoCAD drawing",
                    &["autocad", "arc"],
                ),
                (
                    &format!("autocad.m5.{mode}.create_polyline"),
                    "batch.polylines",
                    "Create LWPOLYLINE in AutoCAD drawing",
                    &["autocad", "polyline"],
                ),
                (
                    &format!("autocad.m5.{mode}.reassign_layer"),
                    "batch.layer_reassignments",
                    "Reassign entity handles to target layer",
                    &["autocad", "layer"],
                ),
            ],
        )
    };

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_autocad_drawing_preview_change",
        profile: McpProfile::Cad,
        domain: "autocad",
        always_loaded: false,
        risk_class: ToolRiskClass::PreviewCompute,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_autocad_drawing_apply_change"),
        summary: "Preview M5.4 closed drawing mutations (layers, lines, circles, arcs, polylines, layer reassignments) and issue HMAC preview token.",
        preconditions: &["Batch limited to 1,000 operations; use `cemp_autocad_edit_preview` for chunked H3 drafting."],
        tags: &["cad", "autocad", "preview", "mutation"],
        operations: acad_m5_ops("cemp_autocad_drawing_preview_change", ToolRiskClass::PreviewCompute, "preview"),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_autocad_drawing_apply_change",
        profile: McpProfile::Cad,
        domain: "autocad",
        always_loaded: false,
        risk_class: ToolRiskClass::ApprovedMutation,
        permission_scope: None,
        requires_approval: true,
        requires_preview_token: true,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_autocad_drawing_preview_change"),
        summary: "Apply approved M5.4 drawing mutations in a single AutoCAD transaction with in-process readback verification.",
        preconditions: &["Requires `approved=true`, matching `document_id`, and valid `preview_token`."],
        tags: &["cad", "autocad", "apply", "mutation", "transaction"],
        operations: acad_m5_ops("cemp_autocad_drawing_apply_change", ToolRiskClass::ApprovedMutation, "apply"),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_autocad_drawing_export_dxf_copy",
        profile: McpProfile::Cad,
        domain: "autocad",
        always_loaded: false,
        risk_class: ToolRiskClass::ManifestExport,
        permission_scope: None,
        requires_approval: true,
        requires_preview_token: false,
        registers_manifest_artifact: true,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_autocad_document_apply"),
        summary: "Export a verified DXF copy of the active AutoCAD drawing into the workspace and register `DrawingDxf` in `manifest.json`.",
        preconditions: &["Requires `approved=true` and `.dxf` target path inside workspace."],
        tags: &["cad", "autocad", "dxf", "export", "manifest"],
        operations: op_list("cemp_autocad_drawing_export_dxf_copy", ToolRiskClass::ManifestExport, &[
            ("autocad.export.dxf_copy", "target_path", "Export DWG copy to DXF via Database.DxfOut", &["autocad", "dxf"]),
            ("autocad.export.dxf_verify_manifest", "target_path", "Re-open exported DXF, compute SHA-256, and register in manifest", &["autocad", "manifest"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_autocad_query_entities",
        profile: McpProfile::Cad,
        domain: "autocad",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_autocad_edit_preview"),
        summary: "Query live AutoCAD 2027 entities with pagination, bbox, layer, type, text, block, and handle filters over v1.1 file-ref transport.",
        preconditions: &["Supports multi-MB responses via `cemp.artifact_transport.v1`."],
        tags: &["cad", "autocad", "query", "pagination", "bbox", "blocks", "text", "dask"],
        operations: op_list("cemp_autocad_query_entities", ToolRiskClass::ReadOnly, &[
            ("autocad.query.by_layer", "layer/layers", "Filter live AutoCAD entities by layer", &["autocad", "layer"]),
            ("autocad.query.by_entity_type", "entity_types", "Filter live AutoCAD entities by type including TEXT/MTEXT/INSERT/DIMENSION/HATCH/SPLINE", &["autocad", "types"]),
            ("autocad.query.by_bbox", "bbox", "Filter live AutoCAD entities by 2D/3D bounding box", &["autocad", "bbox"]),
            ("autocad.query.by_handles", "handles", "Look up live AutoCAD entities by handle", &["autocad", "handles"]),
            ("autocad.query.by_text_or_block", "text_contains/block_name", "Filter by text content or block insert name", &["autocad", "text", "blocks"]),
            ("autocad.query.paginated", "offset/limit", "Paginate across large live DWG drawings cleanly", &["autocad", "pagination"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_autocad_annotations_and_blocks_inspect",
        profile: McpProfile::Cad,
        domain: "autocad",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_autocad_query_entities"),
        summary: "Inspect live AutoCAD 2027 layers, block definitions, cyclic nesting, annotations, PaperSpace layouts, and XREFs.",
        preconditions: &["Read-only inspection against active or specified AutoCAD document."],
        tags: &["cad", "autocad", "blocks", "annotations", "layouts", "xref", "dask"],
        operations: op_list("cemp_autocad_annotations_and_blocks_inspect", ToolRiskClass::ReadOnly, &[
            ("autocad.inspect.layers_visual", "layer_offset/layer_limit", "Inspect layer color, linetype, lineweight, frozen/locked/off", &["layers"]),
            ("autocad.inspect.blocks_and_cycles", "block_offset/block_limit", "Inspect BlockTableRecord definitions and cycle diagnostics", &["blocks"]),
            ("autocad.inspect.annotations", "document_id", "Inspect TEXT, MTEXT, DIMENSION, and HATCH counts", &["annotations"]),
            ("autocad.inspect.paperspace_layouts", "document_id", "Inspect PaperSpace layouts, plot devices, and media", &["layouts"]),
            ("autocad.inspect.xrefs", "document_id", "Inspect external XREF definitions and resolve status", &["xref"]),
        ]),
    }));

    let acad_edit_ops =
        |tool: &str, risk: ToolRiskClass, prefix: &str| -> Vec<OperationDescriptor> {
            AUTOCAD_H3_EDIT_OP_SPECS
                .iter()
                .map(|(variant, selector, desc)| {
                    let mut tags = vec!["autocad", "edit", variant];
                    match *variant {
                        "overkill_and_snap_endpoints" => tags.extend_from_slice(&[
                            "cad-x1",
                            "find",
                            "duplicate",
                            "lines",
                            "overkill",
                            "cleanup",
                        ]),
                        "trim_curves" => tags.extend_from_slice(&["cad-x1", "trim", "geometry"]),
                        "create_revision_cloud" => {
                            tags.extend_from_slice(&["cad-x3", "revcloud", "revision", "cloud"])
                        }
                        "create_dimension_chain_or_baseline" => tags.extend_from_slice(&[
                            "cad-x3",
                            "dimension",
                            "columns",
                            "column",
                            "chain",
                            "baseline",
                        ]),
                        _ => {}
                    }
                    op(
                        tool,
                        &format!("autocad.edit.{prefix}.{variant}"),
                        selector,
                        desc,
                        risk,
                        &tags,
                    )
                })
                .collect()
        };

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_autocad_edit_preview",
        profile: McpProfile::Cad,
        domain: "autocad",
        always_loaded: false,
        risk_class: ToolRiskClass::PreviewCompute,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_autocad_edit_apply"),
        summary: "Preview chunked AutoCAD 2027 H3 + CAD-X1/CAD-X3 drafting operations (trim geometry, overkill duplicate lines, blocks, text, dimension chains, revision clouds, hatches, tables) with HMAC token.",
        preconditions: &["Supports automatic chunk splitting beyond 1,000 operations."],
        tags: &["cad", "autocad", "edit", "preview", "geometry", "blocks", "text", "dimensions", "overkill", "revcloud"],
        operations: acad_edit_ops("cemp_autocad_edit_preview", ToolRiskClass::PreviewCompute, "preview"),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_autocad_edit_apply",
        profile: McpProfile::Cad,
        domain: "autocad",
        always_loaded: false,
        risk_class: ToolRiskClass::ApprovedMutation,
        permission_scope: None,
        requires_approval: true,
        requires_preview_token: true,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_autocad_edit_preview"),
        summary: "Apply approved AutoCAD 2027 H3 drafting operations in transactional chunks with readback verification.",
        preconditions: &["Requires `approved=true`, `approval_reference`, `expected_drawing_state_digest`, and `preview_token`."],
        tags: &["cad", "autocad", "edit", "apply", "transaction"],
        operations: acad_edit_ops("cemp_autocad_edit_apply", ToolRiskClass::ApprovedMutation, "apply"),
    }));

    let acad_doc_ops =
        |tool: &str, risk: ToolRiskClass, prefix: &str| -> Vec<OperationDescriptor> {
            AUTOCAD_DOC_ACTIONS
                .iter()
                .map(|(action, selector, desc)| {
                    op(
                        tool,
                        &format!("autocad.document.{prefix}.{action}"),
                        selector,
                        desc,
                        risk,
                        &["autocad", "document", action],
                    )
                })
                .collect()
        };

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_autocad_document_preview",
        profile: McpProfile::Cad,
        domain: "autocad",
        always_loaded: false,
        risk_class: ToolRiskClass::PreviewCompute,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_autocad_document_apply"),
        summary: "Preview controlled AutoCAD 2027 document lifecycle actions (open, save, save_as, configure_layout, plot_pdf, purge, audit, inspect_xrefs).",
        preconditions: &["File paths are workspace-contained before reaching the worker."],
        tags: &["cad", "autocad", "document", "layout", "plot", "pdf", "audit", "purge", "xref"],
        operations: acad_doc_ops("cemp_autocad_document_preview", ToolRiskClass::PreviewCompute, "preview"),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_autocad_document_apply",
        profile: McpProfile::Cad,
        domain: "autocad",
        always_loaded: false,
        risk_class: ToolRiskClass::ApprovedMutation,
        permission_scope: None,
        requires_approval: true,
        requires_preview_token: true,
        registers_manifest_artifact: true,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_autocad_document_preview"),
        summary: "Apply approved AutoCAD 2027 document lifecycle actions with atomic backups, PDF/DWG readback checks, and manifest registration.",
        preconditions: &["Requires `approved=true`, `approval_reference`, `expected_drawing_state_digest`, and `preview_token`."],
        tags: &["cad", "autocad", "document", "save", "plot", "pdf", "manifest"],
        operations: acad_doc_ops("cemp_autocad_document_apply", ToolRiskClass::ApprovedMutation, "apply"),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_autocad_measure_and_analyze",
        profile: McpProfile::Cad,
        domain: "autocad",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_autocad_qa_and_compare"),
        summary: "Read-only 2D intersection/OSNAP analysis, Block BOM extraction, ACAD_TABLE/grid extraction, curve length/area/distance/angle/section-properties computation, layer quantity takeoff to EngineeringTable, and annotation-vs-geometry cross-checks for live AutoCAD or workspace DXF.",
        preconditions: &["Provide live AutoCAD context (`instance_id`/`document_id`) or a workspace-contained `dxf_fallback_path`."],
        tags: &["cad", "autocad", "dxf", "measure", "intersection", "osnap", "table", "bom", "area", "length", "distance", "angle", "section-properties", "takeoff", "crosscheck", "cad-x1", "cad-x2", "cad-x3", "cad-x5"],
        operations: op_list("cemp_autocad_measure_and_analyze", ToolRiskClass::ReadOnly, &[
            ("autocad.drawing.measure_and_analyze.compute_intersections_and_osnaps", "action=compute_intersections_and_osnaps", "Compute pairwise 2D intersections (none/extend_first/extend_both) and extract endpoint/midpoint/center/quadrant/nearest/perpendicular/tangent OSNAP points", &["intersection", "osnap", "measure"]),
            ("autocad.drawing.measure_and_analyze.block_attribute_extract_bom", "action=block_attribute_extract_bom", "Extract block reference attributes across ModelSpace/PaperSpace and aggregate BOM schedules into a typed EngineeringTable", &["block", "attribute", "bom", "schedule", "cad-x2"]),
            ("autocad.drawing.measure_and_analyze.table_extract_to_engineering_table", "action=table_extract_to_engineering_table", "Extract native ACAD_TABLE or spatial grid geometry+text into a validated typed EngineeringTable", &["table", "schedule", "extract", "units", "cad-x3"]),
            ("autocad.drawing.measure_and_analyze.measure_curves", "action=measure_curves", "Compute handle-addressed 2D curve lengths, chords, radii, sagittas, sweep angles, segment breakdowns, and unit conversion totals (m/cm/mm/ft/in)", &["measure", "length", "curve", "arc", "polyline", "cad-x5"]),
            ("autocad.drawing.measure_and_analyze.measure_area_and_perimeter", "action=measure_area_and_perimeter", "Compute gross/net 2D closed polyline/circle area with inner island subtraction, perimeters, 2D centroid, and optional thickness volume (m3)", &["measure", "closed", "polyline", "area", "perimeter", "volume", "centroid", "cad-x5"]),
            ("autocad.drawing.measure_and_analyze.measure_distance", "action=measure_distance", "Compute 2D distance, delta X/Y, XY angle, and exact minimum clearance witness points for point-to-point, point-to-curve, and curve-to-curve operands", &["measure", "distance", "clearance", "cad-x5"]),
            ("autocad.drawing.measure_and_analyze.measure_angle_and_curvature", "action=measure_angle_and_curvature", "Measure acute/obtuse/CCW angle, parallelism/perpendicularity, and extended intersection between lines/segments, plus arc/circle curvature metrics", &["measure", "angle", "curvature", "radius", "cad-x5"]),
            ("autocad.drawing.measure_and_analyze.measure_section_properties_2d", "action=measure_section_properties_2d", "Compute exact planar 2D cross-section properties (A, P, centroid, centroidal and principal moments of inertia Ixx/Iyy/Ixy/I1/I2, radii of gyration, elastic section moduli) with outer minus inner voids", &["section-properties", "inertia", "centroid", "structural", "cad-x5"]),
            ("autocad.drawing.measure_and_analyze.layer_and_entity_quantity_summary", "action=layer_and_entity_quantity_summary", "Perform single-pass read-only layer-by-layer open length, closed area/perimeter, separate hatch area, and block insert takeoff into a typed EngineeringTable", &["takeoff", "quantity", "layer", "summary", "engineering-table", "cad-x5"]),
            ("autocad.drawing.measure_and_analyze.dimension_and_text_quantity_crosscheck", "action=dimension_and_text_quantity_crosscheck", "Cross-check TEXT/MTEXT/overridden DIMENSION callouts (m2 areas, bxh sections, L= lengths) against enclosing or nearest 2D geometry within tolerance", &["qa", "crosscheck", "annotation", "dimension", "cad-x5"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_autocad_select_and_filter",
        profile: McpProfile::Cad,
        domain: "autocad",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_autocad_edit_preview"),
        summary: "Read-only spatial selection (window/crossing/polygon/fence), visual ByLayer property filtering, annotation predicate filtering, and deep text search in live AutoCAD 2027 or workspace DXF.",
        preconditions: &["Provide live AutoCAD context (`instance_id`/`document_id`) or a workspace-contained `dxf_fallback_path`."],
        tags: &["cad", "autocad", "dxf", "select", "filter", "window", "fence", "text_find", "qselect", "cad-x3"],
        operations: op_list("cemp_autocad_select_and_filter", ToolRiskClass::ReadOnly, &[
            ("autocad.drawing.select_and_filter.window", "mode=window", "Select entities strictly enclosed inside an axis-aligned 2D window", &["select", "window", "cad-x3"]),
            ("autocad.drawing.select_and_filter.crossing_window", "mode=crossing_window", "Select entities enclosed inside or crossing a 2D window boundary", &["select", "crossing", "cad-x3"]),
            ("autocad.drawing.select_and_filter.window_polygon", "mode=window_polygon", "Select entities strictly inside a simple closed 2D polygon", &["select", "polygon", "cad-x3"]),
            ("autocad.drawing.select_and_filter.crossing_polygon", "mode=crossing_polygon", "Select entities enclosed/crossing a closed polygon or intersecting an open fence polyline", &["select", "polygon", "fence", "cad-x3"]),
            ("autocad.drawing.select_and_filter.by_visual_properties", "mode=by_visual_properties", "Filter entities by layer glob, color/linetype/lineweight ByLayer overrides, closure, and visibility", &["qselect", "visual", "bylayer", "cad-x3"]),
            ("autocad.drawing.select_and_filter.by_annotation_predicates", "mode=by_annotation_predicates", "Filter annotations/blocks by text regex, style, height bounds, dimension subtype/overrides, and attributes", &["filter", "annotation", "attributes", "cad-x3"]),
            ("autocad.drawing.select_and_filter.text_find", "mode=text_find", "Deep text search across TEXT, MTEXT, ATTRIB, MLEADER, DIMENSION, and TABLE cells across spaces", &["find", "text", "search", "cad-x3"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_autocad_qa_and_compare",
        profile: McpProfile::Cad,
        domain: "autocad",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_autocad_measure_and_analyze"),
        summary: "Read-only 2D topology QA, layer usage/orphan audit, boundary closure validation, drawing preflight completeness, standards/ByLayer compliance, dimension truth audit, and revision diff in live AutoCAD 2027 or workspace DXF fallback.",
        preconditions: &["Provide live AutoCAD context (`instance_id`/`document_id`) or a workspace-contained `dxf_fallback_path`."],
        tags: &["cad", "autocad", "dxf", "qa", "topology", "layer", "orphan", "boundary", "preflight", "standards", "bylayer", "dimension", "diff", "cad-x1", "cad-x2", "cad-x3", "cad-x6"],
        operations: op_list("cemp_autocad_qa_and_compare", ToolRiskClass::ReadOnly, &[
            ("autocad.drawing.qa_and_compare.topology_gaps_overlaps_and_collisions", "action=topology_gaps_overlaps_and_collisions", "Audit 2D geometry for exact/reversed duplicates, collinear overlaps, near-gaps, dangling overshoots, and text/dimension collisions", &["qa", "topology", "gap", "overlap", "collision"]),
            ("autocad.drawing.qa_and_compare.layer_usage_and_orphan_audit", "action=layer_usage_and_orphan_audit", "Audit per-layer ModelSpace/PaperSpace/Block counts, purgeable empty layers, block-referenced layers, and DEFPOINTS/layer 0 hygiene", &["qa", "layer", "orphan", "purge", "cad-x2"]),
            ("autocad.drawing.qa_and_compare.boundary_validate_closure_and_islands", "action=boundary_validate_closure_and_islands", "Validate boundary loop watertightness, open gap locations, self-intersections, island containment, and net area", &["qa", "boundary", "watertight", "hatch", "cad-x3"]),
            ("autocad.drawing.qa_and_compare.drawing_preflight_and_completeness", "action=drawing_preflight_and_completeness", "Comprehensive non-mutating drawing preflight audit with explicit qa_coverage ledger across units, XREFs, block cycles, proxies/unsupported entities, viewports, spatial outliers, and titleblock attributes", &["qa", "preflight", "completeness", "coverage", "xref", "cad-x6"]),
            ("autocad.drawing.qa_and_compare.standards_and_bylayer_audit", "action=standards_and_bylayer_audit", "Audit layer naming regex, layer 0/DEFPOINTS placement, ByLayer Color/Linetype/LineWeight (-1 vs -2/-3/explicit), text styles/heights, and dimstyles", &["qa", "standards", "bylayer", "lineweight", "layer", "cad-x6"]),
            ("autocad.drawing.qa_and_compare.dimension_measurement_truth_audit", "action=dimension_measurement_truth_audit", "Audit dimension definition-point geometric truth vs actual measurement, DIMLFAC tampering, manual text overrides, and numeric disagreements", &["qa", "dimension", "truth", "dimlfac", "override", "cad-x6"]),
            ("autocad.drawing.qa_and_compare.drawing_diff_revisions", "action=drawing_diff_revisions", "Compare two drawing revisions (DWG/DXF vs baseline) by SHA-256, handle matching, and spatial signature reconciliation", &["qa", "diff", "revisions", "compare", "cad-x6"]),
        ]),
    }));

    let acad_layer_style_ops =
        |tool: &str, risk: ToolRiskClass, prefix: &str| -> Vec<OperationDescriptor> {
            AUTOCAD_LAYER_STYLE_OP_SPECS
                .iter()
                .map(|(action, selector, desc)| {
                    op(
                        tool,
                        &format!("autocad.layer_style.{prefix}.{action}"),
                        selector,
                        desc,
                        risk,
                        &["autocad", "layer", "style", "cad-x2", action],
                    )
                })
                .collect()
        };

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_autocad_layer_style_preview",
        profile: McpProfile::Cad,
        domain: "autocad",
        always_loaded: false,
        risk_class: ToolRiskClass::PreviewCompute,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_autocad_layer_style_apply"),
        summary: "Preview AutoCAD 2027 layer governance (rename, merge, clone/set_current/delete_empty, layer states), linetype loading, textstyles, and dimstyles/tablestyles.",
        preconditions: &["Protected layers `0` and `DEFPOINTS` cannot be renamed, merged, or deleted."],
        tags: &["cad", "autocad", "layer", "linetype", "textstyle", "dimstyle", "cad-x2"],
        operations: acad_layer_style_ops(
            "cemp_autocad_layer_style_preview",
            ToolRiskClass::PreviewCompute,
            "preview",
        ),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_autocad_layer_style_apply",
        profile: McpProfile::Cad,
        domain: "autocad",
        always_loaded: false,
        risk_class: ToolRiskClass::ApprovedMutation,
        permission_scope: None,
        requires_approval: true,
        requires_preview_token: true,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_autocad_layer_style_preview"),
        summary: "Apply approved AutoCAD 2027 layer and style governance mutations with digest check and readback verification.",
        preconditions: &["Requires `approved=true`, `approval_reference`, `expected_drawing_state_digest`, and `preview_token`."],
        tags: &["cad", "autocad", "layer", "style", "apply", "cad-x2"],
        operations: acad_layer_style_ops(
            "cemp_autocad_layer_style_apply",
            ToolRiskClass::ApprovedMutation,
            "apply",
        ),
    }));

    let acad_block_xref_ops =
        |tool: &str, risk: ToolRiskClass, prefix: &str| -> Vec<OperationDescriptor> {
            AUTOCAD_BLOCK_XREF_OP_SPECS
                .iter()
                .map(|(action, selector, desc)| {
                    op(
                        tool,
                        &format!("autocad.block_xref.{prefix}.{action}"),
                        selector,
                        desc,
                        risk,
                        &["autocad", "block", "attribute", "xref", "cad-x2", action],
                    )
                })
                .collect()
        };

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_autocad_block_xref_preview",
        profile: McpProfile::Cad,
        domain: "autocad",
        always_loaded: false,
        risk_class: ToolRiskClass::PreviewCompute,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_autocad_block_xref_apply"),
        summary: "Preview AutoCAD 2027 block definition, rename/replace, attribute edit/ATTSYNC, WBLOCK export, and XREF attach/reload/bind operations.",
        preconditions: &["Export and XREF paths are workspace-contained and checked for circular nesting."],
        tags: &["cad", "autocad", "block", "attribute", "wblock", "xref", "cad-x2"],
        operations: acad_block_xref_ops(
            "cemp_autocad_block_xref_preview",
            ToolRiskClass::PreviewCompute,
            "preview",
        ),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_autocad_block_xref_apply",
        profile: McpProfile::Cad,
        domain: "autocad",
        always_loaded: false,
        risk_class: ToolRiskClass::ApprovedMutation,
        permission_scope: None,
        requires_approval: true,
        requires_preview_token: true,
        registers_manifest_artifact: true,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_autocad_block_xref_preview"),
        summary: "Apply approved AutoCAD 2027 block, attribute, WBLOCK export, and XREF operations with readback verification and manifest registration.",
        preconditions: &["Requires `approved=true`, `approval_reference`, `expected_drawing_state_digest`, and `preview_token`."],
        tags: &["cad", "autocad", "block", "xref", "wblock", "apply", "cad-x2"],
        operations: acad_block_xref_ops(
            "cemp_autocad_block_xref_apply",
            ToolRiskClass::ApprovedMutation,
            "apply",
        ),
    }));

    let acad_layout_viewport_ops =
        |tool: &str, risk: ToolRiskClass, prefix: &str| -> Vec<OperationDescriptor> {
            AUTOCAD_LAYOUT_VIEWPORT_OP_SPECS
                .iter()
                .map(|(action, selector, desc)| {
                    let mut tags = vec![
                        "autocad", "layout", "viewport", "plot", "pdf", "cad-x4", action,
                    ];
                    if *action == "batch_plot_multi_layout_pdf" {
                        tags.extend_from_slice(&["export", "layouts"]);
                    }
                    op(
                        tool,
                        &format!("autocad.layout_viewport.{prefix}.{action}"),
                        selector,
                        desc,
                        risk,
                        &tags,
                    )
                })
                .collect()
        };

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_autocad_layout_viewport_preview",
        profile: McpProfile::Cad,
        domain: "autocad",
        always_loaded: false,
        risk_class: ToolRiskClass::PreviewCompute,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_autocad_layout_viewport_apply"),
        summary: "Preview PaperSpace layout lifecycle, tab reorder & page setup, viewport creation/inspect/scale/lock, CHSPACE, and multi-layout PDF plotting.",
        preconditions: &["Plot output paths are workspace-contained; headless DXF fallback rejects device-bound page setup and PDF plot fail-closed."],
        tags: &["cad", "autocad", "layout", "viewport", "chspace", "plot", "pdf", "cad-x4"],
        operations: acad_layout_viewport_ops(
            "cemp_autocad_layout_viewport_preview",
            ToolRiskClass::PreviewCompute,
            "preview",
        ),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_autocad_layout_viewport_apply",
        profile: McpProfile::Cad,
        domain: "autocad",
        always_loaded: false,
        risk_class: ToolRiskClass::ApprovedMutation,
        permission_scope: None,
        requires_approval: true,
        requires_preview_token: true,
        registers_manifest_artifact: true,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_autocad_layout_viewport_preview"),
        summary: "Apply approved PaperSpace layout, page setup, viewport, CHSPACE, and batch export all layouts to PDF with readback, /MediaBox verification, and manifest registration.",
        preconditions: &["Requires `approved=true`, `approval_reference`, `expected_drawing_state_digest`, and `preview_token`."],
        tags: &["cad", "autocad", "layout", "viewport", "chspace", "plot", "pdf", "export", "cad-x4", "apply"],
        operations: acad_layout_viewport_ops(
            "cemp_autocad_layout_viewport_apply",
            ToolRiskClass::ApprovedMutation,
            "apply",
        ),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_autocad_drawing_set_preview",
        profile: McpProfile::Cad,
        domain: "autocad",
        always_loaded: false,
        risk_class: ToolRiskClass::PreviewCompute,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_autocad_drawing_set_apply"),
        summary: "Preflight a bounded multi-DWG/DXF drawing set (1..=25 files) for containment, SHA-256 digests, and CoreConsole batch plot readiness.",
        preconditions: &["Enforces bounded batch size <= 25 and workspace containment."],
        tags: &["cad", "autocad", "drawing set", "multi dwg", "preflight", "batch", "plot", "pdf"],
        operations: op_list("cemp_autocad_drawing_set_preview", ToolRiskClass::PreviewCompute, &[
            ("autocad.drawing_set.preflight", "drawing_paths", "Validate multi-DWG/DXF set bounds, SHA-256 digests, and plot readiness", &["preflight", "batch"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_autocad_drawing_set_apply",
        profile: McpProfile::Cad,
        domain: "autocad",
        always_loaded: false,
        risk_class: ToolRiskClass::ApprovedMutation,
        permission_scope: None,
        requires_approval: true,
        requires_preview_token: true,
        registers_manifest_artifact: true,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_autocad_drawing_set_preview"),
        summary: "Execute approved bounded multi-DWG batch PDF plot with TOCTOU SHA-256 verification and manifest registration.",
        preconditions: &["Requires `approved=true`, `approval_reference`, `expected_drawing_set_sha256s`, and `preview_token`."],
        tags: &["cad", "autocad", "drawing set", "multi dwg", "batch", "plot", "pdf", "apply"],
        operations: op_list("cemp_autocad_drawing_set_apply", ToolRiskClass::ApprovedMutation, &[
            ("autocad.drawing_set.batch_plot_pdf", "drawing_paths", "Execute bounded CoreConsole multi-DWG PDF export and verify output PDFs", &["batch", "plot", "pdf"]),
        ]),
    }));

    let acad_civil2d_ops = |tool: &str,
                            risk: ToolRiskClass,
                            prefix: &str|
     -> Vec<OperationDescriptor> {
        [
                (
                    "structural_grid_generate",
                    "workflow=structural_grid_generate",
                    "Generate 2D orthogonal or rotated structural column grid (S-GRID CENTER), axis bubbles (S-GRID-BUBBLE), 2-tier dimensions, and verified intersection coordinate table",
                    &["autocad", "dxf", "civil2d", "grid", "column", "axis", "cad-x7"][..],
                ),
                (
                    "structural_plan_elements_draft",
                    "workflow=structural_plan_elements_draft",
                    "Draft 2D structural floor framing plan columns (S-COLS), shear walls (S-WALL), double-line beams trimmed at support faces (S-BEAM), slabs, and openings with plan concrete area",
                    &["autocad", "dxf", "civil2d", "plan", "slab", "beam", "wall", "cad-x7"][..],
                ),
                (
                    "foundation_and_footing_plan_draft",
                    "workflow=foundation_and_footing_plan_draft",
                    "Draft 2D isolated pad footings (S-FNDN), blinding concrete rings (grobeton), strip footings, and pile caps with pile symbols and footprint totals",
                    &["autocad", "dxf", "civil2d", "foundation", "footing", "pile", "cad-x7"][..],
                ),
                (
                    "section_elevation_and_detail_callouts",
                    "workflow=section_elevation_and_detail_callouts",
                    "Place 2D section cut markers, elevation datum markers (kot), detail callout bubbles, and oriented north arrow on S-ANNO-SYMB",
                    &["autocad", "dxf", "civil2d", "section", "elevation", "detail", "north", "cad-x7"][..],
                ),
                (
                    "rebar_annotation_and_bar_schedule",
                    "workflow=rebar_annotation_and_bar_schedule",
                    "Draw 2D rebar polylines, stirrups, cross-section dots, callouts, and compute Bar Bending Schedule Table + validated EngineeringTable steel mass",
                    &["autocad", "dxf", "civil2d", "rebar", "schedule", "table", "steel", "cad-x7"][..],
                ),
                (
                    "structural_sheet_compose",
                    "workflow=structural_sheet_compose",
                    "Compose ISO 5457 structural sheet border (A0-A4), zone ticks, CEMP_TITLEBLOCK, revision history table, general notes, and standard S-* layers",
                    &["autocad", "dxf", "civil2d", "sheet", "titleblock", "iso", "cad-x7"][..],
                ),
            ]
            .into_iter()
            .map(|(action, selector, desc, tags)| {
                op(
                    tool,
                    &format!("autocad.civil2d.{prefix}.{action}"),
                    selector,
                    desc,
                    risk,
                    tags,
                )
            })
            .collect()
    };

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_autocad_civil2d_preview",
        profile: McpProfile::Cad,
        domain: "autocad",
        always_loaded: false,
        risk_class: ToolRiskClass::PreviewCompute,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_autocad_civil2d_apply"),
        summary: "Preview CAD-X7 Civil/Structural 2D drafting workflows: column grid generator, framing plan elements, foundation plan, callouts, rebar schedule, and ISO sheet compose.",
        preconditions: &["Outputs are 2D drafting representations (WorkflowVerified); not structural code compliance checks."],
        tags: &["cad", "autocad", "dxf", "civil2d", "structural", "grid", "column", "rebar", "foundation", "sheet", "cad-x7"],
        operations: acad_civil2d_ops(
            "cemp_autocad_civil2d_preview",
            ToolRiskClass::PreviewCompute,
            "preview",
        ),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_autocad_civil2d_apply",
        profile: McpProfile::Cad,
        domain: "autocad",
        always_loaded: false,
        risk_class: ToolRiskClass::ApprovedMutation,
        permission_scope: None,
        requires_approval: true,
        requires_preview_token: true,
        registers_manifest_artifact: true,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_autocad_civil2d_preview"),
        summary: "Apply approved CAD-X7 Civil/Structural 2D drafting workflows (column grid, framing plan, foundations, callouts, rebar schedule, ISO sheet) with readback verification and role handles.",
        preconditions: &["Requires `approved=true`, `approval_reference`, preview token, and digest/fingerprint."],
        tags: &["cad", "autocad", "dxf", "civil2d", "structural", "grid", "rebar", "foundation", "sheet", "cad-x7", "apply"],
        operations: acad_civil2d_ops(
            "cemp_autocad_civil2d_apply",
            ToolRiskClass::ApprovedMutation,
            "apply",
        ),
    }));

    // -------------------------------------------------------------------------
    // Profile: Excel (8 tools)
    // -------------------------------------------------------------------------
    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_excel_inspect",
        profile: McpProfile::Excel,
        domain: "excel",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_excel_inspect_formulas"),
        summary: "Inspect a workspace XLSX workbook via pure-Rust calamine reader returning bounded typed cells without mutating files.",
        preconditions: &["Workspace-contained `.xlsx` file."],
        tags: &["excel", "xlsx", "inspect", "calamine", "cells"],
        operations: op_list("cemp_excel_inspect", ToolRiskClass::ReadOnly, &[
            ("excel.inspect.worksheets", "input_file", "List worksheet names and cell counts", &["excel", "sheets"]),
            ("excel.inspect.bounded_cells", "max_cells_per_sheet", "Extract bounded typed non-empty cells", &["excel", "cells"]),
            ("excel.inspect.preservation_strict", "input_file", "Inspect OOXML preservation readiness under strict mode", &["excel", "preservation"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_excel_read_table",
        profile: McpProfile::Excel,
        domain: "excel",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_excel_table_preview"),
        summary: "Read a CEMP-managed or external worksheet into a typed `EngineeringTable` with explicit unit columns and row provenance.",
        preconditions: &["External sheets without `__cemp_metadata` require `allow_external=true` or explicit header/id/unit options."],
        tags: &["excel", "xlsx", "table", "units", "external", "dask"],
        operations: op_list("cemp_excel_read_table", ToolRiskClass::ReadOnly, &[
            ("excel.read.cemp_managed_table", "worksheet", "Read `__cemp_metadata` + `__cemp_row_id` CEMP table", &["excel", "table"]),
            ("excel.read.external_table", "allow_external=true", "Read unmanaged external engineering worksheet cleanly", &["excel", "external"]),
            ("excel.read.with_unit_overrides", "column_units", "Bind explicit EngineeringUnit overrides per column header", &["excel", "units"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_excel_table_preview",
        profile: McpProfile::Excel,
        domain: "excel",
        always_loaded: false,
        risk_class: ToolRiskClass::PreviewCompute,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_excel_table_apply"),
        summary: "Validate a canonical `EngineeringTable` XLSX create/update, compute row diffs, and issue a single-use HMAC preview token.",
        preconditions: &["Strict mode refuses unmanaged sheets, formulas, or drawings; use `cemp_excel_patch_preview` for styled multi-sheet workbooks."],
        tags: &["excel", "xlsx", "table", "preview", "diff"],
        operations: op_list("cemp_excel_table_preview", ToolRiskClass::PreviewCompute, &[
            ("excel.table.preview.create", "output_file", "Preview creating a new CEMP-managed XLSX workbook", &["excel", "create"]),
            ("excel.table.preview.update", "worksheet", "Preview updating an existing CEMP-managed worksheet", &["excel", "update"]),
            ("excel.table.preview.diff_rows", "table", "Compute added, modified, unchanged, and deleted row counts", &["excel", "diff"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_excel_table_apply",
        profile: McpProfile::Excel,
        domain: "excel",
        always_loaded: false,
        risk_class: ToolRiskClass::ApprovedMutation,
        permission_scope: None,
        requires_approval: true,
        requires_preview_token: true,
        registers_manifest_artifact: true,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_excel_table_preview"),
        summary: "Apply a validated `EngineeringTable` update to XLSX under advisory lock, atomic replacement, readback check, and manifest registration.",
        preconditions: &["Requires `approved=true`, valid HMAC `preview_token`, and strict preservation check pass."],
        tags: &["excel", "xlsx", "table", "apply", "manifest"],
        operations: op_list("cemp_excel_table_apply", ToolRiskClass::ApprovedMutation, &[
            ("excel.table.apply.create", "approved=true", "Create new CEMP-managed XLSX workbook atomically", &["excel", "create"]),
            ("excel.table.apply.update", "approved=true", "Update CEMP-managed XLSX workbook with backup and rollback", &["excel", "update"]),
            ("excel.table.apply.manifest_register", "manifest.json", "Register `ScheduleXlsx` SHA-256 entry in `manifest.json`", &["excel", "manifest"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_excel_inspect_formulas",
        profile: McpProfile::Excel,
        domain: "excel",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_excel_patch_preview"),
        summary: "Inspect styled multi-sheet XLSX workbooks (formulas, cached values, merged cells, styles, embedded PNG drawings/charts) via Rust + openpyxl.",
        preconditions: &["Requires Python runtime with `openpyxl` installed; `.xlsm` workbooks are forbidden."],
        tags: &["excel", "xlsx", "openpyxl", "formulas", "drawings", "charts", "styles", "dask"],
        operations: op_list("cemp_excel_inspect_formulas", ToolRiskClass::ReadOnly, &[
            ("excel.formulas.inspect_expressions", "include_cells=true", "Read formula expressions (`data_only=False`)", &["openpyxl", "formulas"]),
            ("excel.formulas.inspect_cached_values", "include_cells=true", "Read cached formula evaluation values (`data_only=True`)", &["openpyxl", "cached"]),
            ("excel.formulas.inspect_merged_ranges", "sheets", "Inspect merged cell coordinates and sheet dimensions", &["openpyxl", "merged"]),
            ("excel.formulas.inspect_drawings_and_charts", "input_file", "Inventory `xl/drawings/*`, embedded PNG media, and charts", &["openpyxl", "drawings", "dask"]),
            ("excel.formulas.assess_nondestructive_preservation", "input_file", "Assess OOXML `NonDestructivePatch` ZIP safety invariants", &["preservation"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_excel_patch_preview",
        profile: McpProfile::Excel,
        domain: "excel",
        always_loaded: false,
        risk_class: ToolRiskClass::PreviewCompute,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_excel_patch_apply"),
        summary: "Preview non-destructive cell/table patches on styled multi-sheet XLSX workbooks (preserving drawings, charts, styles, and formulas) via openpyxl.",
        preconditions: &["Fails closed on formula overwrites unless `allow_overwrite_formula=true`; `.xlsm` forbidden."],
        tags: &["excel", "xlsx", "openpyxl", "patch", "preview", "drawings", "dask"],
        operations: op_list("cemp_excel_patch_preview", ToolRiskClass::PreviewCompute, &[
            ("excel.patch.preview.cell_patch", "cell_patches", "Validate targeted A1 cell value/number_format patches", &["openpyxl", "cell"]),
            ("excel.patch.preview.table_patch", "table_patches", "Validate multi-row tabular range patches from `start_cell`", &["openpyxl", "table"]),
            ("excel.patch.preview.formula_overwrite_guard", "allow_overwrite_formula", "Detect and guard existing formula cells before apply", &["openpyxl", "formulas"]),
            ("excel.patch.preview.preservation_diff", "input_file/output_file", "Verify sheet/drawing/media counts under `NonDestructivePatch`", &["preservation", "dask"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_excel_patch_apply",
        profile: McpProfile::Excel,
        domain: "excel",
        always_loaded: false,
        risk_class: ToolRiskClass::ApprovedMutation,
        permission_scope: None,
        requires_approval: true,
        requires_preview_token: true,
        registers_manifest_artifact: true,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_excel_patch_preview"),
        summary: "Apply approved non-destructive openpyxl cell/table patches preserving all untouched sheets, 20+ drawings, charts, styles, and formulas.",
        preconditions: &["Requires `approved=true` and HMAC `preview_token` from `cemp_excel_patch_preview`."],
        tags: &["excel", "xlsx", "openpyxl", "patch", "apply", "drawings", "manifest", "dask"],
        operations: op_list("cemp_excel_patch_apply", ToolRiskClass::ApprovedMutation, &[
            ("excel.patch.apply.cell_patch", "cell_patches", "Apply A1 cell updates via sandboxed openpyxl worker", &["openpyxl", "cell"]),
            ("excel.patch.apply.table_patch", "table_patches", "Apply structured row/header range updates via openpyxl", &["openpyxl", "table"]),
            ("excel.patch.apply.preserve_drawings", "approved=true", "Verify untouched sheets, drawings, and media count post-patch", &["openpyxl", "drawings", "dask"]),
            ("excel.patch.apply.manifest_register", "manifest.json", "Register updated `ScheduleXlsx` artifact in `manifest.json`", &["excel", "manifest"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_excel_com_recalculate_export",
        profile: McpProfile::Excel,
        domain: "excel",
        always_loaded: false,
        risk_class: ToolRiskClass::ManifestExport,
        permission_scope: Some(PermissionScope::DeliverableExport),
        requires_approval: true,
        requires_preview_token: false,
        registers_manifest_artifact: true,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_excel_patch_apply"),
        summary: "Run isolated Excel COM CalculateFullRebuild and optional PDF export with macros disabled. Requires approved=true, no approval_reference.",
        preconditions: &["Windows host with Microsoft Excel (`EXCEL.EXE`) installed and `approved=true`."],
        tags: &["excel", "com", "recalculate", "formulas", "pdf", "export", "manifest"],
        operations: op_list("cemp_excel_com_recalculate_export", ToolRiskClass::ManifestExport, &[
            ("excel.com.calculate_full_rebuild", "approved=true", "Execute headless `Application.CalculateFullRebuild()` with macros disabled", &["com", "formulas"]),
            ("excel.com.export_xlsx", "output_xlsx_file", "Save recalculated workbook and register `ScheduleXlsx` in manifest", &["com", "xlsx"]),
            ("excel.com.export_pdf", "output_pdf_file", "Export recalculated workbook to verified PDF and register `ReportPdf`", &["com", "pdf"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_excel_workbook_preview",
        profile: McpProfile::Excel,
        domain: "excel",
        always_loaded: false,
        risk_class: ToolRiskClass::PreviewCompute,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_excel_workbook_apply"),
        summary: "Preview workbook authoring (sheet create/copy, Excel tables, named ranges, formats/print setup, local charts) with protection/.xlsb/macro guards and HMAC preview_token.",
        preconditions: &["Refuses .xlsb, encrypted, macro-enabled, protected, and external-link workbooks."],
        tags: &["excel", "workbook", "sheet", "table", "named range", "chart", "print", "format", "preview"],
        operations: op_list("cemp_excel_workbook_preview", ToolRiskClass::PreviewCompute, &[
            ("excel.workbook.author_preview", "operations", "Validate sheet/table/named-range/format/chart operations and issue HMAC preview_token", &["author", "preview"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_excel_workbook_apply",
        profile: McpProfile::Excel,
        domain: "excel",
        always_loaded: false,
        risk_class: ToolRiskClass::ApprovedMutation,
        permission_scope: Some(PermissionScope::MutationApply),
        requires_approval: true,
        requires_preview_token: true,
        registers_manifest_artifact: true,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_excel_workbook_preview"),
        summary: "Apply approved Excel workbook authoring (sheets, tables, named ranges, formats, print setup, local charts) with openpyxl readback and manifest registration.",
        preconditions: &["Requires `approved=true`, `approval_reference`, and valid `preview_token`."],
        tags: &["excel", "workbook", "sheet", "table", "named range", "chart", "print", "format", "apply"],
        operations: op_list("cemp_excel_workbook_apply", ToolRiskClass::ApprovedMutation, &[
            ("excel.workbook.author_apply", "operations", "Execute bounded workbook authoring via openpyxl with readback and manifest registration", &["author", "apply"]),
        ]),
    }));

    // -------------------------------------------------------------------------
    // Profile: Rfem (15 tools: 14 RFEM + cemp_structural_verify)
    // -------------------------------------------------------------------------
    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_rfem_health",
        profile: McpProfile::Rfem,
        domain: "rfem",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::ContractVerified,
        paired_tool: Some("cemp_rfem_application_info"),
        summary: "Inspect local Dlubal RFEM 6.16 installation, RFEM6.exe process state, loopback gRPC port 9000 reachability, and API key status.",
        preconditions: &["Endpoint strictly restricted to local loopback (`127.0.0.1`, `::1`, `localhost`)."],
        tags: &["rfem", "health", "grpc", "diagnostics"],
        operations: op_list("cemp_rfem_health", ToolRiskClass::ReadOnly, &[
            ("rfem.health.install_check", "host/port", "Locate RFEM6.exe and bundled Dlubal Python interpreter", &["rfem", "install"]),
            ("rfem.health.process_and_grpc_check", "host/port", "Check running RFEM6.exe process and gRPC socket reachability", &["rfem", "grpc"]),
            ("rfem.health.compatibility_and_capabilities", "host/port", "Evaluate dlubal.api version policy and feature capabilities", &["rfem", "compatibility"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_rfem_application_info",
        profile: McpProfile::Rfem,
        domain: "rfem",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::ApiSuccess,
        paired_tool: Some("cemp_rfem_health"),
        summary: "Query live RFEM 6 application version, build, UI language, and licensed add-on options at zero Core quota cost.",
        preconditions: &["Requires running `RFEM6.exe` with gRPC API enabled and valid `DLUBAL_API_KEY`."],
        tags: &["rfem", "application_info", "license", "addons", "quota"],
        operations: op_list("cemp_rfem_application_info", ToolRiskClass::ReadOnly, &[
            ("rfem.application_info.metadata", "get_application_info", "Read RFEM version, build number, and server/language metadata", &["rfem", "version"]),
            ("rfem.application_info.licensed_options", "options", "Inspect active Dlubal add-on licenses (Modal, Time-History, Stability, etc.)", &["rfem", "addons"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_rfem_inspect_model",
        profile: McpProfile::Rfem,
        domain: "rfem",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::ContractVerified,
        paired_tool: Some("cemp_rfem_model_preview"),
        summary: "Inspect the active RFEM 6 finite-element model across all 23 1D/2D/orthotropic/dynamic/stability/spectral entity categories in SI units.",
        preconditions: &["Requires active RFEM 6 gRPC connection with open model."],
        tags: &["rfem", "inspect", "model", "1d", "2d", "surfaces", "orthotropic", "modal", "time_history", "dask"],
        operations: op_list("cemp_rfem_inspect_model", ToolRiskClass::ReadOnly, &[
            ("rfem.inspect.nodes", "nodes", "Inspect 3D structural node coordinates", &["nodes"]),
            ("rfem.inspect.lines", "lines", "Inspect structural lines and boundary polylines", &["lines"]),
            ("rfem.inspect.members", "members", "Inspect 1D frame/truss members and section assignments", &["members"]),
            ("rfem.inspect.materials", "materials", "Inspect isotropic materials in SI units", &["materials"]),
            ("rfem.inspect.cross_sections", "cross_sections", "Inspect member cross-section profiles and properties", &["sections"]),
            ("rfem.inspect.nodal_supports", "nodal_supports", "Inspect nodal translational/rotational supports and springs", &["supports"]),
            ("rfem.inspect.member_hinges", "member_hinges", "Inspect member end releases and spring stiffnesses", &["hinges"]),
            ("rfem.inspect.load_cases", "load_cases", "Inspect static load cases and action categories", &["loads"]),
            ("rfem.inspect.load_combinations", "load_combinations", "Inspect factored load combinations", &["combinations"]),
            ("rfem.inspect.static_analysis_settings", "static_analysis_settings", "Inspect linear/2nd-order static solver settings", &["static"]),
            ("rfem.inspect.design_situations", "design_situations", "Inspect ULS/SLS/seismic design situations", &["design_situations"]),
            ("rfem.inspect.nodal_loads", "nodal_loads", "Inspect nodal forces and moments", &["nodal_loads"]),
            ("rfem.inspect.member_loads", "member_loads", "Inspect uniform/trapezoidal member loads", &["member_loads"]),
            ("rfem.inspect.orthotropic_materials", "orthotropic_materials", "Inspect 2D orthotropic balsa/timber/plate material matrices", &["orthotropic", "dask"]),
            ("rfem.inspect.surface_thicknesses", "surface_thicknesses", "Inspect surface thickness definitions", &["thickness", "surfaces"]),
            ("rfem.inspect.surfaces_and_openings", "surfaces/openings", "Inspect 2D structural surfaces, stiffness types, and openings", &["surfaces", "openings", "dask"]),
            ("rfem.inspect.line_supports", "line_supports", "Inspect continuous line boundary supports", &["line_supports"]),
            ("rfem.inspect.semi_rigid_joints", "semi_rigid_joints", "Inspect nonlinear/semi-rigid connection definitions", &["joints", "dask"]),
            ("rfem.inspect.nodal_masses_and_conversions", "nodal_masses/load_to_mass", "Inspect lumped nodal masses and load-to-mass conversions", &["mass", "dynamic"]),
            ("rfem.inspect.damping_and_modal_settings", "damping/modal_analysis_settings", "Inspect Rayleigh/modal damping and modal eigenvalue settings", &["modal", "damping"]),
            ("rfem.inspect.accelerograms_and_time_history", "accelerograms/time_history", "Inspect KYH seismic accelerograms and time-history cases", &["accelerogram", "time_history", "dask"]),
            ("rfem.inspect.surface_line_temperature_loads", "surface_loads/line_loads/temperature_loads", "Inspect area, line, and thermal loads", &["surface_loads", "line_loads", "temperature"]),
            ("rfem.inspect.stability_and_response_spectra", "stability_settings/response_spectra", "Inspect buckling stability settings and response spectra", &["stability", "buckling", "spectrum"]),
        ]),
    }));

    let rfem_model_ops = |tool: &str, risk: ToolRiskClass, mode: &str| {
        op_list(
            tool,
            risk,
            &[
                (&format!("rfem.model.{mode}.1d_frame"), "model.base", "1D nodes, lines, members, isotropic materials, sections, supports, hinges, static loads", &["1d", "frame"]),
                (&format!("rfem.model.{mode}.2d_surfaces_orthotropic"), "model.surfaces/orthotropic_materials", "2D surfaces, openings, thicknesses, and orthotropic timber/panel properties", &["2d", "surfaces", "orthotropic", "dask"]),
                (&format!("rfem.model.{mode}.semi_rigid_joints_line_supports"), "model.semi_rigid_joints/line_supports", "Semi-rigid joints and continuous line supports", &["joints", "line_supports"]),
                (&format!("rfem.model.{mode}.surface_line_temperature_loads"), "model.surface_loads/line_loads/temperature_loads", "Area surface loads, line loads, and temperature loads", &["surface_loads", "line_loads", "temperature"]),
                (&format!("rfem.model.{mode}.modal_analysis"), "model.modal_analysis_settings/nodal_masses", "Nodal masses, load-to-mass conversion, and modal eigenvalue settings", &["modal", "mass", "dask"]),
                (&format!("rfem.model.{mode}.time_history_accelerograms"), "model.accelerograms/time_history_cases", "Seismic KYH accelerograms, damping, and time-history analysis cases", &["time_history", "accelerogram", "dask"]),
                (&format!("rfem.model.{mode}.stability_pdelta_buckling"), "model.stability_analysis_settings", "Second-order P-Delta and linear buckling stability configurations", &["stability", "pdelta", "buckling"]),
                (&format!("rfem.model.{mode}.response_spectrum"), "model.response_spectra/spectral_analysis_settings", "Response spectrum curves and modal directional combination settings", &["spectrum", "seismic"]),
                (&format!("rfem.model.{mode}.file_ref_large_model"), "model_file", "Load multi-MB `ExtendedStructuralModel` JSON via H2 v1.1 file-ref transport", &["file_ref", "large_model", "dask"]),
            ],
        )
    };

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_rfem_model_preview",
        profile: McpProfile::Rfem,
        domain: "rfem",
        always_loaded: false,
        risk_class: ToolRiskClass::PreviewCompute,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::ContractVerified,
        paired_tool: Some("cemp_rfem_model_apply"),
        summary: "Validate 1D/2D/orthotropic/dynamic `ExtendedStructuralModel` (inline or multi-MB `model_file`), estimate RFEM quota, and issue HMAC token.",
        preconditions: &["Provide either inline `model` or workspace-relative `model_file`, not both."],
        tags: &["rfem", "model", "preview", "extended", "orthotropic", "surfaces", "modal", "time_history", "dask"],
        operations: rfem_model_ops("cemp_rfem_model_preview", ToolRiskClass::PreviewCompute, "preview"),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_rfem_model_apply",
        profile: McpProfile::Rfem,
        domain: "rfem",
        always_loaded: false,
        risk_class: ToolRiskClass::ApprovedMutation,
        permission_scope: None,
        requires_approval: true,
        requires_preview_token: true,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_rfem_model_preview"),
        summary: "Create and populate an isolated RFEM 6 model (`ExtendedStructuralModel`) over v1.1 file-ref IPC with closed-loop readback verification.",
        preconditions: &["Requires `approved=true`, single-use `approval_token`, and running `RFEM6.exe`."],
        tags: &["rfem", "model", "apply", "extended", "orthotropic", "surfaces", "modal", "time_history", "dask"],
        operations: rfem_model_ops("cemp_rfem_model_apply", ToolRiskClass::ApprovedMutation, "apply"),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_rfem_analysis_preview",
        profile: McpProfile::Rfem,
        domain: "rfem",
        always_loaded: false,
        risk_class: ToolRiskClass::PreviewCompute,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::ContractVerified,
        paired_tool: Some("cemp_rfem_analysis_run"),
        summary: "Generate a non-mutating RFEM 6 solver execution plan, quota estimate, and plan-bound HMAC approval token.",
        preconditions: &["Pin `target_model_name` and optionally `expected_model_id` GUID."],
        tags: &["rfem", "analysis", "solver", "preview", "quota"],
        operations: op_list("cemp_rfem_analysis_preview", ToolRiskClass::PreviewCompute, &[
            ("rfem.analysis.preview.calculate_all", "calculate_all=true", "Preview solving all load cases and combinations", &["analysis", "all"]),
            ("rfem.analysis.preview.specific_loadings", "calculate_all=false,loading_ids", "Preview solving explicit load case/combination IDs", &["analysis", "selective"]),
            ("rfem.analysis.preview.quota_estimate", "estimated_core_requests", "Estimate Dlubal Core and Service request consumption", &["quota"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_rfem_analysis_run",
        profile: McpProfile::Rfem,
        domain: "rfem",
        always_loaded: false,
        risk_class: ToolRiskClass::ApprovedAnalysis,
        permission_scope: None,
        requires_approval: true,
        requires_preview_token: true,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_rfem_analysis_preview"),
        summary: "Execute RFEM 6 FE analysis with model GUID pinning, single-use HMAC token, `.cemp/rfem_analysis_ledger.json` guard, and solver FSM tracking.",
        preconditions: &["Requires `approved=true`, `approval_token`, and zero unresolved operations in analysis ledger."],
        tags: &["rfem", "analysis", "solver", "run", "static", "pdelta", "modal", "time_history", "stability", "dask"],
        operations: op_list("cemp_rfem_analysis_run", ToolRiskClass::ApprovedAnalysis, &[
            ("rfem.analysis.run.linear_static", "calculate_all/loading_ids", "Solve linear static load cases and combinations", &["static"]),
            ("rfem.analysis.run.second_order_pdelta", "calculate_all/loading_ids", "Solve geometric nonlinear second-order P-Delta cases", &["pdelta"]),
            ("rfem.analysis.run.modal_and_time_history", "calculate_all/loading_ids", "Solve modal eigenvalue and dynamic time-history cases", &["modal", "time_history", "dask"]),
            ("rfem.analysis.run.stability_buckling", "calculate_all/loading_ids", "Solve buckling/stability eigenvalue cases", &["stability", "buckling"]),
            ("rfem.analysis.run.response_spectrum", "calculate_all/loading_ids", "Solve seismic response spectrum cases", &["spectrum", "seismic"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_rfem_analysis_reconcile",
        profile: McpProfile::Rfem,
        domain: "rfem",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::ApiSuccess,
        paired_tool: Some("cemp_rfem_analysis_run"),
        summary: "Read-only RFEM solver state reconciliation checking model reachability and `has_results()` without retrying solver submission.",
        preconditions: &["Never retries calculation; optionally clears unresolved ledger entry when verified."],
        tags: &["rfem", "analysis", "reconcile", "timeout", "ledger"],
        operations: op_list("cemp_rfem_analysis_reconcile", ToolRiskClass::ReadOnly, &[
            ("rfem.analysis.reconcile.check_state", "target_model_name", "Query RFEM model presence and `has_results()` state safely", &["reconcile"]),
            ("rfem.analysis.reconcile.clear_unresolved_ledger", "clear_unresolved_if_verified=true", "Clear unresolved operation lock in `.cemp/rfem_analysis_ledger.json` once reconciled", &["ledger"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_rfem_results_preview",
        profile: McpProfile::Rfem,
        domain: "rfem",
        always_loaded: false,
        risk_class: ToolRiskClass::PreviewCompute,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::ContractVerified,
        paired_tool: Some("cemp_rfem_results_extract"),
        summary: "Read-only preview of static, 2D surface, and dynamic result extraction plans issuing a plan-bound HMAC approval token.",
        preconditions: &["Set `include_surface_results=true` and/or `include_dynamic=true` to cover 2D/dynamic tables."],
        tags: &["rfem", "results", "preview", "static", "surfaces", "dynamic", "modal", "units"],
        operations: op_list("cemp_rfem_results_preview", ToolRiskClass::PreviewCompute, &[
            ("rfem.results.preview.static_1d", "target_model_name", "Plan extraction of nodal displacements, reactions, and member internal forces", &["static"]),
            ("rfem.results.preview.surface_internal_forces", "include_surface_results=true", "Plan extraction of 2D surface plate forces `m_x`, `m_y`, `n_x`", &["surfaces"]),
            ("rfem.results.preview.dynamic_modal_time_history", "include_dynamic=true", "Plan extraction of modal frequencies, mode shapes, and time-history peaks", &["dynamic", "modal"]),
            ("rfem.results.preview.display_unit_conversion", "display_*_unit", "Validate EngineeringUnit display conversion targets for EngineeringTables", &["units"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_rfem_results_extract",
        profile: McpProfile::Rfem,
        domain: "rfem",
        always_loaded: false,
        risk_class: ToolRiskClass::ManifestExport,
        permission_scope: Some(PermissionScope::DeliverableExport),
        requires_approval: true,
        requires_preview_token: true,
        registers_manifest_artifact: true,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_rfem_results_preview"),
        summary: "Extract RFEM static 1D and optional 2D surface internal forces in SI units, persist verified JSON bundle, and register in manifest.",
        preconditions: &["Requires `approved=true` and single-use `approval_token` from `cemp_rfem_results_preview`."],
        tags: &["rfem", "results", "extract", "static", "surfaces", "tables", "manifest"],
        operations: op_list("cemp_rfem_results_extract", ToolRiskClass::ManifestExport, &[
            ("rfem.results.extract.nodal_displacements", "loading_filter", "Extract SI nodal translations and rotations", &["displacements"]),
            ("rfem.results.extract.support_reactions", "loading_filter", "Extract SI nodal support reaction forces and moments", &["reactions"]),
            ("rfem.results.extract.member_internal_forces", "loading_filter", "Extract SI member axial/shear/moment/torsion forces", &["member_forces"]),
            ("rfem.results.extract.surface_internal_forces", "include_surface_results=true", "Extract SI surface plate moments/membrane forces (`m_x`, `m_y`, `n_x`)", &["surface_forces"]),
            ("rfem.results.extract.engineering_tables", "display_*_unit", "Build unit-tagged `EngineeringTable` views inside `StructuralResultBundle`", &["tables"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_rfem_dynamic_results_extract",
        profile: McpProfile::Rfem,
        domain: "rfem",
        always_loaded: false,
        risk_class: ToolRiskClass::ManifestExport,
        permission_scope: Some(PermissionScope::DeliverableExport),
        requires_approval: true,
        requires_preview_token: true,
        registers_manifest_artifact: true,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_rfem_results_preview"),
        summary: "Extract normalized RFEM 6 Modal (frequencies, mode shapes, effective modal mass) and Time-History peaks into `StructuralDynamicResultBundle`.",
        preconditions: &["Requires `approved=true` and `approval_token` from `cemp_rfem_results_preview`."],
        tags: &["rfem", "results", "dynamic", "modal", "time_history", "kyh", "manifest", "dask"],
        operations: op_list("cemp_rfem_dynamic_results_extract", ToolRiskClass::ManifestExport, &[
            ("rfem.dynamic_results.extract.modal_frequencies_mass", "modal_setting_id", "Extract natural frequencies, periods, and effective modal mass ratios", &["modal"]),
            ("rfem.dynamic_results.extract.modal_mode_shapes", "modal_setting_id", "Extract per-node eigenvector mode shapes (`ux`, `uy`, `uz`, rotations)", &["mode_shapes"]),
            ("rfem.dynamic_results.extract.time_history_nodal_peaks", "time_history_case_ids", "Extract peak nodal displacements and accelerations for KYH/TH cases", &["time_history", "dask"]),
        ]),
    }));

    let rfem_export_ops =
        |tool: &str, risk: ToolRiskClass, mode: &str| -> Vec<OperationDescriptor> {
            RFEM_EXPORT_FORMATS
                .iter()
                .map(|(fmt, selector, desc)| {
                    op(
                        tool,
                        &format!("rfem.export.{mode}.{fmt}"),
                        selector,
                        desc,
                        risk,
                        &["rfem", "export", fmt],
                    )
                })
                .collect()
        };

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_rfem_export_preview",
        profile: McpProfile::Rfem,
        domain: "rfem",
        always_loaded: false,
        risk_class: ToolRiskClass::PreviewCompute,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::ContractVerified,
        paired_tool: Some("cemp_rfem_export_apply"),
        summary: "Preview native RFEM 6 model/report export (`ifc`, `gltf`, `glb`, `csv`, `xlsx`, `printout_pdf/html/rtf`; fails closed on `dxf`).",
        preconditions: &["Output path must be workspace-contained; unsupported `dxf` format fails closed."],
        tags: &["rfem", "export", "preview", "ifc", "gltf", "xlsx", "pdf"],
        operations: rfem_export_ops("cemp_rfem_export_preview", ToolRiskClass::PreviewCompute, "preview"),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_rfem_export_apply",
        profile: McpProfile::Rfem,
        domain: "rfem",
        always_loaded: false,
        risk_class: ToolRiskClass::ManifestExport,
        permission_scope: Some(PermissionScope::DeliverableExport),
        requires_approval: true,
        requires_preview_token: true,
        registers_manifest_artifact: true,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_rfem_export_preview"),
        summary: "Execute approved RFEM 6 native export (`ifc`, `gltf`, `glb`, `csv`, `xlsx`, `printout_*`), verify SHA-256 on disk, and register in manifest.",
        preconditions: &["Requires `approved=true`, valid `approval_token`, and running `RFEM6.exe`."],
        tags: &["rfem", "export", "apply", "ifc", "gltf", "xlsx", "pdf", "manifest"],
        operations: rfem_export_ops("cemp_rfem_export_apply", ToolRiskClass::ManifestExport, "apply"),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_structural_verify",
        profile: McpProfile::Rfem,
        domain: "structural",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::EngineeringChecked,
        paired_tool: Some("cemp_rfem_analysis_provenance"),
        summary: "Vendor-neutral deterministic engineering verification (`CHK-01..CHK-16`), freshness diffing, and strict Level 7 `EngineeringChecked` gate.",
        preconditions: &["Mock/fake solvers and unmeasured `estimated` inputs cannot pass Level 7 `EngineeringChecked`."],
        tags: &["rfem", "structural", "verify", "chk", "level7", "engineering_checked", "orthotropic", "modal", "dask"],
        operations: op_list("cemp_structural_verify", ToolRiskClass::ReadOnly, &[
            ("CHK-01-MODEL-COMPLETENESS", "model/extended_model", "Verify non-empty structural topology and project metadata", &["chk01"]),
            ("CHK-02-CONNECTIVITY", "model", "Verify node-to-line-to-member connectivity and orphaned entities", &["chk02"]),
            ("CHK-03-MATERIAL-COMPLETENESS", "materials", "Verify isotropic material stiffness/density validity", &["chk03"]),
            ("CHK-04-CROSS-SECTION-COMPLETENESS", "cross_sections", "Verify cross-section definitions and geometric properties", &["chk04"]),
            ("CHK-05-SUPPORT-COMPLETENESS", "nodal_supports", "Verify global stability boundary support constraints", &["chk05"]),
            ("CHK-06-HINGE-AND-CONNECTION", "member_hinges", "Verify member hinge and release stiffness validity", &["chk06"]),
            ("CHK-07-LOADING-COMPLETENESS", "load_cases/load_combinations", "Verify load case and load combination consistency", &["chk07"]),
            ("CHK-08-ANALYSIS-CONFIG", "static_analysis_settings", "Verify solver analysis settings completeness", &["chk08"]),
            ("CHK-09-UNIT-CONSISTENCY", "context.unit_spec", "Verify SI unit consistency across model, project, and result tables", &["chk09"]),
            ("CHK-10-SOLVER-AND-RESULTS", "result_bundle", "Reconcile static solver execution with result bundle SHA-256 and equilibrium", &["chk10"]),
            ("CHK-11-INPUT-PROVENANCE", "context.input_provenance", "Enforce measured vs estimated provenance gate on material/joint inputs", &["chk11", "dask"]),
            ("CHK-12-UNSUPPORTED-ELEMENTS", "model", "Fail closed when unsupported modeling constructs exist without waivers", &["chk12"]),
            ("CHK-13-SURFACES-AND-ORTHOTROPY", "extended_model.surfaces", "Verify 2D surface topology, thicknesses, and orthotropic material matrices", &["chk13", "orthotropic", "dask"]),
            ("CHK-14-SEMI-RIGID-JOINTS-AND-LINE-SUPPORTS", "extended_model.semi_rigid_joints", "Verify semi-rigid joint stiffnesses and continuous line supports", &["chk14"]),
            ("CHK-15-DYNAMIC-MODEL-AND-RESULTS", "dynamic_result_bundle", "Verify modal mass participation, frequencies, and time-history results", &["chk15", "modal", "dask"]),
            ("CHK-16-ANALYSIS-PROVENANCE-INTEGRITY", "context.solver_evidence", "Verify immutable analysis provenance hashes and non-mock solver flag", &["chk16"]),
            ("structural.verify.freshness_diff", "previous_report", "Compare current model/results/manifest hashes against prior verification report", &["freshness"]),
            ("structural.verify.level7_gate", "context.review_record", "Evaluate strict promotion gate to `VerificationLevel::EngineeringChecked`", &["level7"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_rfem_analysis_provenance",
        profile: McpProfile::Rfem,
        domain: "rfem",
        always_loaded: false,
        risk_class: ToolRiskClass::ApprovedMutation,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: true,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_structural_verify"),
        summary: "Create, verify, attach to `manifest.json`, or detect stale immutable analysis provenance records (`cemp.analysis.provenance.v2`).",
        preconditions: &["Supports both `v2` vendor-neutral and legacy `v1` RFEM records."],
        tags: &["rfem", "provenance", "manifest", "sha256", "stale"],
        operations: op_list("cemp_rfem_analysis_provenance", ToolRiskClass::ApprovedMutation, &[
            ("rfem.provenance.create", "action=create", "Seal an immutable SHA-256 hashed analysis provenance record", &["provenance", "create"]),
            ("rfem.provenance.verify", "action=verify", "Verify record SHA-256, model hash, and result hash against manifest or file", &["provenance", "verify"]),
            ("rfem.provenance.attach_to_manifest", "action=attach_to_manifest", "Attach immutable analysis record atomically to `manifest.json`", &["provenance", "manifest"]),
            ("rfem.provenance.detect_stale", "action=detect_stale", "Audit manifest analysis records for revision staleness or hash drift", &["provenance", "stale"]),
        ]),
    }));

    // -------------------------------------------------------------------------
    // Profile: Sap2000 (21 tools)
    // -------------------------------------------------------------------------
    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_sap2000_health",
        profile: McpProfile::Sap2000,
        domain: "sap2000",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_sap2000_model_inspect"),
        summary: "Probe CSI SAP2000 Windows STA COM registration, OAPI version (GetOAPIVersionNumber), optional read-only attach, and .NET 10 worker health.",
        preconditions: &["Read-only health probe; set `allow_mock_host=true` only for offline contract tests."],
        tags: &["sap2000", "health", "com", "dotnet", "blocked"],
        operations: op_list("cemp_sap2000_health", ToolRiskClass::ReadOnly, &[
            ("sap2000.health.live_com_probe", "include_com_probe=true", "Probe `CSI.SAP2000.API.SapObject` ProgID and installation path", &["sap2000", "com"]),
            ("sap2000.health.mock_contract", "allow_mock_host=true", "Verify offline .NET 10 worker IPC v1.1 contract (`is_mock_data=true`)", &["sap2000", "mock"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_sap2000_reset",
        profile: McpProfile::Sap2000,
        domain: "sap2000",
        always_loaded: false,
        risk_class: ToolRiskClass::ApprovedMutation,
        permission_scope: Some(PermissionScope::Destructive),
        requires_approval: true,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_sap2000_health"),
        summary: "Shut down and clear the persistent cemp-sap2000-worker slot (e.g., after a Faulted timeout) as a destructive lifecycle operation while preserving unresolved ledger state.",
        preconditions: &[
            "Requires destructive worker lifecycle authorization.",
            "Propagates worker shutdown errors and preserves unresolved operation state requiring reconciliation.",
        ],
        tags: &["sap2000", "worker", "reset", "recovery", "lifecycle"],
        operations: vec![OperationDescriptor {
            operation_id: "sap2000.worker.reset".to_string(),
            tool_name: "cemp_sap2000_reset".to_string(),
            action_selector: "no params".to_string(),
            summary: "Shut down and clear the persistent SAP2000 worker slot".to_string(),
            permission_scope: PermissionScope::Destructive,
            risk_class: ToolRiskClass::ApprovedMutation,
            tags: vec!["sap2000".into(), "reset".into(), "lifecycle".into()],
        }],
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_sap2000_model_inspect",
        profile: McpProfile::Sap2000,
        domain: "sap2000",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_sap2000_analysis_preview"),
        summary: "Read-only inspect CSI SAP2000 `.sdb` model into validated SI `ExtendedStructuralModel`, `Sap2000NameMap`, `DatabaseTables` cross-check, and `UnsupportedEntityNotice` items via persistent STA .NET 10 worker.",
        preconditions: &["Explicit `unit_preset` is mandatory; live calls fail closed when SAP2000 is absent."],
        tags: &["sap2000", "inspect", "sdb", "units"],
        operations: op_list("cemp_sap2000_model_inspect", ToolRiskClass::ReadOnly, &[
            ("sap2000.model.inspect.metadata_and_units", "unit_preset", "Inspect model metadata under locked CSI OAPI unit preset", &["sap2000", "units"]),
            ("sap2000.model.inspect.load_patterns_and_combos", "model_file", "List load patterns, analysis cases, and response combinations", &["sap2000", "loads"]),
            ("sap2000.model.inspect.mock_contract", "allow_mock_host=true", "Run deterministic offline contract model inspection", &["sap2000", "mock"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_sap2000_analysis_preview",
        profile: McpProfile::Sap2000,
        domain: "sap2000",
        always_loaded: false,
        risk_class: ToolRiskClass::PreviewCompute,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_sap2000_analysis_run"),
        summary: "Read-only preview of CSI SAP2000 analysis load cases and solver options, issuing a single-use HMAC approval token for cemp_sap2000_analysis_run.",
        preconditions: &["Read-only preview; never executes RunAnalysis()."],
        tags: &["sap2000", "analysis", "preview", "token"],
        operations: op_list("cemp_sap2000_analysis_preview", ToolRiskClass::PreviewCompute, &[
            ("sap2000.analysis.preview.dry_run", "load_cases", "Validate selected SAP2000 load cases and issue HMAC approval token", &["sap2000", "preview"]),
            ("sap2000.analysis.preview.solver_options", "model_file", "Inspect GetSolverOption_3 and GetModelIsLocked before solve", &["sap2000", "solver"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_sap2000_analysis_run",
        profile: McpProfile::Sap2000,
        domain: "sap2000",
        always_loaded: false,
        risk_class: ToolRiskClass::ApprovedAnalysis,
        permission_scope: None,
        requires_approval: true,
        requires_preview_token: true,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_sap2000_analysis_reconcile"),
        summary: "Execute bounded CSI SAP2000 solver on an authorized scratch `.sdb` with HMAC token verification, GetCaseStatus==4 assertion, and non-idempotent ledger guard.",
        preconditions: &["Requires `approved=true` and single-use `approval_token` from `cemp_sap2000_analysis_preview`."],
        tags: &["sap2000", "analysis", "run", "solver", "hmac"],
        operations: op_list("cemp_sap2000_analysis_run", ToolRiskClass::ApprovedAnalysis, &[
            ("sap2000.analysis.run.solve_scratch", "approval_token", "Save scratch .sdb, run Analyze.RunAnalysis(), verify GetCaseStatus==4 and GetModelIsLocked()==true", &["sap2000", "solve"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_sap2000_analysis_reconcile",
        profile: McpProfile::Sap2000,
        domain: "sap2000",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_sap2000_analysis_run"),
        summary: "Read-only reconcile CSI SAP2000 model lock and GetCaseStatus after an interrupted or timed-out solver run, clearing ReconciliationRequiredBeforeRetry.",
        preconditions: &["Read-only reconciliation; never runs solver."],
        tags: &["sap2000", "analysis", "reconcile"],
        operations: op_list("cemp_sap2000_analysis_reconcile", ToolRiskClass::ReadOnly, &[
            ("sap2000.analysis.reconcile.case_status", "model_file", "Inspect GetModelIsLocked and GetCaseStatus and clear unresolved ledger state", &["sap2000", "reconcile"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_sap2000_results_preview",
        profile: McpProfile::Sap2000,
        domain: "sap2000",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_sap2000_results_extract"),
        summary: "Preview finished SAP2000 cases, combos, lock state and SDB digest. Eligible locked previews include individual case read batches.",
        preconditions: &["Read-only preview; never extracts or mutates model."],
        tags: &["sap2000", "results", "preview"],
        operations: op_list("cemp_sap2000_results_preview", ToolRiskClass::ReadOnly, &[
            ("sap2000.results.preview.available_cases", "model_file", "Inspect GetModelIsLocked and finished cases/combos before extraction", &["sap2000", "preview"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_sap2000_results_extract",
        profile: McpProfile::Sap2000,
        domain: "sap2000",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_sap2000_analysis_provenance"),
        summary: "Extract typed CSI SAP2000 results into SI bundles or UI-ready compact 5-section summaries (`detail_level: summary|envelope|full`) with atomic raw disk streaming for large models.",
        preconditions: &["Refuses unlocked or stale .sdb models; never claims `EngineeringChecked` on mock data (`is_mock_data=true`)."],
        tags: &["sap2000", "results", "extract", "displacements", "forces", "modal"],
        operations: op_list("cemp_sap2000_results_extract", ToolRiskClass::ReadOnly, &[
            ("sap2000.results.extract.joint_displacements", "load_combos", "Extract SI joint displacements by load case/combo", &["sap2000", "displacements"]),
            ("sap2000.results.extract.frame_internal_forces", "load_combos", "Extract SI frame axial/shear/moment internal forces", &["sap2000", "forces"]),
            ("sap2000.results.extract.unit_locked_si", "unit_preset", "Normalize SAP2000 outputs across all 16 CSI eUnits presets", &["sap2000", "units"]),
            ("sap2000.results.extract.modal_dynamic", "include_mode_shapes", "Extract modal periods, participating mass ratios, and mode shapes", &["sap2000", "modal"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_sap2000_analysis_provenance",
        profile: McpProfile::Sap2000,
        domain: "sap2000",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: true,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_sap2000_results_extract"),
        summary: "Seal a verified CSI SAP2000 result bundle into an immutable cemp.analysis.provenance.v2 record in manifest.json.",
        preconditions: &["Requires existing result bundle artifact on disk with matching SHA-256."],
        tags: &["sap2000", "provenance", "manifest", "sha256"],
        operations: op_list("cemp_sap2000_analysis_provenance", ToolRiskClass::ReadOnly, &[
            ("sap2000.analysis.provenance.seal_v2", "analysis_id", "Compute record_sha256 and register AnalysisProvenanceRecord v2 in manifest.json", &["sap2000", "provenance"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_sap2000_model_preview",
        profile: McpProfile::Sap2000,
        domain: "sap2000",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_sap2000_model_apply"),
        summary: "Read-only preview and deterministic plan-hash computation for building an isolated CSI SAP2000 .sdb from ExtendedStructuralModel, issuing a single-use HMAC approval token.",
        preconditions: &["Read-only preview; enforces .sdb containment and merge_tol_m <= 1e-4 m; never mutates model."],
        tags: &["sap2000", "model", "preview", "build", "hmac"],
        operations: op_list("cemp_sap2000_model_preview", ToolRiskClass::ReadOnly, &[
            ("sap2000.model.preview.plan_build", "model_file", "Validate ExtendedStructuralModel, map Sap2000ModelBuildSpec, and issue HMAC approval token", &["sap2000", "preview"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_sap2000_model_apply",
        profile: McpProfile::Sap2000,
        domain: "sap2000",
        always_loaded: false,
        risk_class: ToolRiskClass::ApprovedMutation,
        permission_scope: None,
        requires_approval: true,
        requires_preview_token: true,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_sap2000_model_preview"),
        summary: "Controlled creation or overwrite of an isolated CSI SAP2000 .sdb with single-use HMAC token consumption, backup/rollback, and closed-loop readback verification.",
        preconditions: &["Requires `approved=true` and non-replayed `approval_token` from `cemp_sap2000_model_preview`."],
        tags: &["sap2000", "model", "apply", "mutation", "readback"],
        operations: op_list("cemp_sap2000_model_apply", ToolRiskClass::ApprovedMutation, &[
            ("sap2000.model.apply.build_and_verify", "approval_token", "Backup existing .sdb, populate via STA OAPI in SI N_m_C, and readback-verify geometry within 1e-6 m", &["sap2000", "build"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_sap2000_capability_matrix",
        profile: McpProfile::Sap2000,
        domain: "sap2000",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_sap2000_session_policy"),
        summary: "Inspect SAP-H0/H10/H11 capability matrix, bilingual Turkish/English OAPI signature discovery, specialist entitlement routes, scale budgets, and destructive deletion guard.",
        preconditions: &["Read-only discovery; registry flags alone never inflate live host evidence."],
        tags: &["sap2000", "capability", "discovery", "bilingual", "fixtures", "specialist"],
        operations: op_list("cemp_sap2000_capability_matrix", ToolRiskClass::ReadOnly, &[
            ("sap2000.hardening.capability_matrix", "query", "Query pinned SAP2000 capability matrix, bilingual discovery, and specialist boundaries", &["sap2000", "discovery"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_sap2000_session_policy",
        profile: McpProfile::Sap2000,
        domain: "sap2000",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_sap2000_health"),
        summary: "Enforce SAP-H1 instance disambiguation, AttachedReadOnly vs OwnedIsolated ownership rules, transient state restoration verification, and solve reconciliation gate.",
        preconditions: &["Blocks mutations/solves on AttachedReadOnly sessions and retries until reconciled."],
        tags: &["sap2000", "session", "ownership", "isolation", "reconciliation"],
        operations: op_list("cemp_sap2000_session_policy", ToolRiskClass::ReadOnly, &[
            ("sap2000.hardening.session_policy", "sessions", "Disambiguate instances, verify transient state restoration, and check retry reconciliation gate", &["sap2000", "session"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_sap2000_revision_diff",
        profile: McpProfile::Sap2000,
        domain: "sap2000",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_sap2000_edit_preview"),
        summary: "Validate SAP-H2 retained-clone file records, compute semantic snapshot diffs with result invalidation, assess SDB/S2K/CSV/DXF/IFC boundaries, and verify staged publication.",
        preconditions: &["Rejects unknown file versions, missing dependencies, and stale input hashes."],
        tags: &["sap2000", "revision", "snapshot", "diff", "interchange", "staging"],
        operations: op_list("cemp_sap2000_revision_diff", ToolRiskClass::ReadOnly, &[
            ("sap2000.hardening.revision_diff", "before_snapshot", "Compute semantic snapshot diff, result invalidation, and staged publication state", &["sap2000", "revision"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_sap2000_table_query",
        profile: McpProfile::Sap2000,
        domain: "sap2000",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_sap2000_edit_preview"),
        summary: "Discover SAP-H3 native table schemas, execute bounded paged queries with CSV SHA-256 offload, and run key-matched unit-aware Joint Coordinates cross-checks.",
        preconditions: &["Distinguishes Ok, EmptyQuery, MissingResults, UnsupportedTable, and Unauthorized."],
        tags: &["sap2000", "tables", "paging", "csv", "crosscheck"],
        operations: op_list("cemp_sap2000_table_query", ToolRiskClass::ReadOnly, &[
            ("sap2000.hardening.table_query", "table_key", "Discover native table catalog, page rows with revision cursor, and cross-check joint coordinates", &["sap2000", "tables"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_sap2000_edit_preview",
        profile: McpProfile::Sap2000,
        domain: "sap2000",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_sap2000_edit_apply"),
        summary: "Read-only SAP-H4 preservation-first edit preview computing before/after diffs, dependency impact, invalidated results, preserved unmanaged entries, and single-use HMAC approval token.",
        preconditions: &["Rejects non-allowlisted editable tables, missing objects, and in-place source overwrites."],
        tags: &["sap2000", "edit", "preview", "preserving", "hmac"],
        operations: op_list("cemp_sap2000_edit_preview", ToolRiskClass::ReadOnly, &[
            ("sap2000.hardening.edit_preview", "plan", "Preview preservation-first object and allowlisted table edits without NewBlank", &["sap2000", "edit"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_sap2000_edit_apply",
        profile: McpProfile::Sap2000,
        domain: "sap2000",
        always_loaded: false,
        risk_class: ToolRiskClass::ApprovedMutation,
        permission_scope: None,
        requires_approval: true,
        requires_preview_token: true,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_sap2000_edit_preview"),
        summary: "Apply SAP-H4 preservation-first edits in an isolated clone under HMAC approval binding, non-replayed nonce consumption, native import-log gating, and untouched-attribute verification.",
        preconditions: &["Requires `approved=true` and single-use `approval_token` from `cemp_sap2000_edit_preview`."],
        tags: &["sap2000", "edit", "apply", "preserving", "import_log"],
        operations: op_list("cemp_sap2000_edit_apply", ToolRiskClass::ApprovedMutation, &[
            ("sap2000.hardening.edit_apply", "approval_token", "Apply approved preserving edits in clone and verify untouched unmanaged attributes", &["sap2000", "edit"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_sap2000_mesh_and_loads",
        profile: McpProfile::Sap2000,
        domain: "sap2000",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_sap2000_case_and_convergence"),
        summary: "Compute SAP-H5 frame/area load static resultants, audit mesh & topology for duplicates/near-misses/disconnected DOFs, and generate 3-level Coarse/Medium/Fine mesh plans.",
        preconditions: &["Never mutates topology implicitly; emits reviewable findings and observation maps."],
        tags: &["sap2000", "loads", "resultants", "mesh", "topology", "dask"],
        operations: op_list("cemp_sap2000_mesh_and_loads", ToolRiskClass::ReadOnly, &[
            ("sap2000.hardening.mesh_and_loads", "build_spec", "Verify load resultants, audit topology, and build 3-level shell mesh refinement plan", &["sap2000", "mesh"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_sap2000_case_and_convergence",
        profile: McpProfile::Sap2000,
        domain: "sap2000",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_sap2000_native_design"),
        summary: "Resolve SAP-H6 case DAGs and license tier entitlements, classify solver outcomes, evaluate SAP-H7 3-level mesh convergence, and emit row-linked SVG/JSON visual review artifacts.",
        preconditions: &["Flags incomplete/singular convergence quantities as Inconclusive and checks row lineage."],
        tags: &["sap2000", "cases", "convergence", "visual", "svg", "results"],
        operations: op_list("cemp_sap2000_case_and_convergence", ToolRiskClass::ReadOnly, &[
            ("sap2000.hardening.case_and_convergence", "cases", "Order case DAG, evaluate 3-level mesh convergence, and render row-linked visual review artifacts", &["sap2000", "convergence"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_sap2000_native_design",
        profile: McpProfile::Sap2000,
        domain: "sap2000",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_sap2000_parametric_compare"),
        summary: "Discover SAP-H8 native steel/concrete design codes, enforce analysis-vs-design section freshness gate, and inspect CSI steel/concrete design benchmark summaries.",
        preconditions: &["Blocks stale design checks on mismatched sections and requires independent engineering review."],
        tags: &["sap2000", "design", "steel", "concrete", "aisc", "aci"],
        operations: op_list("cemp_sap2000_native_design", ToolRiskClass::ReadOnly, &[
            ("sap2000.hardening.native_design", "execution_request", "Verify design code entitlement, section freshness gate, and governing member ratios", &["sap2000", "design"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_sap2000_parametric_compare",
        profile: McpProfile::Sap2000,
        domain: "sap2000",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_sap2000_capability_matrix"),
        summary: "Run SAP-H9 M11 two-revision lineage reconciliation, cross-solver alignment checks, DASK/general recipe quality gates, and bounded read-only-baseline parametric comparisons.",
        preconditions: &["Verifies baseline hash remains unchanged and leaves failed/incomplete variants unranked."],
        tags: &["sap2000", "parametric", "m11", "lineage", "sensitivity", "dask"],
        operations: op_list("cemp_sap2000_parametric_compare", ToolRiskClass::ReadOnly, &[
            ("sap2000.hardening.parametric_compare", "parametric_study", "Reconcile M11 revisions and compare bounded SAP2000 parametric variants", &["sap2000", "parametric"]),
        ]),
    }));

    // -------------------------------------------------------------------------
    // Profile: Schedule (7 tools)
    // -------------------------------------------------------------------------
    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_schedule_build",
        profile: McpProfile::Schedule,
        domain: "schedule",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_schedule_validate"),
        summary: "Deterministic integer-second CPM scheduling, exact decimal resource/budget calculation, and time-phased cash-flow S-curve computation.",
        preconditions: &["Provide either inline `schedule_model` or `schedule_model_file`, not both."],
        tags: &[
            "schedule",
            "cpm",
            "cost",
            "fx",
            "cashflow",
            "scurve",
            "s-curve",
            "reporting",
            "schedule health",
            "is programi",
            "nakit akisi",
            "raporlama",
            "program sagligi",
        ],
        operations: op_list("cemp_schedule_build", ToolRiskClass::ReadOnly, &[
            ("schedule.build.strict_validate", "strict_validation=true", "Run strict canonical schedule topology and calendar checks", &["schedule", "validate"]),
            ("schedule.build.cpm_forward_backward", "compute_cpm=true", "Calculate integer-second forward/backward pass, floats, and critical paths", &["cpm", "critical_path"]),
            ("schedule.build.cost_and_fx", "compute_cost=true", "Calculate `ExactDecimal` activity/resource costs and FX consolidation", &["cost", "fx"]),
            ("schedule.build.cash_flow_scurve", "include_cash_flow=true", "Generate time-phased cost buckets and cumulative S-curve", &["cashflow", "scurve"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_schedule_validate",
        profile: McpProfile::Schedule,
        domain: "schedule",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_schedule_primavera_export"),
        summary: "Evaluate schedule structural validity, CPM/cost feasibility, M7.4 human review eligibility, and Primavera P6 export compatibility.",
        preconditions: &["Strictly separates domain validity, human review approval, Primavera `ImportReady`, and structural `EngineeringChecked`."],
        tags: &[
            "schedule",
            "validate",
            "primavera",
            "p6",
            "human_review",
            "eligibility",
            "schedule health",
            "duplicate activity",
            "program sagligi",
            "mukerrer aktivite",
        ],
        operations: op_list("cemp_schedule_validate", ToolRiskClass::ReadOnly, &[
            ("schedule.validate.domain_rules", "strict=true", "Validate activities, WBS, calendars, dependencies, and constraints", &["validate"]),
            ("schedule.validate.cpm_feasibility", "check_cpm_feasibility=true", "Check non-cyclic CPM graph executability without mutating model", &["cpm"]),
            ("schedule.validate.cost_feasibility", "check_cost_feasibility=true", "Check exact decimal cost and currency consolidation consistency", &["cost"]),
            ("schedule.validate.human_review_eligibility", "extraction_batch/human_review", "Verify M7.4 cryptographic `HumanReviewRecord` approval binding", &["human_review"]),
            ("schedule.validate.primavera_compatibility", "target_primavera_version/format", "Check P6 R15.2..R25.12 XER/PMXML export compatibility constraints", &["primavera", "p6"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_schedule_primavera_export",
        profile: McpProfile::Schedule,
        domain: "schedule",
        always_loaded: false,
        risk_class: ToolRiskClass::ManifestExport,
        permission_scope: Some(PermissionScope::DeliverableExport),
        requires_approval: true,
        requires_preview_token: false,
        registers_manifest_artifact: true,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_schedule_xer_audit"),
        summary: "Export canonical `ScheduleModel` to Primavera P6 `.xer` or native Oracle PMXML `<APIBusinessObjects>` enforcing M7.4 human review, truthful offline certification, and manifest registration.",
        preconditions: &["Defaults to `RequireHumanReview`; offline exports never claim `ImportReady` without verified P6 host/XSD evidence; requires explicit `overwrite_authorized=true` to overwrite existing files."],
        tags: &[
            "schedule",
            "primavera",
            "p6",
            "xer",
            "pmxml",
            "export",
            "manifest",
            "turkish",
            "cp1254",
            "offline",
            "update",
            "reporting",
            "guncelleme",
            "raporlama",
            "is programi",
        ],
        operations: op_list("cemp_schedule_primavera_export", ToolRiskClass::ManifestExport, &[
            ("schedule.primavera.export_xer", "format=xer", "Export Primavera P6 `.xer` with optional verified reference template", &["primavera", "xer"]),
            ("schedule.primavera.export_pmxml", "format=pmxml", "Export native Oracle P6 XML `<APIBusinessObjects>`", &["primavera", "pmxml"]),
            ("schedule.primavera.export_codes_udfs_accounts", "target_version", "Emit Activity Codes (`ACTVTYPE`/`ACTVCODE`/`TASKACTV`), UDFs, and Cost Accounts", &["primavera", "codes", "udf"]),
            ("schedule.primavera.export_baselines", "target_version", "Emit linked baseline project references (`sum_base_proj_id` / `<BaselineProject>`)", &["primavera", "baselines"]),
            ("schedule.primavera.register_manifest", "require_manifest_registration", "Register `ScheduleXer` / `SchedulePmxml` atomically in `manifest.json`", &["manifest"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_schedule_xer_audit",
        profile: McpProfile::Schedule,
        domain: "schedule",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_schedule_primavera_export"),
        summary: "Read-only Primavera P6 `.xer` parser, Turkish CP1254/CP1252 decoder, relational integrity auditor, and canonical `ScheduleModel` mapper (offline file exchange).",
        preconditions: &["Multi-project XERs require explicit `selected_project_id`; P6 dates remain strictly separate from CEMP CPM."],
        tags: &[
            "schedule",
            "primavera",
            "p6",
            "xer",
            "audit",
            "xer audit",
            "duplicate activity",
            "schedule health",
            "turkish",
            "cp1254",
            "xer denetim",
            "mukerrer aktivite",
            "program sagligi",
            "is programi",
        ],
        operations: op_list("cemp_schedule_xer_audit", ToolRiskClass::ReadOnly, &[
            ("schedule.xer.inventory", "inventory_only=true", "Inspect XER projects, detected encoding, calendars, baselines, and unsupported tables", &["xer", "inventory"]),
            ("schedule.xer.parse_strict", "parse_mode=strict", "Parse 9-token ERMHDR XER strictly rejecting malformed tables", &["xer", "strict"]),
            ("schedule.xer.parse_diagnostic", "parse_mode=diagnostic", "Parse XER collecting non-fatal structural diagnostics", &["xer", "diagnostic"]),
            ("schedule.xer.encoding_cp1254_turkish", "encoding=windows1254", "Decode Turkish Windows-1254 `.xer` exports cleanly", &["xer", "cp1254", "turkish"]),
            ("schedule.xer.encoding_heuristic_fallback", "encoding=auto_with_legacy_fallback", "Decode legacy CP1254/CP1252 XER with explicit heuristic warning", &["xer", "encoding"]),
            ("schedule.xer.relational_integrity_audit", "xer_file/xer_text", "Audit foreign keys across PROJECT, PROJWBS, TASK, TASKPRED, TASKRSRC, ACTVTYPE", &["xer", "audit"]),
            ("schedule.xer.map_to_schedule_model", "include_mapped_model=true", "Map P6 project into canonical `ScheduleModel` with optional CEMP CPM check", &["xer", "map"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_schedule_pmxml_audit",
        profile: McpProfile::Schedule,
        domain: "schedule",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_schedule_primavera_export"),
        summary: "Read-only bounded Oracle Primavera P6 PMXML `<APIBusinessObjects>` inventory, local XSD validator, relational integrity auditor, and canonical `ScheduleModel` mapper.",
        preconditions: &["Rejects DTD/ENTITY declarations and external schema URLs; multi-project PMXML requires explicit `selected_project_id` unless `inventory_only=true`."],
        tags: &[
            "schedule",
            "primavera",
            "p6",
            "pmxml",
            "xml",
            "xsd",
            "audit",
            "inventory",
            "xer audit",
            "schedule health",
            "program sagligi",
        ],
        operations: op_list("cemp_schedule_pmxml_audit", ToolRiskClass::ReadOnly, &[
            ("schedule.pmxml.inventory", "inventory_only=true", "Inspect PMXML `<Project>` entries, namespace, version, and object counts", &["pmxml", "inventory"]),
            ("schedule.pmxml.parse_and_audit", "pmxml_file/pmxml_text", "Parse bounded PMXML `<APIBusinessObjects>` and verify foreign keys", &["pmxml", "audit"]),
            ("schedule.pmxml.local_xsd_validate", "xsd_file", "Execute local DTD-free XSD validation against exact PMXML bytes", &["pmxml", "xsd"]),
            ("schedule.pmxml.map_to_schedule_model", "include_mapped_model=true", "Map PMXML project into canonical `ScheduleModel` with optional CEMP CPM check", &["pmxml", "map"]),
        ]),
    }));

    let whatif_ops = op_list(
        "cemp_schedule_what_if",
        ToolRiskClass::ReadOnly,
        &[
            (
                "schedule.what_if.modify_activity_duration",
                "change_type=modify_activity_duration",
                "Clone baseline and adjust activity original/remaining durations",
                &["what_if", "duration"],
            ),
            (
                "schedule.what_if.modify_activity_status",
                "change_type=modify_activity_status",
                "Adjust activity execution status, percent complete, or actual duration",
                &["what_if", "status"],
            ),
            (
                "schedule.what_if.assign_activity_calendar",
                "change_type=assign_activity_calendar",
                "Reassign activity working calendar",
                &["what_if", "calendar"],
            ),
            (
                "schedule.what_if.add_dependency",
                "change_type=add_dependency",
                "Insert a new predecessor/successor relationship",
                &["what_if", "dependency"],
            ),
            (
                "schedule.what_if.remove_dependency",
                "change_type=remove_dependency",
                "Remove an existing dependency link",
                &["what_if", "dependency"],
            ),
            (
                "schedule.what_if.modify_dependency",
                "change_type=modify_dependency",
                "Modify dependency relationship type, lag, or lag calendar basis",
                &["what_if", "dependency"],
            ),
            (
                "schedule.what_if.add_or_replace_constraint",
                "change_type=add_or_replace_constraint",
                "Add or update an activity schedule constraint",
                &["what_if", "constraint"],
            ),
            (
                "schedule.what_if.remove_constraint",
                "change_type=remove_constraint",
                "Remove an activity schedule constraint",
                &["what_if", "constraint"],
            ),
            (
                "schedule.what_if.modify_activity_budget_cost",
                "change_type=modify_activity_budget_cost",
                "Modify direct activity budgeted cost in exact decimal",
                &["what_if", "cost"],
            ),
            (
                "schedule.what_if.modify_resource_unit_cost",
                "change_type=modify_resource_unit_cost",
                "Modify resource unit cost in exact decimal",
                &["what_if", "cost"],
            ),
            (
                "schedule.what_if.modify_assignment_quantities",
                "change_type=modify_assignment_quantities",
                "Modify planned/actual/remaining assignment quantities and costs",
                &["what_if", "resources"],
            ),
        ],
    );

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_schedule_what_if",
        profile: McpProfile::Schedule,
        domain: "schedule",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_schedule_compare"),
        summary: "Non-destructive in-memory what-if simulation over 11 typed `ScenarioChange` operations returning CPM and cost deltas.",
        preconditions: &["Never mutates baseline model or workspace files; scenario output remains `Draft`."],
        tags: &[
            "schedule",
            "what_if",
            "simulation",
            "cpm",
            "cost",
            "delta",
            "update",
            "baseline variance",
            "guncelleme",
            "temel sapma",
        ],
        operations: whatif_ops,
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_schedule_compare",
        profile: McpProfile::Schedule,
        domain: "schedule",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_schedule_what_if"),
        summary: "Deterministic ID-based structural, CPM float/critical-path, and currency-safe cost comparison across two `ScheduleModel` versions.",
        preconditions: &["Preserves `Unknown` vs `0` financial semantics cleanly."],
        tags: &[
            "schedule",
            "compare",
            "diff",
            "baseline",
            "baseline variance",
            "cpm",
            "cost",
            "reporting",
            "temel sapma",
            "raporlama",
            "is programi",
        ],
        operations: op_list("cemp_schedule_compare", ToolRiskClass::ReadOnly, &[
            ("schedule.compare.structural_diff", "baseline_model/target_model", "Compare added/removed/modified WBS, activities, dependencies, and constraints", &["diff"]),
            ("schedule.compare.cpm_delta", "compute_cpm_comparison=true", "Compare early/late dates, total float deltas, and critical path shifts", &["cpm", "delta"]),
            ("schedule.compare.cost_delta", "compute_cost_comparison=true", "Compare exact decimal planned budgets by currency", &["cost", "delta"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_schedule_pdf_extract",
        profile: McpProfile::Schedule,
        domain: "schedule",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::ContractVerified,
        paired_tool: Some("cemp_schedule_primavera_export"),
        summary: "Extract evidence-backed schedule candidates from digital PDFs via isolated Python `[pdf]` worker into `ExtractionBatch`, forcing human review.",
        preconditions: &["Requires Python `pypdf` + `pdfplumber`; fails closed on encrypted, corrupted, empty, or scanned/image-only PDFs."],
        tags: &["schedule", "pdf", "extract", "primavera", "extraction_batch", "human_review"],
        operations: op_list("cemp_schedule_pdf_extract", ToolRiskClass::ReadOnly, &[
            ("schedule.pdf.extract_tables", "pdf_file", "Parse digital PDF tables with 1-based page/row/bbox `EvidenceReference` citations", &["pdf", "tables"]),
            ("schedule.pdf.emit_extraction_batch", "output_batch_file", "Emit and optionally persist validated `cemp.schedule.extraction_batch.v1` JSON", &["pdf", "extraction_batch"]),
            ("schedule.pdf.apply_human_review_materialize", "human_review/materialize_model=true", "Adjudicate candidates with `HumanReviewRecord` and materialize draft `ScheduleModel`", &["pdf", "human_review"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_schedule_xer_patch_preview",
        profile: McpProfile::Schedule,
        domain: "schedule",
        always_loaded: false,
        risk_class: ToolRiskClass::PreviewCompute,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_schedule_xer_patch_apply"),
        summary: "Preview preservation-first Primavera P6 XER patch operations without mutating files, returning row/field diffs and a signed HMAC approval token.",
        preconditions: &["Requires existing workspace-relative .xer source file and distinct destination path."],
        tags: &["schedule", "primavera", "xer", "patch", "preview", "p6-h3", "yeni_degisiklik_onizleme"],
        operations: op_list("cemp_schedule_xer_patch_preview", ToolRiskClass::PreviewCompute, &[
            ("schedule.xer.patch_preview", "plan", "Compute byte-preserving XER patch preview and issue HMAC approval token", &["xer", "patch"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_schedule_xer_patch_apply",
        profile: McpProfile::Schedule,
        domain: "schedule",
        always_loaded: false,
        risk_class: ToolRiskClass::ApprovedMutation,
        permission_scope: Some(PermissionScope::DeliverableExport),
        requires_approval: true,
        requires_preview_token: true,
        registers_manifest_artifact: true,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_schedule_xer_audit"),
        summary: "Apply approved preservation-first XER patch transactionally under advisory lock with source SHA-256 check, atomic commit, independent readback, and manifest registration.",
        preconditions: &["Requires approved=true, expected_original_xer_sha256, and single-use HMAC approval_token from cemp_schedule_xer_patch_preview."],
        tags: &["schedule", "primavera", "xer", "patch", "apply", "transactional", "p6-h3"],
        operations: op_list("cemp_schedule_xer_patch_apply", ToolRiskClass::ApprovedMutation, &[
            ("schedule.xer.patch_apply", "approved=true", "Publish patched XER atomically with journal and readback verification", &["xer", "apply"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_schedule_roundtrip_verify",
        profile: McpProfile::Schedule,
        domain: "schedule",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_schedule_xer_patch_apply"),
        summary: "Report P6 operator handoff or compare exchanged files. Exchange parity alone does not verify native scheduling.",
        preconditions: &["Requires existing workspace-relative .xer or .xml baseline file; provide reexported_file after P6 GUI schedule/export to run comparator."],
        tags: &["schedule", "primavera", "p6", "roundtrip", "handoff", "verify", "comparator", "kontrol_et"],
        operations: op_list("cemp_schedule_roundtrip_verify", ToolRiskClass::ReadOnly, &[
            ("schedule.primavera.roundtrip_verify", "read_only", "Generate P6 GUI operator handoff steps or run P6 round-trip comparator on re-exported file", &["primavera", "roundtrip"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_schedule_resource_leveling",
        profile: McpProfile::Schedule,
        domain: "schedule",
        always_loaded: false,
        risk_class: ToolRiskClass::PreviewCompute,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::EngineeringChecked,
        paired_tool: Some("cemp_schedule_build"),
        summary: "Run deterministic serial priority-based local resource leveling (cemp-heuristic-serial-priority.v1) preserving completed and in-progress work.",
        preconditions: &["Requires typed LevelingActivityInput and LevelingResourceCapacity slices."],
        tags: &["schedule", "primavera", "resource", "leveling", "kaynak_dengeleme", "p6-h10"],
        operations: op_list("cemp_schedule_resource_leveling", ToolRiskClass::PreviewCompute, &[
            ("schedule.resource.level_local", "activities/capacities", "Level resource overloads deterministically with local heuristic", &["resource", "leveling"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_schedule_earned_value",
        profile: McpProfile::Schedule,
        domain: "schedule",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::EngineeringChecked,
        paired_tool: Some("cemp_schedule_controls_preview"),
        summary: "Compute deterministic Earned Value Management metrics (PV, EV, AC, BAC, CV, SV, CPI, SPI, ETC, EAC) at Activity, WBS, and Project levels.",
        preconditions: &["Requires EarnedValuePolicy and EarnedValueActivityInput rows."],
        tags: &["schedule", "primavera", "earned_value", "evm", "cpi", "spi", "kazanilan_deger", "p6-h10"],
        operations: op_list("cemp_schedule_earned_value", ToolRiskClass::ReadOnly, &[
            ("schedule.cost.earned_value", "policy/inputs", "Calculate Activity, WBS, and Project EVM metrics", &["evm", "cost"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_schedule_controls_preview",
        profile: McpProfile::Schedule,
        domain: "schedule",
        always_loaded: false,
        risk_class: ToolRiskClass::PreviewCompute,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::EngineeringChecked,
        paired_tool: Some("cemp_schedule_controls_apply"),
        summary: "Preview P6-H5 recurring project controls: baseline assignment, periodic progress updates, GAO/P6 schedule health audit, variance report, and HMAC approval token.",
        preconditions: &["Requires current ScheduleSnapshotRecord; optional baseline and progress updates."],
        tags: &["schedule", "primavera", "baseline", "progress", "variance", "health", "ilerleme", "sapma", "p6-h5"],
        operations: op_list("cemp_schedule_controls_preview", ToolRiskClass::PreviewCompute, &[
            ("schedule.controls.preview", "current_snapshot/progress_updates", "Validate progress updates, run GAO/P6 health checks, and compute baseline variance", &["baseline", "variance"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_schedule_controls_apply",
        profile: McpProfile::Schedule,
        domain: "schedule",
        always_loaded: false,
        risk_class: ToolRiskClass::ApprovedMutation,
        permission_scope: Some(PermissionScope::DeliverableExport),
        requires_approval: true,
        requires_preview_token: true,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_schedule_controls_preview"),
        summary: "Apply approved P6-H5 progress updates with HMAC token verification and optional atomic workspace snapshot persistence.",
        preconditions: &["Requires approved=true and single-use HMAC approval_token from cemp_schedule_controls_preview."],
        tags: &["schedule", "primavera", "progress", "apply", "p6-h5"],
        operations: op_list("cemp_schedule_controls_apply", ToolRiskClass::ApprovedMutation, &[
            ("schedule.controls.apply", "approved=true", "Commit validated progress updates to next immutable snapshot revision", &["progress", "apply"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_schedule_author_preview",
        profile: McpProfile::Schedule,
        domain: "schedule",
        always_loaded: false,
        risk_class: ToolRiskClass::PreviewCompute,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_schedule_author_apply"),
        summary: "Preview P6-H9 project authoring: create from template, copy WBS subtree, bulk change, deterministic Global Change, Reflection 3-way merge, and P6 XLSX lane.",
        preconditions: &["Requires typed AuthoringOperationRequest."],
        tags: &["schedule", "primavera", "authoring", "template", "wbs", "global_change", "reflection", "xlsx", "p6-h9"],
        operations: op_list("cemp_schedule_author_preview", ToolRiskClass::PreviewCompute, &[
            ("schedule.author.preview", "operation", "Simulate authoring/global-change/merge/xlsx operation and issue HMAC approval token", &["authoring", "preview"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_schedule_author_apply",
        profile: McpProfile::Schedule,
        domain: "schedule",
        always_loaded: false,
        risk_class: ToolRiskClass::ApprovedMutation,
        permission_scope: Some(PermissionScope::DeliverableExport),
        requires_approval: true,
        requires_preview_token: true,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_schedule_author_preview"),
        summary: "Apply approved P6-H9 authoring operation with HMAC token verification and optional atomic workspace state persistence.",
        preconditions: &["Requires approved=true and single-use HMAC approval_token from cemp_schedule_author_preview."],
        tags: &["schedule", "primavera", "authoring", "apply", "p6-h9"],
        operations: op_list("cemp_schedule_author_apply", ToolRiskClass::ApprovedMutation, &[
            ("schedule.author.apply", "approved=true", "Apply approved template/bulk/global-change/merge operation atomically", &["authoring", "apply"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_schedule_portfolio_report",
        profile: McpProfile::Schedule,
        domain: "schedule",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_primavera_capability_matrix"),
        summary: "Build P6-H11 multi-project EPS/OBS portfolio read model, evaluate governance thresholds, and generate headless schedule reports.",
        preconditions: &["Requires EPS/OBS nodes and PortfolioProjectEntry items."],
        tags: &["schedule", "primavera", "portfolio", "eps", "obs", "governance", "report", "p6-h11"],
        operations: op_list("cemp_schedule_portfolio_report", ToolRiskClass::ReadOnly, &[
            ("schedule.portfolio.report", "projects/thresholds/report_selection", "Build portfolio rollup, evaluate thresholds, and emit headless report", &["portfolio", "report"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_primavera_capability_matrix",
        profile: McpProfile::Schedule,
        domain: "schedule",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_schedule_primavera_export"),
        summary: "Inspect P6-H12 machine-readable Primavera workflow capability matrix, live P6 Professional local install status, and offline vs operator-handoff boundaries.",
        preconditions: &["None (read-only capability discovery)."],
        tags: &["schedule", "primavera", "capabilities", "matrix", "status", "p6-h12"],
        operations: op_list("cemp_primavera_capability_matrix", ToolRiskClass::ReadOnly, &[
            ("primavera.capabilities.matrix", "family/action", "Query verified offline, operator-handoff, and unavailable P6 capabilities", &["primavera", "capabilities"]),
        ]),
    }));

    // -------------------------------------------------------------------------
    // Profile: Blender
    // -------------------------------------------------------------------------
    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_blender_scene_inspect",
        profile: McpProfile::Blender,
        domain: "blender",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::ContractVerified,
        paired_tool: None,
        summary: "Inspect the open Blender scene through the official Blender Lab MCP server.",
        preconditions: &["Open Blender 5.1 or later and start the included Blender Lab add-on."],
        tags: &["blender", "scene", "objects", "visualization", "mcp"],
        operations: op_list(
            "cemp_blender_scene_inspect",
            ToolRiskClass::ReadOnly,
            &[
                (
                    "blender.scene.summary",
                    "view=summary",
                    "Read Blender data-block counts and the active render engine",
                    &["blender", "scene"],
                ),
                (
                    "blender.scene.objects",
                    "view=objects",
                    "Read Blender collections and objects",
                    &["blender", "objects"],
                ),
            ],
        ),
    }));

    // -------------------------------------------------------------------------
    // Profile: Python (3 tools)
    // -------------------------------------------------------------------------
    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_python_runtime_info",
        profile: McpProfile::Python,
        domain: "python",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_python_list_capabilities"),
        summary: "Inspect trusted Python interpreter discovery, `-I -u` sandbox profile, installed packages, and managed worker health.",
        preconditions: &["Strictly ignores untrusted `<workspace>/workers/python-runtime` and `<workspace>/.venv`."],
        tags: &["python", "runtime", "info", "discovery", "health"],
        operations: op_list("cemp_python_runtime_info", ToolRiskClass::ReadOnly, &[
            ("python.runtime.inspect_discovery", "refresh", "Probe trusted Python 3.x interpreter and package inventory", &["python", "discovery"]),
            ("python.runtime.worker_health", "refresh", "Report warm `cemp-python-core` and `cemp-python-scientific` slot health", &["python", "health"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_python_list_capabilities",
        profile: McpProfile::Python,
        domain: "python",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::ContractVerified,
        paired_tool: Some("cemp_python_worker_execute"),
        summary: "List all registered deterministic Python worker capabilities along with required/optional package availability.",
        preconditions: &["Read-only static registry + live dependency status check."],
        tags: &["python", "capabilities", "list", "parametric", "scientific"],
        operations: op_list("cemp_python_list_capabilities", ToolRiskClass::ReadOnly, &[
            ("python.capabilities.list_all", "worker_id=None", "List all Python worker manifests and registered operations", &["python", "capabilities"]),
            ("python.capabilities.filter_by_worker", "worker_id", "Filter capabilities for `cemp-python-core` or `cemp-python-scientific`", &["python", "worker"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_python_worker_execute",
        profile: McpProfile::Python,
        domain: "python",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::ContractVerified,
        paired_tool: Some("cemp_python_list_capabilities"),
        summary: "Execute a registered ReadOnly parametric or scientific Python operation inside an isolated `-I -u` worker process.",
        preconditions: &["Mutating Python operations (Excel patch/COM) must run via their dedicated preview/approval MCP tools; never grants `EngineeringChecked`."],
        tags: &["python", "execute", "parametric", "scientific", "linear_system", "numpy", "scipy"],
        operations: op_list("cemp_python_worker_execute", ToolRiskClass::ReadOnly, &[
            ("cemp.runtime.health.v1", "operation_id=cemp.runtime.health.v1", "Report Python worker runtime health and package environment", &["python", "health"]),
            ("cemp.runtime.capabilities.v1", "operation_id=cemp.runtime.capabilities.v1", "List capabilities directly from inside isolated Python worker", &["python", "capabilities"]),
            ("cemp.parametric.rectangular_section.v1", "operation_id=cemp.parametric.rectangular_section.v1", "Evaluate high-precision Decimal rectangular section properties with explicit units", &["parametric", "section", "units"]),
            ("cemp.scientific.linear_system.solve.v1", "operation_id=cemp.scientific.linear_system.solve.v1", "Solve dimension-checked square linear system `A*x=b` via NumPy/SciPy", &["scientific", "linear_system", "numpy", "scipy"]),
            ("cemp.scientific.balsa_coupon_stats.v1", "operation_id=cemp.scientific.balsa_coupon_stats.v1", "Compute balsa coupon statistics, density envelopes, and outlier flags", &["scientific", "balsa", "statistics", "dask"]),
            ("cemp.scientific.kyh_response_envelope.v1", "operation_id=cemp.scientific.kyh_response_envelope.v1", "Compute Newmark SDOF response spectrum, PGA/PGV, Arias intensity, and KYH drift/acceleration envelopes", &["scientific", "kyh", "spectrum", "dask"]),
            ("cemp.scientific.parameter_sensitivity_sweep.v1", "operation_id=cemp.scientific.parameter_sensitivity_sweep.v1", "Evaluate bounded deterministic stiffness/drift sensitivity sweep", &["scientific", "sensitivity", "dask"]),
        ]),
    }));

    // -------------------------------------------------------------------------
    // Profile: Dask (6 tools — H8)
    // -------------------------------------------------------------------------
    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_dask_inspect_and_validate",
        profile: McpProfile::Dask,
        domain: "dask",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_dask_convert_extended"),
        summary: "Validate DASK engineering-v1 (1.0.0-1.4.0) geometry, designRelations, wallAssemblies, and competition constraints read-only.",
        preconditions: &["Read-only validation; estimated balsa weights are never promoted to measured."],
        tags: &["dask", "inspect", "validate", "designRelations", "wallAssemblies"],
        operations: op_list("cemp_dask_inspect_and_validate", ToolRiskClass::ReadOnly, &[
            ("dask.inspect.schema_and_refs", "model_file", "Validate DASK 1.0.0-1.4.0 units, finiteness, and cross-references", &["dask", "schema"]),
            ("dask.inspect.design_relations_and_walls", "model_file", "Audit 1.4.0 designRelations and wallAssemblies joint continuity", &["dask", "wallAssemblies"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_dask_convert_extended",
        profile: McpProfile::Dask,
        domain: "dask",
        always_loaded: false,
        risk_class: ToolRiskClass::ManifestExport,
        permission_scope: Some(PermissionScope::DeliverableExport),
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: true,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_dask_cross_artifact_verify"),
        summary: "Convert validated DASK models and optional calibration overrides to SI ExtendedStructuralModel + reversible DaskEntityIdMap files.",
        preconditions: &["Output files remain workspace-contained and preserve estimated/unknown provenance."],
        tags: &["dask", "convert", "extended_model", "id_map", "rfem"],
        operations: op_list("cemp_dask_convert_extended", ToolRiskClass::ManifestExport, &[
            ("dask.convert.to_extended_model", "output_extended_model_file", "Map 1D rods, 2D surfaces, orthotropic balsa, and KYH records to SI ExtendedStructuralModel", &["dask", "extended"]),
            ("dask.convert.emit_entity_id_map", "output_entity_id_map_file", "Emit reversible SHA-256-indexed DaskEntityIdMap", &["dask", "id_map"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_dask_reconcile_mass_and_stock",
        profile: McpProfile::Dask,
        domain: "dask",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_dask_calibration_update"),
        summary: "Estimate balsa mass and aggregate stock usage, compare revisions, and optionally plan homogeneous rod and rectangular panel placement using stock_sizes.",
        preconditions: &["Preserves low/nominal/high estimated bounds when lab weighing is missing."],
        tags: &["dask", "mass", "stock", "reconcile", "compare", "r04", "r05"],
        operations: op_list("cemp_dask_reconcile_mass_and_stock", ToolRiskClass::ReadOnly, &[
            ("dask.reconcile.mass_and_1000g_rules", "options", "Compute rod/panel volumes, net mass bounds, and DASK 1,000 g compliance band", &["dask", "mass"]),
            ("dask.reconcile.compare_revisions", "baseline_model_file", "Compare moved columns, relocated shear walls, and mass delta between two revisions", &["dask", "compare"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_dask_calibration_update",
        profile: McpProfile::Dask,
        domain: "dask",
        always_loaded: false,
        risk_class: ToolRiskClass::PreviewCompute,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_dask_convert_extended"),
        summary: "Ingest measured lab balsa coupons, part weights, joint stiffnesses, and KYH accelerograms into DaskExtendedConversionOptions.",
        preconditions: &["Measured entries require non-empty lab source_reference; fails closed otherwise."],
        tags: &["dask", "calibration", "measured", "kyh", "provenance"],
        operations: op_list("cemp_dask_calibration_update", ToolRiskClass::PreviewCompute, &[
            ("dask.calibration.apply_lab_overrides", "update", "Validate and persist calibrated material/joint/mass/KYH overrides with provenance audit", &["dask", "calibration"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_dask_assembly_schedule",
        profile: McpProfile::Dask,
        domain: "dask",
        always_loaded: false,
        risk_class: ToolRiskClass::PreviewCompute,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_schedule_primavera_export"),
        summary: "Generate deterministic bottom-up 1,139-part workshop assembly ScheduleModel and execute M7 integer-second CPM scheduling.",
        preconditions: &["Feeds cemp_schedule_primavera_export cleanly for XER/PMXML export."],
        tags: &["dask", "assembly", "schedule", "cpm", "1139", "primavera"],
        operations: op_list("cemp_dask_assembly_schedule", ToolRiskClass::PreviewCompute, &[
            ("dask.schedule.build_and_cpm", "output_schedule_model_file", "Map DASK parts/splices/stories to acyclic WBS/Activity/Dependency DAG and run CPM", &["dask", "cpm"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_dask_cross_artifact_verify",
        profile: McpProfile::Dask,
        domain: "dask",
        always_loaded: false,
        risk_class: ToolRiskClass::ManifestExport,
        permission_scope: Some(PermissionScope::DeliverableExport),
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: true,
        max_verification_level: VerificationLevel::EngineeringChecked,
        paired_tool: Some("cemp_structural_verify"),
        summary: "Register and verify cryptographic SHA-256 cross-artifact provenance across DASK JSON, ExtendedModel, Excel, AutoCAD, RFEM, and verification reports.",
        preconditions: &["Requires initialized cemp_project.json + manifest.json and fails closed on any digest or revision drift."],
        tags: &["dask", "provenance", "manifest", "verify", "cross_artifact"],
        operations: op_list("cemp_dask_cross_artifact_verify", ToolRiskClass::ManifestExport, &[
            ("dask.provenance.register_and_verify", "register_artifacts=true", "Bind all discipline artifacts to manifest.json and emit DaskCrossArtifactProvenanceBundle", &["dask", "manifest"]),
            ("dask.provenance.audit_bundle", "bundle_file", "Verify an existing provenance bundle read-only against disk files and manifest", &["dask", "audit"]),
        ]),
    }));

    // -------------------------------------------------------------------------
    // M11 Cross-Application Engineering Workflow (3 tools)
    // -------------------------------------------------------------------------
    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_m11_workflow_preview",
        profile: McpProfile::Dask,
        domain: "cross_app",
        always_loaded: false,
        risk_class: ToolRiskClass::PreviewCompute,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_m11_workflow_apply"),
        summary: "Preview M11 cross-application workflow across DXF/AutoCAD, SAP2000, RFEM 6, Excel, and Primavera P6; verifies continuity, source hashes, and issues HMAC approval token.",
        preconditions: &["Requires initialized cemp_project.json + manifest.json in workspace."],
        tags: &["m11", "cross_app", "dxf", "autocad", "sap2000", "rfem", "excel", "primavera", "schedule", "dask", "continuity"],
        operations: op_list("cemp_m11_workflow_preview", ToolRiskClass::PreviewCompute, &[
            ("m11.workflow.preview", "stories/elements", "Build structural/schedule/entity-map plan, verify continuity and source hashes, and issue approval token", &["m11", "preview"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_m11_workflow_apply",
        profile: McpProfile::Dask,
        domain: "cross_app",
        always_loaded: false,
        risk_class: ToolRiskClass::ApprovedMutation,
        permission_scope: Some(PermissionScope::DeliverableExport),
        requires_approval: true,
        requires_preview_token: true,
        registers_manifest_artifact: true,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_m11_workflow_verify"),
        summary: "Apply approved M11 cross-application workflow under manifest lock with HMAC token verification, step-level recovery, DXF/XLSX/Primavera outputs, and provenance DAG.",
        preconditions: &["Requires approved=true and single-use HMAC approval_token from cemp_m11_workflow_preview."],
        tags: &["m11", "cross_app", "apply", "dxf", "excel", "primavera", "manifest", "provenance", "sap2000", "rfem"],
        operations: op_list("cemp_m11_workflow_apply", ToolRiskClass::ApprovedMutation, &[
            ("m11.workflow.apply", "approved=true", "Write structural model, DXF drawing, entity map, XLSX workbook, Primavera XER/PMXML, and manifest provenance chain", &["m11", "apply"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_m11_workflow_verify",
        profile: McpProfile::Dask,
        domain: "cross_app",
        always_loaded: false,
        risk_class: ToolRiskClass::ReadOnly,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::EngineeringChecked,
        paired_tool: Some("cemp_m11_workflow_apply"),
        summary: "Audit M11 cross-application artifacts read-only against manifest SHA-256 digests, project revision, entity map, Excel sheets, structural verification, and Primavera exports.",
        preconditions: &["Fails closed on any hash drift, stale manifest entry, or unresolved partial failure."],
        tags: &["m11", "cross_app", "verify", "audit", "manifest", "provenance", "sap2000", "rfem", "excel", "primavera"],
        operations: op_list("cemp_m11_workflow_verify", ToolRiskClass::ReadOnly, &[
            ("m11.workflow.verify", "provenance_chain_file", "Verify cross-application manifest hashes, continuity, solver checks, and provenance DAG", &["m11", "verify"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_m11_project_controls_preview",
        profile: McpProfile::Dask,
        domain: "cross_app",
        always_loaded: false,
        risk_class: ToolRiskClass::PreviewCompute,
        permission_scope: None,
        requires_approval: false,
        requires_preview_token: false,
        registers_manifest_artifact: false,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_m11_project_controls_apply"),
        summary: "Preview M11 project-controls deliverable bundle (reconciled 6-sheet Excel workbook, strict XER/PMXML export, CAD/BOQ lineage check, revision impact) with HMAC approval token.",
        preconditions: &["Requires valid ScheduleModel and fresh ProjectControlsSourceContext revision/hashes."],
        tags: &["m11", "project_controls", "cost", "scurve", "excel", "primavera", "xer", "pmxml", "lineage"],
        operations: op_list("cemp_m11_project_controls_preview", ToolRiskClass::PreviewCompute, &[
            ("m11.project_controls.preview", "bundle", "Validate lineage, build cost/S-curve reconciliation preview, and issue HMAC approval token", &["project_controls", "preview"]),
        ]),
    }));

    catalog.push(make_tool_meta(ToolSpecSeed {
        tool_name: "cemp_m11_project_controls_apply",
        profile: McpProfile::Dask,
        domain: "cross_app",
        always_loaded: false,
        risk_class: ToolRiskClass::ApprovedMutation,
        permission_scope: Some(PermissionScope::DeliverableExport),
        requires_approval: true,
        requires_preview_token: true,
        registers_manifest_artifact: true,
        max_verification_level: VerificationLevel::WorkflowVerified,
        paired_tool: Some("cemp_m11_workflow_verify"),
        summary: "Apply approved M11 project-controls deliverable bundle atomically under manifest lock, writing workbook, XER, PMXML, model JSON, and verifying SHA-256 digests.",
        preconditions: &["Requires approved=true and single-use HMAC approval_token from cemp_m11_project_controls_preview."],
        tags: &["m11", "project_controls", "apply", "excel", "primavera", "manifest", "bundle"],
        operations: op_list("cemp_m11_project_controls_apply", ToolRiskClass::ApprovedMutation, &[
            ("m11.project_controls.apply", "approved=true", "Write project controls XLSX, XER, PMXML, JSON, register in manifest, and verify digests", &["project_controls", "apply"]),
        ]),
    }));

    catalog
}

/// Validates structural invariants of the static platform catalog against the live `ToolRouter`.
pub fn verify_catalog_against_router(
    catalog: &[ToolCatalogMetadata],
    router_tools: &[rmcp::model::Tool],
) -> Result<(), String> {
    let mut catalog_names = BTreeSet::new();
    let mut seen_op_ids = BTreeMap::<String, String>::new();

    for meta in catalog {
        if !catalog_names.insert(meta.tool_name.clone()) {
            return Err(format!("duplicate tool in catalog: '{}'", meta.tool_name));
        }
        if meta.operations.is_empty() {
            return Err(format!(
                "catalog tool '{}' must declare at least one OperationDescriptor",
                meta.tool_name
            ));
        }
        for op in &meta.operations {
            if op.tool_name != meta.tool_name {
                return Err(format!(
                    "operation '{}' references tool '{}' instead of '{}'",
                    op.operation_id, op.tool_name, meta.tool_name
                ));
            }
            if let Some(prev_tool) =
                seen_op_ids.insert(op.operation_id.clone(), meta.tool_name.clone())
            {
                return Err(format!(
                    "duplicate operation_id '{}' across '{}' and '{}'",
                    op.operation_id, prev_tool, meta.tool_name
                ));
            }
        }
    }

    let router_names: BTreeSet<String> = router_tools.iter().map(|t| t.name.to_string()).collect();
    if router_names != catalog_names {
        let missing_in_catalog: Vec<_> = router_names.difference(&catalog_names).cloned().collect();
        let extra_in_catalog: Vec<_> = catalog_names.difference(&router_names).cloned().collect();
        return Err(format!(
            "catalog/router mismatch: missing_in_catalog={missing_in_catalog:?}, extra_in_catalog={extra_in_catalog:?}"
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn static_catalog_has_expected_tools_over_240_unique_operations_and_valid_invariants() {
        let catalog = build_platform_tool_catalog();
        assert_eq!(catalog.len(), 117);
        let op_count: usize = catalog.iter().map(|m| m.operations.len()).sum();
        assert!(
            op_count > 240,
            "expected > 240 discrete operations, got {op_count}"
        );

        let mut seen_tools = BTreeSet::new();
        let mut seen_ops = BTreeSet::new();
        for meta in &catalog {
            assert!(
                seen_tools.insert(meta.tool_name.clone()),
                "duplicate tool {}",
                meta.tool_name
            );
            assert_eq!(meta.risk_code, meta.risk_class.code());
            for op in &meta.operations {
                assert_eq!(op.tool_name, meta.tool_name);
                assert!(
                    seen_ops.insert(op.operation_id.clone()),
                    "duplicate operation_id {}",
                    op.operation_id
                );
            }
        }
    }

    #[test]
    fn operator_handoff_availability_maps_to_operator_step() {
        let synthetic_meta = make_tool_meta(ToolSpecSeed {
            tool_name: "cemp_schedule_roundtrip_verify",
            profile: McpProfile::Schedule,
            domain: "schedule",
            always_loaded: false,
            risk_class: ToolRiskClass::ReadOnly,
            permission_scope: None,
            requires_approval: false,
            requires_preview_token: false,
            registers_manifest_artifact: false,
            max_verification_level: VerificationLevel::WorkflowVerified,
            paired_tool: None,
            summary: "Verify exported schedule against host re-export.",
            preconditions: &[],
            tags: &["primavera", "roundtrip"],
            operations: vec![],
        });
        let active = BTreeSet::from([McpProfile::Core, McpProfile::Schedule]);
        let inv = HostRuntimeInventorySnapshot {
            autocad_installed: false,
            autocad_worker_available: false,
            sap2000_installed: false,
            sap2000_worker_available: false,
            excel_installed: false,
            p6_installed: true,
            rfem_installed: false,
            python_available: true,
            blender_launcher_configured: false,
        };

        let summary = evaluate_tool_availability(&synthetic_meta, &active, &inv);
        assert_eq!(summary.execution_mode, ExecutionMode::OperatorHandoff);
        assert_eq!(summary.status, OperationAvailabilityStatus::OperatorStep);
        assert!(summary.next_step.contains("P6 Professional"));
    }
}
