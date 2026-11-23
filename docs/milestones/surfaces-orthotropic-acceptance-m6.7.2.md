# M6.7.2 Acceptance Record — 2D Surfaces, Orthotropic Materials & Semi-Rigid Connection Extensions

**Date:** 2026-11-14  
**Milestone:** M6.7.2 — Generic `cemp-structural` 2D Surfaces, Orthotropic Balsa & Boundary Extensions  
**Status:** **ACCEPTED**  
**Branch:** `main`  
**Previous Accepted Commit:** `f856c798050bbf11f9f77fc88ff2e78c71c2abf7` (M6.7.1 + M6.7 sub-phase roadmap)

---

## 1. Scope & Architectural Contract

M6.7.2 extends CEMP's generic engineering units and structural domain crates with vendor-neutral support for 2D shell/panel elements, polygonal surface openings, orthotropic constitutive material definitions, line boundary supports, and semi-rigid spring joints while preserving 100% backward compatibility with M6.5/M6.6 schemas and keeping core crates strictly independent of DASK-specific code or dependencies.

### Implemented Components

1. **`crates/cemp-units` (`Dimension::RotationalStiffness`):**
   - Added `Dimension::RotationalStiffness`, `RotationalStiffnessDimension`, `NewtonMeterPerRadian` (`N·m/rad`), `KilonewtonMeterPerRadian` (`kN·m/rad`), aliases `RotationalStiffnessNmRad` / `RotationalStiffnessKNmRad`, constructor helpers `RotationalStiffness::newton_meters_per_radian` / `kilonewton_meters_per_radian`, and `EngineeringUnit::{NmPerRad, KNmPerRad}` parsing & SI conversion support.
2. **`crates/cemp-structural/src/surfaces_and_connections.rs`:**
   - Added `OrthotropicAxisConvention` (`LocalX`, `LocalY`, `ExplicitVector([f64; 3])`) and `StructuralOrthotropicMaterial` with positive-modulus, symmetry, and thermodynamic 2D/3D positive-definite compliance matrix validation (`validate()`).
   - Added `MaterialReference` (`Isotropic(u32)` / `Orthotropic(u32)`), `StructuralSurfaceThickness`, `SurfaceStiffnessType`, `StructuralSurfaceClassification`, `SurfaceNormalSense`, `StructuralSurfaceLocalAxes`, `StructuralSurfaceOpening`, and `StructuralSurface` with Newell-method normal/area/centroid/coplanarity metrics (`polygon_metrics()`).
   - Added `TranslationalDofBehavior` (`N/m`), `RotationalDofBehavior` (`N·m/rad`), `LineSupportCoordinateSystem`, `StructuralLineSupport`, `ConnectionModelKind`, and `StructuralSemiRigidJoint` enforcing joint-to-member and joint-to-surface nodal attachment and strict provenance tracking (`InputProvenanceStatus`).
   - Added `ExtendedStructuralModel` wrapping `#[serde(flatten)] pub base: StructuralModel` with `skip_serializing_if = "Vec::is_empty"` extension collections so legacy 1D static models serialize identically and retain identical `canonical_sha256()` digests.
3. **`crates/cemp-structural/src/verification.rs` (`verify_extended_structural_engineering`):**
   - Refactored verification entrypoints to compute digests against `ExtendedStructuralModel::canonical_sha256()` while leaving M6.6 `verify_structural_engineering(&StructuralModel, ...)` behavior untouched.
   - Added `CHK-13-SURFACES-AND-ORTHOTROPY` and `CHK-14-SEMI-RIGID-JOINTS-AND-LINE-SUPPORTS`, including orthotropic unit-weight vs. `rho * g0` reconciliation, planar surface & opening containment checks, connected-component support inclusion across surface openings, non-`Measured` human-review gating, and explicit `UnsupportedEntityNotice` emission (`NonLinearSupportOrHinge` / `Surface2D`) for `NonlinearSpring` / `SurfaceStiffnessType::Other`.

---

## 2. Modified & Created Files

- `crates/cemp-units/src/lib.rs`
- `crates/cemp-units/src/engineering.rs`
- `crates/cemp-units/tests/units_test.rs`
- `crates/cemp-structural/src/surfaces_and_connections.rs` *(new)*
- `crates/cemp-structural/src/lib.rs`
- `crates/cemp-structural/src/verification.rs`
- `crates/cemp-structural/tests/surfaces_orthotropic_tests.rs` *(new)*
- `ROADMAP.md`
- `docs/milestones/surfaces-orthotropic-acceptance-m6.7.2.md` *(this record)*

---

## 3. Verification Evidence

Executed on Windows (`main`, offline unit/structural/workspace suites without live RFEM mutation or modifying external DASK files):

1. `cargo fmt && cargo fmt --check` — **PASSED**
2. `cargo clippy --workspace --all-targets -- -D warnings` — **PASSED** (0 warnings)
3. `cargo test -p cemp-units` — **PASSED** (`20` integration tests including `test_rotational_stiffness_units`, plus `1` compile-fail doctest)
4. `cargo test -p cemp-structural --test surfaces_orthotropic_tests` — **PASSED** (`6` / `6` M6.7.2 tests: empty-extension hash identity, orthotropic 2D/3D positive-definiteness & axis validation, surface/opening/line-support/semi-rigid-joint validation, non-planar/degenerate/bad-opening rejection, zero/unattached spring rejection, Level 7 promotion + human-review + nonlinear/bad-density rejection)
5. `cargo test --workspace --all-targets` — **PASSED** (`0` failures across all workspace debug targets)
6. `cargo test --workspace --release --target-dir target/m6.7-release` — **PASSED** (`0` failures across all workspace release targets; isolated `--target-dir target/m6.7-release` used so the pre-existing `target/release/cemp-mcp.exe` PID `9700` file lock remains untouched)

---

## 4. Known Boundaries & Next Phase

- Dynamic domain schemas (modal settings, damping, nodal masses, load-to-mass conversion, `AccelerationTimeHistory` accelerograms, time-history integration cases, and dynamic result bundles) belong to **M6.7.3**.
- Live RFEM 6.16 surface/orthotropic/dynamic API serialization & execution belong to **M6.7.4**, and DASK-to-`ExtendedStructuralModel` full mapping belongs to **M6.7.5**–**M6.7.6**.
