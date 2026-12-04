//! End-to-end civil/structural workflow capability & acceptance matrix (`WF-00`).
//!
//! Maps bilingual (Turkish/English) civil engineering outcomes to CEMP MCP tools,
//! execution paths, host/license requirements, reproducible fixture inventories, and
//! honest evidence levels distinguishing framework/contract tests from live host runs.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

/// Honest verification/evidence tier for a workflow capability entry.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowEvidenceLevel {
    /// Verified via Rust/C# unit, contract, or mock-worker IPC tests without live CAD/SAP host.
    FrameworkTested,
    /// Verified end-to-end against an actual licensed local host application (AutoCAD/SAP2000).
    NativeVerified,
    /// Core read/query path works, while specific sub-objects or mutations are gated/omitted.
    PartiallySupported,
    /// Execution pauses and requests explicit engineering or file inputs before continuing.
    RequiresInput,
    /// Operation is blocked on operator action, license, or manual host setup.
    RequiresOperator,
    /// Host binary/COM/license was probed and is absent or blocked on the current environment.
    HostBlocked,
}

/// Execution route used by a workflow capability entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowExecutionMode {
    HeadlessRust,
    WorkerIpcMock,
    WorkerIpcLiveHost,
    HybridPreviewApply,
    HandoffOnly,
}

/// Single bilingual civil engineering outcome entry in the WF-00 capability matrix.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkflowOutcomeEntry {
    pub outcome_id: String,
    pub domain: String,
    pub title_tr: String,
    pub title_en: String,
    pub user_prompt_examples_tr: Vec<String>,
    pub user_prompt_examples_en: Vec<String>,
    pub mapped_tools: Vec<String>,
    pub best_execution_path: String,
    pub object_scope: String,
    pub input_formats: Vec<String>,
    pub supported_host_edition: String,
    pub required_extension_license: String,
    pub execution_mode: WorkflowExecutionMode,
    pub limits: Vec<String>,
    pub validation_method: String,
    pub evidence_id: String,
    pub evidence_level: WorkflowEvidenceLevel,
    pub api_present: bool,
    pub adapter_supported: bool,
    pub live_host_verified: bool,
}

/// Reproducible fixture specification tracked under WF-00.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkflowFixtureRecord {
    pub fixture_id: String,
    pub category: String,
    pub description: String,
    pub source_sha256: String,
    pub reference_inventory: Vec<String>,
    pub expected_out_of_scope: Vec<String>,
    pub verification_method: String,
}

/// Summary counts across the WF-00 capability matrix.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkflowCapabilityMatrixSummary {
    pub total_outcomes: usize,
    pub total_fixtures: usize,
    pub framework_tested_count: usize,
    pub native_verified_count: usize,
    pub partially_supported_count: usize,
    pub requires_input_count: usize,
    pub requires_operator_count: usize,
    pub host_blocked_count: usize,
}

/// Complete WF-00 workflow capability and fixture acceptance matrix.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkflowCapabilityMatrix {
    pub schema_version: String,
    pub entries: Vec<WorkflowOutcomeEntry>,
    pub fixtures: Vec<WorkflowFixtureRecord>,
}

/// Deterministic SHA-256 hex digest helper for canonical fixture seeds.
pub fn deterministic_fixture_sha256(seed: &str) -> String {
    let digest = Sha256::digest(seed.as_bytes());
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

/// Normalizes Turkish diacritics and casing to ASCII lowercase for bilingual matching.
pub fn fold_turkish_ascii(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            'ç' | 'Ç' => out.push('c'),
            'ğ' | 'Ğ' => out.push('g'),
            'ı' | 'İ' => out.push('i'),
            'ö' | 'Ö' => out.push('o'),
            'ş' | 'Ş' => out.push('s'),
            'ü' | 'Ü' => out.push('u'),
            other => {
                for lc in other.to_lowercase() {
                    out.push(lc);
                }
            }
        }
    }
    out
}

impl WorkflowCapabilityMatrix {
    /// Builds the baseline WF-00 matrix covering all 8 Section-4 scenarios plus core CAD/SAP tasks.
    pub fn build_baseline() -> Self {
        let entries = vec![
            WorkflowOutcomeEntry {
                outcome_id: "WF-OUTCOME-01-DWG-READ-TAKEOFF".to_string(),
                domain: "cad".to_string(),
                title_tr: "DWG/DXF oku, kolon ve elemanları say, eksik referansları raporla".to_string(),
                title_en: "Read DWG/DXF, count columns and elements, report missing XREFs".to_string(),
                user_prompt_examples_tr: vec![
                    "Bu DWG'de kolonları bul, kat ve kesite göre say, eksik referansları da göster.".to_string(),
                ],
                user_prompt_examples_en: vec![
                    "Read this DWG, count columns by story and section, and list missing XREFs.".to_string(),
                ],
                mapped_tools: vec![
                    "cemp_autocad_drawing_inspect".to_string(),
                    "cemp_autocad_query_entities".to_string(),
                    "cemp_autocad_annotations_and_blocks_inspect".to_string(),
                    "cemp_dxf_inspect".to_string(),
                    "cemp_dxf_query_entities".to_string(),
                    "cemp_dxf_quantity_preview".to_string(),
                ],
                best_execution_path: "AutoCAD read-only side-database/open-doc inspector for DWG; headless cemp-dxf for DXF".to_string(),
                object_scope: "Model space, paper space layouts, layers, block definitions, nested/rotated/mirrored block inserts, XREFs, text/dimensions".to_string(),
                input_formats: vec!["DWG".to_string(), "DXF".to_string()],
                supported_host_edition: "AutoCAD 2027 R26.0 (DWG) or Headless Rust (DXF)".to_string(),
                required_extension_license: "Licensed local AutoCAD 2027 for DWG; none for DXF".to_string(),
                execution_mode: WorkflowExecutionMode::WorkerIpcLiveHost,
                limits: vec![
                    "Password-protected or missing-enabler custom objects report explicit unavailability instead of silent omission.".to_string(),
                ],
                validation_method: "Scope-aware entity count reconciliation + nested transform verification + XREF graph check".to_string(),
                evidence_id: "WF-02-COVERAGE-MATRIX".to_string(),
                evidence_level: WorkflowEvidenceLevel::FrameworkTested,
                api_present: true,
                adapter_supported: true,
                live_host_verified: false,
            },
            WorkflowOutcomeEntry {
                outcome_id: "WF-OUTCOME-02-DRAFT-FOUNDATION-PDF".to_string(),
                domain: "cad".to_string(),
                title_tr: "Verilen aks ve ölçülerle 2B temel/kalıp planı çiz, pafta ve PDF hazırla".to_string(),
                title_en: "Draft 2D foundation/framing plan from grids and dimensions with layout and PDF".to_string(),
                user_prompt_examples_tr: vec![
                    "Verdiğim aks ve ölçülerle temel planını çiz, pafta ve PDF hazırla.".to_string(),
                ],
                user_prompt_examples_en: vec![
                    "Draft a foundation plan from these grids and dimensions, prepare a sheet and PDF.".to_string(),
                ],
                mapped_tools: vec![
                    "cemp_autocad_civil2d_preview".to_string(),
                    "cemp_autocad_civil2d_apply".to_string(),
                    "cemp_autocad_layout_viewport_preview".to_string(),
                    "cemp_autocad_layout_viewport_apply".to_string(),
                    "cemp_autocad_document_apply".to_string(),
                    "cemp_dxf_workflow".to_string(),
                ],
                best_execution_path: "Typed Civil2D/drawing-intent preview -> signed approval -> apply + reopen readback + PDF plot".to_string(),
                object_scope: "Structural grid axes, footings, tie beams, columns, dimension annotations, paper layouts, titleblock, PDF export".to_string(),
                input_formats: vec!["JSON intent".to_string(), "DWG".to_string(), "DXF".to_string()],
                supported_host_edition: "AutoCAD 2027 R26.0 / Headless DXF".to_string(),
                required_extension_license: "AutoCAD 2027 for native DWG/PDF plot; none for DXF draft".to_string(),
                execution_mode: WorkflowExecutionMode::HybridPreviewApply,
                limits: vec![
                    "Requires explicit units, grid spacing, and section/footing dimensions before apply.".to_string(),
                ],
                validation_method: "Reopen generated drawing, verify entities/layers/units, compare quantity table and PDF artifact hash".to_string(),
                evidence_id: "WF-03-DRAFT-DELIVERABLES".to_string(),
                evidence_level: WorkflowEvidenceLevel::FrameworkTested,
                api_present: true,
                adapter_supported: true,
                live_host_verified: false,
            },
            WorkflowOutcomeEntry {
                outcome_id: "WF-OUTCOME-03-ISOLATED-DWG-EDIT".to_string(),
                domain: "cad".to_string(),
                title_tr: "Mevcut paftada yalnızca seçili elemanları önizlemeli ve korumalı düzenle".to_string(),
                title_en: "Edit only targeted elements in an existing drawing via isolated preview/apply".to_string(),
                user_prompt_examples_tr: vec![
                    "Bu paftada yalnızca işaretlediğim kirişleri düzenle.".to_string(),
                ],
                user_prompt_examples_en: vec![
                    "Modify only the selected beams in this sheet and keep everything else untouched.".to_string(),
                ],
                mapped_tools: vec![
                    "cemp_autocad_select_and_filter".to_string(),
                    "cemp_autocad_edit_preview".to_string(),
                    "cemp_autocad_edit_apply".to_string(),
                    "cemp_autocad_qa_and_compare".to_string(),
                    "cemp_dxf_batch_preview".to_string(),
                    "cemp_dxf_batch_apply".to_string(),
                ],
                best_execution_path: "Target handle/layer filter -> signed preview bound to source SHA-256 -> isolated copy apply -> reopen QA compare".to_string(),
                object_scope: "Selected handles, layers, blocks, or layout entities with unrelated content preservation".to_string(),
                input_formats: vec!["DWG".to_string(), "DXF".to_string()],
                supported_host_edition: "AutoCAD 2027 R26.0 / Headless DXF".to_string(),
                required_extension_license: "AutoCAD 2027 for DWG; none for DXF".to_string(),
                execution_mode: WorkflowExecutionMode::HybridPreviewApply,
                limits: vec![
                    "Rejects stale source hash if drawing was modified between preview and apply.".to_string(),
                ],
                validation_method: "Verify source file byte-unchanged, changed handle delta, and untouched entity parity".to_string(),
                evidence_id: "WF-03-ISOLATED-REVISION".to_string(),
                evidence_level: WorkflowEvidenceLevel::FrameworkTested,
                api_present: true,
                adapter_supported: true,
                live_host_verified: false,
            },
            WorkflowOutcomeEntry {
                outcome_id: "WF-OUTCOME-04-SAP-TABLES-EDIT".to_string(),
                domain: "sap2000".to_string(),
                title_tr: "SAP2000 tablo verilerini getir ve kopya SDB üzerinde korumalı kesit düzenle".to_string(),
                title_en: "Query SAP2000 model tables and apply preserving section edits on an SDB clone".to_string(),
                user_prompt_examples_tr: vec![
                    "SAP2000 modelindeki kesit tablosunu getir, bu gruptaki elemanların kesitini değiştir.".to_string(),
                ],
                user_prompt_examples_en: vec![
                    "Fetch the frame section table from the SAP2000 model and update sections for this group.".to_string(),
                ],
                mapped_tools: vec![
                    "cemp_sap2000_table_query".to_string(),
                    "cemp_sap2000_edit_preview".to_string(),
                    "cemp_sap2000_edit_apply".to_string(),
                    "cemp_sap2000_revision_diff".to_string(),
                ],
                best_execution_path: "Supervised Rust-to-C# STA worker IPC table query -> signed edit preview -> isolated SDB clone apply -> second readback".to_string(),
                object_scope: "Allowlisted SAP2000 model definition tables and direct OAPI frame/area assignments".to_string(),
                input_formats: vec!["SDB".to_string()],
                supported_host_edition: "SAP2000 26.2.0.3006".to_string(),
                required_extension_license: "Licensed CSI SAP2000 26.2 OAPI".to_string(),
                execution_mode: WorkflowExecutionMode::WorkerIpcLiveHost,
                limits: vec![
                    "Edits invalidate prior analysis results explicitly; caller-supplied raw_rows mode is labeled as fixture data.".to_string(),
                ],
                validation_method: "Second fresh-session readback of edited clone + source SHA-256 unchanged check".to_string(),
                evidence_id: "WF-04-SAP-TABLES-EDIT".to_string(),
                evidence_level: WorkflowEvidenceLevel::FrameworkTested,
                api_present: true,
                adapter_supported: true,
                live_host_verified: false,
            },
            WorkflowOutcomeEntry {
                outcome_id: "WF-OUTCOME-05-DWG-TO-SAP-SOLVE".to_string(),
                domain: "m11".to_string(),
                title_tr: "DWG/DXF çiziminden onaylı analiz modeli kur, SAP2000'de çöz ve sonuçları bağla".to_string(),
                title_en: "Interpret DWG/DXF to M11 structural model, solve in SAP2000, and trace results".to_string(),
                user_prompt_examples_tr: vec![
                    "DWG'den bu katların analiz modelini oluştur ve onayladığım yüklerle çöz.".to_string(),
                ],
                user_prompt_examples_en: vec![
                    "Build the structural analysis model for these stories from DWG and solve with approved loads.".to_string(),
                ],
                mapped_tools: vec![
                    "cemp_m11_workflow_preview".to_string(),
                    "cemp_m11_workflow_apply".to_string(),
                    "cemp_m11_workflow_verify".to_string(),
                    "cemp_sap2000_model_preview".to_string(),
                    "cemp_sap2000_model_apply".to_string(),
                    "cemp_sap2000_analysis_run".to_string(),
                    "cemp_sap2000_results_extract".to_string(),
                ],
                best_execution_path: "CAD interpretation + connectivity audit -> M11 story/element spec -> SAP2000 native build/solve/readback -> canonical ID trace".to_string(),
                object_scope: "Grids, stories, columns, beams, shear walls, slabs, openings, supports, loads, combinations".to_string(),
                input_formats: vec!["DWG".to_string(), "DXF".to_string(), "SDB".to_string()],
                supported_host_edition: "AutoCAD 2027 + SAP2000 26.2.0.3006".to_string(),
                required_extension_license: "SAP2000 26.2 OAPI (Plus/Advanced/Ultimate per case type)".to_string(),
                execution_mode: WorkflowExecutionMode::HybridPreviewApply,
                limits: vec![
                    "Ambiguous geometry or missing loads/sections pause and batch questions before analytical model build.".to_string(),
                ],
                validation_method: "Plan/elevation continuity check + joint/member reconciliation + canonical ID traceability".to_string(),
                evidence_id: "WF-06-DWG-TO-SAP-BRIDGE".to_string(),
                evidence_level: WorkflowEvidenceLevel::FrameworkTested,
                api_present: true,
                adapter_supported: true,
                live_host_verified: false,
            },
            WorkflowOutcomeEntry {
                outcome_id: "WF-OUTCOME-06-PARAMETRIC-VARIANTS".to_string(),
                domain: "sap2000".to_string(),
                title_tr: "Aynı projede kesit veya bağlantı seçeneklerini izole varyantlarla karşılaştır".to_string(),
                title_en: "Compare section or connection variants in isolated native solves".to_string(),
                user_prompt_examples_tr: vec![
                    "Aynı projede iki kesit veya bağlantı seçeneğini karşılaştır.".to_string(),
                ],
                user_prompt_examples_en: vec![
                    "Compare two section or connection alternatives on the same baseline model.".to_string(),
                ],
                mapped_tools: vec![
                    "cemp_sap2000_parametric_compare".to_string(),
                    "cemp_sap2000_mesh_and_loads".to_string(),
                    "cemp_sap2000_case_and_convergence".to_string(),
                ],
                best_execution_path: "Baseline hash lock -> isolated clone variant solves -> comparable observation extraction -> H7/H9 comparison".to_string(),
                object_scope: "Baseline model + >=2 parametric or mesh variants with equivalent non-varied inputs".to_string(),
                input_formats: vec!["SDB".to_string(), "JSON variant spec".to_string()],
                supported_host_edition: "SAP2000 26.2.0.3006".to_string(),
                required_extension_license: "Licensed CSI SAP2000 26.2".to_string(),
                execution_mode: WorkflowExecutionMode::WorkerIpcLiveHost,
                limits: vec![
                    "Baseline SDB remains untouched; fixture-only metric comparisons are labeled explicitly.".to_string(),
                ],
                validation_method: "Baseline SHA-256 unchanged + comparable observation point alignment + variant SDB/result hashes".to_string(),
                evidence_id: "WF-05-VARIANTS".to_string(),
                evidence_level: WorkflowEvidenceLevel::FrameworkTested,
                api_present: true,
                adapter_supported: true,
                live_host_verified: false,
            },
            WorkflowOutcomeEntry {
                outcome_id: "WF-OUTCOME-07-SAP-DESIGN-CHECK".to_string(),
                domain: "sap2000".to_string(),
                title_tr: "Çelik ve betonarme tasarım kontrollerini çalıştır, belirleyici elemanları raporla".to_string(),
                title_en: "Run steel and concrete frame design checks and report governing members".to_string(),
                user_prompt_examples_tr: vec![
                    "Çelik ve betonarme tasarım kontrollerini çalıştır, belirleyici elemanları raporla.".to_string(),
                ],
                user_prompt_examples_en: vec![
                    "Run steel and concrete design checks and report the governing members and ratios.".to_string(),
                ],
                mapped_tools: vec![
                    "cemp_sap2000_native_design".to_string(),
                    "cemp_sap2000_case_and_convergence".to_string(),
                    "cemp_sap2000_results_extract".to_string(),
                ],
                best_execution_path: "Verify analysis revision freshness -> native steel/concrete design run -> governing summary readback".to_string(),
                object_scope: "Steel frame design (AISC/Eurocode) and concrete frame design (ACI/TS500/Eurocode) after verified analysis".to_string(),
                input_formats: vec!["SDB".to_string()],
                supported_host_edition: "SAP2000 26.2.0.3006".to_string(),
                required_extension_license: "Licensed CSI SAP2000 26.2 with Steel/Concrete Design modules".to_string(),
                execution_mode: WorkflowExecutionMode::WorkerIpcLiveHost,
                limits: vec![
                    "Refuses stale analysis results; benchmark summaries remain labeled as fixture_benchmark.".to_string(),
                ],
                validation_method: "Analysis revision hash match + design summary readback + CSI benchmark reference cross-check".to_string(),
                evidence_id: "WF-05-NATIVE-DESIGN".to_string(),
                evidence_level: WorkflowEvidenceLevel::FrameworkTested,
                api_present: true,
                adapter_supported: true,
                live_host_verified: false,
            },
            WorkflowOutcomeEntry {
                outcome_id: "WF-OUTCOME-08-PREFLIGHT-PARTIAL-HANDOFF".to_string(),
                domain: "core".to_string(),
                title_tr: "Eksik veri, XREF veya lisans engelini bildir, okunabilen kısmı çıkar ve devam ettir".to_string(),
                title_en: "Report blockers and missing inputs, extract partial scope, and resume when provided".to_string(),
                user_prompt_examples_tr: vec![
                    "Bu dosyayı okuyamıyorsan bana hangi veri lazım olduğunu söyle ve okuyabildiğin kısmı çıkar.".to_string(),
                ],
                user_prompt_examples_en: vec![
                    "If you cannot read all of this file, tell me what input is needed and return the readable partial scope.".to_string(),
                ],
                mapped_tools: vec![
                    "cemp_capabilities_search".to_string(),
                    "cemp_capability_describe".to_string(),
                    "cemp_system_info".to_string(),
                    "cemp_sap2000_capability_matrix".to_string(),
                    "cemp_autocad_status".to_string(),
                ],
                best_execution_path: "Preflight capability/host/input probe -> run safe read-only scope -> emit partial scope + batched input request + resume token".to_string(),
                object_scope: "Missing XREF, unsupported/proxy objects, unknown units, missing structural inputs, unavailable SAP tier, interrupted approvals".to_string(),
                input_formats: vec!["DWG".to_string(), "DXF".to_string(), "SDB".to_string(), "JSON".to_string()],
                supported_host_edition: "Cross-platform core + Windows host probes".to_string(),
                required_extension_license: "None for preflight and partial DXF/manifest reporting".to_string(),
                execution_mode: WorkflowExecutionMode::HeadlessRust,
                limits: vec![
                    "Partial results always display covered vs omitted scope before numbers are used.".to_string(),
                ],
                validation_method: "6-fixture blocker suite (missing XREF, proxy, unknown unit, missing input, SAP tier, interrupted approval) + resume check".to_string(),
                evidence_id: "WF-08-PREFLIGHT-HANDOFF".to_string(),
                evidence_level: WorkflowEvidenceLevel::FrameworkTested,
                api_present: true,
                adapter_supported: true,
                live_host_verified: false,
            },
            WorkflowOutcomeEntry {
                outcome_id: "WF-OUTCOME-09-RICHER-3D-CIVIL3D".to_string(),
                domain: "cad".to_string(),
                title_tr: "Dinamik blok, 3B katı/yüzey ve Civil 3D nesnelerini yetenek kapılı oku".to_string(),
                title_en: "Inspect dynamic blocks, 3D solids/meshes, and Civil 3D custom objects with capability gating".to_string(),
                user_prompt_examples_tr: vec![
                    "Dinamik blokları, 3B katıları ve Civil 3D nesnelerini veri kaybı olmadan incele.".to_string(),
                ],
                user_prompt_examples_en: vec![
                    "Query dynamic blocks, 3D solids, and Civil 3D objects without flattening 3D semantics.".to_string(),
                ],
                mapped_tools: vec![
                    "cemp_autocad_query_entities".to_string(),
                    "cemp_autocad_annotations_and_blocks_inspect".to_string(),
                    "cemp_autocad_measure_and_analyze".to_string(),
                ],
                best_execution_path: "Capability-gated worker read for dynamic properties, 3D bbox/volume, and Civil 3D proxy diagnostics".to_string(),
                object_scope: "Dynamic block properties, 3DSOLID/MESH/SURFACE, Civil 3D alignments/profiles/surfaces/corridors".to_string(),
                input_formats: vec!["DWG".to_string(), "DXF".to_string()],
                supported_host_edition: "AutoCAD 2027 R26.0 / Civil 3D enabler".to_string(),
                required_extension_license: "Civil 3D / Object Enabler required for native Civil 3D semantics".to_string(),
                execution_mode: WorkflowExecutionMode::WorkerIpcLiveHost,
                limits: vec![
                    "Never silently flattens 3D geometry to 2D; proxy objects report required product/enabler.".to_string(),
                ],
                validation_method: "Mixed 2D/3D non-collapse checks + dynamic property verification + proxy handoff diagnostics".to_string(),
                evidence_id: "WF-07-RICHER-COVERAGE".to_string(),
                evidence_level: WorkflowEvidenceLevel::PartiallySupported,
                api_present: true,
                adapter_supported: true,
                live_host_verified: false,
            },
        ];

        let fixtures = vec![
            WorkflowFixtureRecord {
                fixture_id: "FIX-DWG-2D-STRUCT".to_string(),
                category: "native_2d_dwg".to_string(),
                description: "2-story structural framing plan (grids, columns, beams, shear walls, slabs)".to_string(),
                source_sha256: deterministic_fixture_sha256("cemp.wf00.fixture.native_2d_dwg.v1"),
                reference_inventory: vec![
                    "grids:6".to_string(),
                    "columns:9".to_string(),
                    "beams:12".to_string(),
                    "shear_walls:2".to_string(),
                ],
                expected_out_of_scope: vec![],
                verification_method: "Entity count, layer membership, and coordinate reconciliation".to_string(),
            },
            WorkflowFixtureRecord {
                fixture_id: "FIX-DWG-NESTED-MIRRORED-DYN".to_string(),
                category: "nested_mirrored_dynamic_blocks".to_string(),
                description: "Nested rotated/mirrored block inserts and dynamic block visibility/stretch properties".to_string(),
                source_sha256: deterministic_fixture_sha256("cemp.wf00.fixture.nested_mirrored_dynamic.v1"),
                reference_inventory: vec![
                    "block_definitions:3".to_string(),
                    "nested_occurrences:6".to_string(),
                    "mirrored_inserts:2".to_string(),
                    "dynamic_props:4".to_string(),
                ],
                expected_out_of_scope: vec![],
                verification_method: "4x4 world transform composition + mirror flag + dynamic property readback".to_string(),
            },
            WorkflowFixtureRecord {
                fixture_id: "FIX-DWG-MULTILAYOUT-XREF".to_string(),
                category: "multi_layout_xref".to_string(),
                description: "Multi-layout DWG/DXF with resolved, unloaded, unresolved, and circular XREFs".to_string(),
                source_sha256: deterministic_fixture_sha256("cemp.wf00.fixture.multi_layout_xref.v1"),
                reference_inventory: vec![
                    "layouts:3".to_string(),
                    "xref_resolved:1".to_string(),
                    "xref_unresolved:1".to_string(),
                    "xref_circular:1".to_string(),
                ],
                expected_out_of_scope: vec!["unresolved_xref_entities".to_string()],
                verification_method: "XREF graph resolution state + layout viewport bounds + missing dependency notice".to_string(),
            },
            WorkflowFixtureRecord {
                fixture_id: "FIX-DWG-3D-AND-PROXY".to_string(),
                category: "standard_3d_and_proxy".to_string(),
                description: "Mixed 2D/3D solids/meshes and Civil 3D custom proxy objects".to_string(),
                source_sha256: deterministic_fixture_sha256("cemp.wf00.fixture.standard_3d_proxy.v1"),
                reference_inventory: vec![
                    "solid3d:2".to_string(),
                    "mesh3d:1".to_string(),
                    "civil3d_proxy:2".to_string(),
                ],
                expected_out_of_scope: vec!["native_civil3d_corridor_authoring_without_enabler".to_string()],
                verification_method: "Verify 3D Z-extents preserved and Civil 3D proxy reports enabler requirement".to_string(),
            },
            WorkflowFixtureRecord {
                fixture_id: "FIX-DWG-MALFORMED-PASSWORD".to_string(),
                category: "malformed_or_password_dwg".to_string(),
                description: "Corrupt header / password-protected drawing fixture for safe rejection".to_string(),
                source_sha256: deterministic_fixture_sha256("cemp.wf00.fixture.malformed_password.v1"),
                reference_inventory: vec!["unreadable_drawing:1".to_string()],
                expected_out_of_scope: vec!["all_entities_until_decrypted_or_repaired".to_string()],
                verification_method: "Structured error code + actionable recovery without hanging on modal dialogs".to_string(),
            },
            WorkflowFixtureRecord {
                fixture_id: "FIX-SDB-CLEAN-AND-COMPLEX".to_string(),
                category: "clean_and_complex_sdb".to_string(),
                description: "CSI benchmark portal frame and multi-story dual frame/shell SDB fixtures".to_string(),
                source_sha256: deterministic_fixture_sha256("cemp.wf00.fixture.sdb_clean_complex.v1"),
                reference_inventory: vec![
                    "joints:24".to_string(),
                    "frames:36".to_string(),
                    "areas:12".to_string(),
                    "load_cases:4".to_string(),
                ],
                expected_out_of_scope: vec![],
                verification_method: "Joint/frame/area count + table cross-check + static/modal/design benchmark checks".to_string(),
            },
            WorkflowFixtureRecord {
                fixture_id: "FIX-INCOMPLETE-ENGINEERING".to_string(),
                category: "incomplete_engineering_input".to_string(),
                description: "Drawing missing units, story heights, and section/load definitions".to_string(),
                source_sha256: deterministic_fixture_sha256("cemp.wf00.fixture.incomplete_input.v1"),
                reference_inventory: vec!["ambiguous_columns:4".to_string()],
                expected_out_of_scope: vec!["unverified_solver_solve".to_string()],
                verification_method: "Preflight returns batched missing-input questions + resumes on user submission".to_string(),
            },
        ];

        Self {
            schema_version: "cemp.wf00.capability_matrix.v1".to_string(),
            entries,
            fixtures,
        }
    }

    /// Validates uniqueness, SHA-256 format, and non-empty bilingual descriptions.
    pub fn validate(&self) -> Result<(), String> {
        if self.entries.is_empty() {
            return Err("WF-00 capability matrix cannot have empty entries".to_string());
        }
        let mut seen_outcomes = BTreeSet::new();
        for entry in &self.entries {
            if !seen_outcomes.insert(entry.outcome_id.as_str()) {
                return Err(format!("Duplicate WF-00 outcome_id '{}'", entry.outcome_id));
            }
            if entry.title_tr.trim().is_empty() || entry.title_en.trim().is_empty() {
                return Err(format!(
                    "WF-00 entry '{}' must have non-empty Turkish and English titles",
                    entry.outcome_id
                ));
            }
            if entry.mapped_tools.is_empty() {
                return Err(format!(
                    "WF-00 entry '{}' must map to at least one MCP tool",
                    entry.outcome_id
                ));
            }
            if entry.live_host_verified
                && entry.evidence_level != WorkflowEvidenceLevel::NativeVerified
            {
                return Err(format!(
                    "WF-00 entry '{}' marks live_host_verified=true without NativeVerified level",
                    entry.outcome_id
                ));
            }
        }

        let mut seen_fixtures = BTreeSet::new();
        for fix in &self.fixtures {
            if !seen_fixtures.insert(fix.fixture_id.as_str()) {
                return Err(format!("Duplicate WF-00 fixture_id '{}'", fix.fixture_id));
            }
            if fix.source_sha256.len() != 64
                || !fix.source_sha256.chars().all(|c| c.is_ascii_hexdigit())
            {
                return Err(format!(
                    "WF-00 fixture '{}' has invalid sha256 '{}'",
                    fix.fixture_id, fix.source_sha256
                ));
            }
            if fix.reference_inventory.is_empty() {
                return Err(format!(
                    "WF-00 fixture '{}' must declare reference_inventory",
                    fix.fixture_id
                ));
            }
        }
        Ok(())
    }

    /// Computes summary counts across all matrix entries and fixtures.
    pub fn summary(&self) -> WorkflowCapabilityMatrixSummary {
        let mut s = WorkflowCapabilityMatrixSummary {
            total_outcomes: self.entries.len(),
            total_fixtures: self.fixtures.len(),
            framework_tested_count: 0,
            native_verified_count: 0,
            partially_supported_count: 0,
            requires_input_count: 0,
            requires_operator_count: 0,
            host_blocked_count: 0,
        };
        for e in &self.entries {
            match e.evidence_level {
                WorkflowEvidenceLevel::FrameworkTested => s.framework_tested_count += 1,
                WorkflowEvidenceLevel::NativeVerified => s.native_verified_count += 1,
                WorkflowEvidenceLevel::PartiallySupported => s.partially_supported_count += 1,
                WorkflowEvidenceLevel::RequiresInput => s.requires_input_count += 1,
                WorkflowEvidenceLevel::RequiresOperator => s.requires_operator_count += 1,
                WorkflowEvidenceLevel::HostBlocked => s.host_blocked_count += 1,
            }
        }
        s
    }

    /// Deterministic bilingual search over outcomes using Turkish-folded tokens.
    pub fn search(&self, query: &str) -> Vec<&WorkflowOutcomeEntry> {
        let tokens: Vec<String> = fold_turkish_ascii(query)
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-')
            .filter(|t| t.len() >= 2)
            .map(str::to_string)
            .collect();
        if tokens.is_empty() {
            return self.entries.iter().collect();
        }
        let mut scored: Vec<(usize, &WorkflowOutcomeEntry)> = self
            .entries
            .iter()
            .filter_map(|entry| {
                let blob = fold_turkish_ascii(&format!(
                    "{} {} {} {} {} {} {}",
                    entry.outcome_id,
                    entry.domain,
                    entry.title_tr,
                    entry.title_en,
                    entry.user_prompt_examples_tr.join(" "),
                    entry.user_prompt_examples_en.join(" "),
                    entry.mapped_tools.join(" ")
                ));
                let hits = tokens
                    .iter()
                    .filter(|tok| blob.contains(tok.as_str()))
                    .count();
                if hits > 0 {
                    Some((hits, entry))
                } else {
                    None
                }
            })
            .collect();
        scored.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.outcome_id.cmp(&b.1.outcome_id))
        });
        scored.into_iter().map(|(_, e)| e).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn baseline_matrix_validates_and_matches_bilingual_queries() {
        let matrix = WorkflowCapabilityMatrix::build_baseline();
        matrix
            .validate()
            .expect("baseline WF-00 matrix must validate");
        assert!(matrix.entries.len() >= 8);
        assert!(matrix.fixtures.len() >= 7);

        let tr_col = matrix.search("kolonları say eksik referans");
        assert!(!tr_col.is_empty());
        assert_eq!(tr_col[0].outcome_id, "WF-OUTCOME-01-DWG-READ-TAKEOFF");

        let tr_sap = matrix.search("kesit tablosunu getir");
        assert!(!tr_sap.is_empty());
        assert_eq!(tr_sap[0].outcome_id, "WF-OUTCOME-04-SAP-TABLES-EDIT");

        let en_design = matrix.search("steel concrete design governing");
        assert!(!en_design.is_empty());
        assert_eq!(en_design[0].outcome_id, "WF-OUTCOME-07-SAP-DESIGN-CHECK");
    }
}
