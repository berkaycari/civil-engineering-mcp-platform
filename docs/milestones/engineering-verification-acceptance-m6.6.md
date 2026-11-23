# M6.6 — Generic Engineering Verification & `EngineeringChecked` (Level 7) Acceptance Record

**Date:** 2026-11-13  
**Branch:** `main`  
**Baseline:** M6.5 accepted (`03798ce`)  
**Status:** **ACCEPTED** (All 12 generic verification checks, strict Level 7 promotion gate, read-only MCP tool `cemp_structural_verify`, offline synthetic test suites, Rust fmt/check/clippy/test debug & release gates, Python tests, and whitespace checks passed)

---

## 1. Summary of Scope & Roadmap Reconciliation

Before coding, a scope conflict was identified and resolved with user approval between the existing `ROADMAP.md` (`M6.6 = DASK Maket end-to-end`) and the M6.6 specification (`Generic Engineering Verification & EngineeringChecked Level 7`):

1. **M6.6** — Generic Engineering Verification & `EngineeringChecked` (Level 7) *(this milestone)*
2. **M6.7** — DASK Maket end-to-end dynamic workflow *(preserves Modal, Time-History, and KYH1/KYH2 dynamic analysis scope)*
3. **M6.8** — Packaging, compatibility and reliability acceptance *(preserves fault-injection and compatibility scope)*

The accepted M6.5 implementation and `docs/milestones/rfem-live-results-acceptance-m6.5.md` were preserved untouched. Zero DASK-specific converters, zero live RFEM/AutoCAD mutations, and zero live solver executions were introduced in M6.6.

---

## 2. Verification Architecture & Implemented Capabilities

Implemented vendor-neutral engineering verification in `crates/cemp-structural/src/verification.rs` (re-exported from `cemp_structural`) and exposed read-only via `apps/cemp-mcp`:

### 2.1 The 12 Deterministic Engineering Checks

Every call to `verify_structural_engineering(&model, result_bundle, &context)` deterministically evaluates:

| # | Check ID | Category | Evaluates |
|---|----------|----------|-----------|
| 1 | `CHK-01-MODEL-COMPLETENESS` | `model_completeness` | Non-empty `model_name`, `StructuralModel::validate()`, and non-empty core structural collections (`nodes`, `lines`, `members`, `materials`, `cross_sections`, `nodal_supports`, `load_cases`, `static_analysis_settings`). |
| 2 | `CHK-02-CONNECTIVITY` | `node_member_connectivity` | Non-zero member segment lengths (`> geometry_length_tol_m`), member orientation validity, orphan nodes, and structural graph connected-component topology. |
| 3 | `CHK-03-MATERIAL-COMPLETENESS` | `material_completeness` | Finite positive $E, G, \nu, \gamma, \rho$, isotropic consistency ($E \approx 2G(1+\nu)$ within `material_elastic_rel_tol`), unit-weight vs $\rho g_0$ consistency (within `material_weight_rel_tol`), yield strength presence, explicit orthotropic constitutive properties ($E_1, E_2, E_3, G_{12}, G_{13}, G_{23}, \nu_{12}, \nu_{13}, \nu_{23}$), and explicit Timber constitutive declaration. |
| 4 | `CHK-04-CROSS-SECTION-COMPLETENESS` | `cross_section_completeness` | Non-empty section name and known `shape_type`, valid material reference, positive $A, I_y, I_z, J$, and explicit effective shear areas (`shear_area_y`, `shear_area_z`). |
| 5 | `CHK-05-SUPPORT-COMPLETENESS` | `support_boundary_conditions` | Supported nodes, global translational restraint in X/Y/Z, non-collinear or rotationally restrained support axes (catching 3D rigid-body spin mechanisms), and every structural connected component supported. |
| 6 | `CHK-06-HINGE-AND-CONNECTION` | `hinge_and_connections` | Double-ended axial/torsion/shear release mechanisms on member hinges, unresolved connection stiffness (`ConnectionClassification::Unresolved`), missing semi-rigid stiffness constants, and non-`Measured` semi-rigid/assumed connection provenance. |
| 7 | `CHK-07-LOADING-COMPLETENESS` | `load_case_and_combinations` | Non-empty load cases, non-zero loading definition per load case (self-weight or nodal/member loads), non-empty load combinations (when `require_load_combinations`), expected `LoadActionCategory` coverage, and verified load-case / loading note flags (`LoadingVerificationSpec`). |
| 8 | `CHK-08-ANALYSIS-CONFIG` | `analysis_configuration` | Valid `StructuralStaticAnalysisSettings`, non-zero `max_iterations` for nonlinear settings, and explicit `static_analysis_setting_id` binding on every load case. |
| 9 | `CHK-09-UNIT-CONSISTENCY` | `unit_consistency` | Recognized SI unit systems (`MetricSI`, `SI_MM_N`, `SI_M_KN`), `coordinate_system` (`cartesian_z_up` / `cartesian_z_down`), unit-norm `gravity_direction` consistent with coordinate Z axis, project unit-system compatibility, `DeclaredResultUnits` dimensional check via `cemp-units`, and result `EngineeringTable` column dimensions. |
| 10 | `CHK-10-SOLVER-AND-RESULTS` | `solver_and_result_reconciliation` | Expected model SHA-256 check, real solver provenance (`!is_fake_solver`, `SolverLifecycleState::Completed`, `has_results == true`), `solved_model_sha256 == model.canonical_sha256()`, `result_bundle_sha256` match, project ID & revision match, manifest integrity/freshness flags, referential integrity of nodal/support/member result rows, 3D force & moment global equilibrium ($\sum F, \sum M$ around origin under explicit `SupportReactionConvention`: `ActionOnSupport` or `ReactionOnStructure`), and linear combination superposition against weighted load cases. |
| 11 | `CHK-11-INPUT-PROVENANCE` | `input_provenance` | Counts `Measured`, `Estimated`, `Assumed`, and `Unknown` records across `provenance_records`, material orthotropic sources, and connection assumptions; blocks unconditionally on any critical `Unknown` value, and requires hash-bound `HumanEngineeringReview` for critical `Estimated` or `Assumed` inputs. |
| 12 | `CHK-12-UNSUPPORTED-ELEMENTS` | `unsupported_elements` | Surfaces curved/generic line types (`Spline`, `Circle`, `Other`), `MemberType::Other`, `MaterialCategory::Other`, `StaticAnalysisType::LargeDeformation`, and declared `UnsupportedEntityNotice` findings (`Surface2D`, `Panel2D`, `WallAssembly`, `GussetPlate`, `Solid3D`, `NonLinearMaterial`, `NonLinearSupportOrHinge`, `DynamicAnalysis`, `Other`) without silent discarding. |

Each check outputs: `check_id`, `category`, `status` (`PASS` / `FAIL` / `BLOCKED` / `NOT_APPLICABLE`), `severity` (`info` / `warning` / `error` / `critical`), `mandatory_for_level7`, `evidence_refs`, `entities`, `message`, and `requires_human_review`.

---

## 3. Strict Level 7 (`EngineeringChecked`) Promotion Rules

`evaluate_level7_promotion` enforces the following non-bypassable contract:

1. **Anti-Self-Certification:** Any input setting `baseline_level >= VerificationLevel::EngineeringChecked` is clamped to `WorkflowVerified` and explicitly records a blocking reason rejecting self-certification.
2. **Minimum Baseline Level:** `effective_baseline` must be at least `VerificationLevel::WorkflowVerified` (Level 6).
3. **Zero Staleness:** `provenance.staleness_reasons` must be empty (`evidence_fresh == true`).
4. **All Mandatory Checks Must Pass:** No mandatory check (`mandatory_for_level7 == true`) may have `CheckStatus::Fail` or `CheckStatus::Blocked`.
5. **No Unresolved Critical Unknowns:** Critical `Unknown` inputs block promotion unconditionally (`CHK-11`).
6. **Hash-Bound Human Engineering Review:** Whenever `context.require_human_review_for_level7` is true or any check flags `requires_human_review == true` (e.g., critical `Estimated`/`Assumed` inputs), a valid `HumanEngineeringReview` must be present with `approved: true`, non-empty `reviewer_name`, `reviewed_model_sha256 == model.canonical_sha256()`, and `reviewed_result_sha256 == bundle.canonical_sha256()` (when results are present).
7. **Deterministic Gate Output:** Only if all conditions above hold does `PromotionOutcome` transition to `gate_status: GateStatus::Promoted`, `achieved_level: VerificationLevel::EngineeringChecked`, `promoted_to_engineering_checked: true`. Otherwise it returns `Blocked` or `Failed` with exact `blocking_reasons`, `failed_check_ids`, and `blocked_check_ids`, leaving `achieved_level <= effective_baseline`.

---

## 4. Evidence & Provenance Model

- **Versioned Schema:** `STRUCTURAL_VERIFICATION_SCHEMA_VERSION = "cemp.structural.verification.v1"`.
- **Canonical Self-Digest:** `StructuralVerificationReport.report_sha256` hashes the canonical JSON serialization of the report deterministically (excluding `report_sha256` itself).
- **End-to-End Cryptographic Linkage (`VerificationProvenance`):**
  - `model_sha256` computed via `StructuralModel::canonical_sha256()`
  - `project_id`, `project_revision`
  - `solver_run_id`, `solved_model_sha256`, `result_bundle_sha256`, `result_archive_path`
  - `evidence_fresh` and `staleness_reasons`
- **Freshness Re-Evaluation (`StructuralVerificationReport::verify_freshness`):**
  Detects any subsequent change to:
  1. Source model SHA-256 (`model_hash_matches`)
  2. Result bundle SHA-256 or bundle presence/absence (`result_hash_matches`)
  3. Project revision (`revision_matches`)
  4. Project manifest on-disk validity (`manifest_valid`)

---

## 5. MCP Integration (`cemp_structural_verify`)

- **Tool Name:** `cemp_structural_verify` (total registered MCP tools: `29`).
- **Mode:** Strictly **read-only** (`read_only: true` in `StructuralVerifyToolReport`, schema `"cemp.mcp.structural_verify.v1"`); never writes workspace artifacts, manifests, RFEM models, or AutoCAD drawings, and never invokes external processes or live solvers.
- **Inputs (`StructuralVerifyParams`):**
  - Inline `model` or workspace-contained `model_file` (resolved via `cemp_project::manifest::resolve_safe_workspace_path`)
  - Optional inline `result_bundle` or workspace `result_bundle_file`
  - Optional workspace `project_file` (binds and cross-checks `project_id`, `project_revision`, and unit system)
  - Optional workspace `manifest_file` (runs `ArtifactManifest::verify_on_disk(workspace)` and tightens `manifest_integrity_valid` / `manifest_freshness_current`)
  - Optional inline `previous_report` or workspace `previous_report_file` (computes `freshness_against_previous`)
  - `context: VerificationEvidenceContext`
- **Stdout Isolation:** Zero non-protocol stdout writes; stdio transport carries exclusively JSON-RPC frames.

---

## 6. Test Fixtures & Results

1. **Crate Verification Suite (`crates/cemp-structural/tests/verification_test.rs` — 12 tests):**
   - Complete synthetic portal-frame promotion (`HEB 200` + `S235`, exact M6.5 benchmark physics & equilibrium/superposition) -> `Promoted` + identical `report_sha256` determinism + `verify_freshness` pass.
   - Sign convention coverage (`ActionOnSupport` and `ReactionOnStructure` both pass when matched; inverted signs fail `CHK-10`).
   - Baseline & anti-self-certification gate (`ContractVerified` blocked; pre-declared `EngineeringChecked` rejected).
   - Material completeness (missing `G`/`rho`/`yield_strength`, incomplete orthotropic constants, Poisson/shear mismatch).
   - Missing supports & 3D collinear rotational spin instability.
   - Incomplete load cases, missing combinations, unverified loading notes.
   - Unsupported element preservation (`LineType::Spline`, `MemberType::Other`, `UnsupportedEntityKind::Panel2D`).
   - Provenance matrix (`Measured` vs `Estimated` without/with hash-bound `HumanEngineeringReview` vs unwaivable critical `Unknown`).
   - Stale solver results (`is_fake_solver`, stale `solved_model_sha256`), coordinate mutation freshness invalidation, revision bump, and manifest invalidation.
   - Invalid `DeclaredResultUnits` dimension & contradicting gravity vector.
   - Failed global equilibrium & failed linear displacement superposition.
   - Generic DASK-compatibility multi-finding diagnostic scenario (Panels + Wall Assemblies + Gusset Plates + missing orthotropic balsa constants + unresolved connection stiffness + incomplete supports + unverified loading surfaced simultaneously without silent discarding).
2. **MCP Integration Suite (`apps/cemp-mcp/tests/structural_verification_test.rs` + `stdio_handshake_test.rs`):**
   - End-to-end real JSON-RPC MCP `cemp_structural_verify` call over `tokio::io::duplex` promoting workspace `model.json` + `results.json` + `cemp_project.json` + `manifest.json` while verifying workspace files remain untouched (`read_only: true`).
   - Inline blocked check + `freshness_against_previous` staleness verification.
   - Workspace path traversal (`../escape.json`) rejection.
   - On-disk `results.json` tampering detection via manifest SHA-256 verification.
   - Real subprocess `stdio` handshake asserting `29` registered tools including `cemp_structural_verify`.

---

## 7. Quality Gate Results (All Verified After Final Code/Formatting Edits)

| Gate | Command | Result |
|------|---------|--------|
| Formatting | `cargo fmt --all -- --check` | **PASS** (exit 0) |
| Workspace Check | `cargo check --workspace --all-targets` | **PASS** (exit 0) |
| Strict Lints | `cargo clippy --workspace --all-targets -- -D warnings` | **PASS** (exit 0, 0 warnings) |
| Debug Workspace Tests | `cargo test --workspace --all-targets` | **PASS** (`303 passed; 0 failed; 0 ignored`) |
| Release Workspace Tests | `cargo test --workspace --release --target-dir target\release-verify` *(isolated target-dir used because live `target\release\cemp-mcp.exe` was held open by the IDE MCP server)* | **PASS** (`304 passed; 0 failed; 0 ignored`, includes 1 doc-test) |
| Python Worker Tests | `& "D:\Dlubal\RFEM 6.16\bin\python.exe" -m unittest discover -s workers/rfem-python/tests -v` | **PASS** (`56` tests in `6.487s`, OK) |
| Whitespace / Git Diff | `git diff --check` | **PASS** (exit 0) |

---

## 8. Known Limitations

1. **1D Linear Static Mechanics Scope:** M6.6 verifies 1D linear static models (beams, columns, trusses, rigid/pinned/semi-rigid connections, global equilibrium, linear combination superposition). Nonlinear `LargeDeformation`, buckling stability eigenvalues, time-history/modal dynamics (deferred to M6.7), and 2D/3D FEM surface/solid internal stress equilibrium are flagged explicitly via `CHK-12` and cannot be silently passed.
2. **Lumped UDL Moment Approximation:** Global equilibrium moment checks lump uniform member loads (`StructuralMemberUniformLoad`) at segment midpoints along straight segments; for multi-segment polylines this integrates segment-by-segment, which assumes straight segments between consecutive polyline vertices.
3. **Optional Contextual Declarations:** Because `StructuralModel` preserves backward-compatible M6.2–M6.5 struct layouts, external 2D surfaces/walls/orthotropic constants/semi-rigid joint stiffnesses that live outside `StructuralModel`'s 1D schema must be supplied via `VerificationEvidenceContext` (where M6.7's converters will populate them directly).
4. **Engineering Responsibility:** `VerificationLevel::EngineeringChecked` within CEMP establishes algorithmic completeness, physical equilibrium/superposition consistency, cryptographic freshness, and evidence traceability; final statutory design sign-off remains the responsibility of a licensed structural engineer.

