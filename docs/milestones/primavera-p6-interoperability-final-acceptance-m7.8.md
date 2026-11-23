# Milestone Acceptance Record — M7.8: Live P6 Interoperability, Round-Trip Tests & Final Acceptance

- **Milestone:** `M7.8` — Live P6 Interoperability, Round-Trip Tests & Final Acceptance
- **Overall M7 Acceptance Verdict:** **`PARTIAL`** — Software implementation, offline deterministic CPM/calendar/cost/review/export engines, MCP stdio integration & security boundaries, cross-format `25.12` round-trip tests, and read-only genuine P6 `.xer` interoperability (`15.2`, `23.12`, `25.12`) are **ACCEPTED / PASSED**; live Primavera P6 GUI/database import + P6-originated re-export round-trip and official copyrighted Oracle PMXML `.xsd` schema validation remain **UNVERIFIED**.
- **Branch:** `main`
- **Crates / Binaries:** `crates/cemp-schedule`, `crates/cemp-primavera`, `apps/cemp-mcp`

---

## 1. Starting Git State

Verified on `main` before M7.8 edits:

- `git branch --show-current`: `main`
- Starting `HEAD`: `1567264838be7887924e9dfca37b0edbe7a28f1e` (`M7.7`)
- `origin/main`: `aaab9a1c27a917874cef8bb1f135cbb5e833905f` (`M7.2`)
- `git status --short --branch`: `## main...origin/main [ahead 5]` (clean working tree)

---

## 2. M7.1–M7.7 Commit Chain (Preserved Intact)

All prior M7 milestone commits were preserved on `main` without reset, rebase, amend, or history rewrite:

| Milestone | Commit SHA | Commit Subject |
|---|---|---|
| M7.1 | `45cecacf93c0f3ae2cadfdac0715fdab83500d50` | `feat(m7.1): add vendor-neutral cemp-schedule canonical domain model` |
| M7.2 | `aaab9a1c27a917874cef8bb1f135cbb5e833905f` | `feat(schedule): implement M7.2 calendar engine and deterministic CPM core` |
| M7.3 | `9cdeb5aeb858a21b77ec750bb3c1c27e8c81ed34` | `feat(cemp-schedule): complete M7.3 budget, resource cost and cash flow engine` |
| M7.4 | `c91c5dcfcf8a27c9543619dcb75981705b3cebd1` | `feat(cemp-schedule): implement M7.4 PDF extraction contract, provenance, and human review gate` |
| M7.5 | `fffed12c05223fa9562575e921451442f20ca417` | `feat(primavera): implement read-only XER adapter and schedule audit` |
| M7.6 | `894a557696aca8eccd3fea94e62078d029e58bdc` | `feat(primavera): implement deterministic XER and PMXML exporters` |
| M7.7 | `1567264838be7887924e9dfca37b0edbe7a28f1e` | `feat(cemp-mcp): implement M7.7 scheduling and Primavera MCP tools with security boundaries` |

---

## 3. Environment & Primavera P6 Availability Classification

| Capability / Asset | Observed Local State | Evidence / Detail |
|---|---|---|
| Primavera P6 desktop installation | Present (`25.12.0`) | `Oracle Primavera P6 Professional 25.12.0` (`PM.exe` `FileVersion=25.12.0.54843`, `ProductVersion=25.12.0.54843`) |
| Unattended / headless P6 import CLI or REST DB | **Unavailable without interactive GUI / DB write** | P6 Professional executable requires interactive GUI login and DB profile; CEMP avoids unauthorized automation or writes into user P6 databases |
| Official Oracle PMXML `.xsd` (`p6apibo.xsd`) | **Not Present** | P6 Professional installation only embeds MS Project schemas (`mspdi*.xsd`) in `Primavera.Venus.Data.FileStore.dll`; copyrighted Oracle PMXML `.xsd` schemas are not bundled |
| Genuine P6-exported `.xer` sample artifacts | Present (`6` local user files) | Inspected strictly read-only (`v15.2`, `v23.12`, `v25.12`); **never modified or committed to repository** |
| Workspace isolation | Verified | Separate DASK structural workspace and user P6 database files untouched |

Accordingly:

- Real P6 `.xer` **read / audit / canonical mapping / CPM recalculation** is verified on genuine exports from P6 `15.2`, `23.12`, and `25.12`.
- Real P6 **GUI/database import and P6-originated re-export round-trip** and **official Oracle PMXML `.xsd` schema validation** remain **UNVERIFIED**, and offline/CI export certification strictly refuses `ExportArtifactCertification::ImportReady`.

---

## 4. Real P6 Interoperability Evidence & Adapter Hardening

Testing `cemp-primavera` against six genuine Primavera P6 `.xer` exports surfaced real-world P6 conventions that differed from synthetic fixtures; all were resolved in `crates/cemp-primavera` and `apps/cemp-mcp` without relaxing validation or security invariants:

1. **P6 `25.12` Version Profile Support** (`crates/cemp-primavera/src/export_profile.rs`, `apps/cemp-mcp/src/workflows/scheduling/primavera.rs`):
   - Added `PrimaveraExportVersion::P6R25_12` (`"25.12"` / `"25"`, PMXML namespace `http://xmlns.oracle.com/Primavera/P6/V25.12/API/BusinessObjects`).
2. **Genuine 9-Token `ERMHDR` Layout** (`crates/cemp-primavera/src/xer_parser.rs`):
   - Real P6 `15.2` / `23.12` / `25.12` exports emit 9 tab-separated `ERMHDR` fields (`ERMHDR\t<ver>\t<date>\tProject\t<short>\t<user>\t<db>\t<app>\t<curr>`), with trailing currency code at field index `7` (column 8), database at index `5`, and application name at index `6` (falling back to index `2` for 7-token headers).
3. **External EPS Parent on Project Root `PROJWBS`** (`crates/cemp-primavera/src/xer_audit.rs`, `crates/cemp-primavera/src/xer_mapping.rs`):
   - Single-project P6 `.xer` exports set `PROJWBS.parent_wbs_id` on the `proj_node_flag=Y` project root row to the global EPS node ID omitted from the export.
   - `collect_raw_xer_audit` now emits `XerAuditSeverity::Info` (`XER_PROJECT_ROOT_EPS_PARENT`) rather than `Error` (`XER_ORPHAN_WBS_PARENT`), while genuine non-root orphan WBS rows remain `Error`.
   - `map_xer_to_schedule_model` maps root `parent_wbs_id` to `None` and stores `p6_eps_parent_wbs_id` under `adapter_extensions["primavera_p6"]`.
4. **Sibling-Scoped Duplicate `PROJWBS.wbs_short_name`** (`crates/cemp-primavera/src/xer_mapping.rs`):
   - P6 allows identical `wbs_short_name` values across distinct branches of a WBS hierarchy (e.g., repeated `GF`, `F1`, `BSMT`, `GEN`, `A`, `B`, `1`, `2`), whereas canonical `ScheduleModel::validate` requires project-unique `wbs_code` (`DUPLICATE_WBS_CODE`).
   - `map_xer_to_schedule_model` preserves exact `wbs_short_name` when globally unique within the project, deterministically disambiguates colliding nodes hierarchically (`PARENT.CHILD`, or `~<raw_wbs_id>` if intra-sibling duplicates exist), and retains `p6_wbs_short_name` in `adapter_extensions["primavera_p6"]`.
5. **Resource Currency Fallback & `CURRTYPE.base_exch_rate` FX Synthesis** (`crates/cemp-primavera/src/xer_mapping.rs`):
   - `TASKRSRC` rows without explicit currency inherit `RSRC.curr_id` when present, and `build_model_exchange_rates` derives explicit `ExchangeRateRecord` entries from `CURRTYPE.base_exch_rate` (`target_rate / source_rate` with provenance metadata) across multi-currency assignments.
6. **Non-UTF-8 Windows ANSI P6 Exports (`XerEncoding::Auto` vs `Windows1252`)**:
   - Under `XerEncoding::Auto`, CEMP validates strict UTF-8 and intentionally refuses to silently guess legacy codepages (`XerEncodingError::InvalidOrAmbiguousUtf8` returned on 5 local P6 files containing single-byte CP1252/CP1254 characters such as `Metreküp` or `ADMİN`). Explicit `XerEncoding::Windows1252` cleanly decoded all 5 files (`15.2`, `23.12`, `25.12`).

Read-only verification summary across all 6 genuine local P6 `.xer` exports (`local_genuine_p6_xer_files_smoke_verification_when_present`):

| Artifact (Local User File, Not Committed) | Size (B) | SHA-256 | `ERMHDR` | Currency | Detected Encoding | WBS / Tasks | Audit `is_valid` / Validation / CPM |
|---|---|---|---|---|---|---|---|
| `ARR19-SOL_S0_P6.xer` | `25099` | `8cedc6212309607ee41e976fec7a8386694ad845317a5925ea0f080e809a60de` | `23.12` | `EUR` | `Utf8Ascii` | `44` / `28` | `true` (`XER_PROJECT_ROOT_EPS_PARENT` Info) / valid / CPM recalculated |
| `OFIS-KEY_P6_2026-11-02.xer` | `36618` | `6f458cfe6be71093f4b2274385c366421dc87ec22ee1a07ac4417b30f4de2fb0` | `23.12` | `EUR` | `Windows1252Explicit` | `8` / `25` | `true` / valid / CPM recalculated |
| `CE491_W04_OFIS_Cozum_v1.0.xer` | `34991` | `4f8366ce1c66a61ebcb3627314d16194db40ca812feb9baaaae988ef3e253e08` | `15.2` | `USD` | `Windows1252Explicit` | `8` / `25` | `true` / valid / CPM recalculated |
| `Berkay-Carı-23050411020-Quiz-OFIS.xer` | `21629` | `4e5e93fa1f7bb9eba7d0942231b0915da0313a5afc6632cd74a89b2b3c4f520b` | `25.12` | `USD` | `Windows1252Explicit` | `8` / `25` | `true` / valid / CPM recalculated |
| `CE491_W02_23050411020_CARI_v01.xer` | `9550` | `e9f1a60aa16486f6f55b2e86a868b45b7e1b02a99e648bb7a1165197769abc80` | `25.12` | `USD` | `Windows1252Explicit` | `12` / `4` | `true` / valid / CPM recalculated |
| `CE491_W03_23050411020_CARI_v01.xer` | `20361` | `c08b26adfb84abb19fc35bc53f39a138e71f11db9fa3c221eaa37654a5320352` | `25.12` | `USD` | `Windows1252Explicit` | `12` / `20` | `true` (`Warning:XER_UNSUPPORTED_CONSTRAINT_TYPE` for `CS_MSOA`) / valid / CPM recalculated |

Across all 6 files, `mapped.model.calculation_results` remained `None`, ensuring pre-calculated P6 floats/dates are never confused with CEMP deterministic CPM results.

---

## 5. Offline / Synthetic / Cross-Format Round-Trip Evidence

Verified in [`interoperability_and_reproducibility_tests.rs`](../../crates/cemp-primavera/tests/interoperability_and_reproducibility_tests.rs):

- `genuine_p6_23_12_and_25_12_xer_conventions_parse_audit_map_and_recalculate_cpm`: verifies `23.12` and `25.12` 9-token `ERMHDR` headers, project-root external EPS parents, `DaysOfWeek` split intervals (`08:00-12:00`, `13:00-17:00`) + `Exceptions`, multi-currency `RSRC`/`CURRTYPE` (`USD` vs `EUR`), preservation of unsupported `PROJCOST` table counts in `XerImportProvenance`, `model.calculation_results.is_none()`, and CEMP CPM critical path calculation (`24 * 3600` ticks).
- `p6_25_12_xer_and_pmxml_cross_format_consistency_and_round_trip`: exports an M7.4 human-review-approved model (`REV-M78-01`) to both `25.12` XER (`ERMHDR\t25.12\t`) and `25.12` PMXML (`http://xmlns.oracle.com/Primavera/P6/V25.12/API/BusinessObjects`), proves identical `entity_counts`, `id_mapping.entries`, `source_model_sha256`, and `human_review_sha256` across both formats with honest `StructurallyVerifiedSyntheticOnly` certification, re-imports the exported `.xer` via `read_and_map_xer_bytes`, and verifies zero drift in `calculated_project_start`, `calculated_project_finish`, and per-activity `early_start`, `early_finish`, `total_float`, and `is_critical`.

---

## 6. Deterministic Reproducibility Evidence

Verified in `deterministic_reproducibility_and_truthful_certification_gates`:

- Repeated exports (`export_schedule_model_to_xer` and `export_schedule_model_to_pmxml`) across distinct `ExportExecutionMetadata { exported_at }` timestamps (`2026-11-14T10:00:00Z` vs `2026-11-14T15:30:00Z`) produced **byte-for-byte identical** XER and PMXML payloads, identical `output_sha256 == compute_xer_bytes_sha256(&bytes)`, and identical `deterministic_manifest_sha256 == manifest.compute_deterministic_hash()`.
- Truthful gate checks confirmed that `CompatibilityGatePolicy::RequireVerifiedNativeCompatibility` blocks `ImportReady` cleanly on both synthetic XER templates and `PmxmlSchemaSource::NoneAvailable` (`XerExportError::Blocked | Template`, `PmxmlExportError::SchemaValidationUnavailable`).
- Missing/invalid checksum status cleanly blocks `ImportReady`.

---

## 7. End-to-End MCP Workflow Evidence

Verified in [`primavera_mcp_e2e_stdio_test.rs`](../../apps/cemp-mcp/tests/primavera_mcp_e2e_stdio_test.rs) (`m78_real_subprocess_stdio_end_to_end_scheduling_workflow`) by spawning the actual `cemp-mcp` binary over stdin/stdout JSON-RPC 2.0:

1. `initialize` + `notifications/initialized` + `tools/list` (`36` registered tools confirmed).
2. `build_and_calculate_schedule` (`total_project_duration_ticks == 374400` on 5-day 8h calendar `ACT-10` + `ACT-20`).
3. `validate_schedule_model` for target Primavera `25.12` (`strict_validation_passed == true`, `cpm_feasible == true`, `primavera_import_ready == false`).
4. `export_primavera_file` producing both `exports/project_25_12.xer` (`certification == "structurally_verified_synthetic_only"`) and `exports/project_25_12.xml` (containing `http://xmlns.oracle.com/Primavera/P6/V25.12/API/BusinessObjects`).
5. `read_and_audit_schedule` round-trip back on `exports/project_25_12.xer` (`audit_report.is_valid == true`, `mapped_model.calculation_results` null, `recalculated_cpm` populated).
6. `simulate_what_if_scenario` (`+8h` on `ACT-10` yields `project_finish_delta_ticks == 259200` across weekend boundary, with disk `schedule_model.json` SHA-256 proven unchanged).
7. `compare_schedules` (`project_finish_delta_ticks == 259200`).
8. Clean JSON-RPC rejections for `../outside.xml` traversal (`invalid_file_path` / `workspace_boundary_violation`), un-authorized overwrite (`export_write_failure`), and protected source overwrite even with `overwrite_authorized = true` (`workspace_boundary_violation`), followed by clean stdin EOF exit `0`.

---

## 8. Security & Safety Verification

- Offline & synthetic exports never emit `ExportArtifactCertification::ImportReady` (`StructurallyVerifiedSyntheticOnly` max without genuine P6 template + checksum / Oracle XSD).
- `EngineeringChecked` / `engineering_checked: false` remains permanently false for automated schedule calculation & P6 interoperability outputs without independent review.
- `M7.4` `HumanReviewRecord` approval + `bound_reviewed_model_sha256` revision binding remain enforced by default for export.
- `XerSecurityLimits` bounded reads, strict `XerEncoding::Auto` UTF-8 validation, stdio line byte (`16 MiB`) & JSON nesting depth (`64`) limits, workspace path containment, non-destructive atomic writes, and source-file overwrite protection are verified across unit, integration, and real-process stdio suites.

---

## 9. Local Quality Gate Results

All local Rust quality gates ran on `main` after final code/test edits and exited cleanly with code `0`:

| Command | Result | Observed Details |
|---|---|---|
| `cargo fmt --all -- --check` | **PASSED** | Zero formatting diffs |
| `cargo check --workspace --all-targets` | **PASSED** | Clean build across all workspace targets |
| `cargo clippy --workspace --all-targets -- -D warnings` | **PASSED** | Zero warnings across all crates/tests/bins |
| `cargo test --workspace --all-targets` | **PASSED** | `425` passed across `64` runners (`0` failed, `0` ignored), including `cemp-schedule` (`45` tests / `10` suites), `cemp-primavera` (`23` tests / `7` suites), and `cemp-mcp` (`148` tests / `14` binaries including `m78_mcp_e2e_stdio_test` `1/1`, `scheduling_mcp_tests` `8/8`, `stdio_handshake_test` `3/3`) |
| `cargo test --workspace --release` | **PASSED** | `427` passed across `75` runners including `2` `compile_fail` doctests (`cemp-schedule` `ids.rs`, `cemp-units` `lib.rs`); `0` failed, `0` ignored |
| `git diff --check` | **PASSED** | Zero trailing-whitespace or conflict markers |

---

## 10. GitHub Actions Multi-Platform CI Results

Multi-platform `.github/workflows/rust-ci.yml` ran cleanly on `main` commit `a40833a501b382cc14ed3b57b4d1dbd049b0c45f`:

- **Workflow:** `Rust CI` (`rust-ci.yml`)
- **Run ID:** `43636211142` (`https://github.com/berkaycari/civil-engineering-mcp-platform/actions/runs/43636211142`)
- **Overall Status / Conclusion:** `completed` / **`success`**

| Platform Job | Job ID | Conclusion | URL |
|---|---|---|---|
| `Validate (macos-latest)` | `132573461929` | **success** | `https://github.com/berkaycari/civil-engineering-mcp-platform/actions/runs/43636211142/job/132573461929` |
| `Validate (windows-latest)` | `132573462028` | **success** | `https://github.com/berkaycari/civil-engineering-mcp-platform/actions/runs/43636211142/job/132573462028` |
| `Validate (ubuntu-latest)` | `132573462187` | **success** | `https://github.com/berkaycari/civil-engineering-mcp-platform/actions/runs/43636211142/job/132573462187` |

*(Note: CI runners have no user-owned local P6 `.xer` files, so `local_genuine_p6_xer_files_smoke_verification_when_present` returns cleanly after exercising all synthetic/cross-format/reproducibility/MCP E2E suites across all three OS targets.)*

---

## 11. Complete M7 Acceptance Matrix

| Item | Scope / Milestone | Status | Primary Evidence |
|---|---|---|---|
| A | **M7.1** Canonical Schedule Domain Model | **PASSED** | `crates/cemp-schedule`, [`canonical-schedule-domain-acceptance-m7.1.md`](canonical-schedule-domain-acceptance-m7.1.md) |
| B | **M7.2** Calendar Engine & Deterministic CPM Core | **PASSED** | `calendar_engine_tests` (5), `cpm_engine_tests` (6), `cpm_performance_tests` (1), [`calendar-cpm-acceptance-m7.2.md`](calendar-cpm-acceptance-m7.2.md) |
| C | **M7.3** Budget, Resource Cost & Cash Flow Engine | **PASSED** | `cost_and_fx_tests` (4), `cash_flow_and_scurve_tests` (3), `cost_performance_tests` (1), [`budget-cashflow-acceptance-m7.3.md`](budget-cashflow-acceptance-m7.3.md) |
| D | **M7.4** Extraction Contract, Provenance & Human Review Gate | **PASSED** | `extraction_provenance_tests` (4), `human_review_and_gate_tests` (4), [`extraction-review-acceptance-m7.4.md`](extraction-review-acceptance-m7.4.md) |
| E | **M7.5** Primavera P6 XER Read Adapter & Schedule Audit | **PASSED** (Synthetic + Genuine P6 `.xer` Read) | `xer_parser_and_encoding_tests` (4), `xer_mapping_and_audit_tests` (4), `xer_scale_performance_tests` (1), genuine `15.2`/`23.12`/`25.12` P6 `.xer` verification |
| F | **M7.6** Primavera P6 XER & PMXML Export Adapter | **PARTIAL** (Offline/Synthetic/Self-Roundtrip Verified; Live P6 DB Import & Official Oracle XSD Unverified) | `xer_export_tests` (6), `pmxml_export_and_cross_format_tests` (3), `export_scale_performance_tests` (1), `m78_interoperability_and_reproducibility_tests` (4) |
| G | **M7.7** MCP Tool Integration & Security Boundaries | **PASSED** | `scheduling_mcp_tests` (8), `stdio_handshake_test` (3), `m78_mcp_e2e_stdio_test` (1), [`mcp-integration-acceptance-m7.7.md`](mcp-integration-acceptance-m7.7.md) |
| H | **M7.8** Interoperability, Deterministic Reproducibility, CI & Final Acceptance | **PARTIAL** (Interoperability Fixes, Genuine `.xer` Readback, `25.12` Cross-Format Round-Trip, Reproducibility, MCP E2E & Multi-Platform CI **PASSED**; Live P6 GUI/DB Import & Official XSD **UNVERIFIED**) | `m78_interoperability_and_reproducibility_tests`, `m78_mcp_e2e_stdio_test`, CI Run `43636211142`, this acceptance record |

---

## 12. Known Limitations & Unverified Boundaries

1. **Live Primavera P6 Import & P6 Re-Export Unverified:** CEMP-exported `.xer` and `.xml` files have not been imported into live Primavera P6 Professional GUI/SQLite databases and re-exported by P6 for post-P6 comparison. `ExportArtifactCertification::ImportReady` remains intentionally blocked in offline/automated workflows until native template checksum & live P6 import evidence are provided.
2. **Official Copyrighted Oracle PMXML `.xsd` Validation Unverified:** Oracle's copyrighted `p6apibo.xsd` schema files are not bundled in the repository or in the local P6 Professional `25.12.0` desktop installation; PMXML structural verification currently uses CEMP's `quick-xml` streaming self-validator and round-trip semantic checks.
3. **Turkish ANSI (`CP1254`) vs `Windows-1252` Codepage Distinction:** Legacy BOM-less Windows P6 `.xer` exports require explicit `XerEncoding::Windows1252` opt-in (`XerEncoding::Auto` strictly avoids silent guessing). Dedicated `CP1254` codepage support for Turkish P6 database exports (`İ`/`ı`/`Ş`/`ş`/`Ğ`/`ğ` such as `ADMİN` -> `0xDD`) is a documented future enhancement.
4. **PMXML Import Adapter & Unsupported Tables Scope:** M7 implements PMXML export and XER read/write; PMXML import/readback remains out of scope for M7, and non-core P6 tables (`PROJCOST`, enterprise UDFs, baselines beyond active schedules) remain preserved in `XerImportProvenance` / extension records rather than full bidirectional domain entities.
5. **Engineering Authority Boundary:** CEMP CPM, calendar, cost, cash-flow, and interoperability checks never grant `EngineeringChecked` or replace independent professional engineering / project-controls review.

---

## 13. Final Commit & Push Status

- **Implementation & Acceptance Commit:** `a40833a501b382cc14ed3b57b4d1dbd049b0c45f` (`test(primavera): complete M7 interoperability and final acceptance`), pushed cleanly on linear `main` above `M7.1`–`M7.7` (`aaab9a1..a40833a5 main -> main`) and verified via GitHub Actions `Rust CI` run `43636211142`.
- **CI Record Documentation Update:** Followed immediately by `docs(m7.8): record multi-platform CI verification run` on `main` and pushed to `origin/main` so the repository record captures run `43636211142` without leaving uncommitted edits.

---

## 14. Overall M7 Acceptance Verdict

**Overall Verdict: `PARTIAL`**

- **Accepted / Passed:** Complete vendor-neutral schedule core (`crates/cemp-schedule`), deterministic calendar/CPM/cost/cash-flow engines, M7.4 extraction provenance & cryptographic human-review gate, XER read/audit/mapping verified against synthetic fixtures and six genuine P6 `.xer` exports (`15.2`, `23.12`, `25.12`), deterministic XER + PMXML `25.12` exporters, cross-format consistency & CPM round-trip invariance, 36-tool MCP stdio subprocess end-to-end verification, security boundaries, local debug + release workspace quality gates (`425` debug / `427` release tests passing, `clippy -D warnings` clean), and multi-platform GitHub Actions CI (`macos-latest`, `windows-latest`, `ubuntu-latest` all passing on `a40833a501b382cc14ed3b57b4d1dbd049b0c45f`).
- **Explicitly Unverified (Preventing `FULL` Acceptance):** Live Primavera P6 GUI/database import + P6 re-export round-trip verification and validation against official Oracle PMXML `.xsd` schemas.
