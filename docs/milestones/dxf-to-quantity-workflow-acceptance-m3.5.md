# M3.5 Acceptance Record — End-to-End DXF-to-Quantity Workflow

**Date:** 2026-11-09  
**Status:** Completed (`M3.5.1`, `M3.5.1.1`, `M3.5.2`, `M3.5.3`, and `M3.5.4` implemented and verified)  
**Milestone:** M3.5  
**Target Branch:** `main`

---

## 1. Milestone Overview

Milestone M3.5 delivers a deterministic, traceable, and verifiable end-to-end engineering quantity takeoff workflow connecting headless DXF drawings to typed Excel quantity schedules and project artifact manifests:

**DXF → Geometry → Measurement → Quantity Takeoff → EngineeringTable → Preview → Explicit Approval → XLSX Apply → Readback Verification → Project Manifest Registration**

All operations are bounded, unit-aware, dimensionally checked, and protected by explicit human approval, cryptographic preview-token binding, fail-closed workbook preservation, and atomic replacement with semantic readback verification.

---

## 2. Architecture Boundaries

M3.5 strictly preserves the CEMP crate dependency hierarchy:

- `cemp-units`: Typed physical dimensions, `EngineeringUnit`, `QuantityValue`, and `EngineeringTable`.
- `cemp-project`: Project identity, revision tracking, workspace path containment (`resolve_safe_workspace_path`, `normalize_rel_path_str`), and `ArtifactManifest`.
- `cemp-geometry`: Format-independent 2D planar geometry primitives (`LineSegment2`, `Arc2`, `Circle2`, `Polyline2`), `GeometricTolerance`, and `EntityMetadata`.
- `cemp-dxf`: Headless DXF ingestion (`DxfReader`, `DxfImportOptions`, `ImportPolicy`, `ImportResult`) and unit scaling to SI meters.
- `cemp-excel`: Generic geometry measurement extraction (`extract_geometry_measurements_with_policy`), typed quantity takeoff (`QuantityInput`, `QuantityReport`, `QuantityKind`, `QuantitySource`, `compute_source_entity_id`), and XLSX inspection/creation/readback (`quantity_report_table_for_worksheet`, `read_quantity_report_from_worksheet`).
- `apps/cemp-mcp`: Application workflow orchestration (`apps/cemp-mcp/src/workflows/dxf_quantity.rs`), transactional XLSX mutation (`apps/cemp-mcp/src/tools.rs`), and MCP server tool registration (`apps/cemp-mcp/src/lib.rs`).

**Boundary Verification:** `cemp-excel` does **not** depend on `cemp-dxf`. No new workspace crates or third-party dependencies were introduced.

---

## 3. Submilestone Completion Summary

| Submilestone | Scope | Status | Commit |
|---|---|---|---|
| **M3.5.1** | Core measurement engine, drawing units (`declared_units`, `effective_units`, `unit_override`), original DXF entity type preservation (`source_type`), direct geometry `QuantityKind` variants, `ConcreteAreaThickness`, structured `QuantitySource` provenance | Completed | `be5b5b2a8818c3737c01371a79d15276bf9a01b6` |
| **M3.5.1.1** | Collision-resistant length-prefixed SHA-256 `compute_source_entity_id`, strict `DirectGeometry` category restriction, strict `ConcreteAreaThickness` positive finite boundary validation, reconciliation semantics for missing independent totals | Completed | `3a2f31629eea9957102feac7edd95c45cc592653` |
| **M3.5.2** | Application workflow orchestration in `apps/cemp-mcp/src/workflows/dxf_quantity.rs`, layer filtering, deterministic layer takeoff recipes, reconciliation integration, canonical SHA-256 preview token, empty-model completeness fix (`measured_entity_count == 0` -> `Failed`), custom worksheet table/readback support | Completed | `9290d50620fbbba4063006276fbf4de71a4a1b4e` |
| **M3.5.3** | MCP tool integration (`cemp_dxf_quantity_preview` and `cemp_dxf_quantity_apply`) in `apps/cemp-mcp/src/tools.rs` and `apps/cemp-mcp/src/lib.rs`, bounded preview row truncation, JSON-RPC protocol & handler tests | Completed | `850449a8c13451cc5db239d94831cde0130da440` |
| **M3.5.4** | Transaction hardening, deterministic failure-injection test suite across temp creation, write, readback, backup digest, replacement, restoration, manifest commit, backup cleanup, and concurrency locking; full acceptance record & release quality gates | Completed | `3cef04073869a766bfe279198877bd1d2bb61b3e` |
| **M3.5.5** | DXF source snapshot integrity hardening: read/hash source in one immutable snapshot, parse from cursor, pre-replacement source re-resolution and SHA-256 validation callback, regression tests | Completed | `fix(workflow): bind DXF digest to parsed source snapshot` |

---

## 4. DXF Unit Normalization and Provenance

- `cemp_dxf::reader::ImportResult` preserves strongly-typed `DxfDrawingUnits`:
  - `declared_units: DxfDrawingUnits` — raw unit declared by `$INSUNITS` in the DXF header (including `Unitless` or `Unsupported(i16)`).
  - `effective_units: DxfDrawingUnits` — unit used to normalize coordinates into canonical SI meters (`m`) during DXF ingestion.
  - `unit_override: Option<DxfDrawingUnits>` — caller-supplied explicit unit override, if any.
  - `units: DxfDrawingUnits` — effective units alias retained for backward compatibility.
- Because `cemp-dxf` normalizes all imported geometry coordinates into SI meters once during ingestion, `workflows::dxf_quantity` never applies a second unit conversion during measurement or quantity takeoff.
- Unitless DXF drawings without an explicit `unit_override` are rejected with `DxfError::UnitlessDrawingWithoutOverride`. Unsupported `$INSUNITS` codes without an explicit `unit_override` are rejected with `DxfError::UnsupportedUnits`.
- Each generated `QuantityRow` records `SourceArtifactContext` in `QuantitySource.artifact` containing `path`, `sha256`, `format: "dxf"`, `declared_units`, `effective_units`, and `unit_override`.

---

## 5. Entity Metadata and Provenance Preservation

- `cemp_geometry::EntityMetadata` and `GeometryEntity` preserve `layer: String`, `handle: Option<String>`, and `source_type: Option<String>` (`"LINE"`, `"ARC"`, `"CIRCLE"`, `"LWPOLYLINE"`, `"POLYLINE"`).
- `compute_source_entity_id` computes a collision-resistant, delimiter-safe identifier (`entity:<sha256_hex>`) over length-prefixed canonical fields: `project_id`, `project_revision`, `artifact_path`, `artifact_sha256`, `layer`, `handle` (or fallback index when absent), and `source_entity_type`.
- Every `QuantityRow` preserves both the deterministic `element_id` (`entity:<sha256_hex>`) and human-readable provenance fields in `QuantitySource` (`artifact`, `entity_handle`, `layer: Option<String>`, `source_entity_type`, `drawing_reference`, `note`), which round-trip losslessly through the hidden `__CEMP_METADATA__` payload in the XLSX worksheet.

---

## 6. Layer Filtering and Recipe Model

- Layer selection (`selected_layers`) and recipe matching (`recipes`) use **exact, case-sensitive layer name matching** without implicit trimming or case folding.
- Validation rules enforced before or during preview/apply:
  - Empty, whitespace-only, or leading/trailing-whitespace layer names are rejected.
  - Empty `selected_layers` or duplicate layers in `selected_layers` are rejected.
  - Empty `recipes` are rejected.
  - Every layer in `selected_layers` must have at least one recipe, and every recipe's `layer` must appear in `selected_layers`.
  - Duplicate or conflicting recipes on the same layer producing the same target `QuantityKind` are rejected.
  - Multiple recipes on the same layer producing **distinct** `QuantityKind` values (e.g., `ConcreteFromArea` -> `ConcreteVolume` and `DirectGeometry(Perimeter)` -> `PerimeterLength` on `"SLABS"`) are supported and sorted deterministically by `(layer, target_quantity_kind)`.
  - Every configured recipe must match at least one valid entity measurement (`recipe_match_counts[idx] > 0`); unused recipes or recipes whose required measurement kind is disabled in `enabled_measurements` fail validation explicitly.
- Entities on unselected layers are counted in `filtered_out_entity_count` and their layer names are listed deterministically in `filtered_out_layers` without being treated as geometry errors.

---

## 7. Supported Geometry and Quantity Calculations

| Geometry Primitive | Supported Measurements | Supported Recipe Operations & Output Quantities |
|---|---|---|
| `LINE` (`LineSegment2`) | `Length` (`m`) | `DirectGeometry(Length)` → `GeometricLength` (`m`) |
| `ARC` (`Arc2`) | `Length` (`m`) | `DirectGeometry(Length)` → `GeometricLength` (`m`) |
| Open `LWPOLYLINE` / `POLYLINE` (`Polyline2`, `closed = false`) | `Length` (`m`) | `DirectGeometry(Length)` → `GeometricLength` (`m`) |
| Closed `LWPOLYLINE` / `POLYLINE` (`Polyline2`, `closed = true`, straight or bulged) | `Area` (`m²`), `Perimeter` (`m`) | `DirectGeometry(Area)` → `GeometricArea` (`m²`)<br/>`DirectGeometry(Perimeter)` → `PerimeterLength` (`m`)<br/>`ConcreteFromArea { thickness_m }` → `ConcreteVolume` (`m³`, $V = A \times t$) |
| `CIRCLE` (`Circle2`) | `Area` (`m²`), `Circumference` (`m`) | `DirectGeometry(Area)` → `GeometricArea` (`m²`)<br/>`DirectGeometry(Circumference)` → `CircumferenceLength` (`m`)<br/>`ConcreteFromArea { thickness_m }` → `ConcreteVolume` (`m³`, $V = A \times t$) |

- `ConcreteFromArea { thickness_m }` validates that `thickness_m` is finite and strictly positive (`> 0.0`) and delegates to `QuantityInput::ConcreteAreaThickness`, which uses checked `AreaM2::try_mul_length`.
- Open polylines, lines, and arcs do not produce areas or concrete volumes; closed polylines and circles do not produce open `Length` measurements.

---

## 8. Strict vs Permissive Policy and Completeness Semantics

- **DXF Import Policy (`import_policy`)**:
  - `ImportPolicy::Strict`: Rejects the workflow immediately on any unsupported DXF entity (`POINT`, `TEXT`, `MTEXT`, `INSERT`, `HATCH`, `SPLINE`, `ELLIPSE`, `DIMENSION`, `SOLID`, `3DFACE`, `MESH`), non-planar 3D coordinates ($|z| > \text{tolerance}$), tilted extrusion vectors, or invalid polyline vertex counts.
  - `ImportPolicy::Permissive`: Records `UnsupportedEntityWarning` items in `import_warnings` and continues importing supported planar entities.
- **Geometry Measurement Policy (`measurement_policy`)**:
  - `MeasurementPolicy::Strict`: Rejects the workflow if any selected entity produces a measurement diagnostic (e.g., `POLYLINE_SELF_INTERSECTION`) or lacks a matching recipe for its primitive type.
  - `MeasurementPolicy::Permissive`: Records per-entity diagnostics in `geometry_diagnostics` and continues extracting valid measurements.
- **Empty Model Completeness Fix**:
  - Both `cemp_excel::takeoff::extract_geometry_measurements_with_policy` and `workflows::dxf_quantity::preview_dxf_quantity` enforce that zero measured entities (`measured_entity_count == 0`, including when `total_entity_count == 0`) is never reported as `Complete`. Empty DXF imports, zero selected entities, or zero valid quantity rows return an explicit error.
- **Takeoff Completeness (`TakeoffCompleteness`)**:
  - `Complete`: `import_warnings.is_empty() && geometry_diagnostics.is_empty() && measurement_report.completeness == MeasurementCompleteness::Complete && excluded_measurement_entity_count == 0 && recipe_matched_entity_count == selected_entity_count`.
  - `Partial`: Returned under permissive policy when at least one valid quantity row is produced alongside import warnings, geometry diagnostics, or excluded entities on selected layers. Sets `requires_partial_approval = true` and requires `allow_partial_results = true` in addition to `approved = true` on apply.

---

## 9. Independent Total Reconciliation

- `expected_totals` is optional:
  - `None` (omitted): `reconciliation_requested = false`, `reconciliation_passed = None`, `reconciliation = None`.
  - `Some(vec![])` (explicitly empty): `reconciliation_requested = true`; all non-zero calculated quantity kinds fail reconciliation with `ReconciliationIssue::MissingIndependentTotal` (`expected: "missing (interpreted as zero)"`).
  - `Some(entries)`: Validates each entry before calculation (rejecting unknown quantity labels, duplicate quantity kinds, non-finite or negative values, and invalid/incompatible engineering units), converts compatible units explicitly into the canonical `QuantityKind` unit, and runs `QuantityReport::reconcile` across all 7 quantity kinds with explicit $10^{-9}$ tolerance.
- When `reconciliation_passed == Some(false)`, `can_apply` is `false`, `apply_blockers` lists the failure, and `apply_dxf_quantity` refuses to mutate the target workbook.

---

## 10. Preview Fingerprint and Apply Revalidation

- **Immutable Source Snapshot Ingestion (M3.5.5):**
  - In `preview_dxf_quantity()`, the source DXF is read into memory once as an immutable byte slice (`fs::read`).
  - Both file size and SHA-256 digest are computed directly from this exact byte snapshot (`Sha256::digest(&source_bytes)`).
  - The DXF document is parsed from the identical byte snapshot using `DxfReader::read_from_reader(&mut Cursor::new(&source_bytes), &import_options)`, eliminating any window for file modification between digest calculation and parsing.
- `compute_dxf_quantity_preview_token` computes a domain-separated SHA-256 hex digest (`CEMP_DXF_QUANTITY_PREVIEW_TOKEN_V1\n` + canonical JSON bytes) over:
  1. `schema_version` (`"cemp-dxf-quantity-preview-v1"`)
  2. `project_id` and `project_revision`
  3. Normalized `source_dxf_path` and `source_dxf_sha256`
  4. `declared_units`, `effective_units`, and `unit_override`
  5. `import_policy`, `measurement_policy`, sorted `enabled_measurements`, and `tolerance` (`distance_m` and `angle_rad` canonical IEEE-754 `u64` bits, normalizing `-0.0` to `+0.0`)
  6. `selected_layers` and sorted canonical `recipes` (including `thickness_m` bits)
  7. Sorted canonical `expected_totals` (distinguishing `None` vs `Some([])` vs `Some(entries)`)
  8. Normalized `output_xlsx_path` and `worksheet`
  9. `table_sha256` (canonical SHA-256 of the generated `EngineeringTable`, including definition, columns, provenance, row IDs, cell values, and structured cell sources)
  10. `inner_excel_preview_token` (binding existing target workbook SHA-256, operation mode, row diff, and preservation state)
- On `apply_dxf_quantity`:
  - Verifies `approved == true` (and `allow_partial_results == true` when `requires_partial_approval == true`).
  - Re-runs `preview_dxf_quantity` against current disk state and verifies `recomputed.preview_token == apply_request.preview_token`, `recomputed.reconciliation_passed != Some(false)`, and `recomputed.excel_preview.preservation_safe`.

---

## 11. M3.4 Transactional XLSX and Manifest Integration

`apply_dxf_quantity_with_filesystem` delegates workbook mutation to `handle_excel_table_apply_with_filesystem_and_validators`, preserving all M3.4/M3.4.1 guarantees:

1. In-process per-workbook concurrency lock (`acquire_workbook_lock`).
2. Fail-closed OOXML preservation assessment (`assess_workbook_preservation`): rejects workbooks with unmanaged sheets, formulas, custom styles/number formats, hidden sheets, external relationships, or unknown ZIP parts before any write.
3. Multi-sheet CEMP workbook preservation: existing CEMP-managed worksheets other than the target worksheet are preserved unchanged.
4. Exclusive temporary workbook creation (`.workbook.cemp-tmp-...`), serialization, and reopen inspection.
5. Dual semantic readback verification on the temporary workbook before replacement:
   - `EngineeringTable` equality check (`imported == params.table`).
   - `QuantityReport` semantic readback check (`quantity_report_from_table(&imported, &recomputed.quantity_report)`), verifying every row ID, `QuantityKind`, `QuantityValue`, unit, and `QuantitySource` provenance field.
6. Pre-replacement TOCTOU path and SHA-256 re-verification of the target workbook.
7. Pre-replacement source validator callback (M3.5.5): executes after temporary workbook readback and target TOCTOU check, but strictly before target backup creation and replacement. Re-resolves the source DXF path via `resolve_safe_workspace_path`, verifies `is_file()`, verifies path identity, and recomputes the SHA-256 digest to ensure the input DXF was not modified between recomputed preview generation and replacement.
8. Collision-protected backup creation (`.workbook-backup-...`) with backup SHA-256 digest verification against the pre-replacement hash.
9. Controlled replacement (`rename`) with automatic backup restoration if replacement fails, and explicit recovery artifact path reporting if restoration also fails.
10. Atomic `manifest.json` registration under `ArtifactType::ScheduleXlsx` (`write_manifest_atomically_with_filesystem`); if manifest commit fails, the workbook is rolled back to its original state.
11. Post-commit backup cleanup warnings never roll back an already committed transaction; warnings and `recovery_artifacts` are surfaced in `DxfQuantityApplyReport`.

---

## 12. MCP Tool Contracts

Registered in `CempServer` (`apps/cemp-mcp/src/lib.rs`) and implemented in `apps/cemp-mcp/src/tools.rs`:

- `cemp_dxf_quantity_preview` (`DxfQuantityPreviewParams` → `DxfQuantityPreview`):
  - Read-only analysis and preview token generation.
  - Supports `max_preview_rows` (`1..=5000`, default `500`), setting `preview_rows_truncated = true` when `quantity_rows` is truncated for transport while keeping `quantity_row_count`, `table_sha256`, and `preview_token` bound to the complete takeoff.
- `cemp_dxf_quantity_apply` (`DxfQuantityApplyParams` → `DxfQuantityApplyReport`):
  - Requires `approved: true` (and `allow_partial_results: Some(true)` for partial takeoffs) plus the matching `preview_token`.

---

## 13. Test and Failure-Injection Matrix

| Test Suite | Coverage | Result |
|---|---|---|
| `crates/cemp-excel/tests/quantity_tests.rs` | 15 tests: concrete/reinforcement/formwork takeoff, direct geometry kinds & forbidden categories, area × thickness validation, collision-resistant entity IDs, strict/permissive measurement policies, empty-model `Failed` completeness, reconciliation semantics, structured provenance round-trip | 15 passed |
| `apps/cemp-mcp/tests/dxf_quantity_workflow_test.rs` | 10 comprehensive integration tests covering all supported geometry primitives (`LINE`, `ARC`, open `LWPOLYLINE`, closed `LWPOLYLINE`, bulge `LWPOLYLINE`, `CIRCLE`), unit/provenance matrix, layer matching & recipe validation, strict/permissive import & measurement policies, empty DXF rejection, reconciliation semantics, 17-point preview token sensitivity, fail-closed preservation, full M3.5.4 failure-injection matrix (temp creation, write, readback inspection, semantic quantity readback mismatch, backup creation, backup digest failure/mismatch, replacement failure, replacement+restoration failure, manifest failure rollback, backup cleanup warnings, workbook lock contention), and M3.5.5 source snapshot integrity & pre-replacement validation | 10 passed |
| `apps/cemp-mcp/tests/tools_test.rs` | 14 tests including `handle_dxf_quantity_preview` and `handle_dxf_quantity_apply` parameter validation, partial result approval gates, unitless DXF rejection, reconciliation failure, row truncation, manifest verification, and pre-replacement validator target preservation & temp cleanup | 14 passed |
| `apps/cemp-mcp/tests/mcp_protocol_test.rs` | Full in-memory duplex JSON-RPC lifecycle including tool discovery (`cemp_dxf_quantity_preview`, `cemp_dxf_quantity_apply`), preview call, unapproved apply rejection, approved apply commit, and `cemp_manifest_verify` verification | 1 passed |

---

## 14. Quality Gate Results

All mandatory workspace quality gates were executed locally on Windows:

- `cargo fmt --check` — **Passed**
- `cargo check --workspace --all-targets` — **Passed**
- `cargo test --workspace --all-targets` — **Passed** (all unit, integration, and doc tests across all crates)
- `cargo test --workspace --release` — **Passed**
- `cargo clippy --workspace --all-targets -- -D warnings` — **Passed** (zero warnings)
- `git diff --check` — **Passed**
- **GitHub Actions CI Status:** Local quality gates passed; remote GitHub Actions status was not independently verified from the local environment.

---

## 15. Known Limitations and Deferred Scope

- **Planar 2D Geometry Scope:** Only planar 2D DXF entities (`LINE`, `ARC`, `CIRCLE`, `LWPOLYLINE`, `POLYLINE`) in world XY coordinates are measured. Non-planar 3D geometry, arbitrary OCS/UCS transformations, blocks (`INSERT`), hatches (`HATCH`), splines (`SPLINE`), ellipses (`ELLIPSE`), text/dimensions, and topology repair remain unsupported and are reported explicitly.
- **No Excel Formula Evaluation:** Excel formula recalculation is not supported; existing workbooks containing formulas, custom styles, macros, charts, or unmanaged sheets are rejected by the fail-closed preservation policy.
- **Process-Local Concurrency Locking:** `acquire_workbook_lock` provides deterministic in-process synchronization; cross-process OS file locking and OS-level race-free directory handles (`openat`) remain future hardening items.
- **Filesystem Race Boundaries:** While the pre-replacement source validation callback and target TOCTOU checks eliminate any window where source or target were modified prior to the check, user-space checks cannot eliminate external modifications occurring in the sub-millisecond window between the check and atomic replacement without OS-level file locking (`LockFileEx`/`flock`) or kernel atomic directory operations (`openat`).

---

## 16. Commit SHAs and Branch Verification

- **M3.5.1.1 Baseline Commit:** `3a2f31629eea9957102feac7edd95c45cc592653`
- **M3.5.2 Commit:** `9290d50620fbbba4063006276fbf4de71a4a1b4e` (`feat(workflow): implement M3.5.2 DXF quantity orchestration`)
- **M3.5.3 Commit:** `850449a8c13451cc5db239d94831cde0130da440` (`feat(mcp): implement M3.5.3 DXF quantity preview and apply`)
- **M3.5.4 Commit:** `3cef04073869a766bfe279198877bd1d2bb61b3e` (`test(m3.5): complete transaction hardening and acceptance`)
- **M3.5.5 Commit:** Recorded in git history on `main` (`fix(workflow): bind DXF digest to parsed source snapshot`)
