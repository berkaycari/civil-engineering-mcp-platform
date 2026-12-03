# Primavera P6-H9 Acceptance Record — Project Authoring & Controlled Bulk Changes

- **Milestone:** `P6-H9` — Complete project authoring and controlled change operations
- **Status:** **PASSED (Software & Deterministic MCP Authoring; Live P6 Native Reflection/XLSX Host Round-Trip Remains Operator Handoff)**
- **Implementation:**
  - [`crates/cemp-schedule/src/authoring.rs`](../../crates/cemp-schedule/src/authoring.rs)
  - [`apps/cemp-mcp/src/workflows/scheduling/primavera_hardening.rs`](../../crates/cemp-mcp/src/workflows/scheduling/primavera_hardening.rs) (`cemp_schedule_author_preview`, `cemp_schedule_author_apply`)
- **Verified Capabilities:**
  - Sanitized template-based project creation (`create_project_from_template`) with WBS hierarchy, activities, `P6DurationType`, and dependencies.
  - Paged filtered activity queries (`query_activities_paged`) and deterministic WBS subtree cloning (`copy_wbs_subtree`) with explicit ID mappings.
  - Scoped codes (`Project`, `Resource`, `Activity`), typed UDF assignments, weighted activity steps with progress impact preview (`preview_step_progress_impact`), and activity notes.
  - Controlled bulk authoring (`preview_bulk_authoring` / `apply_bulk_authoring`), deterministic allowlisted Global Change (`preview_global_change` / `apply_global_change`, rejecting prohibited fields like `activity_id` and bounded by `max_rows`), Reflection-style three-way merge (`three_way_merge_reflection`) surfacing concurrent conflicts, and P6-compatible XLSX subject-area row preview (`preview_p6_xlsx_lane`).
- **Verification Evidence:**
  - `cargo test -p cemp-schedule --test p6_h9_authoring_tests` (`2 passed; 0 failed`)
  - Exercised end-to-end via MCP stdio JSON-RPC (`cemp_schedule_author_preview` / `cemp_schedule_author_apply`) in `p6_h12_both_journeys_via_actual_mcp_stdio_calls`.
- **Known External Boundaries:**
  - Live Primavera P6 Professional GUI/DB import & native Reflection/XLSX host round-trip remains an operator-executed step on Windows P6 Professional `25.12.0.54843`.
