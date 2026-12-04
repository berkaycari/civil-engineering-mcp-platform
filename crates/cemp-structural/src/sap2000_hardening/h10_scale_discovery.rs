//! `SAP-H10` — Bilingual (TR/EN) discovery & OAPI help index, scale/payload benchmark
//! budgets across small/medium/large fixtures, and Windows x64 packaging gate contracts.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Bilingual (Turkish/English) discovery entry with OAPI signature and error reason codes (`SAP-H10`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000BilingualDiscoveryEntry {
    pub tool_name: String,
    pub oapi_signature: String,
    pub min_build: String,
    pub tr_name: String,
    pub tr_keywords: Vec<String>,
    pub en_name: String,
    pub en_keywords: Vec<String>,
    pub error_reasons: Vec<String>,
}

/// Builds the searchable Turkish/English SAP2000 operation & local OAPI signature index.
pub fn build_sap2000_bilingual_discovery_index() -> Vec<Sap2000BilingualDiscoveryEntry> {
    vec![
        Sap2000BilingualDiscoveryEntry {
            tool_name: "cemp_sap2000_capability_matrix".to_string(),
            oapi_signature: "Helper.GetOAPIVersionNumber / SAP2000v1.dll".to_string(),
            min_build: "26.0.0".to_string(),
            tr_name: "SAP2000 Yetenek Matrisi ve Türkçe/İngilizce Keşif".to_string(),
            tr_keywords: vec!["yetenek", "matris", "keşif", "imza", "lisans", "oapi"]
                .into_iter()
                .map(str::to_string)
                .collect(),
            en_name: "SAP2000 Capability Matrix & Bilingual Discovery".to_string(),
            en_keywords: vec![
                "capability",
                "matrix",
                "discovery",
                "signature",
                "license",
                "oapi",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            error_reasons: vec![
                "SAP2000_NOT_INSTALLED".into(),
                "SAP2000_UNSUPPORTED_VERSION".into(),
            ],
        },
        Sap2000BilingualDiscoveryEntry {
            tool_name: "cemp_sap2000_session_policy".to_string(),
            oapi_signature: "Helper.GetObjectProcess / CreateObject / ApplicationExit".to_string(),
            min_build: "26.0.0".to_string(),
            tr_name: "Oturum Sahipliği, Durum İzolasyonu ve Uzlaştırma".to_string(),
            tr_keywords: vec![
                "oturum",
                "izolasyon",
                "kilit",
                "zaman aşımı",
                "uzlaştırma",
                "hata",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            en_name: "Session Ownership, State Isolation & Reconciliation".to_string(),
            en_keywords: vec![
                "session",
                "ownership",
                "isolation",
                "quarantine",
                "timeout",
                "reconcile",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            error_reasons: vec![
                "SAP2000_OWNED_SESSION_REQUIRED".into(),
                "SAP2000_SESSION_QUARANTINED".into(),
                "SAP2000_RECONCILIATION_REQUIRED".into(),
            ],
        },
        Sap2000BilingualDiscoveryEntry {
            tool_name: "cemp_sap2000_table_query".to_string(),
            oapi_signature: "SapModel.DatabaseTables.GetTableForDisplayArray".to_string(),
            min_build: "26.0.0".to_string(),
            tr_name: "Yerel Tablo Kataloğu ve Sayfalı Sorgu".to_string(),
            tr_keywords: vec![
                "tablo",
                "sorgu",
                "sayfalama",
                "csv",
                "koordinat",
                "karşılaştırma",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            en_name: "Native Table Catalog & Paged Query".to_string(),
            en_keywords: vec![
                "table",
                "query",
                "paging",
                "csv",
                "coordinates",
                "crosscheck",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            error_reasons: vec![
                "UNSUPPORTED_TABLE".into(),
                "MISSING_RESULTS".into(),
                "UNAUTHORIZED".into(),
            ],
        },
        Sap2000BilingualDiscoveryEntry {
            tool_name: "cemp_sap2000_edit_preview".to_string(),
            oapi_signature: "DatabaseTables.SetTableForEditingArray (preview plan)".to_string(),
            min_build: "26.0.0".to_string(),
            tr_name: "Koruyucu Model Düzenleme Önizlemesi".to_string(),
            tr_keywords: vec!["önizleme", "düzenleme", "koruma", "fark", "kesit", "etki"]
                .into_iter()
                .map(str::to_string)
                .collect(),
            en_name: "Preservation-First Edit Preview".to_string(),
            en_keywords: vec!["preview", "edit", "preserve", "diff", "section", "impact"]
                .into_iter()
                .map(str::to_string)
                .collect(),
            error_reasons: vec!["TABLE_NOT_ALLOWLISTED".into(), "AMBIGUOUS_OBJECT".into()],
        },
        Sap2000BilingualDiscoveryEntry {
            tool_name: "cemp_sap2000_edit_apply".to_string(),
            oapi_signature: "DatabaseTables.ApplyEditedTables".to_string(),
            min_build: "26.0.0".to_string(),
            tr_name: "Onaylı Koruyucu Model Uygulama ve İçe Aktarım Günlüğü".to_string(),
            tr_keywords: vec!["uygula", "onay", "kopya", "aktarım", "doğrulama"]
                .into_iter()
                .map(str::to_string)
                .collect(),
            en_name: "Approval-Bound Preserving Apply & Import Log".to_string(),
            en_keywords: vec!["apply", "approval", "clone", "import", "verification"]
                .into_iter()
                .map(str::to_string)
                .collect(),
            error_reasons: vec![
                "STALE_SOURCE".into(),
                "APPROVAL_MISMATCH".into(),
                "NATIVE_TABLE_IMPORT_REJECTED".into(),
            ],
        },
        Sap2000BilingualDiscoveryEntry {
            tool_name: "cemp_sap2000_mesh_and_loads".to_string(),
            oapi_signature: "FrameObj.SetLoadDistributed / SetLoadPoint / AreaObj.SetLoadUniform"
                .to_string(),
            min_build: "26.0.0".to_string(),
            tr_name: "Yayılı/Tekil Yükleme, Topoloji Denetimi ve Ağ İnceltme".to_string(),
            tr_keywords: vec![
                "yük", "yayılı", "döşeme", "ağ", "mesh", "bileşke", "topoloji",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            en_name: "Frame/Area Load Resultants, Topology Audit & Mesh Plan".to_string(),
            en_keywords: vec![
                "load",
                "distributed",
                "area",
                "mesh",
                "resultant",
                "topology",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            error_reasons: vec!["NEAR_MISS_JOINTS".into(), "DISCONNECTED_COMPONENT".into()],
        },
        Sap2000BilingualDiscoveryEntry {
            tool_name: "cemp_sap2000_native_design".to_string(),
            oapi_signature: "DesignSteel.StartDesign / DesignConcrete.StartDesign".to_string(),
            min_build: "26.0.0".to_string(),
            tr_name: "Çelik ve Betonarme Yerel Tasarım Kontrolü".to_string(),
            tr_keywords: vec![
                "çelik",
                "betonarme",
                "tasarım",
                "kapasite",
                "donatı",
                "yönetmelik",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            en_name: "Native Steel & Concrete Design Check".to_string(),
            en_keywords: vec![
                "steel",
                "concrete",
                "design",
                "utilization",
                "rebar",
                "code",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            error_reasons: vec![
                "STALE_DESIGN_SECTION_MISMATCH".into(),
                "UNSUPPORTED_CODE_OR_TIER".into(),
            ],
        },
        Sap2000BilingualDiscoveryEntry {
            tool_name: "cemp_sap2000_parametric_compare".to_string(),
            oapi_signature: "cemp.scientific.parameter_sensitivity_sweep.v1".to_string(),
            min_build: "26.0.0".to_string(),
            tr_name: "M11 Köken İzleme ve Parametrik Varyant Karşılaştırması".to_string(),
            tr_keywords: vec![
                "parametrik",
                "varyant",
                "karşılaştırma",
                "revizyon",
                "m11",
                "dask",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            en_name: "M11 Lineage & Bounded Parametric Comparison".to_string(),
            en_keywords: vec![
                "parametric",
                "variant",
                "comparison",
                "revision",
                "m11",
                "dask",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            error_reasons: vec![
                "BASELINE_HASH_MUTATED".into(),
                "DEPENDENT_RESULTS_STALE".into(),
            ],
        },
    ]
}

/// Searches the bilingual index by Turkish/English keyword, tool name, OAPI method, or error code.
pub fn search_sap2000_bilingual_discovery<'a>(
    index: &'a [Sap2000BilingualDiscoveryEntry],
    query: &str,
) -> Vec<&'a Sap2000BilingualDiscoveryEntry> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return index.iter().collect();
    }
    index
        .iter()
        .filter(|e| {
            e.tool_name.to_lowercase().contains(&q)
                || e.oapi_signature.to_lowercase().contains(&q)
                || e.tr_name.to_lowercase().contains(&q)
                || e.en_name.to_lowercase().contains(&q)
                || e.tr_keywords.iter().any(|k| k.to_lowercase().contains(&q))
                || e.en_keywords.iter().any(|k| k.to_lowercase().contains(&q))
                || e.error_reasons
                    .iter()
                    .any(|r| r.to_lowercase().contains(&q))
        })
        .collect()
}

/// Fixed fixture scale tier (`SAP-H10`).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Sap2000ScaleTier {
    Small,
    Medium,
    Large,
}

/// Recorded timing, memory, and payload metrics for a SAP2000 scale fixture.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000ScaleBenchmarkRecord {
    pub tier: Sap2000ScaleTier,
    pub object_count: usize,
    pub dof_count: usize,
    pub case_count: usize,
    pub result_rows: usize,
    pub cold_start_ms: u64,
    pub table_read_ms: u64,
    pub snapshot_ms: u64,
    pub apply_ms: u64,
    pub solve_ms: u64,
    pub extract_ms: u64,
    pub peak_memory_mb: f64,
    pub payload_bytes: usize,
    pub paging_or_offload_enabled: bool,
}

/// Budget thresholds enforced across small/medium/large fixtures (`SAP-H10`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000ScaleBudget {
    pub max_inline_payload_bytes: usize,
    pub max_cold_start_ms: u64,
    pub max_extract_ms: u64,
    pub max_memory_mb: f64,
}

impl Default for Sap2000ScaleBudget {
    fn default() -> Self {
        Self {
            max_inline_payload_bytes: 512 * 1024,
            max_cold_start_ms: 30_000,
            max_extract_ms: 20_000,
            max_memory_mb: 2048.0,
        }
    }
}

/// Aggregate scale benchmark evaluation result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000ScaleBenchmarkReport {
    pub within_budget: bool,
    pub violations: Vec<String>,
    pub evaluated_tiers: usize,
}

/// Validates scale benchmark records against payload caps, offload rules, and memory/time budgets.
pub fn evaluate_scale_benchmarks(
    records: &[Sap2000ScaleBenchmarkRecord],
    budget: &Sap2000ScaleBudget,
) -> Result<Sap2000ScaleBenchmarkReport, String> {
    if records.is_empty() {
        return Err("At least one scale benchmark record is required".to_string());
    }
    let mut violations = Vec::new();
    for r in records {
        if !r.peak_memory_mb.is_finite() || r.peak_memory_mb <= 0.0 {
            return Err(format!("Non-finite peak_memory_mb in tier {:?}", r.tier));
        }
        if r.cold_start_ms > budget.max_cold_start_ms {
            violations.push(format!(
                "{:?} cold_start_ms ({}) exceeded budget ({})",
                r.tier, r.cold_start_ms, budget.max_cold_start_ms
            ));
        }
        if r.extract_ms > budget.max_extract_ms {
            violations.push(format!(
                "{:?} extract_ms ({}) exceeded budget ({})",
                r.tier, r.extract_ms, budget.max_extract_ms
            ));
        }
        if r.peak_memory_mb > budget.max_memory_mb {
            violations.push(format!(
                "{:?} peak_memory_mb ({:.1}) exceeded budget ({:.1})",
                r.tier, r.peak_memory_mb, budget.max_memory_mb
            ));
        }
        if r.payload_bytes > budget.max_inline_payload_bytes && !r.paging_or_offload_enabled {
            violations.push(format!(
                "{:?} payload_bytes ({}) exceeds inline cap ({}) without paging/offload",
                r.tier, r.payload_bytes, budget.max_inline_payload_bytes
            ));
        }
    }

    Ok(Sap2000ScaleBenchmarkReport {
        within_budget: violations.is_empty(),
        violations,
        evaluated_tiers: records.len(),
    })
}

/// Windows x64 packaged-client readiness and dual-transport verification report (`SAP-H10`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000PackagingGateReport {
    pub platform: String,
    pub staged_worker_version: String,
    pub owned_session_launch_verified: bool,
    pub com_discovery_verified: bool,
    pub no_interactive_prompt_deadlock: bool,
    pub restart_recovery_verified: bool,
    pub stdio_and_streamable_http_parity: bool,
    pub workspace_contained_artifacts_verified: bool,
    pub gate_passed: bool,
    pub diagnostics: Vec<String>,
}

/// Evaluates Windows x64 packaging & runtime delivery invariants (`SAP-H10`).
#[allow(clippy::too_many_arguments)]
pub fn evaluate_sap2000_packaging_gate(
    platform: impl Into<String>,
    staged_worker_version: impl Into<String>,
    owned_session_launch_verified: bool,
    com_discovery_verified: bool,
    no_interactive_prompt_deadlock: bool,
    restart_recovery_verified: bool,
    stdio_and_streamable_http_parity: bool,
    workspace_contained_artifacts_verified: bool,
) -> Sap2000PackagingGateReport {
    let plat = platform.into();
    let ver = staged_worker_version.into();
    let mut diagnostics = Vec::new();
    if !plat.eq_ignore_ascii_case("windows-x86_64") {
        diagnostics.push(format!(
            "Unsupported packaging platform '{plat}'; requires windows-x86_64"
        ));
    }
    if ver.trim().is_empty() {
        diagnostics.push("Staged worker version is missing".to_string());
    }
    if !owned_session_launch_verified {
        diagnostics.push("Owned-session launch gate failed".to_string());
    }
    if !com_discovery_verified {
        diagnostics.push("COM discovery verification failed".to_string());
    }
    if !no_interactive_prompt_deadlock {
        diagnostics.push("Interactive prompt deadlock guard unverified".to_string());
    }
    if !restart_recovery_verified {
        diagnostics.push("Worker restart recovery unverified".to_string());
    }
    if !stdio_and_streamable_http_parity {
        diagnostics.push("stdio vs Streamable HTTP transport parity unverified".to_string());
    }
    if !workspace_contained_artifacts_verified {
        diagnostics
            .push("Workspace-contained visual/parametric artifact delivery unverified".to_string());
    }

    Sap2000PackagingGateReport {
        platform: plat,
        staged_worker_version: ver,
        owned_session_launch_verified,
        com_discovery_verified,
        no_interactive_prompt_deadlock,
        restart_recovery_verified,
        stdio_and_streamable_http_parity,
        workspace_contained_artifacts_verified,
        gate_passed: diagnostics.is_empty(),
        diagnostics,
    }
}
