# Milestone H7 — MCP Tool Catalog Consolidation, Profiles & Dynamic Discovery Acceptance Record

- **Milestone:** `H7` (`MCP-002` in `CEMP_HARDENING_ROADMAP.md`)
- **Date:** 2026-11-20
- **Repository:** `berkaycari/civil-engineering-mcp-platform` (`main`)
- **Starting Baseline (`H6` Accepted):** `4d1fe8b`
- **Status:** **IMPLEMENTED & VERIFIED**

---

## 1. Summary & Architectural Outcomes

Milestone `H7` eliminates full-catalog MCP `ListTools` schema bloat (`646,797` JSON bytes / `~161,700` estimated tokens across `61` tools) by adding shared profile governance contracts, strict schema hardening across all tool DTOs, a consolidated `61`-tool / `342`-operation platform catalog, selective startup/session `McpProfile` filtering, dynamic read/activate discovery tools (`cemp_capabilities_search`, `cemp_capability_describe`), and live MCP `notifications/tools/list_changed` delivery.

In default minimal/discovery startup (`--profiles minimal` or `CEMP_MCP_PROFILES=core`), `ListTools` exposes `5` tools totaling `5,359` JSON bytes (`~1,340` estimated tokens), achieving a **99% schema token reduction** relative to the unfiltered `61`-tool catalog while keeping all `342` discrete operations searchable and dynamically activatable within the same MCP session.

---

## 2. Implemented Deliverables

| Area | Implemented Behavior | Primary Files / Symbols |
| :--- | :--- | :--- |
| **Shared Profile & Catalog Contracts** | Added `McpProfile` (`core`, `cad`, `excel`, `rfem`, `sap2000`, `schedule`, `python`, `dask` with domain aliases plus `all`/`*`/`full`/`minimal`/`discovery`), `ToolRiskClass` (`RO`, `PRV`, `MUT`, `ANL`, `EXP`), `parse_permission_scope`, `OperationDescriptor`, `ToolCatalogMetadata`, `ProfileSummary`, and `ProfileTokenBudgetMetrics`; derived `schemars::JsonSchema` on `PermissionScope` | `crates/cemp-adapter-api/src/catalog.rs`, `crates/cemp-adapter-api/src/lib.rs` |
| **Strict Schemas & Typed DXF Mutation Schema** | Added `#[serde(deny_unknown_fields)]` across all MCP tool parameter and approval token structs so generated JSON Schemas set `"additionalProperties": false` and runtime deserialization rejects unknown fields with `-32602`; derived `JsonSchema` on `DxfVertex2D`, `DxfDimensionSubtype`, and `DxfMutationOp` and annotated `DxfBatchPreviewParams.operations` / `DxfBatchApplyParams.operations` with `#[schemars(with = "Vec<DxfMutationOp>")]`; explicitly rejected unexpected arguments on parameterless `cemp_system_info` inside `CempServer::call_tool` | `crates/cemp-dxf/src/{cad_model.rs, mutation.rs}`, `apps/cemp-mcp/src/{lib.rs, tools.rs, tools_cad_h3.rs}`, `apps/cemp-mcp/src/workers/rfem.rs`, `apps/cemp-mcp/src/workflows/{autocad.rs, autocad_h3.rs, verification.rs}` |
| **Consolidated Catalog & Discovery Engine** | Cataloged all `61` router tools and `342` globally unique `OperationDescriptor` entries (>240 requirement) across the 8 `McpProfile`s; implemented `resolve_initial_profiles_from_env`, `compute_token_budget`, `build_profile_summaries`, `verify_catalog_against_router`, `handle_capabilities_search`, and `handle_capability_describe` | `apps/cemp-mcp/src/catalog.rs` |
| **Server Routing, Profiles & `notifications/tools/list_changed`** | Exposed `cemp_capabilities_search` and `cemp_capability_describe`; replaced `#[tool_handler]` with explicit `ServerHandler::{get_info, list_tools, call_tool}` advertising `.enable_tool_list_changed()`; added `--profiles` / `CEMP_MCP_PROFILES` CLI & env startup parsing with fail-closed startup exit on invalid profile strings; enforced active-profile call gating (`-32602` naming owning profile when inactive); emitted `Peer::notify_tool_list_changed()` whenever session profiles change | `apps/cemp-mcp/src/lib.rs`, `apps/cemp-mcp/src/main.rs` |
| **Test Coverage** | Updated `59 -> 61` tool assertions and `listChanged: true` check in stdio handshake tests; added `h7_catalog_discovery_profiles_test.rs` testing 1:1 catalog/router parity, `>240` unique ops, `additionalProperties: false` + `DxfMutationOp` variants, runtime `-32602` checks, `>85%` token reduction, async duplex `ClientHandler::on_tool_list_changed`, and real compiled subprocess `--profiles` / `CEMP_MCP_PROFILES` + `notifications/tools/list_changed` E2E | `apps/cemp-mcp/tests/{stdio_handshake_test.rs, m78_mcp_e2e_stdio_test.rs, h7_catalog_discovery_profiles_test.rs}` |

---

## 3. Catalog Inventory & Measured Token Budget Metrics

- **Catalog Totals:** `61` top-level tools, `342` unique `OperationDescriptor` entries.
- **Always-Loaded Tools (`ALWAYS_LOADED_TOOLS`):** `cemp_system_info`, `cemp_capabilities_search`, `cemp_capability_describe` (`always_loaded: true`, `profile: McpProfile::Core`). These `3` tools remain visible even when all profiles are disabled (`BTreeSet::new()`).
- **Per-Profile Tool Counts:**
  - `Core`: `5` tools (`3` always-loaded + `cemp_project_init`, `cemp_manifest_verify`)
  - `Cad`: `19` tools (DXF & AutoCAD inspection/query/quantity/batch/edit/document/workflow)
  - `Excel`: `8` tools (`cemp_excel_*`)
  - `Rfem`: `15` tools (`cemp_rfem_*` + `cemp_structural_verify`)
  - `Sap2000`: `4` tools (`cemp_sap2000_*`)
  - `Schedule`: `7` tools (`cemp_schedule_*`)
  - `Python`: `3` tools (`cemp_python_*`)
  - `Dask`: `0` top-level `cemp_dask_*` tools in `H7` (deferred to `H8`; cross-cutting DASK-relevant tools carry `"dask"` tags for discovery)
- **Measured `ListTools` Schema Budget (`selective_profiles_and_token_budget_reduction_exceeds_85_percent`):**
  - Full catalog (`all`, `61` tools): `646,797` JSON bytes (`161,700` estimated tokens via `bytes.div_ceil(4)`)
  - `core` / `minimal` (`5` tools): `5,359` JSON bytes (`1,340` estimated tokens) -> **`99%` reduction** (`99% > 85%` target)

---

## 4. Verification Evidence (Post-Final Edit)

| Gate | Command | Result |
| :--- | :--- | :--- |
| Formatting | `cargo fmt --check` | Passed (exit `0`) |
| Workspace Check | `cargo check --workspace --all-targets` | Passed (`0` errors, `0` warnings) |
| Clippy | `cargo clippy --workspace --all-targets -- -D warnings` | Passed (`0` errors, `0` warnings) |
| H7 Dedicated Suite | `cargo test -p cemp-mcp --test h7_catalog_discovery_profiles_test -- --nocapture` | Passed (`5/5` tests) |
| Full Debug Workspace Tests | `cargo test --workspace --all-targets` | Passed (`542` passed, `0` failed, `1` ignored `h3_live_autocad2027_smoke`) |
| Full Release Workspace Tests & Doc-Tests | `cargo test --workspace --release --target-dir target/release-verify` | Passed (`547` passed = `542` unit/integration tests + `5` doc-tests, `0` failed, `1` ignored `h3_live_autocad2027_smoke`) |
| Diff Hygiene | `git diff --check` | Passed (exit `0`, no whitespace errors) |

---

## 5. Known Limitations & Notes

- **Locked `target/release/cemp-mcp.exe` During Test Run:** Running `cargo test --workspace --release` against the default `target/` directory failed at link-time removal with Windows `os error 5` (`Access is denied`) because an active IDE/host MCP server process (`cemp-mcp.exe`) held a file lock on that executable. Running `cargo test --workspace --release --target-dir target/release-verify` compiled and executed the complete workspace `--release` suite and doc-tests cleanly (`target/release-verify` was removed after verification).
- **DASK Top-Level Tools (`H8`):** `McpProfile::Dask` is registered and searchable across tagged CAD/Excel/RFEM capabilities, while dedicated `cemp_dask_*` MCP tools remain scheduled for Milestone `H8`.
- **Dynamic Unsafe Execution Out of Scope:** Arbitrary dynamic code execution (`call_tool(any_code)`) remains explicitly excluded; all tool dispatch stays typed, static, and validated against `#[serde(deny_unknown_fields)]` schemas.
