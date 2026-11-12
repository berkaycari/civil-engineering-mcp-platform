# Acceptance Record — Milestone M6.3.2 Stage 2: Live RFEM Scratch Model Creation & Closed-Loop Verification

**Milestone:** M6.3.2 Stage 2 — Live RFEM Scratch Model Creation & Closed-Loop Verification  
**Date:** 2026-11-12  
**Status:** **PASS / ACCEPTED**  
**Repository:** `berkaycari/civil-engineering-mcp-platform`  
**Branch:** `main`  
**Verified Code Commit:** `b9351ca751d90918786ab31724556bede019fea8`  
**Host Platform:** Windows 11 (x86_64)  
**Target Environment:** Dlubal RFEM 6.16 (`6.16.0006.370`, build `93dd93a295a`) at `D:\Dlubal\RFEM 6.16\`, Bundled Python 3.12.2 (`D:\Dlubal\RFEM 6.16\bin\python.exe`), `dlubal.api` 2.16.6.370

---

## 1. Executive Summary

Stage 2 of Milestone M6.3.2 is **ACCEPTED** following genuine live execution inside Dlubal RFEM 6.16 on the host machine.

After Stage 1 preview acceptance established the canonical benchmark plan SHA-256 hash (`dad99b721657fa929ea65928370a9442e3093a23e0a6ca845ddc9e3356c426c6`), the operator manually authorized live model creation in an interactive terminal using the plan-bound confirmation phrase `CREATE CEMP_SCRATCH_M63_20261112 dad99b72`.

The CEMP harness (`cemp-rfem-harness`) and Python RFEM worker created the isolated scratch model `CEMP_SCRATCH_M63_20261112` in RFEM 6.16, partitioned template vs. new entities cleanly, populated all 13 structural categories, read back the exact created `ModelId` (`85b552ab-1309-424e-add8-3b5a71fe3be9`), and achieved **`status: "VERIFIED_MATCH"`** (exit code `0`) across all 13 structural and load categories with zero discrepancies.

In accordance with CEMP's visual inspection policy (`PRESERVED_IN_GUI`), the created model remains open in the RFEM 6 GUI for manual structural engineering audit.

---

## 2. Actual Operator Live Execution Evidence

The following command was executed interactively by the operator in an authenticated PowerShell session with `DLUBAL_API_KEY` and `CEMP_RFEM_APPROVAL_KEY` configured and RFEM 6.16 actively listening on `127.0.0.1:9000`:

```powershell
cargo run -p cemp-mcp --bin cemp-rfem-harness -- --apply-live --target-model-name CEMP_SCRATCH_M63_20261112 --expected-plan-hash dad99b721657fa929ea65928370a9442e3093a23e0a6ca845ddc9e3356c426c6
```

### 2.1 Authorization Gate & Actual Runtime Output (Sanitized)

```text
=== CEMP LIVE RFEM ACCEPTANCE AUTHORIZATION GATE ===
Target model name     : CEMP_SCRATCH_M63_20261112
Canonical plan hash   : dad99b721657fa929ea65928370a9442e3093a23e0a6ca845ddc9e3356c426c6
Estimated Core quota  : 15 calls

Type exactly 'CREATE CEMP_SCRATCH_M63_20261112 dad99b72' to authorize live creation:
CREATE CEMP_SCRATCH_M63_20261112 dad99b72
[harness] Confirmation verified. Applying model mutation...
```

```json
{
  "lifecycle_policy": "PRESERVED_IN_GUI",
  "report": {
    "core_requests_attempted": 18,
    "core_requests_consumed": 18,
    "core_requests_failed": 0,
    "created_counts": {
      "cross_sections": 1,
      "lines": 3,
      "load_cases": 2,
      "load_combinations": 1,
      "materials": 1,
      "member_hinges": 1,
      "member_loads": 1,
      "members": 3,
      "nodal_forces": 1,
      "nodal_moments": 1,
      "nodal_supports": 2,
      "nodes": 4,
      "static_analysis_settings": 1
    },
    "dlubal_subscription_counter_delta": 0,
    "dlubal_subscription_requests_after": 46,
    "dlubal_subscription_requests_before": 46,
    "execution_mode": "live",
    "project_id": "CEMP-M6-3-2",
    "revision": "1",
    "rfem_model_id": "guid: \"85b552ab-1309-424e-add8-3b5a71fe3be9\"\n",
    "service_requests_attempted": 3,
    "service_requests_consumed": 3,
    "service_requests_failed": 0,
    "status": "MUTATION_APPLIED",
    "summary": {
      "bounding_box_meters": [
        0.0,
        0.0,
        0.0,
        5.0,
        0.0,
        3.5
      ],
      "cross_section_count": 1,
      "line_count": 3,
      "load_case_count": 2,
      "load_combination_count": 1,
      "material_count": 1,
      "member_count": 3,
      "member_hinge_count": 1,
      "member_load_count": 1,
      "nodal_force_count": 1,
      "nodal_moment_count": 1,
      "nodal_support_count": 2,
      "node_count": 4,
      "static_analysis_settings_count": 1
    },
    "target_model_name": "CEMP_SCRATCH_M63_20261112",
    "verification": {
      "plan_hash": "3994df0036cdda4b2032000a54e0e22470de9e21f452e479b4ad386825ce066b",
      "readback_hash": "49d378b7d6786f665e814430d9a58c1bc5ff123bb4573118fe1ce562bdf4a630",
      "status": "VERIFIED_MATCH",
      "tolerance_used": 0.0001
    }
  },
  "status": "VERIFIED_MATCH"
}
```

**Execution Exit Code:** `0` (`VERIFIED_MATCH`)

---

## 3. 13-Category Closed-Loop Verification Audit

Every structural, boundary, analysis, and loading category of the canonical 2D portal frame (`5.0 m` span, `3.5 m` height) passed closed-loop verification against the exact `ModelId` readback within `tolerance_used = 0.0001`:

| # | Category | Created Count | Readback Status |
|---|---|---|---|
| 1 | Nodes | `4` | **VERIFIED_MATCH** |
| 2 | Lines | `3` | **VERIFIED_MATCH** |
| 3 | Members | `3` | **VERIFIED_MATCH** |
| 4 | Materials (`S235`) | `1` | **VERIFIED_MATCH** |
| 5 | Cross-Sections (`HEB 200`) | `1` | **VERIFIED_MATCH** |
| 6 | Nodal Supports | `2` | **VERIFIED_MATCH** |
| 7 | Member Hinges | `1` | **VERIFIED_MATCH** |
| 8 | Static Analysis Settings | `1` | **VERIFIED_MATCH** |
| 9 | Load Cases | `2` | **VERIFIED_MATCH** |
| 10 | Load Combinations | `1` | **VERIFIED_MATCH** |
| 11 | Nodal Forces | `1` | **VERIFIED_MATCH** |
| 12 | Nodal Moments | `1` | **VERIFIED_MATCH** |
| 13 | Member Loads | `1` | **VERIFIED_MATCH** |

### Telemetry & Quota Accounting
- **Core Requests Attempted / Consumed / Failed:** `18 / 18 / 0` (model creation, batched `create_object_list` / `update_object_list`, `get_base_data`, `get_object_id_list`, and batched `get_object_list` per entity category).
- **Service Requests Attempted / Consumed / Failed:** `3 / 3 / 0`
- **Dlubal Server Subscription Counter (`api_requests_count`):** `before: 46`, `after: 46`, `delta: 0` during the successful run.
- **Lifecycle Policy:** `PRESERVED_IN_GUI` (model remained open in RFEM 6 GUI; no automated save, close, or deletion performed).

---

## 4. Live RFEM Protocol Discoveries & Fixes Applied

Live execution against RFEM 6.16 (`dlubal.api` 2.16.6.370) surfaced several real-world gRPC/protobuf behaviors not observable under offline mocks, all of which were resolved cleanly on `main`:

1. **`2b343b5`** — `structure_core.Line` uses `TYPE_POLYLINE` rather than `TYPE_LINE` for straight lines in RFEM 6; also added `.cemp/` runtime state ignore.
2. **`fcd174e`** — Default RFEM model templates pre-instantiate template entities (e.g., Nodal Support No. 1, Static Analysis Settings No. 1, Load Case No. 1). Partitioned batch mutation via `get_object_id_list` into `create_object_list` for new entities and `update_object_list` for pre-existing template objects.
3. **`b1d545d`** — Child load entities (`NodalLoad`, `MemberLoad`) require parent `load_case` numbers extracted from `ObjectId.parent_no` when querying `get_object_list`.
4. **`015df83`** — Read `cross_section_start` (with fallback to `section_start`) on `structure_core.Member` during readback inspection.
5. **`0056bc5`** — Filtered out unassigned RFEM template library support definitions (`nodes == []`) during nodal support readback.
6. **`3792676`** — Populated `combination_rule_str` explicitly on `LoadCombination` creation and added rule-string regex parsing fallback during readback.
7. **`1e6dec1`** — Added explicit `int` casts on load node/member/load-case references and `magnitude` / `magnitude_1` fallback handling.
8. **`b9351ca`** — Fixed double unit scaling in `_extract_material_properties`: Dlubal protobuf messages (`DESCRIPTOR` / `dlubal.api`) always transmit physical values in SI base units (`Pa`, `N/m³`, `kg/m³`) even when `row.unit` carries GUI display strings (`N/mm²`, `kN/m³`). Added `test_dlubal_protobuf_material_si_values_not_double_scaled` regression test.

---

## 5. Quality Gates & Automated Verification

- `cargo fmt --check` — passed
- `cargo check --workspace --all-targets` — passed
- `cargo clippy --workspace --all-targets -- -D warnings` — passed (0 warnings)
- `cargo test --workspace --all-targets` — passed (all crates and doc-tests green)
- `cargo test --workspace --release` — passed (all crates and doc-tests green)
- `D:\Dlubal\RFEM 6.16\bin\python.exe -m unittest discover -s workers/rfem-python/tests` — passed (`39` tests in `2.373s`)
- `git diff --check` — passed

---

## 6. Gate Decision

- **M6.3.2 Stage 2 Status:** **ACCEPTED**
- **M6.3.2 Overall Status:** **ACCEPTED**
- **M6.4 Gate Status:** **UNBLOCKED** — Linear static analysis execution & solver lifecycle orchestration may proceed to live RFEM 6 testing under separate operator authorization.
