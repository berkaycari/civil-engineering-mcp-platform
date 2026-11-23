# Milestone Acceptance Record — M7.7: MCP Tool Integration & Security

- **Milestone:** `M7.7` — MCP Tool Integration & Security
- **Status:** Accepted (Offline Functional, Protocol & Security Suite Verified; Live Primavera P6 Software & Oracle XSDs Not Present in Environment)
- **Branch:** `main`
- **Primary Crate:** `apps/cemp-mcp`

---

## 1. Delivered Scope

1. **Thin Scheduling & Primavera Orchestration Layer** (`apps/cemp-mcp/src/workflows/scheduling/`):
   - **`mod.rs`**: Shared MCP envelope (`SchedulingToolResponse`, `cemp.mcp.scheduling.response.v1`), boxed error carrier (`SchedulingToolError` wrapping `SchedulingToolErrorData`), `SchedulingOutcomeKind`, `SchedulingErrorKind`, `SchedulingDiagnostic`, `SchedulingProvenanceSummary`, `SchedulingMcpLimits`, workspace path containment (`validate_workspace_relative_input`, `resolve_safe_read_file`, `resolve_safe_write_file`), streamed bounded file reads (`read_bounded_workspace_bytes`), request JSON depth/size and entity collection guards (`enforce_request_bounds`, `enforce_model_collection_limits`), response size bounding (`encode_tool_outcome`), and `build_provenance_summary` always enforcing `engineering_checked: false`.
   - **`build_and_validate.rs`**:
     - `build_and_calculate_schedule`: accepts inline `ScheduleModel` or workspace-contained JSON file, enforces structural validation, and executes deterministic M7.2 CPM scheduling plus optional M7.3 budget/cash-flow computation with explicit `CostAmount::Unknown` vs zero semantics. Zero workspace disk writes.
     - `validate_schedule_model`: strictly separates structural schema validation, CPM/cost feasibility, M7.4 human-review / `export_eligible` status, and Primavera XER/PMXML export compatibility checks (`engineering_checked: false`). Zero workspace disk writes.
   - **`primavera.rs`**:
     - `export_primavera_file`: version-aware (`20.12`..`24.12` via `parse_mcp_primavera_version`), format-separated (`xer` vs native Oracle `<APIBusinessObjects>` `pmxml`), defaulting `authorization_policy` to `ExportAuthorizationPolicy::RequireHumanReview`, enforcing M7.4 cryptographic approval and `cemp_primavera::write_export_artifact_atomic` non-destructive writes (`overwrite_authorized`, protected source/template paths, post-write SHA-256 verification). Never emits `ImportReady` offline.
     - `read_and_audit_schedule`: bounded `.xer` parse, audit, and canonical `ScheduleModel` mapping (`Draft`), rejecting multi-project XER inputs without explicit `selected_project_id` (`project_selection_required`), isolating pre-calculated P6 dates/floats from `ScheduleModel.calculation_results`, and placing optional M7.2 recalculation cleanly into `recalculated_cpm`.
   - **`scenario_and_compare.rs`**:
     - `simulate_what_if_scenario`: clones baseline read-only, increments revision, clears prior human-review authorization (`Draft`), applies typed `ScenarioChange` mutations in memory, recomputes CPM/cost deltas without modifying baseline files on disk.
     - `compare_schedules`: deterministic entity ID-based structural diff plus optional CPM date/float/critical-path deltas and M7.3 monetary deltas preserving `CostAmount::Unknown` vs zero.
2. **MCP Server Registration & Transport Hardening**:
   - Exported `workflows::scheduling` via `apps/cemp-mcp/src/workflows/mod.rs` and registered all six tools on `CempServer` in `apps/cemp-mcp/src/lib.rs` (bringing total registered MCP tools from `30` to `36`).
   - Hardened `CempStdioTransport::receive` (`apps/cemp-mcp/src/stdio_transport.rs`) with `MAX_MCP_JSONRPC_LINE_BYTES` (`16 MiB`) and iterative JSON nesting depth pre-scan (`MAX_MCP_JSONRPC_DEPTH = 64`), returning non-panicking JSON-RPC `-32600` (`InvalidRequest`) errors on oversized or overly deep frames.
   - Updated `apps/cemp-mcp/tests/stdio_handshake_test.rs` to assert all `36` tools over live stdio subprocess `tools/list`, including all 6 M7.7 tools alongside existing DXF/RFEM/AutoCAD tools.
3. **Integration Test Suite** (`apps/cemp-mcp/tests/scheduling_mcp_tests.rs`):
   - Added 8 comprehensive end-to-end MCP tests (`m77_01`–`m77_08`) covering tool schema discovery, malformed parameter & stdio depth/size limits, CPM calculation & cycle rejection with unknown-cost preservation, separated validation authority layers, M7.4 human-review gating + XER/PMXML export + path traversal / source-overwrite protection, multi-project XER isolation, baseline immutability in what-if scenarios + schedule comparison, and JSON depth / collection / response byte limits.
4. **Documentation**:
   - [CEMP MCP Scheduling & Primavera Tools Architecture](../architecture/cemp-mcp-scheduling-tools.md)
   - [CEMP MCP Scheduling Security Boundaries](../architecture/cemp-mcp-scheduling-security.md)
   - [M7 Primavera P6 Milestone Plan](./primavera-p6-milestone-plan-m7.md)
   - [ROADMAP](../../ROADMAP.md)

---

## 2. Quality Gates & Measured Offline Evidence

All checks ran locally on `main` after final code/test edits (no `git push`, no GitHub Actions CI triggered):

- `cargo fmt --all -- --check`: passed.
- `cargo check --workspace --all-targets`: passed.
- `cargo clippy --workspace --all-targets -- -D warnings`: passed (zero warnings).
- `cargo test --workspace --all-targets`: passed — `420` tests passed across `62` test binaries/suites (`0` failed, `0` ignored), including `scheduling_mcp_tests` (`8` passed, `0` failed), `stdio_handshake_test` (`3` passed, `0` failed), `mcp_protocol_test` (`1` passed, `0` failed), and all `cemp-schedule` and `cemp-primavera` suites.
- `cargo test --workspace --release`: passed — `422` tests passed across `73` runners (including doc-tests; `0` failed, `0` ignored).
- `graphify update .`: updated local knowledge graph (`7930` nodes, `20360` edges, `290` communities).
- `git diff --check`: passed (zero whitespace/conflict errors).

---

## 3. Known Limitations & Unverified Boundaries

- **Live Primavera P6 Import & Execution NOT Verified Offline:** Oracle Primavera P6 desktop/EPPM software, genuine P6 XER templates, proprietary P6 XER trailer/checksum rules, and Oracle's copyrighted PMXML `.xsd` schema files are **not** present in this offline environment. Accordingly, `export_primavera_file` never emits `ImportReady` offline (`StructurallyVerifiedSyntheticOnly` or `PreviewDiagnosticOnly` only), and real Primavera P6 round-trip / multi-platform CI validation remains deferred to `M7.8`.
- **Disabled Non-Scope Capabilities:** Live P6 COM/database/REST integration (`M7.8`) and Python worker / external OCR / LLM document extraction (`M8`) are out of scope and absent from `apps/cemp-mcp`.
