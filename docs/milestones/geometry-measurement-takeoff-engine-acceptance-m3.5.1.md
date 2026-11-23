# M3.5.1 & M3.5.1.1 Acceptance Record — Geometry Measurement & Takeoff Engine Foundation and Hardening

**Date:** 2026-11-09<br/>
**Status:** Completed (including M3.5.1.1 correctness & provenance hardening)<br/>
**Milestone:** M3.5.1 / M3.5.1.1 of M3.5<br/>
**Target Branch:** `main`

## 1. Objectives & Delivered Capabilities

M3.5.1 and M3.5.1.1 establish the foundational engineering measurement and quantity calculation engine for integrating DXF drawings with traceable Excel quantity reports. The implementation strictly adheres to crate boundaries: `cemp-dxf` remains independent of `cemp-excel`, and `cemp-excel` does not depend on `cemp-dxf`. All application orchestration is deferred to M3.5.2 (`apps/cemp-mcp/src/workflows/dxf_quantity.rs`).

### 1.1 DXF Drawing Unit Provenance & Coordinate Normalization
- Extended `cemp_dxf::reader::ImportResult` to preserve:
  - `declared_units: DxfDrawingUnits`: Unit explicitly declared by DXF header `$INSUNITS` (including `DxfDrawingUnits::Unitless` or `DxfDrawingUnits::Unsupported(i16)`).
  - `effective_units: DxfDrawingUnits`: Unit actually used for coordinate scaling to SI meters.
  - `unit_override: Option<DxfDrawingUnits>`: Caller-supplied unit override (if provided).
  - `units: DxfDrawingUnits`: Maintained for backward compatibility, reflecting effective units.
- Geometry coordinate scaling remains normalized to SI meters upon ingestion. Storing declared vs. effective units prevents double conversion downstream while recording precise drawing unit provenance.
- Implemented and verified unit test matrix in `crates/cemp-dxf/tests/dxf_adapter_tests.rs`:
  - Declared millimeters without override.
  - Declared meters without override.
  - Unitless drawing without override (rejected with `DxfError::UnitlessDrawingWithoutOverride`).
  - Unitless drawing with millimeter override (successfully scaled).
  - Declared unit with explicit override (override honored, declared preserved).
  - Prevention of double conversion.

### 1.2 Original DXF Entity Type Preservation
- Extended `cemp_geometry::EntityMetadata` and `GeometryEntity` with `source_type: Option<String>` and builder/accessor methods (`with_source_type`, `source_type`).
- `cemp_dxf::convert_drawing` preserves exact entity types: `LINE`, `ARC`, `CIRCLE`, `LWPOLYLINE`, and legacy `POLYLINE`.
- Entity counting in `cemp_dxf::workflow::DxfWorkflow::inspect()` distinguishes `LWPOLYLINE` from legacy `POLYLINE` without inferring types from `GeometryPrimitive::type_name()`.
- Entity metadata survives cloning and serialization without leaking DXF internal types into `cemp-geometry`.

### 1.3 Measurement Policy & Completeness Tracking
- Extended `cemp_excel::takeoff` with:
  - `MeasurementPolicy`: `Strict` (fails if any diagnostic occurs) or `Permissive` (collects valid measurements and logs per-entity diagnostics).
  - `MeasurementCompleteness`: `Complete`, `PartialWithDiagnostics`, `Failed`.
  - `GeometryMeasurementReport`: Contains `total_entity_count`, `measured_entity_count`, `measurement_count`, `excluded_entity_count`, `diagnostics`, `measurements`, and `completeness`.
- `extract_geometry_measurements_with_policy`:
  - Accurately tracks unique measured entity indices to avoid discrepancy when an entity yields multiple measurements or diagnostics (e.g. self-intersecting closed polyline producing a valid perimeter but failing area).
  - `measured_entity_count`: Count of unique entities yielding at least one valid measurement.
  - `excluded_entity_count = total_entity_count.saturating_sub(measured_entity_count)`.
  - Completeness evaluation:
    - `Failed` if `measured_entity_count == 0` (including empty models with `total_entity_count == 0`).
    - `Complete` if `diagnostics.is_empty() && excluded_entity_count == 0`.
    - `PartialWithDiagnostics` otherwise.
- Maintained `extract_geometry_measurements` as a backward-compatible strict wrapper returning `Result<Vec<GeometryMeasurement>, Vec<GeometryDiagnostic>>`.

### 1.4 Type-Safe Direct Geometry Quantities & Area × Thickness Calculation
- Extended `QuantityKind` with direct geometry variants:
  - `GeometricLength` (`m`)
  - `GeometricArea` (`m²`)
  - `PerimeterLength` (`m`)
  - `CircumferenceLength` (`m`)
- Updated unit mappings, column labels, and label parsing.
- Extended `QuantityInput` with:
  - `ConcreteAreaThickness { element_id, area, thickness, source }`: Calculates concrete volume ($V = A \times t$) using checked `AreaM2::try_mul_length` and finite, strictly positive validation.
  - `DirectGeometry { element_id, quantity_type, value, source }`: Direct geometry measurement input with checked dimensional validation against target `quantity_type`.
- Independent reconciliation in `QuantityReport::reconcile()` validates all 7 quantity kinds against expected totals with explicit $10^{-9}$ tolerances.

### 1.5 Structured Quantity Provenance
- Extended `QuantitySource` with optional fields:
  - `artifact: Option<SourceArtifactContext>` (path, SHA-256, format, `declared_units: Option<String>`, `effective_units: Option<String>`, `unit_override: Option<String>`).
  - `entity_handle: Option<String>`.
  - `layer: Option<String>`.
  - `source_entity_type: Option<String>`.
- Fully backward compatible with existing serialized JSON records via `#[serde(default)]`.
- Verified round-trip through typed Excel workbook export and readback without loss or corruption.

### 1.6 API Compatibility & Source-Level Boundaries
- **Serialized-Data Compatibility:** Provided by `#[serde(default)]` on all new struct fields (`EntityMetadata.source_type`, `QuantitySource.artifact`, `QuantitySource.entity_handle`, `QuantitySource.layer`, `QuantitySource.source_entity_type`). Legacy JSON payloads without these fields deserialize cleanly.
- **Existing Field & Accessor Compatibility:** Existing struct fields (`ImportResult.units`, `ImportResult.model`, `ImportResult.warnings`, `EntityMetadata.layer`, `EntityMetadata.handle`) and accessors remain fully available. Existing consumers reading these fields function without modification.
- **Source-Level Breaking Changes for Struct-Literal Consumers:** External consumers constructing public structs (`cemp_dxf::reader::ImportResult`, `cemp_geometry::EntityMetadata`) using raw struct-literal syntax without `..Default::default()` will encounter compile errors due to newly added fields. Full Rust source compatibility cannot be claimed for struct-literal syntax; constructor/builder functions or `with_*` methods should be preferred.
- **Type Clarification:** `cemp_dxf::reader::ImportResult` stores strongly-typed `DxfDrawingUnits` (`declared_units: DxfDrawingUnits`, `effective_units: DxfDrawingUnits`, `unit_override: Option<DxfDrawingUnits>`, `units: DxfDrawingUnits`), while `cemp_excel::takeoff::SourceArtifactContext` stores optional human-readable strings (`Option<String>`) for generic serialized metadata.

### 1.7 M3.5.1.1 Hardening Capabilities
1. **Collision-Resistant Source Entity Identity (`compute_source_entity_id`)**:
   - Replaced fragile `path:layer:handle` string concatenation with length-prefixed canonical encoding hashed via SHA-256 (`entity:<sha256_hex>`).
   - Fields included: `project_id`, `project_revision`, `artifact_path`, `artifact_sha256`, `layer`, `handle`, and `source_entity_type`.
   - Length-prefixing guarantees that colons or path separators within field values cannot cause delimiter collisions.
   - Drawing discrimination: drawings with missing paths but differing SHA-256 digests produce distinct IDs.
   - Preserves human-readable provenance fields independently in `QuantitySource` (`source.entity_handle`, `source.layer`, `source.source_entity_type`, `source.artifact`).
2. **DirectGeometry Category Restriction**:
   - Strictly restricted to `GeometricLength`, `GeometricArea`, `PerimeterLength`, and `CircumferenceLength`.
   - Rejects non-geometric kinds (`ConcreteVolume`, `ReinforcementMass`, `FormworkArea`) with `QuantityDiagnostic::InvalidInput`, preventing bypass of dedicated calculation paths.
3. **ConcreteAreaThickness Strict Boundary Validation**:
   - Enforces finite and strictly positive area (`area.value() > 0.0`) and thickness (`thickness.value() > 0.0`).
   - Zero, negative, NaN, and infinity values are explicitly rejected with `QuantityDiagnostic::InvalidInput`.
   - Arithmetic overflow returns `QuantityDiagnostic::Arithmetic`.
4. **Reconciliation Semantics for Missing Independent Totals**:
   - When a calculated quantity total is zero and missing from `independent`: interpreted as expected zero, producing no diagnostic and maintaining consistency.
   - When a calculated quantity total is non-zero and missing from `independent`: produces `ReconciliationIssue::MissingIndependentTotal` with expected `"missing (interpreted as zero)"`.
   - Unit mismatches produce `ReconciliationIssue::IncompatibleUnit`.
   - Value discrepancies produce `ReconciliationIssue::Mismatch`.
   - All seven quantity kinds are verified simultaneously.

---

## 2. Testing & Verification

1. **DXF Tests (`crates/cemp-dxf/tests/dxf_adapter_tests.rs`)**:
   - `test_dxf_unit_provenance_and_override_matrix`
   - `test_polyline_round_trip_both_encodings`
   - All 13 adapter tests, 5 workflow tests, 5 unit tests pass (23 passed).

2. **Takeoff & Quantity Tests (`crates/cemp-excel/tests/quantity_tests.rs`)**:
   - `test_geometry_measurement_policy_permissive_strict_and_completeness`
   - `test_concrete_area_thickness_and_direct_geometry_calculations`
   - `test_structured_provenance_backward_compatibility_and_round_trip`
   - `test_direct_geometry_forbidden_categories_and_allowed_kinds` (M3.5.1.1)
   - `test_concrete_area_thickness_strict_boundary_validation` (M3.5.1.1)
   - `test_collision_resistant_source_entity_identity` (M3.5.1.1)
   - `test_reconciliation_semantics_missing_independent_totals_and_all_kinds` (M3.5.1.1)
   - All 14 quantity tests, 17 preservation tests, 6 workbook tests, 3 unit tests pass (40 passed).

3. **Workspace Quality Gates**:
   - `cargo fmt --check`
   - `cargo check --workspace --all-targets`
   - `cargo clippy --workspace --all-targets -- -D warnings`
   - `cargo test --workspace --all-targets`
   - `cargo test --workspace --release`
   - `git diff --check`

---

## 3. Scope Boundaries & Deferred Work

- **No Crate Dependency Violation:** `cemp-excel` does NOT depend on `cemp-dxf`.
- **No Unsafe Execution:** No shell commands, Python scripts, or unbounded code execution introduced.
- **Deferred to M3.5.2:** Application workflow orchestration (`apps/cemp-mcp/src/workflows/dxf_quantity.rs`), recipe models, layer filtering, and preview token generation.
- **Deferred to M3.5.3:** MCP tools (`cemp_dxf_quantity_preview` and `cemp_dxf_quantity_apply`) and tool registration.
- **Deferred to M3.5.4:** Transaction hardening, failure injection tests, and end-to-end acceptance.
