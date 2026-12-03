# Primavera P6-H7 Desktop, MCP Discoverability, Scale, and Release Readiness Acceptance Record

**Status:** Accepted  
**Milestone:** P6-H7 — Desktop Status, Bilingual MCP Discoverability, Paging, Cancellation & Release Gates  
**Workspace Crates Modified:** `apps/cemp-mcp`, `crates/cemp-primavera`

## 1. Delivered Scope

- **Desktop Capability & Exchange Summary (`apps/cemp-mcp/src/desktop_introspection.rs`):**
  - Added `PrimaveraDesktopStatusSummary` and `build_primavera_desktop_status_summary`, explicitly separating `Primavera P6 Professional Local File Exchange (XER / PMXML)` from `Primavera P6 EPPM REST Adapter (disabled by default; unverified offline)`, exposing P6 Professional install/build info, offline file capabilities, last trusted XSD status, live host verification status, and the 5-step guided operator file-exchange workflow.
- **Bilingual Turkish / English MCP Discoverability (`apps/cemp-mcp/src/catalog.rs`):**
  - Enriched the 7 `McpProfile::Schedule` catalog entries with Turkish and English search terms (`xer audit`, `duplicate activity`, `baseline variance`, `schedule health`, `update`, `reporting`, `xer denetim`, `mukerrer aktivite`, `temel sapma`, `program sagligi`, `guncelleme`, `raporlama`, `is programi`).
- **Paging, Hash-Verified Offload, Cancellation & Release Gates (`apps/cemp-mcp/src/workflows/p6_h7_release.rs`):**
  - Added bounded `paginate_schedule_items`, workspace-safe `write_hash_verified_artifact_ref` / `verify_hash_verified_artifact_ref`, cooperative `StageCancellationGuard` / `check_stage_boundary`, and `evaluate_p6_release_readiness_gates`.
- **CPM Stack-Safety Hardening (`crates/cemp-schedule/src/cpm.rs`):**
  - Converted critical-path enumeration (`dfs_critical_paths`) from call-stack recursion to an explicit heap-allocated frame stack so 10,000+ node single-chain schedules execute safely without overflowing Windows worker thread stacks.
- **Verification Suites:**
  - `crates/cemp-primavera/tests/p6_h7_scale_and_release_readiness_tests.rs`: CPM + strict XER export + strict XER ingest/audit across 100, 1,000, 5,000, and 10,000 activities with enterprise CostAccounts/Resources/WBS dictionaries, plus malformed/oversized input bounds.
  - `apps/cemp-mcp/tests/p6_h7_desktop_mcp_release_test.rs`: Desktop status summary, Turkish/English schedule catalog search, live loopback Streamable HTTP `cemp_schedule_xer_audit` call, paging, offloaded hash references, cancellation boundary, and truthful offline release gate classification.

## 2. Verification Summary

- `cargo fmt --all -- --check` — passed
- `cargo check --workspace --all-targets` — passed
- `cargo clippy --workspace --all-targets -- -D warnings` — passed
- `cargo test -p cemp-primavera --test p6_h7_scale_and_release_readiness_tests` — passed
- `cargo test -p cemp-mcp --test p6_h7_desktop_mcp_release_test --test catalog_discovery_profiles_test` — passed
- `git diff --check` — passed

## 3. Explicit Scope Boundaries

- `release_candidate_ready_for_file_exchange` passes for offline XER/PMXML/CPM workflows; `release_candidate_ready_for_live_host_claims` explicitly remains `false` without live executed Windows P6 host round-trip artifacts and authoritative Oracle XSD validation.
