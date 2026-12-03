# CEMP Roadmap

**Project:** Civil Engineering MCP Platform (CEMP)
**Repository:** `berkaycari/civil-engineering-mcp-platform`
**Primary branch:** `main`
**Last roadmap review:** 2026-11-16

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

**M1 through M8 and H1 are Completed** (with `M7.8` live Primavera P6 external GUI/database import and Oracle PMXML `.xsd` schema validation remaining partial). M2.1, M2.2, M2.3, M2.4, M2.4.2, M3.1, M3.2, M3.3, M3.4, M3.4.1 (including M3.4.1.1 and M3.4.1.2 hardening), M3.5 (M3.5.1, M3.5.1.1, M3.5.2, M3.5.3, M3.5.4, and M3.5.5), and M4 (M4.1, M4.2, M4.3, and M4.4) established the core Rust domain crates, DXF/Excel pipelines, and worker runtime protocol (`cemp.worker.ipc` v1.0). **H1** hardens core trust boundaries, unified approval tokens, advisory locking, OS process-tree containment, persistent server runtimes, and drive-agnostic host discovery.

**M5 execution (2026-11-09):** [ADR-004](docs/adr/ADR-004-autocad-native-worker.md) and the
[AutoCAD integration research](docs/architecture/autocad-integration-research.md) define M5.1 through M5.5.
All five stages (M5.1, M5.2, M5.3, M5.4, M5.5) are Completed and accepted.

**M6 execution (2026-11-09):** [ADR-005](docs/adr/ADR-005-rfem-6-integration-strategy.md), the
[RFEM 6 integration architecture](docs/architecture/rfem-6-integration.md), and the
[RFEM 6 capability matrix](docs/architecture/rfem-6-capability-matrix.md) define the M6 structural
analysis integration track. Stage M6.0 (RFEM 6 Integration Research, Architecture Decision, and
Roadmap Planning), M6.1 (RFEM Environment & API Connectivity PoC), M6.2 (RFEM Model Inspection Adapter),
M6.2.1 (RFEM Data Integrity & Security Hardening), M6.2.2 (Live RFEM Read-Only Verification),
M6.3 (Controlled Model Creation and Batch Mutation), M6.3.1 (Security, Engineering Fidelity & Mutation Reliability Hardening),
M6.3.1.1 (Approval Ledger & Live Acceptance Harness Hardening), M6.3.1.2 (Staged Approval & Truthful Live Acceptance Harness), M6.3.2 (Live RFEM Scratch Model Acceptance), M6.4 (Live RFEM Solver Execution & Lifecycle Orchestration), and M6.5 (Live Results Extraction, EngineeringTables & Contract Audit — Accepted with Documented Contract Limitations) are completed ([M6.0 acceptance record](docs/milestones/rfem-integration-architecture-acceptance-m6.0.md), [M6.1 acceptance record](docs/milestones/rfem-environment-connectivity-acceptance-m6.1.md), [M6.2 acceptance record](docs/milestones/rfem-model-inspection-acceptance-m6.2.md), [M6.2.1 acceptance record](docs/milestones/rfem-data-integrity-security-acceptance-m6.2.1.md), [M6.2.2 acceptance record](docs/milestones/rfem-live-read-only-verification-acceptance-m6.2.2.md), [M6.3 acceptance record](docs/milestones/rfem-model-creation-batch-mutation-acceptance-m6.3.md), [M6.3.1 acceptance record](docs/milestones/rfem-mutation-integrity-reliability-acceptance-m6.3.1.md), [M6.3.1.1 acceptance record](docs/milestones/rfem-approval-ledger-live-harness-acceptance-m6.3.1.1.md), [M6.3.1.2 acceptance record](docs/milestones/rfem-staged-approval-live-harness-acceptance-m6.3.1.2.md), [M6.3.2 acceptance record](docs/milestones/rfem-live-scratch-model-acceptance-m6.3.2.md), [M6.4 live solver acceptance](docs/milestones/rfem-live-solver-acceptance-m6.4.md), [M6.5 live results acceptance](docs/milestones/rfem-live-results-acceptance-m6.5.md)).
RFEM 6 serves as the pilot structural analysis integration, establishing the unified structural domain model
and adapter contracts that are reused for CSI SAP2000 (M9). Milestones **M6.8**, **M7** (`M7.1`–`M7.7` completed; `M7.8` partial with live Primavera GUI/DB import & Oracle PMXML `.xsd` external boundary documented), and **M8** (Python Engineering Worker Runtime, Parametric Modeling & Scientific Stack) are complete. Post-M8 platform hardening is governed by [CEMP_HARDENING_ROADMAP.md](CEMP_HARDENING_ROADMAP.md) (`H1`–`H8`): **H1** (Core Security, Trust Boundaries, Manifest Locking, Persistent Runtime & Host Discovery) is completed ([H1 acceptance record](docs/milestones/security-runtime-hardening-acceptance-h1.md)), **H2** (Canonical Core Unification, Units Parity, Large-Payload IPC Transport & Worker Convergence) is completed ([H2 acceptance record](docs/milestones/canonical-core-units-ipc-worker-convergence-acceptance-h2.md)), **H3** (AutoCAD 2027 & Headless DXF Drafting Expansion + Large Drawing Scalability, including 10 new H3 CAD MCP tools and live AutoCAD 2027 `accoreconsole.exe` verification) is completed ([H3 acceptance record](docs/milestones/autocad-dxf-scalability-acceptance-h3.md)), **H4** (Microsoft Excel Preservation Patching, Formula Audit & Office COM Bridge) is completed ([H4 acceptance record](docs/milestones/excel-preservation-patch-com-acceptance-h4.md)), and **H5** (RFEM 6 Extended/Dynamic `ExtendedStructuralModel` MCP Wiring, >1 MiB `H2` File-Ref Model Offload, Loads/Stability/Spectra, Dynamic Results & Mode Shapes, Export Preview/Apply, and Alias Removal totaling `59` MCP tools; offline-verified with live `RFEM6.exe` opt-in when running) is completed ([H5 acceptance record](docs/milestones/rfem-extended-dynamic-live-acceptance-h5.md)), **H6** (Primavera P6 Completeness, Evidence-Backed PDF-to-Schedule Worker & CSI SAP2000 Offline Contract Adapter; live SAP2000 remains `BLOCKED` until installed) is completed ([H6 acceptance record](docs/milestones/primavera-pdf-sap2000-acceptance-h6.md)), and **H7** (MCP Tool Catalog Consolidation, `8` Selective `McpProfile`s, Strict `deny_unknown_fields` & Typed `DxfMutationOp` Schemas, Dynamic Discovery via `cemp_capabilities_search` + `cemp_capability_describe`, and `notifications/tools/list_changed` indexing `61` MCP tools and `342` sub-operations with `99%` `core` schema token reduction) is completed ([H7 acceptance record](docs/milestones/mcp-catalog-profiles-discovery-acceptance-h7.md)), and **H8** (DASK End-to-End Orchestration, Calibration/Mass/Assembly Workflows, `6` `cemp_dask_*` Tools indexing `67` MCP tools and `355` sub-operations, M8 Scientific DASK Workers, `scripts/install-cemp-bin.ps1`, and Real `Orgu_Avlu_R05` E2E Verification with external RFEM 6 quota boundary documented) is completed ([H8 acceptance record](docs/milestones/dask-e2e-orchestration-acceptance-h8.md), [DASK readiness runbook](docs/dask-readiness-runbook.md)).

Latest completed implementation commits:

- `3bad193` — `feat(autocad): implement M5.1 native plugin foundation and pipe bridge`
- `0f33cd5` — `feat(autocad): implement M5.2 C# worker shim and instance discovery`
- `70308d6` — `feat(autocad): implement M5.3 read-only drawing inspection and unit conversion`
- `3c1bb1b` — `feat(autocad): implement M5.4 controlled drawing mutations`

Verification status for M5.5:

- `cargo fmt --check` — passed
- `cargo check --workspace --all-targets` — passed
- `cargo test --workspace --all-targets` — passed
- `cargo test --workspace --release` — passed
- `cargo clippy --workspace --all-targets -- -D warnings` — passed
- `dotnet run --project workers/autocad-dotnet/tests/Cemp.AutoCad.Tests/Cemp.AutoCad.Tests.csproj --no-build -c Release` — passed (18/18 test suites)
- `git diff --check` — passed

## Milestones

Status values are `Completed`, `In Progress`, `Planned`, or `Blocked`. A milestone
is only `Completed` when implementation and verification evidence are available.

### M0 â€” Reconnaissance and architecture decisions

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
history is retained in [M1 acceptance](docs/milestones/project-foundation-acceptance-m1.md).

### M1 â€” Rust core and MCP foundation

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

**Evidence:** [M1 acceptance record](docs/milestones/project-foundation-acceptance-m1.md),
commit `0b108c871f398434e04c418d6b0241a2b4d9a6ea`.

### M1.1 â€” Type safety, containment, and overwrite hardening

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

**Evidence:** [M1 acceptance record](docs/milestones/project-foundation-acceptance-m1.md),
commit `6caf1d575df1ee7fe699d2ff90333d02636b0487`.

### M1.1.1 â€” Resilience and filesystem seam hardening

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

**Evidence:** [M1 acceptance record](docs/milestones/project-foundation-acceptance-m1.md),
commit `4338ec538fcdc9efa203e7a8db48a7b70dd12567`, and the documented 3-platform
CI verification.

### M1.2 â€” Architecture audit and engineering baseline

**Status:** Completed

**Objectives and deliverables**

- Audit the repository against the architecture and security boundaries.
- Record implementation status separately from planned or researched capabilities.
- Establish the headless DXF decision record and engineering safety boundaries.

**Acceptance criteria**

- Audit findings and known risks are documented.
- The next milestone has explicit scope and acceptance boundaries.

**Evidence:** [system audit](docs/architecture/system-audit.md), [M1 acceptance
record](docs/milestones/project-foundation-acceptance-m1.md), and
[ADR-001](docs/adr/ADR-001-headless-dxf-geometry-engine.md).

### M2.1 â€” Headless geometry core and DXF vertical slice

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

**Evidence:** [M2.1 acceptance record](docs/milestones/headless-geometry-dxf-acceptance-m2.1.md),
[ADR-001](docs/adr/ADR-001-headless-dxf-geometry-engine.md), commit
`581801ad600642d918a2baf84f8e4ef0da6b7b2a`.

### M2.2 â€” LWPOLYLINE and bulge support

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

### M2.3 â€” Geometry validation and measurement

**Status:** Completed

**Objectives and deliverables**

- Formalize the geometric tolerance system and measurement operations.
- Add bounding boxes, intersections, overlap checks, gap and duplicate detection.
- Detect closed/open polyline issues and validate geometry topology.
- Produce deterministic, typed validation reports tied to entity metadata.

**Evidence:** [M2.3 acceptance record](docs/milestones/geometry-validation-measurement-acceptance-m2.3.md).

### M2.3.1 â€” Geometry validation correctness and test hardening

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

### M2.3.2 â€” Final geometry edge-case hardening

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

### M2.3.3 â€” Arc endpoint contact classification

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

### M2.4 â€” DXF workflow integration and evidence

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

**Evidence:** [M2.4 acceptance record](docs/milestones/dxf-workflow-integration-acceptance-m2.4.md).

Preview/diff/apply and revision-aware mutations remain deferred. When a project
manifest exists, verified DXF exports are registered through an atomic update and
the result is included in the workflow report.

### M2.4.1 â€” DXF workflow reliability hardening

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

### M2.4.2 â€” Filesystem transaction hardening

**Status:** Completed

- Exclusive temporary-file creation prevents collisions, symlink traversal, and
  pre-existing temporary-file overwrite.
- Replacement strategy is explicit: atomic rename for new targets and
  rollback-based replacement for existing targets.
- Deterministic filesystem failure injection verifies DXF export, replacement,
  rollback, manifest write, manifest replacement, and restoration behavior.

**Evidence:** M2.4 acceptance record, deterministic transaction regression tests,
and the workspace quality gates.

### M3 â€” Excel and engineering quantity system

**Status:** Completed

**Objective:** Generate reliable Excel tables, quantities, and reports from the
shared engineering project model while keeping formulas, units, provenance, and
artifact verification explicit.

#### M3.1 â€” XLSX engine selection and basic I/O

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

**Evidence:** [M3.1 acceptance record](docs/milestones/xlsx-engine-basic-io-acceptance-m3.1.md),
[ADR-002](docs/adr/ADR-002-excel-engine.md), and commit `6f363b9`.

#### M3.2 â€” Engineering tables and quantity model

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

**Evidence:** [M3.2 acceptance record](docs/milestones/engineering-tables-unit-aware-quantities-acceptance-m3.2.md),
unit and Excel integration tests, and workspace quality gates.

#### M3.3 â€” Quantity takeoff and reporting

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

**Evidence:** [M3.3 acceptance record](docs/milestones/quantity-takeoff-reporting-acceptance-m3.3.md),
quantity and Excel integration tests, and workspace quality gates.

#### M3.3.1 â€” Quantity correctness and reporting hardening

**Status:** Completed

- Enforce source project, revision, and element identity for every calculation.
- Reconcile only dimensionally compatible totals using explicit absolute and
  relative tolerances; missing totals, invalid values, and unit mismatches are
  deterministic diagnostics.
- Verify Excel unit cells, project provenance, row identity/count, and semantic
  report equality after readback. Tampered or incomplete workbooks are rejected.

**Evidence:** [M3.3.1 acceptance record](docs/milestones/quantity-correctness-reporting-hardening-acceptance-m3.3.1.md),
hardening regression tests, and workspace quality gates.

#### M3.4 â€” Excel MCP integration

**Status:** Completed

- Add Excel inspection and typed data-read operations.
- Add controlled table creation/update with preview and apply.
- Integrate manifests, artifact verification, and common project revisions with DXF.

**Acceptance criteria**

- Excel mutations require preview, approval, and revision preconditions.
- Outputs are reopened/read back and linked to artifact evidence.
- No arbitrary spreadsheet code or unbounded application execution is exposed.

**Evidence:** [M3.4 acceptance record](docs/milestones/excel-mcp-integration-acceptance-m3.4.md),
workspace quality gates, and MCP regression tests.

#### M3.4.1 â€” Excel transaction, preservation & recovery hardening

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

**Evidence:** [M3.4.1 acceptance record](docs/milestones/excel-transaction-preservation-recovery-acceptance-m3.4.1.md), unit and failure-injection tests, and workspace quality gates.

#### M3.5 â€” Geometry/DXF quantity integration

**Status:** Completed

The M3.5 milestone connects the existing geometry and DXF capabilities with the existing engineering quantity and Excel reporting infrastructure without coupling `cemp-excel` to the DXF format. Application orchestration lives in `apps/cemp-mcp/src/workflows/dxf_quantity.rs`.

##### M3.5.1 â€” Core measurement engine, drawing units & provenance
**Status:** Completed
- Preserve both declared units (`$INSUNITS`) and effective normalization units in `cemp_dxf::ImportResult`, with full unit override and coordinate scaling matrix tests.
- Preserve original DXF entity types (`LINE`, `ARC`, `CIRCLE`, `LWPOLYLINE`, `POLYLINE`) in `cemp-geometry::EntityMetadata` and `GeometryEntity`.
- Extend `cemp-excel::takeoff` with `extract_geometry_measurements_with_policy()`, `GeometryMeasurementReport`, `MeasurementPolicy` (`Strict`/`Permissive`), and permissive completeness tracking (`Complete`, `PartialWithDiagnostics`, `Failed`).
- Extend `QuantityKind` with type-safe direct geometry variants: `GeometricLength`, `GeometricArea`, `PerimeterLength`, and `CircumferenceLength`, with dimensionally checked reconciliation across all 7 quantity kinds.
- Implement explicit closed planar area Ã— thickness concrete volume calculation ($V = A \times t$) and direct geometry calculation in `QuantityInput` with checked arithmetic and non-negative finite validation.
- Extend `QuantitySource` with structured DXF metadata (`SourceArtifactContext`, handle, layer, source entity type, declared/effective units) with lossless round-trip and backward-compatible serialization.

**Evidence:** [M3.5.1 acceptance record](docs/milestones/geometry-measurement-takeoff-engine-acceptance-m3.5.1.md), unit and integration tests in `cemp-dxf` and `cemp-excel`, and workspace quality gates.

##### M3.5.1.1 â€” Geometry takeoff correctness & provenance hardening
**Status:** Completed
- Implement collision-resistant, delimiter-safe source entity identity (`compute_source_entity_id`) using length-prefixed canonical encoding and SHA-256 (`entity:<sha256_hex>`), discriminating across paths with separators, differing SHA-256 digests without paths, identical handles across drawings, and source entity types while independently preserving human-readable provenance in `QuantitySource`.
- Restrict `QuantityInput::DirectGeometry` strictly to geometric kinds (`GeometricLength`, `GeometricArea`, `PerimeterLength`, `CircumferenceLength`) and reject bypass of dedicated concrete, reinforcement, or formwork calculation paths.
- Enforce strictly positive and finite validation on `ConcreteAreaThickness` (`area > 0.0` and `thickness > 0.0`), rejecting zero, negative, NaN, and infinity values with typed diagnostics.
- Document and verify reconciliation semantics for missing independent totals: zero calculated totals are consistent without entries, non-zero calculated totals fail with `MissingIndependentTotal`, and all 7 quantity kinds are verified simultaneously.
- Clarify public struct-literal source-level compatibility boundaries and exact declared unit types in documentation.

**Evidence:** [M3.5.1 acceptance record](docs/milestones/geometry-measurement-takeoff-engine-acceptance-m3.5.1.md), regression tests in `crates/cemp-excel/tests/quantity_tests.rs`, and workspace quality gates.

##### M3.5.2 â€” Application workflow orchestration (DXF â†’ Geometry â†’ Quantity â†’ EngineeringTable)
**Status:** Completed
- Implement `apps/cemp-mcp/src/workflows/dxf_quantity.rs` orchestrating DXF ingestion, layer filtering, permissive/strict measurement extraction, recipe evaluation, and `EngineeringTable` generation.
- Add typed reconciliation against independent totals using `QuantityValue` and explicit units with $10^{-9}$ tolerances, distinguishing omitted (`None`) from empty (`Some(empty)`).
- Implement preview token generation (`sha256:<hex>`) cryptographically binding DXF file path, DXF SHA-256 hash, output path, worksheet, table hash, recipes, layer filter, import/measurement policies, unit override, tolerances, expected totals, completeness, and project ID/revision.
- Implement `apply_dxf_quantity` delegating to M3.4 transactional Excel apply with semantic `QuantityReport` readback verification and `ArtifactType::ScheduleXlsx` manifest registration.
- Add headless workflow integration tests with synthetic DXF fixtures in `apps/cemp-mcp/tests/dxf_quantity_workflow_test.rs`.

##### M3.5.3 â€” MCP tool integration (`cemp_dxf_quantity_preview` & `cemp_dxf_quantity_apply`)
**Status:** Completed
- Expose `cemp_dxf_quantity_preview` (read-only analysis, diagnostics, diff summary, bounded preview rows, preview token) in `apps/cemp-mcp/src/tools.rs`.
- Expose `cemp_dxf_quantity_apply` (transactional mutation, mandatory explicit approval, partial-approval gate, revision/hash preconditions) in `apps/cemp-mcp/src/tools.rs`.
- Register both tools on `CempServer` in `apps/cemp-mcp/src/lib.rs`.
- Add MCP protocol and handler integration tests in `apps/cemp-mcp/tests/mcp_protocol_test.rs` and `apps/cemp-mcp/tests/tools_test.rs`.

##### M3.5.4 â€” Transaction hardening, failure injection & full acceptance
**Status:** Completed
- Reuse existing M3.4 transactional replacement, in-process workbook locking, fail-closed preservation assessment, exclusive temporary files, reopen readback verification, and backup SHA-256 verification.
- Register verified reports in `manifest.json` under `ArtifactType::ScheduleXlsx`.
- Add deterministic failure-injection tests for temporary creation, write, readback, replacement, backup restoration, and manifest commit in `apps/cemp-mcp/tests/dxf_quantity_workflow_test.rs`.
- Produce [M3.5 acceptance record](docs/milestones/dxf-to-quantity-workflow-acceptance-m3.5.md).
- Pass full quality gate: `cargo fmt --check`, `cargo check --workspace --all-targets`, `cargo test --workspace --all-targets`, `cargo test --workspace --release`, `cargo clippy --workspace --all-targets -- -D warnings`, `git diff --check`.

**Acceptance criteria**

- Takeoff inputs, exclusions, and recipes are explicit and deterministic.
- Imported DXF geometry, drawing units, and generated quantity rows are traceable to source entities.
- Report artifacts are reopened, semantically checked, and registered in the artifact manifest under `ScheduleXlsx`.
- Existing workbooks with unmanaged styles or formulas are protected by fail-closed preservation.

**Evidence:** [M3.5 acceptance record](docs/milestones/dxf-to-quantity-workflow-acceptance-m3.5.md), [M3.5.1 acceptance record](docs/milestones/geometry-measurement-takeoff-engine-acceptance-m3.5.1.md), commits `9290d50`, `850449a`, and `3cef040`, and workspace quality gates.

##### M3.5.5 â€” DXF source snapshot integrity hardening
**Status:** Completed
- In `preview_dxf_quantity()`, read source DXF once into an immutable byte snapshot, compute SHA-256 and size from the exact bytes, and parse from cursor memory via `DxfReader::read_from_reader()`.
- Add an optional pre-replacement validation callback to `handle_excel_table_apply_with_filesystem_and_validators()` executing before target workbook backup and replacement.
- In `apply_dxf_quantity_with_filesystem()`, re-resolve the source DXF path, verify existence and regular file status, verify path identity, and recompute SHA-256 against the recomputed preview before any target mutation.
- Add regression tests covering single-snapshot parsing/hashing, successful apply with unchanged source, source modified after preview, source modified after apply recomputation before pre-replacement validator, source path changes or deletion, target XLSX/manifest non-mutation on failure, and existing M3.4 Excel transaction tests.

**Evidence:** [M3.5 acceptance record](docs/milestones/dxf-to-quantity-workflow-acceptance-m3.5.md), regression tests in `apps/cemp-mcp/tests/dxf_quantity_workflow_test.rs` and `apps/cemp-mcp/tests/tools_test.rs`, and workspace quality gates.

### M4 â€” Worker runtime and process infrastructure

**Status:** Completed

**Objectives and deliverables**

- Implement versioned JSON worker contracts, lifecycle management, process discovery,
  capability negotiation, and stdio IPC.
- Validate requests/responses and enforce operation ID, correlation ID, permission
  scope, timeout, cancellation, and uncertain-outcome reconciliation semantics.
- Add structured logging, audit, crash handling, restart behavior, and core tests on
  Windows, macOS, and Linux.

#### M4.1 â€” Versioned adapter contract and worker protocol

**Status:** Completed

- Formalize `ProtocolVersion`, `ProtocolVersionRange`, and `negotiate_protocol_version` (`cemp.worker.ipc` v1.0) in `cemp-adapter-api::protocol`.
- Implement `WorkerDescriptor`, `PlatformConstraint`, `CapabilityContract`, `IdempotencyClassification`, `RetryClassification`, and `negotiate_capabilities` with strict host allowlist intersection and anti-escalation validation.
- Implement `WorkerMessageEnvelope` and `WorkerMessage` JSON Lines framing with distinct `operation_id` and `correlation_id` validation, `#[serde(deny_unknown_fields)]`, and `OperationState` (`Accepted`, `Running`, `Succeeded`, `Failed`, `CancellationRequested`, `Cancelled`, `TimedOut`, `Uncertain`, `ReconciliationRequired`).
- Preserve M1 baseline contracts (`AdapterContract`, `Capability`, `WorkerRequest`, `WorkerResponse`, `OperationStatus`) for backward serialized compatibility.

#### M4.2 â€” Trusted worker registry, discovery, and process launcher

**Status:** Completed

- Implement `WorkerRegistry`, `RegisteredWorkerSpec`, `EnvironmentPolicy`, `WorkerConcurrencyPolicy`, `WorkerRestartPolicy`, and `WorkerAvailabilityReport` in `apps/cemp-mcp/src/workers/registry.rs`.
- Enforce canonical trusted executable root and working directory containment, symlink/junction escape rejection, shell/script execution prohibition, argument allowlisting, and `env_clear()` environment isolation with value redaction.
- Implement `ManagedWorkerProcess` in `apps/cemp-mcp/src/workers/process.rs` with bounded JSON Lines stdout framing, bounded stderr ring-buffer draining, graceful shutdown, forced termination, and exit-status capture.
- Add deterministic cross-platform `cemp-test-worker` fixture binary and integration tests in `apps/cemp-mcp/tests/worker_runtime_test.rs`.

#### M4.3 â€” Worker IPC, lifecycle, and operation runtime

**Status:** Completed

- Implement `WorkerRuntime`, `WorkerLifecycleState`, `WorkerExecutionRequest`, `WorkerExecutionOutcome`, `OperationLedgerEntry`, and `OperationReconciliationReport` in `apps/cemp-mcp/src/workers/runtime.rs`.
- Enforce startup handshake protocol negotiation, worker identity verification, capability allowlist intersection, and anti-escalation checks before transitioning to `Ready`.
- Enforce host-side permission scopes, mandatory human approval (`approved = true`), and workspace project/revision preconditions before dispatching operation requests.
- Implement strict correlation ID and operation ID routing, duplicate/mismatched response rejection, bounded operation timeouts, cancellation requests with grace periods, `Uncertain` / `ReconciliationRequired` classification for interrupted mutations/analyses, and `reconcile_operation` verification.

#### M4.4 â€” Security, reliability, failure injection, and acceptance

**Status:** Completed

- Add `acknowledge_external_reconciliation` to `WorkerRuntime` for resolving `Uncertain` / `ReconciliationRequired` operations after worker crash/restart via verified out-of-band artifact/manifest evidence.
- Add deterministic failure-injection test coverage in `apps/cemp-mcp/tests/worker_runtime_test.rs` for handshake failures (identity mismatch, protocol mismatch, malformed JSON, timeout, startup crash), mid-operation crashes, protocol violations (mismatched correlation ID, duplicate response, oversized stdout frame), stderr floods, restart policy bounds (`Never` vs `OnCrash { max_restarts }`), and cross-operation recovery.
- Document worker runtime architecture and IPC design in [ADR-003](docs/adr/ADR-003-worker-runtime-and-ipc.md) and verification evidence in [M4 acceptance record](docs/milestones/worker-runtime-process-infrastructure-acceptance-m4.md).

**Acceptance criteria**

- Worker failures, crashes, timeouts, cancellations, and uncertain outcomes are
  explicit and testable.
- The MCP surface never exposes arbitrary Python `exec`, `eval`, or unrestricted
  shell execution.
- Worker compatibility is versioned and capability-driven.

**Evidence:** [M4 acceptance record](docs/milestones/worker-runtime-process-infrastructure-acceptance-m4.md), [ADR-003](docs/adr/ADR-003-worker-runtime-and-ipc.md), contract tests in `crates/cemp-adapter-api/tests/adapter_api_test.rs`, and runtime integration tests in `apps/cemp-mcp/tests/worker_runtime_test.rs`.

### M5 — AutoCAD native integration

**Status:** Completed (M5.1, M5.2, M5.3, M5.4, M5.5 completed and accepted; host discovery updated to AutoCAD 2027 `R26.0` / drive-agnostic `C:\`–`Z:\` in H1)

**Decision:** [ADR-004](docs/adr/ADR-004-autocad-native-worker.md) (ACCEPTED),
[AutoCAD integration research](docs/architecture/autocad-integration-research.md), and
[Autodesk MCP evaluation](docs/research/AUTOCAD-MCP-EVALUATION.md).

**Architecture:** an M4-launched C# stdio **worker shim** (`cemp.worker.ipc` v1.0, targeting independent **.NET 10 LTS**, no Autodesk references)
bridges to an **in-process .NET plugin** (Autodesk `.bundle`) over an authenticated, current-user-only named pipe with a closed typed command
set. AutoCAD is user-owned and attach-only. Compatibility baseline: **AutoCAD 2025–2027 (`R25.0`–`R26.0`)** with drive-agnostic installation discovery (including `D:\Autocad\AutoCAD 2027\acad.exe` on the reference workstation and custom path env overrides).
No arbitrary command/LISP/script/shell/Python exposure; headless DXF remains the default.

**Objectives and deliverables**

- Prove the plugin/bridge architecture on the installed AutoCAD 2025, then deliver read-only drawing inspection, a bounded set
  of preview/approve/apply/readback mutations, packaging, and version-scoped compatibility evidence.
- Compare native AutoCAD results with headless DXF outputs through a host-verified DXF copy.

**Global M5 restrictions** (apply to every submilestone)

- `cemp-geometry` and all Rust domain crates stay free of Autodesk types; AutoCAD code lives only under `workers/autocad-dotnet/`.
- Reuse `cemp.worker.ipc` v1.0 unchanged unless M5.2 proves a minimal additive host change necessary (documented).
- No `SendCommand`/`SendStringToExecute`/`ExecuteCommand`, LISP evaluation, script host, shell, Python, COM automation, or
  dynamic code loading. CEMP never edits `SECURELOAD`, `TRUSTEDPATHS`, `DEMANDLOAD`, or autoload registry keys.
- Every consequential mutation requires preview, host-verified approval, project revision and drawing-context checks, and readback.
- No Autodesk binaries are committed; Autodesk assemblies are referenced from `CEMP_ACAD_REF_DIR`.
- No SAP2000, Python, or new Rust crates in M5. Do not add Rust dependencies without evaluation and approval.
- Tests that need a live AutoCAD are never reported as CI-verified; live results are version-scoped manual evidence.

#### M5.1 â€” AutoCAD SDK compatibility & integration spike

**Status:** Completed

**Evidence:** [M5.1 acceptance record](docs/milestones/autocad-sdk-compatibility-acceptance-m5.1.md), [AutoCAD compatibility matrix](docs/architecture/autocad-compatibility-matrix.md), [ADR-004](docs/adr/ADR-004-autocad-native-worker.md) (`ACCEPTED`), and isolated spike plugin in `workers/autocad-dotnet/spike/`.

**Objective:** Resolve toolchain and platform unknowns with live evidence on AutoCAD 2025 and decide whether ADR-004 is ACCEPTED,
amended, or rejected, **before** any production bridge code exists.

**Scope**

- Obtain explicit user approval, then install a .NET SDK; separate target frameworks: evaluate independent **.NET 10 LTS (`net10.0`)** for
  the worker shim, `netstandard2.0` (or multi-target) for Contracts/Core, and evaluate single `net8.0-windows` vs multi-target
  `net8.0-windows;net10.0-windows` for the in-process plugin based on the AutoCAD 2025 update level (base/pre-2025.1.4 vs 2025.1.4+).
- Reconcile compatibility evidence across official releases: local build 25.0.116 (.NET 8 host), AutoCAD 2025.1.4 (.NET 10 host),
  AutoCAD 2026 (Update 1.1 on .NET 8 vs Update 1.2+ on .NET 10), and AutoCAD 2027 (.NET 10).
- Minimal throwaway plugin (`[CommandMethod]` + `IExtensionApplication`) loaded by `NETLOAD`, then from a `.bundle`; report
  `Application.Version`, `Environment.Version`, hosted runtime, active document and units.
- Confirm exact `TargetFramework` of `acmgd.dll`/`acdbmgd.dll`/`accoremgd.dll` and whether the ObjectARX SDK is required.
- Main-thread dispatch proof: empirically verify thread identity before and during AutoCAD API calls; test safe dispatch while AutoCAD
  is idle; prove immediate typed refusal (`HOST_BUSY`) or bounded behavior during active commands awaiting user prompt input (`CMDACTIVE > 0`,
  `Document.CommandInProgress`) and modal dialogs; ensure zero AutoCAD API calls from background/pipe threads.
- Pipe authentication & security proof: verify current-user ACLs (`PipeOptions.CurrentUserOnly`), per-session random pipe name, server/client
  PID and process creation time (UTC) checks, image path validation (`QueryFullProcessImageName`, documenting its limitations), and session
  handshake nonce exchange. Explicitly document that same-user desktop processes are outside the threat model.
- Managed `Database` events and `DBMOD` as an edit signal; probe `FingerprintGuid`/`VersionGuid` semantics.
- `SECURELOAD` 0/1/2 Ã— bundle location (user/all-users) loading matrix; capture current `SECURELOAD`/`TRUSTEDPATHS` values.
- Probe `DxfOut` of a trivial drawing and re-import with `cemp-dxf` (feasibility only).
- Capture exact Autodesk documentation topic titles/URLs and official .NET support references.
- Version matrix: 2025 verified live; 2026/2027 marked "Not verified" unless installations are provided.

**Out of scope:** any production capability, MCP tools, host changes, mutations beyond drawing a throwaway circle in a scratch
document, launching/closing AutoCAD from code, COM automation (a COM probe, if done at all, is documentation-only and read-only).

**Expected files**

- `docs/architecture/autocad-compatibility-matrix.md` (live evidence, verification levels per `VerificationLevel`)
- `docs/milestones/autocad-sdk-compatibility-acceptance-m5.1.md`
- `docs/adr/ADR-004-autocad-native-worker.md` (status updated to ACCEPTED/amended)
- `workers/autocad-dotnet/spike/` (throwaway projects; may be deleted or promoted in M5.2; never part of the production solution)

**Dependencies:** user approval to install the SDK; ability to run AutoCAD 2025 interactively; none on earlier M5 stages.

**Acceptance criteria**

- Every ADR-004 assumption A1â€“A7 is marked confirmed, contradicted (with amended decision), or still unresolved with a bounded plan.
- Matrix records, with date and product build, what loaded, what did not, and under which security settings.
- Dispatcher mechanism chosen on evidence; busy/refusal behavior documented.
- Hosted runtime and TFM stability risk (R1) has a decided mitigation.
- No Autodesk binary and no unreviewed generated artifact is committed.

**Required tests:** manual live checklist executed on AutoCAD 2025 with recorded outputs (acceptance: evidence level `Called`,
at most `ApiSuccess`); `cargo` quality gate unchanged because no Rust code changes.

**Risks and unresolved questions:** SDK installation approval; interactive-only verification; hosted .NET 10 move; whether the
bundle is exempt from SECURELOAD prompting.

#### M5.2 â€” AutoCAD plugin bootstrap & worker bridge

**Status:** Completed (`docs/milestones/autocad-plugin-worker-bridge-acceptance-m5.2.md`)

**Objective:** Production-quality shim + plugin skeleton integrated with the M4 runtime: handshake, health, lifecycle, instance
discovery, authenticated pipe, main-thread dispatcher â€” exposing only instance/document status.

**Scope**

- `Cemp.AutoCad.Contracts` (cemp.worker.ipc DTOs and bridge DTOs, framing, limits), `Cemp.AutoCad.Core` (IDrawingSession,
  dispatcher abstractions, ledger), `Cemp.AutoCad.Worker` (M4 stdio shim), `Cemp.AutoCad.Plugin` (bundle, pipe server).
- Capabilities: `autocad.instance.list`, `autocad.document.list` (ReadOnly). Handshake, health (`Degraded` with no instance),
  cancellation, shutdown, status query, operation ledger.
- Instance records, validation (PID, start time, image path, pipe server PID), explicit instance selection, `AMBIGUOUS_INSTANCE`.
- Pipe hardening (random name, current-user ACL, reject remote, single client, client PID/image checks).
- Rust registration helper and `RuntimePrerequisiteChecker` (filesystem probing; no new crates); worker spec in registry.
- Golden JSON fixtures proving C# â†” Rust protocol conformance.
- `windows-latest` CI job building/testing Contracts, Core, Worker (not the Autodesk adapter).

**Out of scope:** drawing content access, entity reads, mutations, MCP drawing tools, launching AutoCAD, packaging/signing.

**Expected files**

- `workers/autocad-dotnet/Cemp.AutoCad.sln`, `src/Cemp.AutoCad.{Contracts,Core,Worker,Plugin}/`, `tests/Cemp.AutoCad.Tests/`,
  `bundle/CEMP.AutoCad.bundle/PackageContents.xml`
- `apps/cemp-mcp/src/workers/autocad.rs`, `apps/cemp-mcp/src/workers/mod.rs` (module export)
- `apps/cemp-mcp/tests/autocad_worker_test.rs` (against a fake pipe server and the real shim binary)
- Golden fixtures (path decided in the milestone) and `.github/workflows/` addition
- `docs/milestones/autocad-plugin-worker-bridge-acceptance-m5.2.md`

**Dependencies:** M5.1 accepted ADR; chosen TFMs and dispatcher mechanism.

**Acceptance criteria**

- Shim passes the M4 handshake matrix equivalents (identity, protocol range, capability intersection, platform, anti-escalation).
- `Ready` with zero instances; correct health reporting; clean attach when AutoCAD starts later.
- Unknown capability ids, unknown fields, oversize/malformed frames are rejected with typed errors; no string-to-command path exists
  (automated repository check for forbidden API names).
- Pipe rejects unauthorized/remote/second clients; stale instance records ignored and reported.
- Pipe break while idle â‡’ clean degraded state; shim restart per M4 bounds.

**Required tests**

- Rust: spec validation, registry registration, handshake with the real shim, prerequisite checker, lifecycle (start/stop/restart).
- C#: DTO round-trip against golden fixtures, framing limits, instance-record validation, selection ambiguity, ledger.
- Negative: forbidden commands, malformed bridge frames, unauthorized client, stale PID reuse (start-time mismatch).
- Live (manual, AutoCAD 2025): plugin loads from the bundle; `instance.list`/`document.list` correct with 0, 1, and 2 documents and
  with 2 AutoCAD instances if available.

**Risks and unresolved questions:** host handling of `Degraded` health (A6); client-image pinning approach; DTO drift; timeouts
when the main thread is busy.

#### M5.3 â€” Read-only drawing inspection

**Status:** Completed (`docs/milestones/autocad-drawing-inspection-acceptance-m5.3.md`)

**Objective:** Typed, bounded, read-only inspection of the active/selected drawing with full provenance and explicit unsupported
reporting, exposed as MCP tools.

**Scope**

- Capability `autocad.drawing.inspect` (ReadOnly): application/document status, `INSUNITS`, layers (name, state, color index),
  entity inventory by type, supported entities (LINE, CIRCLE, ARC, planar LWPOLYLINE) with handle, layer, raw coordinates,
  closed flag and bulges, unsupported entities listed with handle/type/layer/reason (non-planar, OCS, widths, blocks, xrefs, â€¦).
- Pagination/entity caps, progress events, bounded responses.
- Rust: convert raw coordinates with the existing unit mapping into `cemp-geometry` entities (reusing `EntityMetadata`); derive
  source entity identity with the existing scheme; MCP tools `cemp_autocad_status` and `cemp_autocad_drawing_inspect`
  (names final in the milestone).
- Comparison helper: inspect result vs headless `cemp-dxf` import of a DXF copy of the same drawing (feasibility harness).

**Out of scope:** paper space, block/xref expansion, text/dimension/hatch/3D, mutations, saving, non-active document writes.

**Expected files**

- `workers/autocad-dotnet/src/Cemp.AutoCad.Plugin/Inspection/*.cs`, `.../Cemp.AutoCad.Core/Inspection/*.cs`
- `apps/cemp-mcp/src/workflows/autocad.rs`, additions to `apps/cemp-mcp/src/tools.rs`, `apps/cemp-mcp/src/lib.rs`
- `apps/cemp-mcp/tests/autocad_inspection_test.rs`, `workers/autocad-dotnet/tests/...`
- `docs/milestones/autocad-drawing-inspection-acceptance-m5.3.md`

**Dependencies:** M5.2 (bridge, dispatcher, instance/document identity).

**Acceptance criteria**

- Inspection is read-only: before/after drawing context identical (edit counter, DBMOD, entity digest) in live tests.
- Units explicit; unitless requires override; unknown units rejected; Rust performs conversion.
- No supported or unsupported entity disappears silently: counts reconcile (`total = supported + unsupported + skipped_with_reason`).
- Bounded responses honor caps and report truncation explicitly.
- Native inspection of a reference drawing matches the headless DXF import within documented tolerance for supported entities.

**Required tests**

- Unit (C# Core with fake `IDrawingSession`): entity classification, non-planar/OCS rejection, pagination, count reconciliation.
- Rust: unit conversion, geometry mapping, MCP handler tests with a fake worker, error propagation.
- Live (manual): fixture drawing with every supported and unsupported entity class, unsaved drawing, two documents, units
  mm/m/in/unitless, read-only invariants, large-drawing cap behavior.
- Regression: all existing headless DXF/XLSX tests unchanged.

**Risks and unresolved questions:** main-thread time on large drawings; ARC/LWPOLYLINE semantic mapping vs DXF; OCS detection API;
handle stability across save/reopen.

#### M5.4 — Controlled drawing mutations

**Status:** Completed (`docs/milestones/autocad-drawing-mutations-acceptance-m5.4.md`)

**Evidence:** [M5.4 acceptance record](docs/milestones/autocad-drawing-mutations-acceptance-m5.4.md), C# mutation test suites in `workers/autocad-dotnet/tests/`, Rust integration suite in `apps/cemp-mcp/tests/autocad_mutation_test.rs`, and workspace quality gates.

**Objective:** Explicit preview/diff/apply with approval, drawing-context and project-revision checks, document locking,
transaction, in-process readback, and host-verified DXF-copy evidence.

**Scope**

- Capabilities: `autocad.drawing.preview_change` (MutationPreview), `autocad.drawing.apply_change` (MutationApply, approval
  required, non-idempotent, reconciliation-required retry), `autocad.drawing.export_dxf_copy` (DeliverableExport, approval required).
- Typed operation set (closed): create layer, create LINE/CIRCLE/ARC/LWPOLYLINE in model space, reassign entity layer (bounded
  handle count). Optional CEMP provenance XData tag if the spike supports it.
- Preview token binding (instance, document, drawing context, operations, protocol and plugin version); apply recomputes context;
  `STALE_DRAWING_CONTEXT` / `ACTIVE_DOCUMENT_CHANGED` refusals with zero mutation.
- One `DocumentLock` + one `Transaction`; abort on error; cancellation only before commit; operation ledger; reconciliation via
  `operation_status` and host-verified evidence.
- DXF copy to worker-owned staging directory; host hashes, re-imports with `cemp-dxf`, compares with plan, then records
  `WorkflowVerified` host-side.
- Rust workflow orchestration reusing M3.5-style preview tokens, approval gating, and manifest registration where applicable.

**Out of scope:** erase/purge/delete layer, geometry modification of existing entities, blocks/text/dimensions/hatch/3D, paper
space, non-active-document writes, saving or overwriting the user's drawing, undo/redo manipulation beyond documented behavior.

**Expected files**

- `workers/autocad-dotnet/src/Cemp.AutoCad.{Core,Plugin}/Mutation/*.cs`
- `apps/cemp-mcp/src/workflows/autocad.rs` (extended), `apps/cemp-mcp/src/tools.rs` (mutation tools)
- `apps/cemp-mcp/tests/autocad_mutation_test.rs`, C# mutation tests, `tools/live/` checklists
- `docs/milestones/autocad-drawing-mutations-acceptance-m5.4.md`; ADR-004 amendment if the spike-confirmed assumptions changed

**Dependencies:** M5.3 (identity, inspection, drawing context); M5.1 edit-signal and undo findings.

**Acceptance criteria**

- No mutation without preview, `approved = true`, project revision match, and matching drawing context.
- Hand edit between preview and apply â‡’ refusal, drawing unchanged (live-verified).
- Active-document switch between preview and apply â‡’ refusal, nothing written to either document.
- Failure inside the transaction leaves the drawing unchanged; readback mismatch is reported as failure, not success.
- Host-verified DXF copy equals the approved plan within documented tolerance; worker never self-reports `WorkflowVerified`.
- Timeout/crash during apply â‡’ `Uncertain` + `ReconciliationRequired`; no automatic replay.
- Behavior of a CEMP apply with respect to the user's undo stack is documented from observation.

**Required tests**

- C# Core (fake session): planning/diff determinism, token binding, stale-context detection, bounds, abort-on-error.
- Rust: preview/apply gating, token mismatch, revision mismatch, missing approval, uncertain/reconcile paths with a fake worker,
  DXF-copy comparison against `cemp-dxf`.
- Failure injection (deterministic where possible): pipe break before/after commit, shim kill, plugin exception mid-transaction,
  stale context, busy host, oversize operation list, invalid entity/layer names.
- Live (manual): all operations on a scratch drawing in AutoCAD 2025; hand-edit-race; tab-switch race; undo observation.
- Regression: existing M3/M4 suites unchanged.

**Risks and unresolved questions:** edit-signal coverage (undo/redo/xref); single-undo-step behavior; `DxfOut` fidelity vs
headless semantics; layer-name and entity validation rules; XData registration side effects.

#### M5.5 — Packaging, compatibility & reliability acceptance

**Status:** Completed (2026-11-09)
**Acceptance Records:** [`docs/milestones/autocad-packaging-compatibility-reliability-acceptance-m5.5.md`](docs/milestones/autocad-packaging-compatibility-reliability-acceptance-m5.5.md), [`docs/milestones/autocad-final-verification-acceptance-m5.5.1.md`](docs/milestones/autocad-final-verification-acceptance-m5.5.1.md)

**Objective:** Releasable, signed bundle and worker; version detection and refusal logic; security, failure-injection, and recovery
verification; version-scoped compatibility results; final acceptance record.

**Scope**

- Bundle layout, `PackageContents.xml` (`Platform="AutoCAD"`, `SeriesMin/SeriesMax` bounded to verified series), install/uninstall
  documentation and scripts (no registry demand-load keys, no security-variable edits); Authenticode signing process.
- Product/version/runtime detection and typed refusal for unsupported products (LT, verticals) and unverified series.
- Security review: pipe ACL, client pinning, forbidden-API repository check, audit log redaction.
- Reliability: AutoCAD crash/exit during idle and during apply, plugin unload, shim crash/restart, stale instance records,
  multiple instances/documents, long-running operations, repeated attach/detach.
- Compatibility matrix finalized (2025 verified; 2026/2027 only if installations are available, otherwise "Not verified").
- Native-vs-headless consistency suite and final acceptance record; ADR-004 status finalized.
- Full Rust quality gate and C# build/test on Windows CI; explicit CI status reporting.

**Out of scope:** launching/closing AutoCAD (would require a new ADR amendment, Job Object handling, and Destructive scope),
installer UX, auto-update, additional capabilities, 2026/2027 support claims without live evidence.

**Expected files**

- `workers/autocad-dotnet/bundle/**`, `workers/autocad-dotnet/tools/{install,uninstall,live}/**`
- `docs/milestones/M5-acceptance-record.md`, `docs/architecture/autocad-compatibility-matrix.md` (final), updated ADR-004
- `.github/workflows/` updates, ROADMAP status update

**Dependencies:** M5.2â€“M5.4 complete.

**Acceptance criteria**

- Clean install/uninstall on a machine with AutoCAD 2025; plugin loads from the bundle without weakening security settings.
- Unsupported products/series are refused with actionable diagnostics.
- Failure-injection matrix passes; no scenario produces a silent success or unreported partial state.
- Compatibility claims are exactly the versions verified live; everything else says "Not verified".
- `cargo fmt --check`, `cargo check --workspace --all-targets`, `cargo test --workspace --all-targets`,
  `cargo test --workspace --release`, `cargo clippy --workspace --all-targets -- -D warnings`, `git diff --check` pass; C# CI
  job status and local live-test status reported separately (never conflated).

**Required tests:** security tests, failure injection, install/uninstall verification, version detection, multi-instance and
multi-document live tests, native-vs-headless comparisons, full regression of M1â€“M4.

**Risks and unresolved questions:** signing certificate availability; AutoCAD 2026/2027 test access; Autodesk update-stream
runtime changes (R1); SECURELOAD behavior across user policies.

**Acceptance criteria for M5 as a whole**

- The worker is isolated behind the versioned contract and advertises Windows and AutoCAD prerequisites.
- Native mutations require explicit approval, context checks, and readback verification.
- Compatibility and consistency tests are version-scoped and honestly reported.
- Headless DXF remains the default for everything it already supports.

### M6 — RFEM 6 structural analysis integration (Pilot Structural Adapter)

**Status:** **COMPLETED** (M6.0–M6.8.6 Implemented & Verified; M6.5 Accepted with Documented Contract Limitations; Live RFEM 6.16 ApplicationInfo, License/Add-on Discovery, Isolated Synthetic Lifecycle, Linear Static Solver, Multi-Load Combination Readback + Superposition, and Immutable Analysis Provenance + Level 7 Integration Verified)
**Acceptance Records:** [`docs/milestones/rfem-integration-architecture-acceptance-m6.0.md`](docs/milestones/rfem-integration-architecture-acceptance-m6.0.md), [`docs/milestones/rfem-environment-connectivity-acceptance-m6.1.md`](docs/milestones/rfem-environment-connectivity-acceptance-m6.1.md), [`docs/milestones/rfem-model-inspection-acceptance-m6.2.md`](docs/milestones/rfem-model-inspection-acceptance-m6.2.md), [`docs/milestones/rfem-data-integrity-security-acceptance-m6.2.1.md`](docs/milestones/rfem-data-integrity-security-acceptance-m6.2.1.md), [`docs/milestones/rfem-live-read-only-verification-acceptance-m6.2.2.md`](docs/milestones/rfem-live-read-only-verification-acceptance-m6.2.2.md), [`docs/milestones/rfem-model-creation-batch-mutation-acceptance-m6.3.md`](docs/milestones/rfem-model-creation-batch-mutation-acceptance-m6.3.md), [`docs/milestones/rfem-mutation-integrity-reliability-acceptance-m6.3.1.md`](docs/milestones/rfem-mutation-integrity-reliability-acceptance-m6.3.1.md), [`docs/milestones/rfem-approval-ledger-live-harness-acceptance-m6.3.1.1.md`](docs/milestones/rfem-approval-ledger-live-harness-acceptance-m6.3.1.1.md), [`docs/milestones/rfem-staged-approval-live-harness-acceptance-m6.3.1.2.md`](docs/milestones/rfem-staged-approval-live-harness-acceptance-m6.3.1.2.md), [`docs/milestones/rfem-stage-1-preview-acceptance-m6.3.2.md`](docs/milestones/rfem-stage-1-preview-acceptance-m6.3.2.md), [`docs/milestones/rfem-stage-2-live-acceptance-m6.3.2.md`](docs/milestones/rfem-stage-2-live-acceptance-m6.3.2.md), [`docs/milestones/rfem-live-scratch-model-acceptance-m6.3.2.md`](docs/milestones/rfem-live-scratch-model-acceptance-m6.3.2.md), [`docs/milestones/rfem-live-solver-acceptance-m6.4.md`](docs/milestones/rfem-live-solver-acceptance-m6.4.md), [`docs/milestones/rfem-live-results-acceptance-m6.5.md`](docs/milestones/rfem-live-results-acceptance-m6.5.md), [`docs/milestones/engineering-verification-acceptance-m6.6.md`](docs/milestones/engineering-verification-acceptance-m6.6.md)
**Technical Specifications:** [RFEM 6 Integration Architecture](docs/architecture/rfem-6-integration.md), [ADR-005](docs/adr/ADR-005-rfem-6-integration-strategy.md), [RFEM 6 Capability Matrix](docs/architecture/rfem-6-capability-matrix.md)

**Objective:** Integrate Dlubal RFEM 6 as CEMP's first finite-element structural analysis application adapter.
The integration establishes a backend-agnostic structural analysis domain model in CEMP that is reused with
CSI SAP2000. Initial pilot application targets the DASK Maket competition workflow.

#### M6.0 — RFEM 6 integration research and architecture decision

**Status:** Completed (2026-11-09)
**Acceptance Record:** [`docs/milestones/rfem-integration-architecture-acceptance-m6.0.md`](docs/milestones/rfem-integration-architecture-acceptance-m6.0.md)

- Inspected workstation environment: RFEM 6.16 (`6.16.0006.370`, build `93dd93a295a`, Trial license) at `D:\Dlubal\RFEM 6.16\`,
  bundled with Python 3.12.2 and `dlubal.api 2.16.6.370`.
- Evaluated official Dlubal MCP (`dlubal-mcp`, module `dlubal_mcp`) over stdio in separate virtual environment vs direct Python gRPC API (`127.0.0.1:9000`).
- Discovered Dlubal licensing and metering boundary: Service methods (non-billable diagnostics) vs Core methods (metered against monthly quota:
  Free 500, Basic 3,000, Pro 10,000, Premium 25,000 Core requests/month).
- Adopted Hybrid Architecture (ADR-005: ACCEPTED): CEMP-owned Python worker under `cemp.worker.ipc` v1.0 wrapping `dlubal.api` as authoritative core,
  with mandatory batched mutations (`create_object_list`) to respect Core API quotas, while treating official `dlubal-mcp` as optional external discovery.
- Evaluated DASK Maket (2026 specification): Preliminary static sizing is available in RFEM Base Program; mandatory KYH1/KYH2 time-history dynamic
  predictions under ground-motion accelerograms require Time History Analysis and Modal Analysis add-ons (enabled in local Trial license).

#### M6.1 — RFEM environment and API connectivity PoC

**Status:** Completed ([Acceptance Record](docs/milestones/rfem-environment-connectivity-acceptance-m6.1.md))

- Evaluated worker execution runtime: verified bundled Python 3.12 at `D:\Dlubal\RFEM 6.16\bin\python.exe` operates cleanly with `dlubal.api` 2.16.6.370 without altering the RFEM installation.
- Implemented `cemp.worker.ipc` v1.0 JSON Lines communication framing, handshake, and health monitoring in `workers/rfem-python/`.
- Implemented non-mutating CEMP worker diagnostic operation `rfem.health` (Toolhelp32 process check, port 9000 reachability, API key presence without secret leakage).
- Implemented CEMP worker operation `rfem.application_info` mapping to Dlubal's `get_application_info()` Service method (non-billable, zero Core request quota impact).
- Kept M6.1 strictly non-mutating (zero model creation, modification, deletion, calculation, or result extraction Core calls).
- Registered CEMP MCP tools: `cemp_rfem_health` and `cemp_rfem_application_info`.

#### M6.2 — RFEM model inspection adapter

**Status:** Completed ([Acceptance Record](docs/milestones/rfem-model-inspection-acceptance-m6.2.md))

- Established vendor-neutral structural analysis domain model crate `crates/cemp-structural` (`StructuralModel`, topology, properties, boundaries, loading).
- Added `SecondMomentOfAreaDimension` ($m^4$, $mm^4$, $cm^4$) and `JsonSchema` support to `crates/cemp-units`.
- Implemented read-only model inspection capability `rfem.model.inspect` in `workers/rfem-python/` querying Dlubal API objects with safe ASCII framing.
- Implemented `StructuralModel::validate` enforcing referential and geometric integrity (uniqueness, node/section/material/load case references).
- Implemented MCP workflow and registered tool `cemp_rfem_inspect_model`.
- Strictly read-only and non-mutating (zero model creation, modification, or solve calls; budgeted at <= 12 Core requests per inspection).
- Verified cross-platform compatibility across Windows, Linux, and macOS runners.

#### M6.2.1 — RFEM data integrity and security hardening

**Status:** Completed ([Acceptance Record](docs/milestones/rfem-data-integrity-security-acceptance-m6.2.1.md))

- Eliminated fabricated engineering defaults across 13 property mappings (node coordinates, $E$, $\nu$, $\gamma$, $\rho$, section dimensions, boundary conditions, and analysis classifications).
- Distinguished physical specific weight $\gamma$ ($\text{N/m}^3$) from mass density $\rho$ ($\text{kg/m}^3$) in domain and unit abstractions (`cemp-units`), with standard gravity conversions ($g_0 = 9.80665\text{ m/s}^2$).
- Implemented independent 6-DOF support and hinge release mapping with elastic spring stiffnesses and non-linearity detection (`ERR_UNSUPPORTED_DATA`).
- Implemented constituent load combination components and factor extraction, rejecting empty combinations with `ERR_INVALID_MODEL_DATA`.
- Implemented static analysis solver method mapping and global axes orientation extraction (Z-down vs Z-up).
- Enforced defense-in-depth endpoint security in both Rust host (`validate_rfem_endpoint`) and Python worker (`validate_endpoint`), strictly restricting connections to local loopback (`127.0.0.1`, `::1`, `localhost`) and failing closed on remote targets.
- Maintained strictly non-mutating guarantees with 0 Core quota impact on live RFEM instances.

#### M6.2.2 — Live RFEM read-only verification

**Status:** Completed ([Acceptance Record](docs/milestones/rfem-live-read-only-verification-acceptance-m6.2.2.md))

- Conducted live workstation environment audit: verified RFEM 6.16 installation at `D:\Dlubal\RFEM 6.16\`, Python 3.12.2 bundled interpreter, and `dlubal.api` 2.16.6.370; documented offline process status without fabricating live data.
- Built independent verification test harness verifying raw entity conversions against expected hand-calculated values and strict tolerances across 15 engineering properties.
- Verified physical units and conjugate conversions ($\gamma = \rho \cdot g_0$, $E$ in $\text{Pa}$, second moments of area $I$ in $\text{m}^4$).
- Verified 6-DOF support and member hinge boundary conditions (Fixed, Free, Elastic Spring) and non-linear release rejection.
- Confirmed strictly read-only boundary (zero model mutations, zero solver executions, zero Core API quota consumed).

#### M6.3 — Controlled model creation and batch mutation

**Status:** Completed ([Acceptance Record](docs/milestones/rfem-model-creation-batch-mutation-acceptance-m6.3.md))

- Implemented 2-phase mutation lifecycle (`cemp_model_preview` -> cryptographic token with 1-hr TTL & plan hash -> explicit user approval -> `cemp_model_apply`).
- Supported isolated model creation (`app.create_model(name)`) and entity batch generation: nodes, lines, members, materials, cross-sections, nodal supports, and member hinges.
- Applied static loads: self-weight flags/factors, nodal forces ($F_x, F_y, F_z$), nodal moments ($M_x, M_y, M_z$), and member uniform loads (`cemp-units` `ForcePerLengthDimension`).
- Enforced strict mutation batching (`create_object_list`) consuming exactly 1 Core API request for batch entity creation.
- Implemented closed-loop readback verification against approved diff with $10^{-4}$ tolerance.
- Registered CEMP MCP tools: `cemp_model_preview`, `cemp_model_apply`, `cemp_rfem_model_preview`, `cemp_rfem_model_apply`.
- Enforced zero live mutations during automated test suites (`CEMP_TEST_MOCK_MODEL_CREATE=1`).

#### M6.3.1 — Security, engineering fidelity & mutation reliability hardening

**Status:** Completed ([Acceptance Record](docs/milestones/rfem-mutation-integrity-reliability-acceptance-m6.3.1.md))

- Implemented RFC 2104 HMAC-SHA256 signature verification with constant-time equality check (`constant_time_eq`), cryptographically secure random nonces, bounded TTL, and clock skew tolerance.
- Enforced strict fail-closed production key management requiring `CEMP_RFEM_APPROVAL_KEY` ($\ge 32$ bytes) in production release environments, with test keys strictly isolated.
- Added host-controlled `ApprovalLedger` replay prevention with pre-dispatch nonce consumption (.cemp/rfem_approval_ledger.json).
- Implemented real Core request accounting via `CoreRequestMeter` and live subscription counter verification (`get_subscription_info().api_requests_count`), eliminating hardcoded estimates.
- Implemented dynamic quota budgeting ($3 + \text{categories}$) with strict 25-request pre-flight limit guard.
- Hardened engineering fidelity: custom materials with `StandardParametersTreeTableRow` parameter rows ($E, \nu, \gamma, \rho, G, f_y, f_u$), custom parametric massive I-sections ($A, I_y, I_z, I_t$), strict 6-DOF support/hinge validation (rejecting silent `fixed` fallbacks), explicit load direction validation (rejecting silent `global_z` fallbacks), real `LoadCombination` object rows, and collision-free load mapping.
- Implemented exact `ModelId` targeting for mutations and closed-loop readbacks, and captured partial failures with `ERR_MODEL_MUTATE_PARTIAL_FAILURE`.
- Enforced evidence classification distinguishing mock runs (`MOCK_VERIFIED`) from live application verification (`MUTATION_APPLIED`).

#### M6.3.1.1 — Approval ledger & live acceptance harness hardening

**Status:** Completed ([Acceptance Record](docs/milestones/rfem-approval-ledger-live-harness-acceptance-m6.3.1.1.md))

- Implemented fail-closed persistence for `ApprovalLedger` using kernel-enforced cross-process file locking (Win32 `dwShareMode = 0` with 5s timeout and backoff) and crash-safe atomic temporary file replacement (`.cemp/rfem_approval_ledger.json.tmp.<uuid>` -> `.cemp/rfem_approval_ledger.json`).
- Enforced strict fail-closed rejection on corrupt JSON, unsupported schema versions, and mismatched ledger IDs, preserving replay history on disk without silent overwrite.
- Enforced strict nonce format validation rejecting empty, short (< 16 chars), long (> 128 chars), control chars, and path-traversal nonces.
- Hardened signing key isolation: eliminated test key environment bypass from production paths; disabled test keys in release builds (`cfg!(not(debug_assertions))`); enforced $\ge 32$ bytes minimum key length; failed closed if unconfigured.
- Clarified client-host human approval trust boundary: formalized that client approval flag (`approved: true` + `client_authorization_reference`), HMAC token verification, and persistent nonce consumption are distinct, non-bypassable controls.
- Enhanced request accounting in `CoreRequestMeter` and model operations to track attempts, successes, and failures separately for Core and Service calls, and reported `dlubal_subscription_counter_delta` (reported as `None` when unqueried, not `0`).
- Implemented standalone Rust acceptance harness binary `cemp-rfem-harness` (`apps/cemp-mcp/src/bin/cemp_rfem_harness.rs`), accepting `--preflight-only`, `--approve-live-creation`, `--host`, `--port`, `--workspace`.
- Updated `workers/rfem-python/scripts/verify_live_scratch_model.py` to delegate execution directly to `cemp-rfem-harness`, removing duplicate/bypass Python creation logic.
- Established `PRESERVED_IN_GUI` model lifecycle policy allowing structural engineers to visually inspect and audit created models in the RFEM GUI (removing misleading auto-delete claims).
- Preserved critical gating: M6.3.2 remains BLOCKED and M6.4 remains Planned until live RFEM environment and API credentials are verified.

#### M6.3.1.2 — Staged approval & truthful live acceptance harness

**Status:** Completed ([Acceptance Record](docs/milestones/rfem-staged-approval-live-harness-acceptance-m6.3.1.2.md))

- Replaced single-step `--approve-live-creation` with a plan-specific, two-stage safety gate (`--preview-only` followed by separate `--apply-live`).
- Deprecated `--approve-live-creation` with migration guidance (exit code 3).
- Mode 1: `--preflight-only` read-only diagnostics (exit code 0 if passed, 2 if blocked).
- Mode 2: `--preview-only` generates benchmark portal frame and full engineering preview with canonical SHA-256 plan hash, without calling apply, mutating models, or consuming nonces (exit code 0).
- Mode 3: `--apply-live` regenerates preview, validates plan hash match (exit code 4 on mismatch), verifies interactive terminal (`std::io::stdin().is_terminal()`, exit code 5), demands exact typed confirmation phrase `CREATE <NAME> <HASH_PREFIX>` (exit code 6), and executes mutation.
- Enforced truthful outcome classification: `VERIFIED_MATCH` (exit 0), `DISCREPANCY_DETECTED` (exit 7), `RECONCILIATION_REQUIRED` (exit 8), failure (exit 1).
- Clarified audit metadata semantics: documented that `client_authorization_reference` is an audit field and does not independently authenticate human identity.
- Updated `verify_live_scratch_model.py` CLI and test suite with comprehensive unit and CLI flag rejection tests.
- Preserved critical gating: M6.3.2 remains BLOCKED and M6.4 remains Planned until live RFEM environment and API credentials are verified.

#### M6.3.2 — Live RFEM scratch model acceptance

**Status:** Completed ([Stage 1 Acceptance Record](docs/milestones/rfem-stage-1-preview-acceptance-m6.3.2.md), [Stage 2 Acceptance Record](docs/milestones/rfem-stage-2-live-acceptance-m6.3.2.md), [Acceptance Record](docs/milestones/rfem-live-scratch-model-acceptance-m6.3.2.md))

- **Stage 1 (Live RFEM Benchmark Preview Acceptance):** PASS / ACCEPTED ([Stage 1 Acceptance Record](docs/milestones/rfem-stage-1-preview-acceptance-m6.3.2.md)).
  - Live preflight verified: RFEM 6.16 process running, gRPC port 9000 reachable, API key and signing key configured in operator environment.
  - Executed non-mutating preview (`cemp-rfem-harness --preview-only --target-model-name CEMP_SCRATCH_M63_20261112`).
  - Canonical plan SHA-256 hash verified: `dad99b721657fa929ea65928370a9442e3093a23e0a6ca845ddc9e3356c426c6`.
  - Entity counts verified: 4 nodes, 3 lines, 3 members, 1 material, 1 section, 2 supports, 1 hinge, 1 analysis setting, 2 load cases, 1 load combo, 1 nodal force, 1 nodal moment, 1 member load.
  - Estimated Core request quota: 15 calls.
  - Confirmed: `mutation_executed: false`, 0 models created, 0 nonces consumed.
- **Stage 2 (Live Scratch Model Creation & Closed-Loop Verification):** PASS / ACCEPTED ([Stage 2 Acceptance Record](docs/milestones/rfem-stage-2-live-acceptance-m6.3.2.md)).
  - Executed live model creation interactively with confirmation phrase `CREATE CEMP_SCRATCH_M63_20261112 dad99b72` against RFEM 6.16 (`b9351ca`).
  - Created isolated scratch model `CEMP_SCRATCH_M63_20261112` (`rfem_model_id: guid: "85b552ab-1309-424e-add8-3b5a71fe3be9"`).
  - Closed-loop exact-`ModelId` readback passed all 13 structural and loading categories (`status: VERIFIED_MATCH`, exit code `0`, `tolerance_used: 0.0001`).
  - Quota telemetry recorded: `18` Core requests consumed (`0` failed), `3` Service requests consumed (`0` failed), `dlubal_subscription_counter_delta: 0` (`46 -> 46`).
  - Preserved open in RFEM GUI (`PRESERVED_IN_GUI`) for visual engineer audit.
- **M6.3.2 Overall Status:** ACCEPTED (Both Stage 1 and Stage 2 verified on live RFEM 6.16).
- **Gate Unblocked:** M6.4 live solver execution gate is satisfied.

#### M6.4 — Analysis execution and solver lifecycle orchestration

**Status:** **ACCEPTED** ([Offline Preparation](docs/milestones/rfem-offline-solver-lifecycle-preparation-m6.4.md), [Live Execution Plan](docs/milestones/rfem-live-solver-execution-plan-m6.4.md), [Live Solver Acceptance Record](docs/milestones/rfem-live-solver-acceptance-m6.4.md))

- Completed offline solver foundation, hardening, and genuine live RFEM 6.16 solver acceptance:
  - Implemented `cemp-structural::solver` with 11-state `SolverLifecycleState`, transition validator, structured diagnostics, and event audit history.
  - Hardened exact target model resolution (`ModelList.model_info[].name`/`.guid` -> `rfem.ModelId(guid=...)`) with fail-closed mismatch/missing errors (`ERR_MODEL_NOT_FOUND`, `ERR_MODEL_ID_MISMATCH`, `ERR_MODEL_LIST_FAILED`), deterministic gRPC session teardown (`_close_rfem_application` + `ERR_RFEM_CLIENT_BUSY`), `DesignSituation` auto-binding in `create_and_populate_model`, and best-effort `ResultTable.ERRORS_AND_WARNINGS_TABLE` extraction on failure.
  - Integrated `CoreRequestMeter` telemetry, pre/post `has_results()` tracking, truthful `is_fake_solver` propagation across all failure paths, read-only `rfem.analysis.reconcile` workflow, `AnalysisOperationLedger` duplicate-retry guard, and plan-bound HMAC `RfemAnalysisApprovalToken` + interactive `--preview-analysis` / `--analyze-live` / `--reconcile-analysis` CLI gates on `cemp-rfem-harness`.
  - **Live RFEM 6.16 Acceptance (`CEMP_SCRATCH_M63_20261112`, `4f97ca73-98b6-409e-a469-ae86570b3868`):**
    - Read-only `--preview-analysis`: PASS (`ANALYSIS_PREVIEW_READY`, `0` Core / `3` Service calls, `has_results: false`).
    - Truthful live failure (`FAILED`, exit `9`): caught missing `DesignSituation` plausibility error (`1` Core / `4` Service calls, `has_results: false`, `is_fake_solver: false`).
    - Live solver completion (`COMPLETED`, exit `0`): after linking `DS1` and clearing results (`has_results_before: false`), solved in `7075 ms` (`not_started -> preflight -> submitted -> running -> completed`, `has_results: true`, `1` Core / `4` Service calls, `is_fake_solver: false`), matching RFEM GUI equilibrium (`Deviation: 0.00%`, `max |u| = 26.7 mm`).
- **Gate Unblocked:** **M6.5 — Results extraction and verification** (`CEMP_SCRATCH_M63_20261112.rf6` saved with live results).

#### M6.5 — Results extraction and verification

**Status:** **ACCEPTED WITH DOCUMENTED CONTRACT LIMITATIONS** ([Results Extraction Plan](docs/milestones/rfem-results-extraction-plan-m6.5.md), [Live Results Acceptance Record](docs/milestones/rfem-live-results-acceptance-m6.5.md))

- Completed offline engineering foundation, workflow contracts, live extraction, persistence, and verification gates:
  - Added `Dimension::Angle` (`rad`, `mrad`, `deg`) and moment/angle `EngineeringUnit` variants (`N·m`, `kN·m`, `rad`, `mrad`, `deg`) in `cemp-units`.
  - Implemented `cemp-structural::results` (`StructuralResultSet`, `StructuralResultBundle`, `StructuralEngineeringTables`, `StructuralResultSummary`, strict validation rejecting NaN/Inf/duplicates/negative stations while preserving explicit zeros verbatim, dimension-safe `EngineeringTable` trio generation, and canonical SHA-256 digests).
  - Implemented `rfem.results.preview` (`0` Core quota) and `rfem.results.extract` (`3` batched `get_results` Core calls with explicit `dlubal.api.rfem.results.settings.COORDINATE_SYSTEM_GLOBAL` and `MEMBER_AXES_SYSTEM_MEMBER_AXES_X_Y_Z`, SI normalization, member station preservation, actual-only support rows, and `close_connection()` teardown guarantees).
  - Added HMAC `RfemResultsApprovalToken` (`results-` nonce domain + single-use `ApprovalLedger`), atomic workspace-contained persistence + byte-for-byte SHA-256 disk readback verification + optional `manifest.json` registration (`VerificationLevel` 5 `ContractVerified` / Level 6 `WorkflowVerified`), MCP tools `cemp_rfem_results_preview` & `cemp_rfem_results_extract`, and gated CLI harness modes `--preview-results` / `--extract-results-live`.
  - **Live RFEM 6.16 Execution (`CEMP_SCRATCH_M63_20261112`, `4f97ca73-98b6-409e-a469-ae86570b3868`, `2026-11-12T21:18:33Z`, `RESULTS_EXTRACTED_VERIFIED`):** extracted `20` nodal displacement rows (`CO1`, `LC1`, `LC2`, `DS1`), `30` support reaction rows, and `725` member internal force rows (`3` Core `get_results` queries, `execution_mode: live`, `is_fake_solver: false`, no solver rerun) and archived outside Git at `results/rfem/cemp_rfem_results_CEMP_SCRATCH_M63_20261112.json` (`3,409,816` bytes, SHA-256 `d046eba51321421750c9054ceb1a8279fa2605769c55df65bdf9d22aea5fd067`). Independent bundle checks verified `CO1` reaction equilibrium (`ΣR_x = 15.0000 kN`, `ΣR_z = -122.4320 kN`), `1.35×LC1 + 1.50×LC2 = CO1` superposition, and discrete nodal max `20.9593 mm` vs continuous beam span deformation `26.7 mm`.
- **Audit Improvements & Honest Contract Limitations:** Added backward-compatible `StructuralResultSource.api_version` (locally detected `dlubal.api` package version) and deterministic `StructuralResultSet.loading_catalog` (`load_case` / `load_combination` / `design_situation` + `loading_id`) for future runs. Documented explicit limitations for the archived live run: `loading_name` requires live RFEM Service queries (remains `None`), `api_version` was omitted on the pre-audit `2026-11-12T21:18:33Z` JSON, `RawResultUnitMetadata` stores column units only (and RFEM returned empty column metadata) rather than separate un-normalized raw response rows, and Verification Level 7 (`EngineeringChecked`) belongs to **M6.6**.

#### M6.6 — Generic Engineering Verification & `EngineeringChecked` (Level 7)

**Status:** **ACCEPTED** ([M6.6 Acceptance Record](docs/milestones/engineering-verification-acceptance-m6.6.md))

- Implemented vendor-neutral `cemp-structural::verification` (`verify_structural_engineering`, `StructuralVerificationReport::verify_freshness`, `StructuralModel::canonical_sha256`, `STRUCTURAL_VERIFICATION_SCHEMA_VERSION = "cemp.structural.verification.v1"`) evaluating all 12 checks (`CHK-01-MODEL-COMPLETENESS` through `CHK-12-UNSUPPORTED-ELEMENTS`) covering model completeness, connectivity, isotropic/orthotropic materials, cross-sections, 3D boundary conditions & collinear spin checks, hinges/connection stiffness, loading & combinations, analysis configuration, units & gravity consistency, solver/result reconciliation (3D equilibrium under `ActionOnSupport`/`ReactionOnStructure` & linear superposition), input provenance (`Measured`/`Estimated`/`Assumed`/`Unknown`), and explicit unsupported-entity preservation (`Surface2D`, `Panel2D`, `WallAssembly`, `GussetPlate`, `LargeDeformation`, etc.).
- Enforced strict non-bypassable Level 7 (`VerificationLevel::EngineeringChecked`) gate rejecting worker self-certification (`baseline_level >= EngineeringChecked`), stale model/result/revision/manifest digests, fake solvers, critical `Unknown` values, and unreviewed critical `Estimated`/`Assumed` assumptions (requiring SHA-256 bound `HumanEngineeringReview`).
- Exposed read-only MCP tool `cemp_structural_verify` (`apps/cemp-mcp`, `29` registered tools) with workspace-contained file resolution, project revision/unit cross-checking, on-disk `manifest.json` verification, freshness comparison against prior reports, and zero file or solver side effects; verified across 12 `verification_test` fixtures, real MCP protocol tests (`structural_verification_test`, `stdio_handshake_test`), 303 debug tests, 304 release tests, and 56 Python worker tests.

#### M6.7 — DASK Maket end-to-end dynamic workflow

**Status:** **COMPLETED** (`M6.7.1`–`M6.7.6` completed)

- ##### M6.7.1 — Isolated DASK `engineering-v1` Converter & Unit/CI Foundation (**COMPLETED**)
  - Created isolated `crates/cemp-dask` (`cemp-dask`) supporting DASK `engineering-v1` schema versions `1.0.0`–`1.4.0` without introducing any DASK dependency into `cemp-structural`, `cemp-adapter-api`, or `cemp-project` ([M6.7.1 Acceptance Record](docs/milestones/dask-converter-acceptance-m6.7.1.md)).
  - Implemented deterministic, strictly reversible, collision-free `DaskEntityIdMap`, schema/referential integrity & finite-value validation, lossless `DaskIntermediateModel` preservation (`extra_fields` + diagnostics), non-coercive 1D `partial_structural_model` projection (`ConversionCompleteness::{Complete, Partial, Unsupported}`), `PropertyProvenanceRecord`, and explicit `UnsupportedEntityNotice` reporting.
  - Extended `cemp-units` with `Dimension::Acceleration` (`m/s²`, `g₀`, `Gal`) and scoped `EngineeringUnit::parse_for_dimension` so gram mass (`g`) and gravitational acceleration (`g₀`) cannot be conflated.
  - Separated offline Python worker unit tests (`workers/rfem-python/tests/test_worker.py`) from live-host checks (`workers/rfem-python/tests/test_rfem_integration.py`) and integrated offline Python tests into the 3-OS `.github/workflows/rust-ci.yml` matrix.
  - Completed read-only MCP binary drift audit distinguishing the pre-M6.6 `target/release/cemp-mcp.exe` (PID 9700, 28 tools) from the active DASK M6.6 `target/m6.6-release/release/cemp-mcp.exe` (PID 29584, 29 tools).
- ##### M6.7.2 — Generic `cemp-structural` 2D Surfaces, Orthotropic Balsa & Boundary Extensions (**COMPLETED**)
  - Added `Dimension::RotationalStiffness` (`N·m/rad`, `kN·m/rad`) and corresponding `EngineeringUnit::{NmPerRad, KNmPerRad}` / `RotationalStiffnessNmRad` typed quantity abstractions in `cemp-units` ([M6.7.2 Acceptance Record](docs/milestones/surfaces-orthotropic-acceptance-m6.7.2.md)).
  - Extended generic `cemp-structural` via `ExtendedStructuralModel` (`#[serde(flatten)] pub base: StructuralModel` with backward-compatible empty-vector omission keeping identical canonical SHA-256 on pure 1D models): `StructuralOrthotropicMaterial` (with thermodynamic 2D/3D positive-definiteness and axis checks), `MaterialReference`, `StructuralSurfaceThickness`, `StructuralSurface`, `StructuralSurfaceOpening` (Newell normal/area/coplanarity & containment checks), `StructuralLineSupport`, and `StructuralSemiRigidJoint` (`TranslationalDofBehavior` / `RotationalDofBehavior`).
  - Added `verify_extended_structural_engineering` (`CHK-13-SURFACES-AND-ORTHOTROPY` and `CHK-14-SEMI-RIGID-JOINTS-AND-LINE-SUPPORTS`) preserving all M6.6 verification gates, human-review requirements for non-`Measured` assumptions, and explicit `UnsupportedEntityNotice` preservation without DASK coupling.
- ##### M6.7.3 — Generic Dynamic Domain Schema (`cemp-structural`) (**COMPLETED**)
  - Extended `cemp-units` with `Dimension::Time` (`s`, `ms`), `Dimension::Frequency` (`Hz`, `rad/s`), and `Dimension::Velocity` (`m/s`, `mm/s`) typed quantity abstractions and `EngineeringUnit` conversions ([M6.7.3 Acceptance Record](docs/milestones/dynamic-schema-acceptance-m6.7.3.md)).
  - Added vendor-neutral dynamic definitions in `crates/cemp-structural/src/dynamic.rs`: `StructuralNodalMass`, `LoadToMassConversion`, `DampingModel` (`ConstantModalDamping`, `RayleighDamping`, `PerModeDamping`), `StructuralDampingDefinition`, `StructuralModalAnalysisSettings`, monotonic SI `AccelerationTimeHistory` accelerograms (`from_uniform_g0`, `from_uniform_mps2`, `canonical_sha256`), `TimeIntegrationScheme` (Newmark stability bounds, HHT-alpha, ModalSuperposition), `StructuralTimeHistoryAnalysisSettings`, and `StructuralTimeHistoryCase` attached via backward-compatible optional vectors on `ExtendedStructuralModel`.
  - Added strictly separated dynamic result bundles in `crates/cemp-structural/src/dynamic_results.rs` (`StructuralModalResultSet`, `StructuralTimeHistoryResultSet`, `StructuralDynamicResultBundle`, `DynamicEngineeringTables` via `cemp-units`) plus `verify_dynamic_structural_engineering` (`CHK-15-DYNAMIC-MODEL-AND-RESULTS`).
- ##### M6.7.4 — RFEM 6.16 Worker Surface, Orthotropic & Dynamic Capabilities (**COMPLETED**)
  - Extended `workers/rfem-python` (`client.py`, `cemp_rfem_worker.py`, `tests/test_worker.py`) for `orthotropic_materials` (compliance positive-definiteness), `surface_thicknesses`, `surfaces` & `openings`, `line_supports`, `semi_rigid_joints` (fail-closed `ERR_UNSUPPORTED_DATA` on `NonlinearSpring`), `nodal_masses`, `load_to_mass_conversions`, `damping_definitions`, `modal_analysis_settings`, `accelerograms`, `time_history_analysis_settings`, and `time_history_cases` ([M6.7.4 Acceptance Record](docs/milestones/rfem-dynamic-worker-acceptance-m6.7.4.md)).
  - Added fail-closed `ERR_DYNAMIC_ADDON_UNAVAILABLE` add-on guard, dynamic readback verification, and `normalize_rfem_dynamic_result_tables` / `extract_dynamic_results` (`cemp.structural.dynamic_results.v1`) strictly separated from static `cemp.structural.results.v1`; verified via `60/60` offline Python unit tests.
- ##### M6.7.5 — Full DASK-to-`StructuralModel` Mapping (**COMPLETED**)
  - Implemented `crates/cemp-dask/src/extended_mapping.rs` and extended `DaskEntityIdMap` (`OrthotropicMaterial`, `SurfaceThickness`, `StructuralSurface`, `SurfaceOpening`, `NodalSupport`, `LineSupport`, `SemiRigidJoint`, `NodalMass`, `LoadCase`, `LoadCombination`, `LoadToMassConversion`, `DampingDefinition`, `ModalAnalysisSetting`, `Accelerogram`, `TimeHistoryAnalysisSetting`, `TimeHistoryCase`) with strict preservation of M6.7.1 entity IDs ([M6.7.5 Acceptance Record](docs/milestones/dask-full-mapping-acceptance-m6.7.5.md)).
  - Mapped 2D wall panels, gusset plates, and floor plates into `StructuralSurfaceThickness` + `StructuralSurface` (with grain axes and coplanar openings), positive-definite `StructuralOrthotropicMaterial` balsa definitions, base nodal/line supports, incident `StructuralSemiRigidJoint` connectors, tributary `StructuralNodalMass` (`g -> kg` conservation residual `< 1e-12 kg`), Lanczos `StructuralModalAnalysisSettings`, Newmark-Beta `StructuralTimeHistoryAnalysisSettings`, and `KYH1`/`KYH2` `AccelerationTimeHistory` excitations (`g₀ -> m/s²`), verified read-only across `PANEL-SIM`, `Ikili_Yarik_R02`, and `Orgu_Avlu_R04` (`116` surfaces).
- ##### M6.7.6 — End-to-End DASK Verification, Dynamic `EngineeringChecked` & Cross-Artifact Provenance (**COMPLETED**)
  - Upgraded MCP `cemp_structural_verify` (`apps/cemp-mcp/src/workflows/verification.rs`, `apps/cemp-mcp/src/lib.rs`) to accept `extended_model` / `extended_model_file` and `dynamic_result_bundle` / `dynamic_result_bundle_file`, routing cleanly across `verify_structural_engineering`, `verify_extended_structural_engineering`, and `verify_dynamic_structural_engineering` (`CHK-01`..`CHK-15`) plus extended/dynamic `freshness_against_previous` validation ([M6.7.6 Acceptance Record](docs/milestones/dask-e2e-verification-acceptance-m6.7.6.md)).
  - Added `crates/cemp-dask/src/provenance_chain.rs` (`verify_dask_extended_workflow`, `verify_and_register_dask_workflow_artifacts`, `verify_dask_cross_artifact_provenance`) binding DASK source JSON, `ExtendedStructuralModel`, `DaskEntityIdMap`, Excel schedule (`.xlsx`), AutoCAD drawing (`.dxf`/`.dwg`), RFEM static and dynamic result bundles, `StructuralVerificationReport`, and `ArtifactManifest` under a unified `project_id`, `project_revision`, and SHA-256 digest chain.
  - Hardened canonical SHA-256 JSON normalization on `ExtendedStructuralModel`, `StructuralResultBundle`, and `StructuralDynamicResultBundle` plus base material shear/yield & Timoshenko shear area propagation in `extended_mapping.rs` so DASK calibrated models promote deterministically to Level 7 `EngineeringChecked` while unmeasured/uncalibrated models (including read-only `Orgu_Avlu_R04_Model.json`) and tampered/stale-revision artifacts fail closed.
- ##### M6.7.6.1 — Engineering Provenance Hardening (**COMPLETED**)
  - Added per-property `OrthotropicPropertyProvenance` (`e1..e3`, `g12..g23`, `nu12..nu23`, `density`, `parallel_strength`, `perpendicular_strength`, `shear_strength`) and thickness `provenance` in `cemp-structural`, preventing blanket `Measured` tags from masking unmeasured/omitted parameters (`CHK-03`, `CHK-11`, `CHK-13`) ([M6.7.6.1 Acceptance Record](docs/milestones/engineering-provenance-hardening-acceptance-m6.7.6.1.md)).
  - Removed silent defaults in `crates/cemp-dask/src/provenance_chain.rs` (`E3=E2`, `nu13=nu12`, `nu23=0.24`, `G13=G12`, `G23=0.25*G12`) and `crates/cemp-dask/src/extended_mapping.rs` (`16 MPa` isotropic yield fallback), emitting individual property provenance records for orthotropic constants, joint stiffness, damping, floor thickness, and nodal mass.
  - Added `AccelerogramSourceKind` (`OfficialRecord`, `Measured`, `SyntheticTest`, `Assumed`, `Unknown`) across `cemp-structural`, `cemp-dask`, and `workers/rfem-python/client.py` (`ERR_UNVERIFIED_ACCELEROGRAM`), blocking `SyntheticTest`, `Assumed`, `Unknown`, and placeholder KYH1/KYH2 records from Level 7 promotion and live RFEM dynamic execution.
  - Tightened `workers/rfem-python/client.py` `max_core_budget` for extended plans from `35` to the exact `3 + 25 = 28` per-operation CEMP guardrail (clearly distinguished from Dlubal's monthly subscription quota) and documented file-integrity vs semantic-equivalence scope for Excel/AutoCAD SHA-256 chains.

#### M6.8 — Packaging, compatibility and reliability acceptance

**Status:** **COMPLETED** (Offline/CI/Fault-Injection/Packaging Verified + M6.8.1–M6.8.6 Verified — see [M6.8 Acceptance Record](docs/milestones/packaging-compatibility-reliability-acceptance-m6.8.md))

- Centralized RFEM 6.16 / `dlubal.api` 2.16 / Python 3.12+ compatibility inventory and fail-closed enforcement (`workers/rfem-python/compatibility.py`, `client.py`, `docs/architecture/rfem-6-compatibility-matrix.md`).
- Read-only 14-dimension diagnostic & preflight system (`workers/rfem-python/diagnostics.py`, `workers/rfem-python/scripts/diagnose_rfem.py`) with strict secret redaction.
- Deterministic fault-injection & reliability hardening (4-stage solver crash + reconciliation, gRPC pipe interruptions with zero mutation/solver auto-replay, quota exhaustion, license/add-on revocation, and worker IPC malformed/mismatch tests).
- Portable RFEM worker packager (`workers/rfem-python/scripts/Package-CempRfemWorker.ps1`) excluding proprietary binaries and secrets, integrated into 3-OS GitHub Actions CI.

---

### M7 — Primavera P6 integration & deterministic CPM scheduling

**Status:** Partial / Completed with Documented Live-P6 Boundaries (`M7.1`–`M7.7` Completed; `M7.8` Partial — Software, Genuine P6 `.xer` Readback, `25.12` Cross-Format Round-Trip & MCP E2E Passed; Live P6 GUI/DB Import & Official Oracle PMXML `.xsd` Unverified)

**Technical Specifications:** [Primavera P6 Integration Architecture](docs/architecture/primavera-p6-integration.md), [Canonical Schedule Domain Model](docs/architecture/cemp-schedule-domain-model.md), [Calendar Engine & Deterministic CPM Core](docs/architecture/cemp-schedule-cpm-and-calendar-engine.md), [Budget, Resource Cost & Cash Flow Engine](docs/architecture/cemp-schedule-cost-and-cashflow-engine.md), [Extraction Contract](docs/architecture/cemp-schedule-extraction-contract.md), [Provenance & Human Review](docs/architecture/cemp-schedule-provenance-and-human-review.md), [Primavera XER Read Adapter](docs/architecture/cemp-primavera-xer-read-adapter.md), [Primavera XER Mapping](docs/architecture/cemp-primavera-xer-mapping.md), [Primavera XER Export Adapter](docs/architecture/cemp-primavera-xer-export-adapter.md), [Primavera PMXML Export Adapter](docs/architecture/cemp-primavera-pmxml-export-adapter.md), [Primavera Export Mapping](docs/architecture/cemp-primavera-export-mapping.md), [MCP Scheduling Tools](docs/architecture/cemp-mcp-scheduling-tools.md), [MCP Scheduling Security](docs/architecture/cemp-mcp-scheduling-security.md), [ADR-006](docs/adr/ADR-006-primavera-p6-and-schedule-domain-strategy.md), [M7 Milestone Plan](docs/milestones/primavera-p6-milestone-plan-m7.md)

**Objectives and deliverables**

- Implement a vendor-neutral **Canonical Schedule Domain Model** (`Project`, `WBS`, `Activity`, `Dependency`, `Calendar`, `Resource/Cost`, `CPMResult`, `ScheduleConstraint`) in a dedicated Rust crate (`crates/cemp-schedule`), completely decoupled from `cemp-structural` and with **zero dependency on M8** (Python Engineering Worker Runtime). *(Completed in M7.1)*
- Build a **Deterministic CPM & Calendar Engine** in Rust supporting DAG/cycle validation, Forward/Backward pass, `FS`/`SS`/`FF`/`SF` relationships, positive/negative lag with explicit lag calendar basis, successor-aware Free Float, multiple critical paths, negative float, 5/6/7-day calendars, holidays, special working exceptions, activity-specific calendars, and integer-tick time arithmetic to prevent floating-point drift. *(Completed in M7.2)*
- Build a **Budget & Cash Flow Engine** supporting activity fixed budgets, resource `unit_cost * quantity`, planned/actual/remaining costs, explicit currency/FX provenance, daily/weekly/monthly distributions, cumulative S-curves, Early vs Late Start cash-flow scenarios, and explicit unknown-cost vs zero-cost semantics. *(Completed in M7.3; metric `kg <-> tonnes` validation compatibility unified in M7.4)*
- Enforce the **LLM Authority Boundary & Human Review Gate** for PDF-to-schedule extraction: the LLM extracts structured inputs with cryptographic source document/field provenance (`pdf_page`, `table_id`, `row_index`) and uncertainty flags; CEMP validates, materializes reviewed drafts, and computes CPM/cash flow; final export remains blocked until human review/approval is cryptographically bound to the reviewed model revision (`cemp-schedule` has zero dependency on PDF OCR engines). *(Completed in M7.4)*
- Implement non-destructive **Primavera P6 File Adapters** (`XER` and `PMXML` read/write) with schema, foreign-key, encoding, and SHA-256 manifest verification.
- Expose the unified scheduling MCP tool set: `build_and_calculate_schedule`, `validate_schedule_model`, `export_primavera_file`, `read_and_audit_schedule`, `simulate_what_if_scenario`, and `compare_schedules`.

**Sub-milestone plan (`M7.1`–`M7.8`):**

- `M7.1` — Canonical Schedule Domain Model (**COMPLETED** — [Canonical Schedule Domain Model](docs/architecture/cemp-schedule-domain-model.md), [M7.1 Acceptance Record](docs/milestones/canonical-schedule-domain-acceptance-m7.1.md))
- `M7.2` — Calendar Engine & Deterministic CPM Core (**COMPLETED** — [Calendar Engine & Deterministic CPM Core](docs/architecture/cemp-schedule-cpm-and-calendar-engine.md), [M7.2 Acceptance Record](docs/milestones/calendar-cpm-acceptance-m7.2.md))
- `M7.3` — Budget, Resource Cost & Cash Flow Engine (**COMPLETED** — [Budget, Resource Cost & Cash Flow Engine](docs/architecture/cemp-schedule-cost-and-cashflow-engine.md), [M7.3 Acceptance Record](docs/milestones/budget-cashflow-acceptance-m7.3.md))
- `M7.4` — PDF-to-Schedule Extraction Contract, Provenance & Human Review (**COMPLETED** — [Extraction Contract](docs/architecture/cemp-schedule-extraction-contract.md), [Provenance & Human Review](docs/architecture/cemp-schedule-provenance-and-human-review.md), [M7.4 Acceptance Record](docs/milestones/extraction-review-acceptance-m7.4.md))
- `M7.5` — Primavera XER Read Adapter & Schedule Audit (**COMPLETED** — [Primavera XER Read Adapter](docs/architecture/cemp-primavera-xer-read-adapter.md), [Primavera XER Mapping](docs/architecture/cemp-primavera-xer-mapping.md), [M7.5 Acceptance Record](docs/milestones/xer-read-adapter-acceptance-m7.5.md))
- `M7.6` — Primavera PMXML / XER Export Adapter (**COMPLETED — Offline Synthetic Verification** — [Primavera XER Export Adapter](docs/architecture/cemp-primavera-xer-export-adapter.md), [Primavera PMXML Export Adapter](docs/architecture/cemp-primavera-pmxml-export-adapter.md), [Primavera Export Mapping](docs/architecture/cemp-primavera-export-mapping.md), [M7.6 Acceptance Record](docs/milestones/primavera-export-acceptance-m7.6.md))
- `M7.7` — MCP Tool Integration & Security (**COMPLETED** — [MCP Scheduling Tools](docs/architecture/cemp-mcp-scheduling-tools.md), [MCP Scheduling Security](docs/architecture/cemp-mcp-scheduling-security.md), [M7.7 Acceptance Record](docs/milestones/mcp-integration-acceptance-m7.7.md))
- `M7.8` — Live P6 Interoperability, Round-trip Tests & Final Acceptance (**PARTIAL — Software, Genuine P6 `.xer` Readback, `25.12` Cross-Format Round-Trip & MCP E2E Passed; Live P6 DB/GUI Import & Oracle XSD Unverified** — [M7.8 Final Acceptance Record](docs/milestones/primavera-p6-interoperability-final-acceptance-m7.8.md))

**Acceptance criteria**

- CPM, calendar, and cash-flow calculations are 100% deterministic, offline-testable, and match analytical benchmarks.
- Exported XER/PMXML artifacts are non-destructive, SHA-256 verified, and bound to `cemp-project` revisions.
- Live Primavera P6 import/round-trip verification is explicitly distinguished from synthetic tests; synthetic passes are never claimed as live P6 acceptance.

### M8 — Python engineering worker runtime (Parametric Modeling & Scientific Stack)

**Status:** Completed (2026-11-15)

**Objectives and deliverables**

- Reusable cross-platform Rust runtime crate (`crates/cemp-python-runtime`) providing deterministic interpreter discovery, trusted worker/operation registries, bounded process supervision over `cemp.worker.ipc` v1.0, and `cemp.python.worker.v1` contracts.
- Reproducible Python worker package (`workers/python-runtime`, `cemp-python-worker`) with `uv.lock`, `requirements-scientific.lock.txt`, `requirements-dev.lock.txt`, zero mandatory runtime dependencies for `cemp-python-core`, and optional `scientific` (`numpy`, `scipy`) extra for `cemp-python-scientific`.
- Typed reference parametric model (`cemp.parametric.rectangular_section.v1` with `cemp-units` pre-validation, 50-digit `Decimal` math, and canonical SI hashing) and scientific operation (`cemp.scientific.linear_system.solve.v1` with explicit `FloatingPointApproximate` semantics, residuals, and ill-conditioning diagnostics).
- Existing `apps/cemp-mcp` integration exposing `cemp_python_runtime_info`, `cemp_python_list_capabilities`, and `cemp_python_worker_execute` alongside all 36 pre-existing tools without altering M6.8 RFEM behavior.
- Architecture & security documentation ([runtime architecture](docs/architecture/cemp-python-worker-runtime.md), [protocol](docs/architecture/cemp-python-worker-protocol.md), [parametric contract](docs/architecture/cemp-python-parametric-model-contract.md), [scientific stack](docs/architecture/cemp-python-scientific-stack.md), [security model](docs/architecture/cemp-python-security.md)) and [M8 acceptance record](docs/milestones/python-runtime-acceptance-m8.md).

**Acceptance criteria**

- Only statically registered typed operations are callable through MCP; arbitrary code, scripts, shell invocation, client interpreter paths, and automatic `EngineeringChecked` promotion are rejected.
- Startup/execution timeouts, process crashes, malformed/oversized/deep frames, bounded stderr, missing optional dependencies, and concurrency limits are verified offline and via real stdio MCP E2E tests.
- Python workers interoperate strictly over versioned stdio JSON Lines without leaking Python objects or bypassing Rust unit/domain authority.

### M9 — SAP2000 structural analysis integration

**Status:** Completed (`SAP-0` through `SAP-8` implemented and live-verified on CSI SAP2000 v26.2.0.3006 / OAPI 2.006; see `docs/architecture/sap2000-integration-roadmap.md` and `docs/milestones/SAP-0..8-acceptance-record.md`)

**Objectives and deliverables**

- Complete an installed-version CSI OAPI compatibility spike, prioritizing a
  C#/.NET 8 worker and evaluating Python `comtypes` as an alternative.
- Plug SAP2000 adapter into the shared structural analysis domain model established in M6.
- Implement application lifecycle, model inspection, unit detection, joints/frames,
  materials/sections, supports/restraints, loads, analysis status, and result extraction.
- Add save/reopen/readback verification, revision-aware modification, and structural
  result evidence/audit.

The first release will provide small, verifiable engineering operations rather than
a complete SAP2000 API copy.

**Acceptance criteria**

- The worker is isolated behind the versioned adapter contract.
- Supported SAP2000 versions and Windows prerequisites are explicit.
- Model changes and analyses are safely bounded, revision-aware, and independently verified.

### M11 — Cross-application engineering workflow

**Status:** Completed (see [M11 acceptance record](docs/milestones/cross-application-engineering-workflow-acceptance-m11.md))

**Objectives and deliverables**

- Maintain one project model and revision graph across DXF/AutoCAD, XLSX/Excel, RFEM 6, Primavera P6 (schedule/cost), and SAP2000.
- Map common element IDs and metadata between artifacts while keeping structural and schedule domain types cleanly separated.
- Generate structural models from DXF, drawings from structural models, and Excel
  quantities/schedules from the same source project manifest.
- Import solver and schedule results, detect revision mismatches, and validate cross-artifact consistency.
- Orchestrate preview, approval, apply, hashes, and verification through one bounded MCP workflow (`cemp_m11_workflow_preview`, `cemp_m11_workflow_apply`, `cemp_m11_workflow_verify`).

**Acceptance criteria**

- Cross-application mappings are typed, revision-aware, and auditable.
- Inconsistent or stale artifacts are detected before mutation or delivery.
- Every workflow produces traceable verification evidence across DXF/AutoCAD, XLSX/Excel, SAP2000, RFEM 6, and Primavera P6.

### M12 — Production readiness and platform hardening

**Status:** Planned

**Objectives and deliverables**

- Complete the security threat model, permissions, approvals, workspace/process isolation,
  and cross-platform packaging.
- Add worker installation/version management, configuration/profiles, diagnostics,
  performance benchmarks, reliability/recovery tests, and a developer SDK.
- Publish compatibility matrices and end-to-end engineering acceptance tests.

**Acceptance criteria**

- Security, reliability, performance, compatibility, and migration risks have documented dispositions.
- Release artifacts are reproducible and verified on supported platforms.
- Documentation and acceptance claims remain evidence-based.

## Completed versus pending task summary

**Completed:** M0, M1, M1.1, M1.1.1, M1.2, M2.1, M2.2, M2.3, M2.3.1, M2.3.2, M2.3.3, M2.4, M2.4.1, M2.4.2, M3.1, M3.2, M3.3, M3.4, M3.4.1, M3.5 (M3.5.1 through M3.5.5), M4 (M4.1 through M4.4), M5 (M5.1 through M5.5), M6.0 research and architecture acceptance, M6.1 through M6.6 (RFEM 6.16 connectivity, inspection, controlled mutation, solver lifecycle, results extraction, and generic `cemp_structural_verify` Level 7 acceptance), M6.7 (`M6.7.1`–`M6.7.6.1` DASK Maket dynamic workflow & provenance hardening), M6.8 (`M6.8`–`M6.8.7` packaging, compatibility matrix, 14-dimension diagnostics, live `ApplicationInfo`/license/add-on verification, deterministic fault-injection, live isolated synthetic lifecycle, Linear Static solver, LoadCombination readback + multi-load superposition, immutable analysis provenance + Level 7 acceptance, and final regression acceptance), M7 (`M7.1`–`M7.7` Completed; `M7.8` Partial acceptance for deterministic schedule core, genuine `.xer` readback, `25.12` exporters, cross-format round-trip & MCP integration), M8 (Python engineering worker runtime, parametric modeling & scientific stack), **M9 (`SAP-0`–`SAP-8`)** (CSI SAP2000 v26.2.0.3006 live `.NET 10` STA COM worker, 16 `eUnits`, model inspect/create/readback verify, HMAC analysis lifecycle + reconcile ledger, B1–B6 analytical benchmarks & RFEM parity, `ModalEigen`/`ModHistLinear`/`DirHistLinear`/`FuncRS` response spectrum, group extraction, and `10`-tool MCP integration), **M11** (cross-application DXF/AutoCAD -> SAP2000/RFEM 6 -> XLSX/Excel -> Primavera P6 workflow across shared `cemp_project` revision graph, typed entity mapping, HMAC preview/apply/reconcile/verify MCP handlers, `structuredContent`/`outputSchema`, session-local HTTP profile activation, SAP2000 reset/solve hardening, DASK manifest locking & provenance extension, Desktop readiness diagnostics, and local offline release validation via `scripts/Validate-CempRelease.ps1`; see [M11 acceptance record](docs/milestones/cross-application-engineering-workflow-acceptance-m11.md)), **H1**, **H2**, **H3**, **DESKTOP-0** (CEMP Desktop Tauri 2 + Rust + React control center, managed Streamable HTTP MCP transport with DNS-rebinding/Origin/Bearer auth, original 84-tool catalog later expanded to 88 tools with focused `core` startup profile and session-local HTTP profile activation, host integration inventory, one-click Google Antigravity integration with backup/restore, and Windows x64 NSIS installer; see [DESKTOP-0 acceptance record](docs/milestones/desktop-server-manager-acceptance-desktop-0.md)), and **DESKTOP-1** (compact phone-sized Drafting Instrument UI, stable port `43120` migration, startup-only optional & offline-safe signed `tauri-plugin-updater` popup, and `.github/workflows/desktop-release.yml`; see [DESKTOP-1 acceptance record](docs/milestones/desktop-compact-ui-signed-updater-acceptance-desktop-1.md) and [CEMP Desktop docs](docs/desktop/README.md)).
**Pending / Partially Verified:** DASK Competition Physical Engineering Readiness (`Orgu_Avlu_R05` — tooling & fail-closed Gate A–E auditors implemented and verified on isolated scratch models, while competition Gates A/B/C/E remain strictly **`BLOCKED`** pending physical glued-joint calibration, lab balsa measurements, ballast masses, and official `KYH1`/`KYH2`/`KYH3` records; see [`dask-engineering-readiness-acceptance-report.md`](docs/engineering/dask-readiness/dask-engineering-readiness-acceptance-report.md)), **Primavera P6 Hardening (`P6-H0`–`P6-H12`)** (all 13 phases implemented and verified offline/via stdio MCP across `99` catalog tools at `v0.2.2`, including `P6-H5` baselines/progress/health/variance and `P6-H9` authoring/bulk/GlobalChange/Reflection/XLSX-lane; live Primavera P6 Professional `25.12.0.54843` GUI/DB import & re-export, official copyrighted Oracle `p6apibo.xsd` schema validation, and live EPPM REST server execution remain external operator/deployment boundaries), post-H3 hardening milestones **H4–H8** in [CEMP_HARDENING_ROADMAP.md](CEMP_HARDENING_ROADMAP.md), and M12 (production hardening).
**DASK conversion updates (2026-11-23):** The shared converter separates architectural contours from the FE mesh, accepts explicit rigid contacts and rod stations, and requires hardware attachment and bridge-axis evidence. SAP2000 gains rigid Body assignments and checks for duplicate mass sources, frame releases, and shell orientation. Physical acceptance, automatic shell remeshing and cut-face inference, KYH3 ingestion, and competition runtime verification remain pending. See the [Workstream D acceptance record](docs/engineering/dask-readiness/dask-engineering-readiness-acceptance-report.md#reusable-cemp-conversion-updates-2026-11-23).

**Blocked / Next Up:** DASK physical model topology resolution (`Gate A`), lab coupon calibration (`Gate B`), official `KYH1`/`KYH2`/`KYH3` ingestion (`Gate C`); **H4–H8** in [CEMP_HARDENING_ROADMAP.md](CEMP_HARDENING_ROADMAP.md).

## Technical decisions and detailed documentation

- [ADR-001: Headless DXF and Geometry Engine](docs/adr/ADR-001-headless-dxf-geometry-engine.md)
  selects the MIT `dxf` 0.6.2 crate and defines the geometry/adapter boundary.
- [ADR-002: Rust XLSX engine boundary](docs/adr/ADR-002-excel-engine.md)
  selects `calamine` for inspection and `rust_xlsxwriter` for creation.
- [ADR-003: Versioned Worker Runtime and Process Infrastructure](docs/adr/ADR-003-worker-runtime-and-ipc.md)
  defines the `cemp.worker.ipc` v1.0 JSON Lines protocol, trusted host worker registry,
  and operation lifecycle state machine.
- [ADR-004: AutoCAD Native Worker](docs/adr/ADR-004-autocad-native-worker.md) selects
  an M4-launched stdio worker shim plus an in-process .NET plugin over an authenticated local
  named pipe, attach-only, with a closed typed command set.
- [ADR-005: RFEM 6 Integration Strategy](docs/adr/ADR-005-rfem-6-integration-strategy.md) selects
  a CEMP-owned Python worker wrapping official `dlubal.api` over local gRPC (port 9000), enforcing
  batched mutations to preserve API subscription quotas, with official Dlubal MCP as optional external discovery.
- [ADR-006: Primavera P6 Integration & Canonical Schedule Domain Strategy](docs/adr/ADR-006-primavera-p6-and-schedule-domain-strategy.md)
  selects a Rust-first deterministic CPM, Calendar, and Budget/Cash-Flow core (`crates/cemp-schedule`) with
  XER/PMXML file adapters, a mandatory Human Review Gate for extracted schedules, and zero dependency on M8.
- [Primavera P6 integration architecture](docs/architecture/primavera-p6-integration.md) and
  [M7 milestone plan](docs/milestones/primavera-p6-milestone-plan-m7.md) define the 4-layer architecture,
  canonical schedule model, CPM/calendar rules, cash flow, XER/PMXML adapters, and M7.1–M7.8 roadmap.
- [RFEM 6 integration architecture](docs/architecture/rfem-6-integration.md) records the comprehensive
  architectural design, local environment findings, API comparison, and DASK Maket feasibility.
- [RFEM 6 capability matrix](docs/architecture/rfem-6-capability-matrix.md) details entity, loading,
  meshing, solver, and result capabilities across RFEM base, API, MCP, and licensing tiers.
- [M6.0 acceptance record](docs/milestones/rfem-integration-architecture-acceptance-m6.0.md) records the M6.0 research scope,
  live machine inventory, evidence sources, findings, and acceptance status.
- [AutoCAD integration research](docs/architecture/autocad-integration-research.md) records the
  2026-11-09 compatibility research, topology comparison, reference evaluation, and risk register.
- [Autodesk MCP evaluation](docs/research/AUTOCAD-MCP-EVALUATION.md) records the experimental
  evaluation of the external Autodesk AutoCAD MCP bundle (`26.0.386.3319` on AutoCAD 2027 `R26.0`).
- [Full-Platform Hardening Roadmap](CEMP_HARDENING_ROADMAP.md) defines post-M8 hardening milestones
  (`H1`–`H8`) and DASK end-to-end readiness gates.
- [H1 Acceptance Record](docs/milestones/security-runtime-hardening-acceptance-h1.md) documents
  security, trust boundary, locking, process-tree containment, persistent worker runtime, and drive-agnostic discovery verification.
- [H2 Acceptance Record](docs/milestones/canonical-core-units-ipc-worker-convergence-acceptance-h2.md) documents
  canonical core/provenance unification, physical units parity across structural/scientific domains, `cemp.worker.ipc` v1.1 artifact-file transport, and M4/M8/RFEM-003 worker supervision convergence.
- [H3 Acceptance Record](docs/milestones/autocad-dxf-scalability-acceptance-h3.md) documents
  headless DXF `39K+` entity scalability, rich CAD entity & chunked mutation support, AutoCAD 2027 `.NET 10` rich inspection/editing/document lifecycle & `cemp.artifact_transport.v1` (`21/21` suites), `49`-tool MCP exposure, and live AutoCAD 2027 `accoreconsole.exe` verification.
- [M11 Acceptance Record](docs/milestones/cross-application-engineering-workflow-acceptance-m11.md) documents
  the M11 cross-application DXF/AutoCAD -> SAP2000/RFEM 6 -> XLSX/Excel -> Primavera P6 workflow, SAP2000 reset/solve verification fixes, DASK manifest locking & provenance extensions, MCP `structuredContent`/`outputSchema` and session-local HTTP profile activation, Desktop readiness diagnostics, local release validation gate (`scripts/Validate-CempRelease.ps1`), and live/unverified host boundaries.
- **Stable MCP Server Binary Convention (`DASK-001`):** Desktop MCP client configurations must invoke the standard release build output `target\release\cemp-mcp.exe` (`cargo build --release -p cemp-mcp`) rather than legacy milestone target directories (e.g., stale `target\m6.6-release\cemp-mcp.exe`).

## Known limitations and unresolved risks

- Arbitrary OCS/UCS extrusion reprojection on transformed inserts/dimensions remains partial across headless DXF (`cemp-dxf` preserves unsupported DXF entity blocks and `HATCH` records losslessly on rewrite, while `Point3`/`Vector3`/`BoundingBox3` model 3D coordinates directly).
- AutoCAD native integration (`M5`, updated in `H1` and `H3`) verifies `D:\Autocad\AutoCAD 2027` (`R26.0`, `.NET 10`) offline (`21/21` suites) and live headless `accoreconsole.exe` (`v26.0.0.0`) pipe handshake, edits, readback, `SaveAs`, `Audit`, `Purge`, and `PlotEngine` PDF export; interactive desktop GUI `acad.exe` dialogs and end-to-end competition bundle runs remain scheduled for `H8`.
- RFEM 6 integration requires a configured Dlubal API key for gRPC calls; Free API subscription
  is limited to 500 Core requests/month, necessitating strict mutation batching.
- Time History Analysis under earthquake accelerograms requires the Time History Analysis and
  Modal Analysis add-ons (enabled in the local Trial license; requires explicit entitlements for student/commercial).
- Primavera P6 XER/PMXML compatibility across target P6 versions requires real P6 import/round-trip verification (`M7.8`, `M11`) and cannot be claimed from synthetic tests alone.
- SAP2000 compatibility is version- and Windows-dependent and validated against installed SAP2000 v26.2.0.3006 (M9); CSI ETABS remains outside current scope.
- Excel formula evaluation/recalculation, live RFEM dynamic execution, SAP2000 live round-trip execution, and DASK end-to-end competition workflow remain governed by [CEMP_HARDENING_ROADMAP.md](CEMP_HARDENING_ROADMAP.md) (`H4`–`H8`), M9, and M11.
- Engineering outputs require independent professional review; CEMP is not a certification authority.

## Long-term product goals

As the milestones mature, CEMP should enable:

1. AI agents to translate natural-language engineering tasks into typed MCP
   operations.
2. DXF drawings and Excel quantities to be generated from one engineering model.
3. Deterministic CPM scheduling, cash-flow/S-curve generation, and non-destructive Primavera P6 XER/PMXML export.
4. Controlled RFEM 6 and SAP2000 model creation, analysis, and result extraction.
5. Consistent model and revision state across all integrated applications.
6. Preview, approval, execution, and verification for every consequential operation.
7. Traceable hashes, revisions, and audit evidence for important engineering
   artifacts.

## Change-control rule

Update this file whenever milestone status, acceptance evidence, technical decisions,
risks, or the next recommended task changes. Do not mark a milestone `Completed`
without implementation and verification evidence. Keep detailed implementation
records in `docs/` and link them here rather than creating another roadmap.
After M2.1 and after every later milestone, reassess scope and ordering against
technical findings; this roadmap may change without marking unimplemented work as
complete.
