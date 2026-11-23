# M6.7.3 Acceptance Record — Generic Dynamic Analysis, Accelerogram, Mass/Damping & Dynamic Result Schemas

**Date:** 2026-11-14  
**Milestone:** M6.7.3 — Generic Dynamic Domain Schema (`cemp-structural` & `cemp-units`)  
**Status:** **ACCEPTED**  
**Branch:** `main`  
**Previous Accepted Commit:** `dca53ec` (M6.7.2)

---

## 1. Scope & Architectural Contract

M6.7.3 introduces vendor-neutral dynamic engineering units, dynamic analysis inputs (masses, load-to-mass rules, damping models, modal eigenanalysis settings, ground-motion accelerograms, and time-history integration cases), strictly separated dynamic result bundles (`EngineeringTable` projections + canonical SHA-256), and dynamic verification (`CHK-15-DYNAMIC-MODEL-AND-RESULTS`) without coupling any core crate to DASK-specific data formats or weakening static M6.5/M6.6 guarantees.

### Implemented Components

1. **`crates/cemp-units` (`Dimension::{Time, Frequency, Velocity}`):**
   - Added `Dimension::Time` (`Second` `"s"`, `Millisecond` `"ms"`), `Dimension::Frequency` (`Hertz` `"Hz"`, `RadiansPerSecond` `"rad/s"` with exact `1/(2π)` conversion), and `Dimension::Velocity` (`MeterPerSecond` `"m/s"`, `MillimeterPerSecond` `"mm/s"`).
   - Added typed aliases (`TimeS`, `TimeMs`, `FrequencyHz`, `AngularFrequencyRadS`, `VelocityMps`, `VelocityMmps`), constructor helpers (`Time`, `Frequency`, `Velocity`), `EngineeringUnit::{S, Ms, Hz, RadPerS, Mps, Mmps}`, and `parse_for_dimension` disambiguation.
2. **`crates/cemp-structural/src/dynamic.rs` & `surfaces_and_connections.rs`:**
   - Added `StructuralNodalMass`, `LoadToMassConversion`, `DampingModel` (`ConstantModalDamping`, `RayleighDamping` with `rayleigh_ratio_at`, `PerModeDamping`), `StructuralDampingDefinition`, `MassMatrixType`, `ModalEigenSolverMethod`, `StructuralModalAnalysisSettings`.
   - Added monotonic SI `AccelerationTimeHistory` (`from_uniform_g0`, `from_uniform_mps2`, `peak_ground_acceleration`, `duration`, `canonical_sha256`, finite and strictly increasing timestamp enforcement), `ExcitationAxis`, `AccelerationUnitTag`, `TimeIntegrationScheme` (Newmark stability bounds `gamma >= 0.5` and `beta >= 0.25*(gamma+0.5)^2`, HHT-Alpha `-1/3 <= alpha <= 0`, `ModalSuperposition`, `LinearAcceleration`), `StructuralTimeHistoryAnalysisSettings`, `TimeHistoryExcitation`, and `StructuralTimeHistoryCase`.
   - Attached dynamic vectors via `#[serde(default, skip_serializing_if = "Vec::is_empty")]` onto `ExtendedStructuralModel` and `validate_dynamic_definitions`, preserving byte-for-byte JSON & SHA-256 parity on 1D/2D models without dynamic fields.
3. **`crates/cemp-structural/src/dynamic_results.rs` & `verification.rs`:**
   - Added strictly separated `StructuralDynamicResultSet`, `StructuralDynamicResultBundle`, `DynamicEngineeringTables` (`modal_modes` and `time_history_peaks` built via `cemp_units::EngineeringTable`), validating `f * T = 1`, `omega = 2πf`, non-decreasing modal cumulative mass participation `<= 1.0`, monotonic time-history step series, and deterministic canonical SHA-256 digests without contaminating static `StructuralResultBundle` tables.
   - Added `verify_dynamic_structural_engineering` and `CHK-15-DYNAMIC-MODEL-AND-RESULTS` enforcing dynamic result presence, SHA-256 model freshness, time-step vs. shortest extracted modal period (`time_step <= T_min`), target modal mass participation, and mandatory `HumanEngineeringReview` for non-`Measured` nodal masses, damping, or accelerogram inputs.

---

## 2. Modified & Created Files

- `crates/cemp-units/src/lib.rs`
- `crates/cemp-units/src/engineering.rs`
- `crates/cemp-units/tests/units_test.rs`
- `crates/cemp-structural/src/dynamic.rs` *(new)*
- `crates/cemp-structural/src/dynamic_results.rs` *(new)*
- `crates/cemp-structural/src/surfaces_and_connections.rs`
- `crates/cemp-structural/src/lib.rs`
- `crates/cemp-structural/src/verification.rs`
- `crates/cemp-structural/tests/dynamic_schema_tests.rs` *(new)*
- `ROADMAP.md`
- `docs/milestones/dynamic-schema-acceptance-m6.7.3.md` *(this record)*

---

## 3. Verification Evidence

Executed on Windows (`main`, offline Rust/C#/Python verification suites without live RFEM mutation or external DASK file modifications):

1. `cargo fmt && cargo fmt --check` — **PASSED**
2. `cargo check --workspace --all-targets` — **PASSED**
3. `cargo clippy --workspace --all-targets -- -D warnings` — **PASSED** (`0` warnings)
4. `cargo test -p cemp-units` — **PASSED** (`21` unit/integration tests + `1` compile-fail doctest)
5. `cargo test -p cemp-structural --test dynamic_schema_tests` — **PASSED** (`5` / `5` tests covering g0->m/s² accelerograms, damping/Newmark/HHT bounds, `ExtendedStructuralModel` dynamic validation & hash preservation, `StructuralDynamicResultBundle` tables/SHA-256/inconsistency rejection, and Level 7 `verify_dynamic_structural_engineering` promotion, staleness, step-size & human-review gates)
6. `cargo test --workspace --all-targets` — **PASSED** (`0` failures across all debug workspace targets)
7. `cargo test --workspace --release --target-dir target/m6.7-release` — **PASSED** (`0` failures across all release workspace targets; isolated `--target-dir target/m6.7-release` kept `target/release/cemp-mcp.exe` PID `9700` undisturbed)
8. `dotnet build workers/autocad-dotnet/Cemp.AutoCad.sln -c Release -m:1 --disable-build-servers` & `Cemp.AutoCad.Tests.exe` — **PASSED** (`0` warnings, `0` errors; `18 / 18` suites passed)
9. `"D:\Dlubal\RFEM 6.16\bin\python.exe" -m unittest discover -s workers/rfem-python/tests -p "test_worker.py" -v` — **PASSED** (`55` tests in `5.249s`)
10. `graphify update .` — **PASSED** (`5469` nodes, `12060` edges, `246` communities)

---

## 4. Known Boundaries & Next Phases

- RFEM 6.16 Python worker live API support for 2D surfaces, orthotropic materials, modal analysis, and time-history dynamic analysis belongs to **M6.7.4**.
- Full DASK `engineering-v1` -> `ExtendedStructuralModel` mapping belongs to **M6.7.5**, and end-to-end verification + cross-artifact provenance manifest linking belongs to **M6.7.6**.
