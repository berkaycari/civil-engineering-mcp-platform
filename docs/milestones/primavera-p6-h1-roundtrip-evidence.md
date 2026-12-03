# P6-H1 Host Round-Trip Harness, Import Allowlist & Evidence Record

- **Milestone:** `P6-H1` — Live P6 Professional Round-Trip Harness, Comparator & Evidence Contract
- **Status:** **PARTIAL (Comparator, Import Allowlist & Offline Harness PASSED; Live P6 GUI Import / Schedule / Re-Export UNVERIFIED)**
- **Branch:** `main`
- **Module / Tests:** `crates/cemp-primavera/src/host_roundtrip.rs`, `crates/cemp-primavera/tests/p6_h1_host_roundtrip_tests.rs`

---

## 1. Local Primavera P6 Host Boundary

- **Installed Product:** Oracle Primavera P6 Professional `25.12.0.54843` (`PM.exe`)
- **Database Boundary:** P6 Professional requires interactive GUI login and a configured standalone/enterprise database profile. CEMP does **not** perform headless GUI automation or unapproved direct writes against operator P6 databases.
- **M7.8 Acceptance Impact:** Because live P6 GUI import, host `Schedule`, and host-originated re-export remain operator-executed outside automated CI, `M7.8` remains **`PARTIAL`** and offline export certification never claims `ExportArtifactCertification::ImportReady`.

---

## 2. Implemented P6-H1 Contracts

1. **Per-Object Import Settings Allowlist (`P6ImportSettingsAllowlist`):**
   - Models P6 Professional v25 import actions (`CreateNewProject`, `UpdateExistingProject`, `ReplaceExistingProject`, `AddIntoExistingProject`) and per-object dispositions (`KeepExisting`, `UpdateExisting`, `InsertNew`, `DoNotImport`, `Delete`).
   - `validate_safe_settings` rejects `Delete` or `ReplaceExistingProject` unless `allow_deletions = true`, and rejects mutating shared dictionaries (`calendars`) during `UpdateExistingProject`.
2. **Scoped Stable-Identity Comparator (`compare_schedule_roundtrip`):**
   - Matches WBS (`wbs_code`), Calendars (`name`), Activities (`activity_code`), Relationships (`pred->succ:type`), Constraints, Resources (`resource_code`), Assignments (`activity@resource`), Activity Codes, UDFs, and Baseline summaries.
   - Separates legitimate numeric P6 ID remapping (`EntityIdentityRemap`) from field deltas (`FieldDelta`) and keeps `before_schedule_deltas` distinct from `after_schedule_deltas`.
3. **Isolated `UpdateExistingProject` Leak Detector (`check_update_existing_isolation`):**
   - Detects any mutation, addition, or deletion to unrelated `PROJECT` rows, unrelated `TASK` rows, or shared `CURRTYPE` / `UMEASURE` dictionary tables.
4. **Evidence Bundle Schema (`cemp.primavera.host_roundtrip_evidence.v1`):**
   - Captures host product/build, `PrimaveraDatabaseMode`, import action/settings, artifact SHA-256s, independent `P6ChecksumStatus`, import/schedule log excerpts, comparison report, review status, and reviewer.

---

## 3. Operator Handoff Procedure (`P6H1-TR-01` & `P6H1-PROG-01`)

`build_p6_h1_operator_handoff_cases()` provides two disposable, sanitized test projects:
1. **`P6H1-TR-01`** — Turkish `CP1254` project (`İ/ı/Ş/ş/Ğ/ğ/Ç/ç/Ö/ö/Ü/ü`).
2. **`P6H1-PROG-01`** — Progressed resource- and cost-loaded schedule with actuals, remaining duration, constraints, cost accounts, and assignments.

Operator execution steps on a disposable standalone SQLite P6 database:
1. Export an unchanged P6 → P6 baseline XER and PMXML to record vendor normalization.
2. Import CEMP-generated XER/PMXML using `CreateNewProject` (`P6ImportSettingsAllowlist::safe_create_new()`).
3. Re-export immediately before scheduling (`HostRoundTripPhase::BeforeScheduleFidelity`) and compare via `compare_schedule_roundtrip`.
4. Run P6 `Schedule` with saved options, re-export (`HostRoundTripPhase::AfterScheduleParity`), and archive import/schedule logs + `HostRoundTripEvidenceRecord`.
5. Repeat `UpdateExistingProject` (`P6ImportSettingsAllowlist::safe_update_existing()`) on an isolated copy containing an unrelated project and verify `check_update_existing_isolation` returns zero leaks.
