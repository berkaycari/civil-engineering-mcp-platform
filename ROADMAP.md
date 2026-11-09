# CEMP Roadmap

**Project:** Civil Engineering MCP Platform (CEMP)
**Repository:** `berkaycari/civil-engineering-mcp-platform`
**Primary branch:** `main`
**Last roadmap review:** 2026-11-09

This is the single source of truth for project progress. Detailed implementation
evidence remains in the linked architecture, ADR, and milestone documents.

## Vision

CEMP is a Rust-first, cross-platform Model Context Protocol platform for civil and
structural engineering workflows. It provides bounded, typed, auditable operations
for project models, geometry, quantities, validation, application adapters, and
artifact verification without making GUI automation or an AI model the engineering
authority.

## Architectural principles

1. Rust owns the shared project model, engineering types, units, deterministic
   calculations, geometry, validation, revisions, permissions, manifests, and MCP
   contracts.
2. Application-specific SDKs, COM, .NET, Python compatibility, and OS-specific
   behavior stay behind versioned adapter/worker contracts.
3. Physical quantities have explicit dimensions and units; adapter boundaries never
   pass unexplained engineering numbers.
4. Engineering logic is deterministic and testable. AI agents orchestrate bounded
   operations but do not silently replace solvers or professional judgment.
5. Mutations use preview/diff, revision preconditions, explicit approval, and
   readback verification where applicable.
6. Core capabilities are cross-platform by default; platform-specific integrations
   advertise their prerequisites accurately.
7. Artifacts are verified through reopen/readback, semantic comparison, hashes, and
   manifests. A successful API response alone is not engineering evidence.
8. CEMP never claims professional certification, code compliance, or design safety
   without independent engineering review.
9. No arbitrary shell, script, Python `exec`/`eval`, or unbounded application API
   execution is exposed as a normal MCP operation.

## Current status

**M4 is Completed.** M2.1, M2.2, M2.3, M2.4, M2.4.2, M3.1, M3.2, M3.3,
M3.4, M3.4.1 (including M3.4.1.1 and M3.4.1.2 hardening), M3.5
(M3.5.1, M3.5.1.1, M3.5.2, M3.5.3, M3.5.4, and M3.5.5), and M4 (M4.1, M4.2, M4.3,
and M4.4) are implemented and locally verified. M2.4 is complete for the bounded
headless DXF workflow; advanced DXF editing and preview/apply remain future work.
M3 completes the XLSX engine, quantity takeoff, and headless DXF-to-quantity
workflow (`cemp_dxf_quantity_preview` and `cemp_dxf_quantity_apply`). M4 establishes
the versioned worker protocol (`cemp.worker.ipc` v1.0), trusted host worker registry,
isolated process launcher, bounded JSON Lines IPC framing, operation lifecycle
orchestration, timeout/cancellation/reconciliation state machine, and deterministic
failure-injection hardening.

Latest completed implementation commits:

- `188f1816020fe5529e429040fab57f99bfad7e42` — `feat(adapter): implement M4.1 versioned worker contracts`
- `0bb9bf4697655faf9d7c67e90022041e21dee2a8` — `feat(runtime): implement M4.2 trusted worker registry and launcher`
- `6086b106dc1fb8b71e18a28e9aab81bad21cce24` — `feat(runtime): implement M4.3 worker IPC and operation lifecycle`

Verification status for that commit:

- `cargo fmt --check` — passed
- `cargo check --workspace --all-targets` — passed
- `cargo test --workspace --all-targets` — passed
- `cargo test --workspace --release` — passed
- `cargo clippy --workspace --all-targets -- -D warnings` — passed
- `git diff --check` — passed
- GitHub Actions CI — pending remote verification / status unverified locally

## Milestones

Status values are `Completed`, `In Progress`, `Planned`, or `Blocked`. A milestone
is only `Completed` when implementation and verification evidence are available.

### M0 — Reconnaissance and architecture decisions

**Status:** Completed

**Objectives and deliverables**

- Establish CEMP identity, repository conventions, reference policy, and the
  Rust-first multi-language architecture.
- Define boundaries for project models, adapters, MCP, units, manifests, and
  engineering verification.
- Record selected AutoCAD/DXF and SAP2000 research references.

**Acceptance criteria**

- Architecture and reference constraints are documented.
- The repository has an actionable implementation baseline.

**Evidence:** historical planning material consolidated here; detailed baseline
history is retained in [M1 acceptance](docs/milestones/M1-acceptance-record.md).

### M1 — Rust core and MCP foundation

**Status:** Completed

**Objectives and deliverables**

- Establish the Rust workspace and `cemp-units`, `cemp-project`,
  `cemp-adapter-api`, and `cemp-mcp`.
- Implement dimension-safe quantities, project identity/revisions, artifact
  manifests, worker contracts, and the initial MCP server.
- Implement `cemp_system_info`, `cemp_project_init`, and
  `cemp_manifest_verify`.

**Acceptance criteria**

- Workspace compiles and foundation tests pass.
- MCP stdio JSON-RPC lifecycle and initial tools are integration-tested.
- Project artifacts and hashes are deterministic and typed.

**Evidence:** [M1 acceptance record](docs/milestones/M1-acceptance-record.md),
commit `0b108c871f398434e04c418d6b0241a2b4d9a6ea`.

### M1.1 — Type safety, containment, and overwrite hardening

**Status:** Completed

**Objectives and deliverables**

- Add compile-time dimension safety and validated unit presets/project names.
- Prevent accidental project/manifest overwrites.
- Separate artifact integrity from revision freshness.
- Add canonical hashing and workspace path containment.
- Remove environment-detection false positives.

**Acceptance criteria**

- Invalid dimensions fail at compile time.
- Traversal, absolute, UNC, and invalid workspace paths are rejected.
- Existing artifacts are preserved on collisions and deterministic hashes remain
  stable.

**Evidence:** [M1 acceptance record](docs/milestones/M1-acceptance-record.md),
commit `6caf1d575df1ee7fe699d2ff90333d02636b0487`.

### M1.1.1 — Resilience and filesystem seam hardening

**Status:** Completed

**Objectives and deliverables**

- Introduce a filesystem test seam and deterministic failure injection.
- Guarantee rollback and ownership preservation during partial project creation.
- Resolve existing ancestors for safe containment checks.
- Verify Windows junction escape rejection.

**Acceptance criteria**

- Partial writes roll back without deleting pre-existing files.
- Cleanup failures preserve the original error.
- Junction/symlink escapes are rejected on the supported CI matrix.

**Evidence:** [M1 acceptance record](docs/milestones/M1-acceptance-record.md),
commit `4338ec538fcdc9efa203e7a8db48a7b70dd12567`, and the documented 3-platform
CI verification.

### M1.2 — Architecture audit and engineering baseline

**Status:** Completed

**Objectives and deliverables**

- Audit the repository against the architecture and security boundaries.
- Record implementation status separately from planned or researched capabilities.
- Establish the headless DXF decision record and engineering safety boundaries.

**Acceptance criteria**

- Audit findings and known risks are documented.
- The next milestone has explicit scope and acceptance boundaries.

**Evidence:** [system audit](docs/architecture/system-audit.md), [M1 acceptance
record](docs/milestones/M1-acceptance-record.md), and
[ADR-001](docs/adr/ADR-001-headless-dxf-geometry-engine.md).

### M2.1 — Headless geometry core and DXF vertical slice

**Status:** Completed

**Objectives and deliverables**

- Implement `cemp-geometry` with validated `Point2`, `Vector2`, `LineSegment2`,
  `Circle2`, `Arc2`, `BoundingBox2`, entities, metadata, and models.
- Keep canonical coordinates in meter-based, dimension-safe quantities.
- Implement `cemp-dxf` using `dxf` 0.6.2 for planar LINE, CIRCLE, and ARC import/export.
- Support explicit drawing units, unitless overrides, layer/handle metadata,
  structured warnings, strict/permissive import policy, and planar checks.
- Verify an actual DXF export/readback semantic round trip.

**Acceptance criteria**

- Geometry rejects non-finite coordinates, invalid radii, and degenerate geometry.
- Supported units are converted correctly; unknown and unitless cases are explicit.
- Unsupported entities and non-planar/tilted geometry never disappear silently.
- Unit, geometry, adapter, malformed-input, metadata, and round-trip tests pass.
- Windows, Ubuntu, and macOS CI pass.

**Evidence:** [M2.1 acceptance record](docs/milestones/M2.1-acceptance-record.md),
[ADR-001](docs/adr/ADR-001-headless-dxf-geometry-engine.md), commit
`581801ad600642d918a2baf84f8e4ef0da6b7b2a`.

### M2.2 — LWPOLYLINE and bulge support

**Status:** Completed

**Objectives and deliverables**

- Import and export LWPOLYLINE and POLYLINE entities.
- Model line, bulge, arc, and curve segments without leaking DXF structs into the
  domain.
- Preserve layer and entity handle/metadata mapping. Full block management and
  text/dimensions remain deferred because they are not required for safe
  polyline round trips.
- Preserve closed/open state and supported planar extrusion semantics.
- Keep unsupported entities behind the existing controlled strict/permissive policy.

**Acceptance criteria**

- Straight, bulged, and supported curve segments round-trip semantically within
  documented tolerance.
- Unsupported OCS, non-planar, malformed, and invalid bulge inputs produce explicit
  errors or structured warnings.
- Fixtures and strict/permissive tests cover all supported behavior.

### M2.3 — Geometry validation and measurement

**Status:** Completed

**Objectives and deliverables**

- Formalize the geometric tolerance system and measurement operations.
- Add bounding boxes, intersections, overlap checks, gap and duplicate detection.
- Detect closed/open polyline issues and validate geometry topology.
- Produce deterministic, typed validation reports tied to entity metadata.

**Evidence:** [M2.3 acceptance record](docs/milestones/M2.3-acceptance-record.md).

### M2.3.1 — Geometry validation correctness and test hardening

**Status:** Completed

**Objectives and deliverables**

- Keep determinant, cross-product, and distance comparisons dimensionally valid.
- Preserve tangent classifications and filter coincident-circle arc intervals.
- Validate polyline and mixed primitive combinations explicitly.
- Accept only the expected shared endpoint between adjacent contour segments.
- Expand regression coverage for scale, topology, arc intervals, and measurements.

**Acceptance criteria**

- Unsupported combinations are reported explicitly and are never represented as
  an intersection `None`.
- Disjoint arcs on one circle return `None`; partial and exact overlaps are distinct.
- Custom measurement tolerances are available for closed polyline area.
- Geometry and workspace quality gates pass with deterministic results.

### M2.3.2 — Final geometry edge-case hardening

**Status:** Completed

**Objectives and deliverables**

- Detect line-circle intersections at segment endpoints even when the infinite
  line projection falls outside the segment.
- Dispatch Circle-Line validation through the existing intersection algorithm.
- Classify reverse-directed representations of the same arc as duplicates.
- Add regression tests for all three edge cases.

**Acceptance criteria**

- Measurements and validations are deterministic and tolerance-aware.
- Every diagnostic identifies affected entities and relevant metadata.
- Fixtures cover valid, invalid, duplicate, overlapping, gapped, open, and
  endpoint-intersection geometry.

### M2.3.3 — Arc endpoint contact classification

**Status:** Completed

**Objectives and deliverables**

- Distinguish point contact from positive-length same-circle arc overlap.
- Preserve direction-independent coincident arc detection and wraparound behavior.
- Verify adjacent bulge arc segments only share their expected endpoint.
- Add analytical regression coverage for endpoint, overlap, duplicate, disjoint,
  and adjacent-bulge cases.

**Acceptance criteria**

- Same-circle arcs return `None`, `Point`, `Overlap`, or `Coincident` according
  to their actual common set.
- Valid adjacent bulge segments do not produce `POLYLINE_SELF_INTERSECTION`.
- All workspace quality gates pass deterministically.

### M2.4 — DXF workflow integration and evidence

**Status:** Completed

**Objectives and deliverables**

- Add drawing inspection, entity query/filtering, DXF creation, and a bounded
  import/validate/export workflow.
- Expose controlled DXF operations through typed MCP contracts with workspace
  containment and overwrite gates.
- Reopen and verify exports before reporting success.

**Acceptance criteria**

- Every implemented operation has typed inputs/outputs, explicit units, bounded
  paths, failure behavior, and readback verification.
- No DXF library type leaks through public domain or MCP contracts.
- Cross-platform headless tests and path/overwrite security tests pass.

**Evidence:** [M2.4 acceptance record](docs/milestones/M2.4-acceptance-record.md).

Preview/diff/apply and revision-aware mutations remain deferred. When a project
manifest exists, verified DXF exports are registered through an atomic update and
the result is included in the workflow report.

### M2.4.1 — DXF workflow reliability hardening

**Status:** Completed

- DXF temporary files are created exclusively in the destination directory.
- Verified exports use atomic rename when no target exists and rollback-based
  replacement when an existing target must be preserved cross-platform.
- Replacement and manifest restoration failures preserve recovery artifacts and
  report their exact paths.
- Deterministic filesystem failure injection covers DXF write, replacement,
  rollback, manifest write, manifest replacement, and restoration failures.

**Evidence:** Commit `4637952b38b3e8a75f18794aab28ccd706007876`, the M2.4
acceptance record, and the workspace quality gates.

### M2.4.2 — Filesystem transaction hardening

**Status:** Completed

- Exclusive temporary-file creation prevents collisions, symlink traversal, and
  pre-existing temporary-file overwrite.
- Replacement strategy is explicit: atomic rename for new targets and
  rollback-based replacement for existing targets.
- Deterministic filesystem failure injection verifies DXF export, replacement,
  rollback, manifest write, manifest replacement, and restoration behavior.

**Evidence:** M2.4 acceptance record, deterministic transaction regression tests,
and the workspace quality gates.

### M3 — Excel and engineering quantity system

**Status:** Completed

**Objective:** Generate reliable Excel tables, quantities, and reports from the
shared engineering project model while keeping formulas, units, provenance, and
artifact verification explicit.

#### M3.1 — XLSX engine selection and basic I/O

**Status:** Completed

- Select and document the Rust XLSX read/write boundary in
  [ADR-002](docs/adr/ADR-002-excel-engine.md).
- Add the isolated `cemp-excel` crate with typed workbook inspection and
  deterministic basic workbook creation.
- Read worksheet names, dimensions, and typed non-empty cells.
- Write text, numeric, boolean, and error cells.
- Define formula, style, macro, and recalculation boundaries without claiming
  formula evaluation.

**Acceptance criteria**

- The selected libraries and licenses are recorded in an ADR.
- Basic read/write and invalid-input tests pass on supported platforms.
- Third-party workbook types do not cross the `cemp-excel` API boundary.
- Formula, style, macro, and recalculation limitations are explicit.

**Evidence:** [M3.1 acceptance record](docs/milestones/M3.1-acceptance-record.md),
[ADR-002](docs/adr/ADR-002-excel-engine.md), and commit `6f363b9`.

#### M3.2 — Engineering tables and quantity model

**Status:** Completed

- Extend `cemp-units` with mass units and checked finite-value/runtime unit
  handling without introducing a competing quantity framework.
- Implement typed engineering tables with stable definitions, columns, rows,
  typed cells, optional values, validation diagnostics, and provenance.
- Map tables through `cemp-excel` while preserving worksheet, unit, row, source
  coordinate, and project revision metadata.
- Harden table metadata round trips, integer boundaries, missing-row-ID
  detection, and checked quantity arithmetic.
- Encode engineering table integers losslessly rather than converting `i64`
  values to IEEE-754 worksheet numbers.

**Acceptance criteria**

- Length, area, volume, mass, and force retain explicit dimensions and units.
- Mass and force cannot be implicitly converted; invalid dimensions and
  non-finite values fail explicitly.
- Rounding is explicit and presentation-only.
- Invalid table schemas/cells produce deterministic diagnostics.
- Excel table round trips preserve units, row identity, source coordinates, and
  serialized project provenance without caller reconstruction.
- Integer table cells preserve the complete `i64` range through export/import.
- Cross-dimensional validated calculations use checked APIs; legacy operators
  remain compatibility-only and are not suitable for M3.3 calculation paths.

**Evidence:** [M3.2 acceptance record](docs/milestones/M3.2-acceptance-record.md),
unit and Excel integration tests, and workspace quality gates.

#### M3.3 — Quantity takeoff and reporting

**Status:** Completed

- Extract explicitly supported length and area measurements from the existing
  geometry model, with source-handle and unsupported-input diagnostics.
- Produce element-level concrete, reinforcement steel, and formwork quantity
  rows through extensible, checked calculation models.
- Generate deterministic Excel quantity tables containing inputs, formulas,
  units, provenance, and validation status; reopen and read back reports.
- Add independent aggregation/reconciliation and stale-revision checks.

**Acceptance criteria**

- Takeoffs can be traced to source entities and project revisions.
- Independent reconciliation catches mismatches and stale inputs.
- Report outputs are read back and verified.

**Boundary:** M3.3 accepts explicit, bounded geometry measurements and typed
quantity inputs. It does not infer structural semantics from arbitrary DXF
layers, perform full DXF-to-quantity mapping, or automate an end-to-end drawing
workflow. Those responsibilities belong to M3.5, which will add the explicit
mapping, exclusions, entity traceability, and verified DXF quantity workflow.

**Evidence:** [M3.3 acceptance record](docs/milestones/M3.3-acceptance-record.md),
quantity and Excel integration tests, and workspace quality gates.

#### M3.3.1 — Quantity correctness and reporting hardening

**Status:** Completed

- Enforce source project, revision, and element identity for every calculation.
- Reconcile only dimensionally compatible totals using explicit absolute and
  relative tolerances; missing totals, invalid values, and unit mismatches are
  deterministic diagnostics.
- Verify Excel unit cells, project provenance, row identity/count, and semantic
  report equality after readback. Tampered or incomplete workbooks are rejected.

**Evidence:** [M3.3.1 acceptance record](docs/milestones/M3.3.1-acceptance-record.md),
hardening regression tests, and workspace quality gates.

#### M3.4 — Excel MCP integration

**Status:** Completed

- Add Excel inspection and typed data-read operations.
- Add controlled table creation/update with preview and apply.
- Integrate manifests, artifact verification, and common project revisions with DXF.

**Acceptance criteria**

- Excel mutations require preview, approval, and revision preconditions.
- Outputs are reopened/read back and linked to artifact evidence.
- No arbitrary spreadsheet code or unbounded application execution is exposed.

**Evidence:** [M3.4 acceptance record](docs/milestones/M3.4-acceptance-record.md),
workspace quality gates, and MCP regression tests.

#### M3.4.1 — Excel transaction, preservation & recovery hardening

**Status:** Completed (including M3.4.1.1 and M3.4.1.2 reliability hardening)

- Enforce a strict fail-closed update policy for existing workbooks using event-driven XML parsing (`quick-xml`): reject updates if the workbook package contains unknown parts, missing package parts (`[Content_Types].xml`, `_rels/.rels`, `xl/_rels/workbook.xml.rels`), or unsupported features (formulas including namespace-prefixed `<x:f>`, custom styles, extra `cellXfs` entries, cell style references `s != "0"`, number formats, merged cells, drawings, charts, hidden sheets, named ranges, hyperlinks, external relationship targets, unresolvable targets, unreferenced worksheet parts, or unmanaged sheets) and keep original files untouched with identical SHA-256.
- Separate temporary file reservation and exclusive creation: hold exclusive file ownership throughout write and avoid pre-release race windows.
- Decouple commit point from backup cleanup: manifest replacement is the commit point; backup cleanup failures emit warnings (`CommittedWithCleanupWarning`) without causing destructive rollbacks that would desynchronize manifest and workbook hashes.
- Collision-proof no-clobber backup paths (`backup_file`) with process ID, sequence numbers, and UUID nonces.
- Fail-closed backup digest verification: compute and verify backup SHA-256 matches expected original digest before replacement; abort on any failure or mismatch, restoring original target workbook or preserving backup with exact recovery path on restoration failure.
- Transactional workbook replacement and rollback: preserve backups in the target directory, execute atomic replacement, and roll back on error.
- Restore failures during rollback preserve recovery artifacts and report their exact paths.
- Concurrency locking: in-process per-workbook RAII locking prevents concurrent conflicting mutations.
- TOCTOU & containment guard: re-validate safe workspace path containment and target file digest immediately before replacement to prevent overwriting concurrent external modifications.
- Safe preview diff semantics: handle inspection errors (`WorkbookUnavailable`), unmanaged worksheets (`WorksheetUnmanaged`), and invalid table metadata (`InvalidTableMetadata`) with explicit `diff_status` and `diff_diagnostic` fields without reporting misleading row diff counts. Genuine row diffs reported for managed worksheets (`Calculated`).

**Acceptance criteria**

- Non-CEMP and unmanaged workbook features are never silently overwritten or destroyed.
- Atomic replacement and manifest registration roll back cleanly on failure.
- Backup verification is fail-closed with deterministic restoration or recovery preservation.
- Commit-point semantics prevent desynchronization between manifest and workbook digests.
- Restoration failure explicitly reports recovery artifact paths.
- Deterministic failure-injection tests verify temp creation, write, readback, replacement, restoration, manifest update, backup verification, backup cleanup, and concurrency behavior.
- All workspace quality gates pass deterministically.

**Evidence:** [M3.4.1 acceptance record](docs/milestones/M3.4.1-acceptance-record.md), unit and failure-injection tests, and workspace quality gates.

#### M3.5 — Geometry/DXF quantity integration

**Status:** Completed

The M3.5 milestone connects the existing geometry and DXF capabilities with the existing engineering quantity and Excel reporting infrastructure without coupling `cemp-excel` to the DXF format. Application orchestration lives in `apps/cemp-mcp/src/workflows/dxf_quantity.rs`.

##### M3.5.1 — Core measurement engine, drawing units & provenance
**Status:** Completed
- Preserve both declared units (`$INSUNITS`) and effective normalization units in `cemp_dxf::ImportResult`, with full unit override and coordinate scaling matrix tests.
- Preserve original DXF entity types (`LINE`, `ARC`, `CIRCLE`, `LWPOLYLINE`, `POLYLINE`) in `cemp-geometry::EntityMetadata` and `GeometryEntity`.
- Extend `cemp-excel::takeoff` with `extract_geometry_measurements_with_policy()`, `GeometryMeasurementReport`, `MeasurementPolicy` (`Strict`/`Permissive`), and permissive completeness tracking (`Complete`, `PartialWithDiagnostics`, `Failed`).
- Extend `QuantityKind` with type-safe direct geometry variants: `GeometricLength`, `GeometricArea`, `PerimeterLength`, and `CircumferenceLength`, with dimensionally checked reconciliation across all 7 quantity kinds.
- Implement explicit closed planar area × thickness concrete volume calculation ($V = A \times t$) and direct geometry calculation in `QuantityInput` with checked arithmetic and non-negative finite validation.
- Extend `QuantitySource` with structured DXF metadata (`SourceArtifactContext`, handle, layer, source entity type, declared/effective units) with lossless round-trip and backward-compatible serialization.

**Evidence:** [M3.5.1 acceptance record](docs/milestones/M3.5.1-acceptance-record.md), unit and integration tests in `cemp-dxf` and `cemp-excel`, and workspace quality gates.

##### M3.5.1.1 — Geometry takeoff correctness & provenance hardening
**Status:** Completed
- Implement collision-resistant, delimiter-safe source entity identity (`compute_source_entity_id`) using length-prefixed canonical encoding and SHA-256 (`entity:<sha256_hex>`), discriminating across paths with separators, differing SHA-256 digests without paths, identical handles across drawings, and source entity types while independently preserving human-readable provenance in `QuantitySource`.
- Restrict `QuantityInput::DirectGeometry` strictly to geometric kinds (`GeometricLength`, `GeometricArea`, `PerimeterLength`, `CircumferenceLength`) and reject bypass of dedicated concrete, reinforcement, or formwork calculation paths.
- Enforce strictly positive and finite validation on `ConcreteAreaThickness` (`area > 0.0` and `thickness > 0.0`), rejecting zero, negative, NaN, and infinity values with typed diagnostics.
- Document and verify reconciliation semantics for missing independent totals: zero calculated totals are consistent without entries, non-zero calculated totals fail with `MissingIndependentTotal`, and all 7 quantity kinds are verified simultaneously.
- Clarify public struct-literal source-level compatibility boundaries and exact declared unit types in documentation.

**Evidence:** [M3.5.1 acceptance record](docs/milestones/M3.5.1-acceptance-record.md), regression tests in `crates/cemp-excel/tests/quantity_tests.rs`, and workspace quality gates.

##### M3.5.2 — Application workflow orchestration (DXF → Geometry → Quantity → EngineeringTable)
**Status:** Completed
- Implement `apps/cemp-mcp/src/workflows/dxf_quantity.rs` orchestrating DXF ingestion, layer filtering, permissive/strict measurement extraction, recipe evaluation, and `EngineeringTable` generation.
- Add typed reconciliation against independent totals using `QuantityValue` and explicit units with $10^{-9}$ tolerances, distinguishing omitted (`None`) from empty (`Some(empty)`).
- Implement preview token generation (`sha256:<hex>`) cryptographically binding DXF file path, DXF SHA-256 hash, output path, worksheet, table hash, recipes, layer filter, import/measurement policies, unit override, tolerances, expected totals, completeness, and project ID/revision.
- Implement `apply_dxf_quantity` delegating to M3.4 transactional Excel apply with semantic `QuantityReport` readback verification and `ArtifactType::ScheduleXlsx` manifest registration.
- Add headless workflow integration tests with synthetic DXF fixtures in `apps/cemp-mcp/tests/dxf_quantity_workflow_test.rs`.

##### M3.5.3 — MCP tool integration (`cemp_dxf_quantity_preview` & `cemp_dxf_quantity_apply`)
**Status:** Completed
- Expose `cemp_dxf_quantity_preview` (read-only analysis, diagnostics, diff summary, bounded preview rows, preview token) in `apps/cemp-mcp/src/tools.rs`.
- Expose `cemp_dxf_quantity_apply` (transactional mutation, mandatory explicit approval, partial-approval gate, revision/hash preconditions) in `apps/cemp-mcp/src/tools.rs`.
- Register both tools on `CempServer` in `apps/cemp-mcp/src/lib.rs`.
- Add MCP protocol and handler integration tests in `apps/cemp-mcp/tests/mcp_protocol_test.rs` and `apps/cemp-mcp/tests/tools_test.rs`.

##### M3.5.4 — Transaction hardening, failure injection & full acceptance
**Status:** Completed
- Reuse existing M3.4 transactional replacement, in-process workbook locking, fail-closed preservation assessment, exclusive temporary files, reopen readback verification, and backup SHA-256 verification.
- Register verified reports in `manifest.json` under `ArtifactType::ScheduleXlsx`.
- Add deterministic failure-injection tests for temporary creation, write, readback, replacement, backup restoration, and manifest commit in `apps/cemp-mcp/tests/dxf_quantity_workflow_test.rs`.
- Produce [M3.5 acceptance record](docs/milestones/M3.5-acceptance-record.md).
- Pass full quality gate: `cargo fmt --check`, `cargo check --workspace --all-targets`, `cargo test --workspace --all-targets`, `cargo test --workspace --release`, `cargo clippy --workspace --all-targets -- -D warnings`, `git diff --check`.

**Acceptance criteria**

- Takeoff inputs, exclusions, and recipes are explicit and deterministic.
- Imported DXF geometry, drawing units, and generated quantity rows are traceable to source entities.
- Report artifacts are reopened, semantically checked, and registered in the artifact manifest under `ScheduleXlsx`.
- Existing workbooks with unmanaged styles or formulas are protected by fail-closed preservation.

**Evidence:** [M3.5 acceptance record](docs/milestones/M3.5-acceptance-record.md), [M3.5.1 acceptance record](docs/milestones/M3.5.1-acceptance-record.md), commits `9290d50`, `850449a`, and `3cef040`, and workspace quality gates.

##### M3.5.5 — DXF source snapshot integrity hardening
**Status:** Completed
- In `preview_dxf_quantity()`, read source DXF once into an immutable byte snapshot, compute SHA-256 and size from the exact bytes, and parse from cursor memory via `DxfReader::read_from_reader()`.
- Add an optional pre-replacement validation callback to `handle_excel_table_apply_with_filesystem_and_validators()` executing before target workbook backup and replacement.
- In `apply_dxf_quantity_with_filesystem()`, re-resolve the source DXF path, verify existence and regular file status, verify path identity, and recompute SHA-256 against the recomputed preview before any target mutation.
- Add regression tests covering single-snapshot parsing/hashing, successful apply with unchanged source, source modified after preview, source modified after apply recomputation before pre-replacement validator, source path changes or deletion, target XLSX/manifest non-mutation on failure, and existing M3.4 Excel transaction tests.

**Evidence:** [M3.5 acceptance record](docs/milestones/M3.5-acceptance-record.md), regression tests in `apps/cemp-mcp/tests/dxf_quantity_workflow_test.rs` and `apps/cemp-mcp/tests/tools_test.rs`, and workspace quality gates.

### M4 — Worker runtime and process infrastructure

**Status:** Completed

**Objectives and deliverables**

- Implement versioned JSON worker contracts, lifecycle management, process discovery,
  capability negotiation, and stdio IPC.
- Validate requests/responses and enforce operation ID, correlation ID, permission
  scope, timeout, cancellation, and uncertain-outcome reconciliation semantics.
- Add structured logging, audit, crash handling, restart behavior, and core tests on
  Windows, macOS, and Linux.

#### M4.1 — Versioned adapter contract and worker protocol

**Status:** Completed

- Formalize `ProtocolVersion`, `ProtocolVersionRange`, and `negotiate_protocol_version` (`cemp.worker.ipc` v1.0) in `cemp-adapter-api::protocol`.
- Implement `WorkerDescriptor`, `PlatformConstraint`, `CapabilityContract`, `IdempotencyClassification`, `RetryClassification`, and `negotiate_capabilities` with strict host allowlist intersection and anti-escalation validation.
- Implement `WorkerMessageEnvelope` and `WorkerMessage` JSON Lines framing with distinct `operation_id` and `correlation_id` validation, `#[serde(deny_unknown_fields)]`, and `OperationState` (`Accepted`, `Running`, `Succeeded`, `Failed`, `CancellationRequested`, `Cancelled`, `TimedOut`, `Uncertain`, `ReconciliationRequired`).
- Preserve M1 baseline contracts (`AdapterContract`, `Capability`, `WorkerRequest`, `WorkerResponse`, `OperationStatus`) for backward serialized compatibility.

#### M4.2 — Trusted worker registry, discovery, and process launcher

**Status:** Completed

- Implement `WorkerRegistry`, `RegisteredWorkerSpec`, `EnvironmentPolicy`, `WorkerConcurrencyPolicy`, `WorkerRestartPolicy`, and `WorkerAvailabilityReport` in `apps/cemp-mcp/src/workers/registry.rs`.
- Enforce canonical trusted executable root and working directory containment, symlink/junction escape rejection, shell/script execution prohibition, argument allowlisting, and `env_clear()` environment isolation with value redaction.
- Implement `ManagedWorkerProcess` in `apps/cemp-mcp/src/workers/process.rs` with bounded JSON Lines stdout framing, bounded stderr ring-buffer draining, graceful shutdown, forced termination, and exit-status capture.
- Add deterministic cross-platform `cemp-test-worker` fixture binary and integration tests in `apps/cemp-mcp/tests/worker_runtime_test.rs`.

#### M4.3 — Worker IPC, lifecycle, and operation runtime

**Status:** Completed

- Implement `WorkerRuntime`, `WorkerLifecycleState`, `WorkerExecutionRequest`, `WorkerExecutionOutcome`, `OperationLedgerEntry`, and `OperationReconciliationReport` in `apps/cemp-mcp/src/workers/runtime.rs`.
- Enforce startup handshake protocol negotiation, worker identity verification, capability allowlist intersection, and anti-escalation checks before transitioning to `Ready`.
- Enforce host-side permission scopes, mandatory human approval (`approved = true`), and workspace project/revision preconditions before dispatching operation requests.
- Implement strict correlation ID and operation ID routing, duplicate/mismatched response rejection, bounded operation timeouts, cancellation requests with grace periods, `Uncertain` / `ReconciliationRequired` classification for interrupted mutations/analyses, and `reconcile_operation` verification.

#### M4.4 — Security, reliability, failure injection, and acceptance

**Status:** Completed

- Add `acknowledge_external_reconciliation` to `WorkerRuntime` for resolving `Uncertain` / `ReconciliationRequired` operations after worker crash/restart via verified out-of-band artifact/manifest evidence.
- Add deterministic failure-injection test coverage in `apps/cemp-mcp/tests/worker_runtime_test.rs` for handshake failures (identity mismatch, protocol mismatch, malformed JSON, timeout, startup crash), mid-operation crashes, protocol violations (mismatched correlation ID, duplicate response, oversized stdout frame), stderr floods, restart policy bounds (`Never` vs `OnCrash { max_restarts }`), and cross-operation recovery.
- Document worker runtime architecture and IPC design in [ADR-003](docs/adr/ADR-003-worker-runtime-and-ipc.md) and verification evidence in [M4 acceptance record](docs/milestones/M4-acceptance-record.md).

**Acceptance criteria**

- Worker failures, crashes, timeouts, cancellations, and uncertain outcomes are
  explicit and testable.
- The MCP surface never exposes arbitrary Python `exec`, `eval`, or unrestricted
  shell execution.
- Worker compatibility is versioned and capability-driven.

**Evidence:** [M4 acceptance record](docs/milestones/M4-acceptance-record.md), [ADR-003](docs/adr/ADR-003-worker-runtime-and-ipc.md), contract tests in `crates/cemp-adapter-api/tests/adapter_api_test.rs`, and runtime integration tests in `apps/cemp-mcp/tests/worker_runtime_test.rs`.

### M5 — AutoCAD native integration

**Status:** Planned

**Objectives and deliverables**

- Research the AutoCAD .NET API and complete a compatibility spike.
- Implement a C#/.NET Windows worker with version and capability detection.
- Support running-instance lifecycle, drawing inspection, layer/block/entity
  operations, controlled creation/modification, preview/diff, apply, and readback.
- Compare native AutoCAD results with headless DXF outputs.

Headless DXF remains the default. Native AutoCAD is only for capabilities that
require the installed application.

**Acceptance criteria**

- The worker is isolated behind the versioned contract and advertises Windows and
  AutoCAD prerequisites.
- Native mutations require explicit approval and readback verification.
- Compatibility and consistency tests are version-scoped.

### M6 — SAP2000 structural analysis integration

**Status:** Planned

**Objectives and deliverables**

- Complete an installed-version CSI OAPI compatibility spike, prioritizing a
  C#/.NET 8 worker and evaluating Python `comtypes` as an alternative.
- Implement application lifecycle, model inspection, unit detection, joints/frames,
  materials/sections, supports/restraints, loads, analysis status, and result
  extraction.
- Add save/reopen/readback verification, revision-aware modification, and structural
  result evidence/audit.

The first release will provide small, verifiable engineering operations rather than
a complete SAP2000 API copy.

**Acceptance criteria**

- The worker is isolated behind the versioned adapter contract.
- Supported SAP2000 versions and Windows prerequisites are explicit.
- Model changes and analyses are safely bounded, revision-aware, and independently
  verified.

### M7 — Python engineering worker runtime

**Status:** Planned

**Objectives and deliverables**

- Add Python worker bootstrap, versioned JSON IPC, health, and capability reporting.
- Add allowlisted typed NumPy/SciPy, pandas, Shapely, and parametric-modeling
  operations.
- Enforce resource limits, process isolation, and integration tests.
- Add a SAP2000 `comtypes` compatibility worker only if the M6 spike requires it.

Python must use the same adapter contract without changing the Rust domain model.

**Acceptance criteria**

- Only allowlisted typed operations are callable through MCP.
- Resource, timeout, crash, and isolation behavior is tested.
- Python workers interoperate without leaking Python objects into Rust.

### M8 — Cross-application engineering workflow

**Status:** Planned

**Objectives and deliverables**

- Maintain one project model and revision graph across DXF, XLSX, and SAP2000.
- Map common element IDs and metadata between artifacts.
- Generate structural models from DXF, drawings from structural models, and Excel
  quantities from the same source model.
- Import SAP2000 results, detect revision mismatches, and validate cross-artifact
  consistency.
- Orchestrate preview, approval, apply, hashes, and verification through one bounded
  MCP workflow.

**Acceptance criteria**

- Cross-application mappings are typed, revision-aware, and auditable.
- Inconsistent or stale artifacts are detected before mutation or delivery.
- Every workflow produces traceable verification evidence.

### M9 — Production readiness and platform hardening

**Status:** Planned

**Objectives and deliverables**

- Complete the security threat model, permissions, approvals, workspace/process
  isolation, and cross-platform packaging.
- Add worker installation/version management, configuration/profiles, diagnostics,
  performance benchmarks, reliability/recovery tests, and a developer SDK.
- Publish compatibility matrices and end-to-end engineering acceptance tests.

**Acceptance criteria**

- Security, reliability, performance, compatibility, and migration risks have
  documented dispositions.
- Release artifacts are reproducible and verified on supported platforms.
- Documentation and acceptance claims remain evidence-based.

## Completed versus pending task summary

**Completed:** M0, M1, M1.1, M1.1.1, M1.2, M2.1, M2.2, M2.3, M2.3.1,
M2.3.2, M2.3.3, M2.4, M2.4.1, M2.4.2, M3.1, M3.2, M3.3, M3.4, M3.4.1,
M3.5 (M3.5.1 through M3.5.5), and M4 (M4.1 through M4.4) implementation and verification.
**Pending:** M5 through M9, including
AutoCAD, SAP2000,
Python, cross-application workflows, and production hardening.
**Blocked:** None currently recorded.

## Technical decisions and detailed documentation

- [ADR-001: Headless DXF and Geometry Engine](docs/adr/ADR-001-headless-dxf-geometry-engine.md)
  selects the MIT `dxf` 0.6.2 crate and defines the geometry/adapter boundary.
- [ADR-002: Rust XLSX engine boundary](docs/adr/ADR-002-excel-engine.md)
  selects `calamine` for inspection and `rust_xlsxwriter` for creation.
- [ADR-003: Versioned Worker Runtime and Process Infrastructure](docs/adr/ADR-003-worker-runtime-and-ipc.md)
  defines the `cemp.worker.ipc` v1.0 JSON Lines protocol, trusted host worker registry,
  and operation lifecycle state machine.
- [System architecture audit](docs/architecture/system-audit.md) records the
  baseline architecture, risks, and integration status.
- [M1 acceptance record](docs/milestones/M1-acceptance-record.md) records M1 through
  M1.1.1 implementation and CI evidence.
- [M2.1 acceptance record](docs/milestones/M2.1-acceptance-record.md) records the
  geometry/DXF slice, tests, limitations, and verification.
- [M3.5 acceptance record](docs/milestones/M3.5-acceptance-record.md) records the
  headless DXF-to-quantity workflow and transaction hardening evidence.
- [M4 acceptance record](docs/milestones/M4-acceptance-record.md) records M4.1 through
  M4.4 worker protocol, runtime, and failure-injection verification.

## Known limitations and unresolved risks

- M2.1 supports planar XY primitives; M2.2 adds planar LWPOLYLINE, legacy
  POLYLINE, and bulge support. OCS/UCS transformations remain deferred.
- Arbitrary OCS/UCS transformations, 3D geometry, blocks, styles, and custom DXF
  data are not yet modeled losslessly.
- Advanced DXF entities, topology repair, and preview/diff/apply are not
  implemented.
- SAP2000 compatibility is version- and Windows-dependent and requires a future
  installed-version spike.
- Excel formula evaluation/recalculation, live AutoCAD/SAP2000 bridges, Python engineering workers,
  and cross-application structural orchestration remain future capabilities (M5–M8).
- Engineering outputs require independent professional review; CEMP is not a
  certification authority.

## Long-term product goals

As the milestones mature, CEMP should enable:

1. AI agents to translate natural-language engineering tasks into typed MCP
   operations.
2. DXF drawings and Excel quantities to be generated from one engineering model.
3. Controlled SAP2000 model creation, analysis, and result extraction.
4. Consistent model and revision state across all integrated applications.
5. Preview, approval, execution, and verification for every consequential operation.
6. Traceable hashes, revisions, and audit evidence for important engineering
   artifacts.

## Change-control rule

Update this file whenever milestone status, acceptance evidence, technical decisions,
risks, or the next recommended task changes. Do not mark a milestone `Completed`
without implementation and verification evidence. Keep detailed implementation
records in `docs/` and link them here rather than creating another roadmap.
After M2.1 and after every later milestone, reassess scope and ordering against
technical findings; this roadmap may change without marking unimplemented work as
complete.
