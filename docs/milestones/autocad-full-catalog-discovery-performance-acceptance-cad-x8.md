# CAD-X8 Acceptance Record — Full Catalog Integration, Discovery Corpus, Performance & Regression Gates

- **Milestone:** `CAD-X8`
- **Status:** Completed and verified
- **Date:** `2026-11-22`
- **Branch:** `main` (parent baseline commit `88fd76f`)
- **Roadmap Reference:** [CEMP_AUTOCAD_MCP_UPGRADE_ROADMAP.md](../../CEMP_AUTOCAD_MCP_UPGRADE_ROADMAP.md)

## 1. Delivered Scope (Full `CAD-X1`..`CAD-X7` Consolidation & Discovery Search Upgrade)

`CAD-X8` finalized full integration across all **90 new logical AutoCAD/DXF 2D operations (`#01`–`#90`)** alongside baseline CEMP tools and verified capability discovery, schema token budgeting, security invariants, and regression gates:

### A. Catalog Consolidation & Token Budget
- **Total Top-Level Consolidated MCP Tools (`apps/cemp-mcp/src/catalog.rs`):** **`78` tools** (exact 1:1 parity verified via `catalog::verify_catalog_against_router`).
- **Total Indexed Sub-Operations Across All Profiles:** **`617` operations** (of which all unique `cemp_autocad_*` operations total $\ge 124$, covering all baseline + `#01`–`#90` logical capabilities).
- **Negotiated AutoCAD Worker IPC Capabilities:** **`21` capabilities** (`WorkerProtocolConstants` / `apps/cemp-mcp/src/workers/autocad.rs`).
- **Startup Schema Token Budget (`minimal` / `Core` profile):**
  - Observed test output (`selective_profiles_and_token_budget_reduction_exceeds_85_percent`):
    - `active_tools = 5` (`5,359` bytes, **`1,340` estimated tokens < `1,500`**)
    - `total_tools = 78` (`870,284` bytes, **`217,571` estimated tokens**)
    - **`schema_token_reduction_percent = 99%`** (`> 85%` requirement exceeded).

### B. Natural-Language Discovery Scorer & 10-Query Benchmark Corpus
Upgraded `normalize_search_token`, `is_search_stopword`, `tokenize_query`, and `score_tool_and_ops` in `apps/cemp-mcp/src/catalog.rs`:
- **Stop-Word Filtering:** Strips English & Turkish filler tokens (`a`, `an`, `the`, `two`, `all`, `to`, `in`, `on`, `of`, `for`, `and`, `or`, `with`, `from`, `into`, `by`, `bir`, `iki`, `tum`, `ve`).
- **Plural / Inflection Stemming:** Normalizes `layers -> layer`, `lines -> line`, `columns -> column`, `revisions -> revision`, `layouts -> layout`, `polylines -> polyline`, `dimensions -> dimension`, `duplicates -> duplicate`, `clouds -> cloud`, `exports -> export`, etc.
- **Intent Tie-Breaking & Operation-Level Ranking:** Scores individual `OperationDescriptor` items by matched query tokens + exact tag hits and aligns `export` queries with deliverable-export tools (`registers_manifest_artifact = true`) while defaulting general authoring queries to safe preview tools (`ToolRiskClass::PreviewCompute`).

All **10 benchmark natural-language discovery queries** in `cad_x8_natural_language_discovery_corpus_and_operation_count_verification` rank the exact target tool and operation at rank #1:

| # | Benchmark Query | Top Ranked Tool | Top Ranked Operation ID |
|---:|---|---|---|
| 1 | `"rename a layer"` | `cemp_autocad_layer_style_preview` | `autocad.layer_style.preview.layer_rename` |
| 2 | `"merge two layers"` | `cemp_autocad_layer_style_preview` | `autocad.layer_style.preview.layer_merge` |
| 3 | `"find duplicate lines"` | `cemp_autocad_edit_preview` | `autocad.edit.preview.overkill_and_snap_endpoints` |
| 4 | `"trim geometry"` | `cemp_autocad_edit_preview` | `autocad.edit.preview.trim_curves` |
| 5 | `"create a revision cloud"` | `cemp_autocad_edit_preview` | `autocad.edit.preview.create_revision_cloud` |
| 6 | `"dimension all columns"` | `cemp_autocad_edit_preview` | `autocad.edit.preview.create_dimension_chain_or_baseline` |
| 7 | `"measure closed polyline area"` | `cemp_autocad_measure_and_analyze` | `autocad.drawing.measure_and_analyze.measure_area_and_perimeter` |
| 8 | `"compare two drawing revisions"` | `cemp_autocad_qa_and_compare` | `autocad.drawing.qa_and_compare.drawing_diff_revisions` |
| 9 | `"generate a column grid"` | `cemp_autocad_civil2d_preview` | `autocad.civil2d.preview.structural_grid_generate` |
| 10 | `"export all layouts to PDF"` | `cemp_autocad_layout_viewport_apply` | `autocad.layout_viewport.apply.batch_plot_multi_layout_pdf` |

### C. Security & Static Arbitrary-Execution Gates
- Verified via workspace grep that zero `SendCommand`, AutoLISP execution, or COM `GetActiveObject` paths exist in `crates/cemp-adapter-api`, `crates/cemp-dxf`, or `apps/cemp-mcp`; all process launches use allowlisted supervised workers (`cemp-adapter-api/src/containment.rs`).

## 2. Verification Summary Across Full Suite

- **Formatting & Clippy:** `cargo fmt --all -- --check` passed; `cargo clippy --workspace --all-targets -- -D warnings` passed with `0` warnings; `git diff --check` exited cleanly (`0`).
- **.NET 10 Solution (`workers/autocad-dotnet`):** Release build `0` warnings / `0` errors; **`35/35` `Cemp.AutoCad.Tests` suites passed**.
- **Rust Workspace Debug (`cargo test --workspace --all-targets`):** **`577` passed, `0` failed** (`8` `#[ignore]` live AutoCAD smoke tests).
- **Rust Workspace Release + Live AutoCAD 2027:** **`582` release tests + `8/8` live AutoCAD 2027 `accoreconsole.exe` smoke tests = `590` passed, `0` failed**.
- **Catalog Discovery & Profile Parity Tests (`h7_catalog_discovery_profiles_test`):** **`6/6` passed**, including `cad_x8_natural_language_discovery_corpus_and_operation_count_verification` and `strict_json_schemas_and_runtime_unknown_field_rejection` across all 78 tools.
