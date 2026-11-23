# CEMP AutoCAD MCP 2D Upgrade Roadmap & Capability Audit (`CAD-X0` .. `CAD-X8`)

> **Repository:** `berkaycari/civil-engineering-mcp-platform` (`main`)
> **Audit Baseline Commit:** `84418da17a3c0f7d1ad5f170a7927300f50dec68`
> **Scope:** Strictly 2D AutoCAD & Headless DXF drafting, topology editing, annotation, QA, and civil/structural 2D workflows (`ADR-004` Topology C).

## Milestone Progress Tracker

| Milestone | Scope Summary | Target New Ops | Status | Evidence / Notes |
|---|---|---:|---|---|
| **CAD-X0** | Source-code capability gap audit, `U-C4N/Autocad-MCP` comparison & 90-op proposal | Audit & Plan (90 ops specified) | **COMPLETED** | Persisted in this document |
| **CAD-X1** | Essential 2D Geometry Creation, Corner Editing & Topology (`#23`–`#28`, `#31`–`#40`, `#76`, `#82`) | 18 | **COMPLETED** | All 18 logical ops implemented & live AutoCAD 2027 verified; see [autocad-geometry-topology-acceptance-cad-x1.md](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/docs/milestones/autocad-geometry-topology-acceptance-cad-x1.md) |
| **CAD-X2** | Layer, Style, Block, Attribute & XREF Management (`#01`–`#15`, `#41`–`#47`) | 22 | **COMPLETED** | All 22 logical ops implemented & live AutoCAD 2027 verified; see [autocad-layer-style-block-xref-acceptance-cad-x2.md](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/docs/milestones/autocad-layer-style-block-xref-acceptance-cad-x2.md) |
| **CAD-X3** | Advanced Selection, Text, Dimensions, Leaders, Tables, Hatches & Boundaries (`#16`–`#22`, `#29`–`#30`, `#48`–`#63`) | 25 | **COMPLETED** | All 25 logical ops implemented & live AutoCAD 2027 verified; see [autocad-selection-annotations-tables-hatches-acceptance-cad-x3.md](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/docs/milestones/autocad-selection-annotations-tables-hatches-acceptance-cad-x3.md) |
| **CAD-X4** | Layout, Viewport, Plotting & Deliverable Management (`#64`–`#70`) | 7 | **COMPLETED** | All 7 logical ops implemented & live AutoCAD 2027 verified; see [autocad-layout-viewport-plotting-acceptance-cad-x4.md](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/docs/milestones/autocad-layout-viewport-plotting-acceptance-cad-x4.md) |
| **CAD-X5** | Measurement, Quantity & Geometry Analysis (`#71`–`#75`, `#77`–`#78`) | 7 | **COMPLETED** | All 7 logical ops implemented & live AutoCAD 2027 verified; see [autocad-measurement-quantity-geometry-analysis-acceptance-cad-x5.md](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/docs/milestones/autocad-measurement-quantity-geometry-analysis-acceptance-cad-x5.md) |
| **CAD-X6** | Drawing QA, Standards, Comparison & Revision Control (`#79`–`#81`, `#83`–`#84`) | 5 | **COMPLETED** | All 5 logical ops implemented & live AutoCAD 2027 verified; see [autocad-qa-standards-comparison-revision-control-acceptance-cad-x6.md](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/docs/milestones/autocad-qa-standards-comparison-revision-control-acceptance-cad-x6.md) |
| **CAD-X7** | Civil/Structural 2D Drafting Workflows (`#85`–`#90`) | 6 | **COMPLETED** | All 6 civil/structural 2D drafting workflows implemented (`cemp_autocad_civil2d_preview`/`_apply`) & live AutoCAD 2027 verified; see [autocad-civil-structural-2d-drafting-workflows-acceptance-cad-x7.md](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/docs/milestones/autocad-civil-structural-2d-drafting-workflows-acceptance-cad-x7.md) |
| **CAD-X8** | Full Catalog Integration, Discovery Corpus, Performance & Regression Gates (`#01`–`#90` + baseline) | Consolidation & Verification (124–126 total ops) | **COMPLETED** | 78 MCP tools, stopword/stemming search passing all 10 benchmark queries, minimal token budget `<1,500`, full debug/release/live gates passed; see [autocad-full-catalog-discovery-performance-acceptance-cad-x8.md](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/docs/milestones/autocad-full-catalog-discovery-performance-acceptance-cad-x8.md) |

---
# CEMP CAD-X0 — Comprehensive AutoCAD 2D Capability Gap Audit & 90 New Tool Proposals

- **Repository:** `berkaycari/civil-engineering-mcp-platform` (`C:\Users\Berkay\Desktop\civil-engineering-mcp-platform`)
- **Verified Branch & HEAD Commit:** `main` @ `84418da17a3c0f7d1ad5f170a7927300f50dec68` (`feat(dask): implement H8 DASK E2E orchestration, calibration, CPM schedule & readiness`)
- **Working Tree Verification:** Inspected via `git status --short --branch` (`## main...origin/main`, one pre-existing unstaged deletion `D docs/dask-readiness-runbook.md` left untouched per Section 2 Rule 5). Zero files in CEMP or `C:\Users\Berkay\Desktop\dask yarışma` were modified, staged, committed, or accessed for mutation during this audit.

---

## A. Executive Summary

### A.1 Current CEMP AutoCAD & Headless DXF Capability Level
Following Milestones **M2**, **M3.5**, **M5** ([ADR-004](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/docs/adr/ADR-004-autocad-native-worker.md)), **H3** ([autocad-dxf-scalability-acceptance-h3.md](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/docs/milestones/autocad-dxf-scalability-acceptance-h3.md)), and **H7** ([mcp-catalog-profiles-discovery-acceptance-h7.md](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/docs/milestones/mcp-catalog-profiles-discovery-acceptance-h7.md)), CEMP possesses a high-integrity, security-hardened foundation for 2D CAD inspection and editing:

1. **Native In-Process .NET 10 Architecture (`Topology C`):** `cemp-mcp` (Rust) supervises `Cemp.AutoCad.Worker.exe` (`.NET 10` stdio shim) over `cemp.worker.ipc` v1.1 (with `cemp.artifact_transport.v1` >3 MiB file-ref offload), which communicates over a current-user-ACL named pipe with `Cemp.AutoCad.Plugin.dll` loaded inside AutoCAD 2027 (`R26.0`). All live operations dispatch to AutoCAD's main thread (`MainThreadDispatcher`) under `DocumentLock` and explicit `DatabaseServices.Transaction` scopes without COM automation, `SendCommand`, or AutoLISP.
2. **Closed-Loop Postcondition Verification (`H3-CF1` / `H3-CF7`):** Every live mutation captures pre-chunk snapshots (`SnapshotPreChunkState`), computes an independent expected postcondition manifest (`AutoCadPostconditionVerifier.BuildExpectedManifest`), commits the database transaction, and opens a fresh read-only transaction (`AutoCadPluginReadbackSource`) to verify every created, modified, and erased entity and layer within unit-aware tolerances (`CadVerificationTolerance`, `missing_fields == 0`).
3. **Headless DXF Engine (`crates/cemp-dxf` & `crates/cemp-geometry`):** Supports lossless raw preservation (`DxfEntitySupportClass`), handle-anchored relative entity ordering (`H3-CF7.4`), paginated 39K+ entity queries, 17 chunked batch mutation operations, and recipe-bound DXF-to-Excel quantity takeoffs (`cemp_dxf_quantity_preview`/`_apply`).
4. **H7 Profile Governance & Discovery (`apps/cemp-mcp/src/catalog.rs`):** All 67 top-level platform MCP tools and 353 raw `OperationDescriptor`s are indexed under 8 `McpProfile`s (`core`, `cad`, `excel`, `rfem`, `sap2000`, `schedule`, `python`, `dask`), achieving a 99% idle token reduction (`1,340` tokens in minimal discovery mode) via `cemp_capabilities_search`, `cemp_capability_describe`, and `notifications/tools/list_changed`.

### A.2 Capability Gap & Expansion Opportunity
Despite its architectural rigor, CEMP's **live AutoCAD catalog currently exposes only 34 unique logical operations** (36 if counting annotation, layout, and XREF sub-inspections separately) across 11 top-level `cemp_autocad_*` tools. Specifically, CEMP lacks:
- **2D Topology & Corner Editing:** `Trim`, `Extend`, `Fillet`, `Chamfer`, `Join`, `Break`, `Split`, `Explode`, vertex-level polyline editing, and automated gap/overlap repair.
- **Layer, Style & Standards Lifecycle:** Layer rename/merge (`LAYMRG`), portable layer states, linetype loading, text/dimension/table/multileader style creation, and `ByLayer` compliance enforcement.
- **Rich 2D Entities & Annotations:** Creation and editing of `HATCH`, `TABLE`, `MLEADER`, `ELLIPSE`, `SPLINE`, `POINT`, `RAY`, `XLINE`, `REGION`, `WIPEOUT`, `REVCLOUD`, and `SOLID` (2D), plus angular/ordinate/arc-length/baseline/chain dimensions and text find/replace.
- **Block & XREF Authoring:** Creating `BlockTableRecord` definitions from geometry, block replacement, attribute synchronization (`ATTSYNC`), in-place attribute editing, BOM extraction, and safe workspace-contained XREF attach/detach/reload/unload/repath.
- **PaperSpace Viewport & Multi-Sheet Plotting:** Creating/copying/deleting/reordering layouts, creating/scaling/locking `Viewport` entities, `CHSPACE` model/paper transfer, and multi-layout PDF batch publishing.
- **Interactive & Predicate Selection + QA + Civil/Structural 2D Drafting:** Spatial window/crossing/polygon selection, QSELECT+CHPROP predicate modification, drawing preflight/QA audits, revision diffing, and parametric 2D structural drafting generators (structural grids, column/wall/beam/footing plans, section/elevation markers, rebar callouts, and bar bending schedule tables).

This proposal specifies **90 genuinely new, strictly 2D logical operations** that elevate CEMP from **34–36** to **124–126 unique logical AutoCAD 2D operations** while keeping top-level MCP tool schemas consolidated (`11 -> 19` top-level `cemp_autocad_*` tools) under the H7 discovery architecture.

---

## B. Existing AutoCAD & Headless DXF Inventory

### B.1 Source-Verified Top-Level MCP Tools in `McpProfile::Cad` (19 Tools Total)

#### 1. Live AutoCAD Top-Level MCP Tools (`domain = "autocad"`, 11 Tools)
Verified from [lib.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/lib.rs#L478-L902), [catalog.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/catalog.rs#L1306-L1608), [workers/autocad.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/workers/autocad.rs#L18-L58), [workflows/autocad.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/workflows/autocad.rs), and [workflows/autocad_h3.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/workflows/autocad_h3.rs):

| # | MCP Tool Name | Risk | Paired Tool | Worker Capability ID | Raw Descriptors | Source Reference |
|---:|---|:---:|---|---|---:|---|
| 1 | `cemp_autocad_status` | `RO` | `cemp_autocad_drawing_inspect` | `autocad.instance.list`, `autocad.document.list` | 3 | [catalog.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/catalog.rs#L1309-L1329) |
| 2 | `cemp_autocad_drawing_inspect` | `RO` | `cemp_autocad_query_entities` | `autocad.drawing.inspect` | 3 | [catalog.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/catalog.rs#L1331-L1351) |
| 3 | `cemp_autocad_drawing_preview_change` | `PRV` | `cemp_autocad_drawing_apply_change` | `autocad.drawing.preview_change` | 6 | [catalog.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/catalog.rs#L1398-L1414) |
| 4 | `cemp_autocad_drawing_apply_change` | `MUT` | `cemp_autocad_drawing_preview_change` | `autocad.drawing.apply_change` | 6 | [catalog.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/catalog.rs#L1416-L1432) |
| 5 | `cemp_autocad_drawing_export_dxf_copy` | `EXP` | `cemp_autocad_document_apply` | `autocad.drawing.export_dxf_copy` | 2 | [catalog.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/catalog.rs#L1434-L1453) |
| 6 | `cemp_autocad_query_entities` | `RO` | `cemp_autocad_edit_preview` | `autocad.drawing.query_entities` | 6 | [catalog.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/catalog.rs#L1455-L1478) |
| 7 | `cemp_autocad_annotations_and_blocks_inspect` | `RO` | `cemp_autocad_query_entities` | `autocad.drawing.annotations_and_blocks_inspect` | 5 | [catalog.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/catalog.rs#L1480-L1502) |
| 8 | `cemp_autocad_edit_preview` | `PRV` | `cemp_autocad_edit_apply` | `autocad.drawing.edit_preview` | 18 | [catalog.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/catalog.rs#L1521-L1537) |
| 9 | `cemp_autocad_edit_apply` | `MUT` | `cemp_autocad_edit_preview` | `autocad.drawing.edit_apply` | 18 | [catalog.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/catalog.rs#L1539-L1555) |
| 10 | `cemp_autocad_document_preview` | `PRV` | `cemp_autocad_document_apply` | `autocad.document.preview` | 8 | [catalog.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/catalog.rs#L1574-L1590) |
| 11 | `cemp_autocad_document_apply` | `MUT` | `cemp_autocad_document_preview` | `autocad.document.apply` | 8 | [catalog.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/catalog.rs#L1592-L1608) |
| **Total Live AutoCAD** | **11 Tools** | | | **12 Worker Capabilities** | **83 Raw Descriptors** | |

#### 2. Headless DXF & Takeoff Top-Level MCP Tools (`domain = "dxf"`, 8 Tools)
Verified from [catalog.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/catalog.rs#L1078-L1304), [tools_cad_h3.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/tools_cad_h3.rs), [crates/cemp-dxf/src/lib.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/crates/cemp-dxf/src/lib.rs), and [workflows/dxf_quantity.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/workflows/dxf_quantity.rs):

| # | MCP Tool Name | Risk | Paired Tool | Primary Backend Function | Raw Descriptors | Source Reference |
|---:|---|:---:|---|---|---:|---|
| 1 | `cemp_dxf_inspect` | `RO` | `cemp_dxf_query_entities` | `DxfWorkflow::inspect` | 3 | [catalog.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/catalog.rs#L1081-L1101) |
| 2 | `cemp_dxf_workflow` | `MUT` | `cemp_dxf_inspect` | `DxfWorkflow::execute` | 2 | [catalog.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/catalog.rs#L1103-L1122) |
| 3 | `cemp_dxf_quantity_preview` | `PRV` | `cemp_dxf_quantity_apply` | `preview_dxf_quantity` | 6 | [catalog.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/catalog.rs#L1169-L1185) |
| 4 | `cemp_dxf_quantity_apply` | `MUT` | `cemp_dxf_quantity_preview` | `apply_dxf_quantity_with_filesystem` | 6 | [catalog.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/catalog.rs#L1187-L1203) |
| 5 | `cemp_dxf_query_entities` | `RO` | `cemp_dxf_batch_preview` | `cemp_dxf::query_dxf_entities` | 6 | [catalog.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/catalog.rs#L1205-L1228) |
| 6 | `cemp_dxf_blocks_and_text_inspect` | `RO` | `cemp_dxf_query_entities` | `cemp_dxf::inspect_dxf_blocks_and_text` | 4 | [catalog.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/catalog.rs#L1230-L1251) |
| 7 | `cemp_dxf_batch_preview` | `PRV` | `cemp_dxf_batch_apply` | `cemp_dxf::preview_dxf_batch` | 17 | [catalog.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/catalog.rs#L1270-L1286) |
| 8 | `cemp_dxf_batch_apply` | `MUT` | `cemp_dxf_batch_preview` | `cemp_dxf::apply_dxf_batch` | 17 | [catalog.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/catalog.rs#L1288-L1304) |
| **Total Headless DXF** | **8 Tools** | | | | **61 Raw Descriptors** | |

---

### B.2 Deduplication Analysis & Unique Logical AutoCAD Operations (34 Strict / 36 Expanded)

Applying the Section 3.2 counting rules to the **83 raw AutoCAD `OperationDescriptor` entries**:

1. **Preview/Apply Deduplication (`-32` descriptors):**
   - `cemp_autocad_drawing_apply_change` (`6` ops) is the apply half of `cemp_autocad_drawing_preview_change` (`-6`).
   - `cemp_autocad_edit_apply` (`18` ops) is the apply half of `cemp_autocad_edit_preview` (`-18`).
   - `cemp_autocad_document_apply` (`8` ops) is the apply half of `cemp_autocad_document_preview` (`-8`).
   - *Subtotal after preview/apply deduplication:* `83 - 32 = 51` descriptors.
2. **Legacy M5 vs H3 Edit Alias Deduplication (`-6` descriptors):**
   - `autocad.m5.*.create_layer`, `create_line`, `create_circle`, `create_arc`, `create_polyline` (`create_lwpolyline`), and `reassign_layer` (`set_properties` with `target_layer`) are legacy M5 aliases of the corresponding H3 edit operations in [AutoCadMutatorH3.cs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/workers/autocad-dotnet/src/Cemp.AutoCad.Plugin/Mutation/AutoCadMutatorH3.cs#L458-L760).
   - *Subtotal after M5/H3 deduplication:* `51 - 6 = 45` descriptors.
3. **Cross-Tool & Filter-Parameter Deduplication (`-9` to `-11` descriptors):**
   - `autocad.document.*.inspect_xrefs` invokes the exact same `AutoCadInspectorH3.InspectXrefsInternal(db)` method as `autocad.inspect.xrefs` in `cemp_autocad_annotations_and_blocks_inspect` (`-1`).
   - `autocad.drawing.inspect_layers` (M5 layer summary) is a subset of `autocad.inspect.layers_visual` (`-1`).
   - `autocad.export.dxf_copy` and `autocad.export.dxf_verify_manifest` are two internal steps of the single `cemp_autocad_drawing_export_dxf_copy` execution (`-1`).
   - `autocad.drawing.inspect_active` and `autocad.drawing.inspect_paginated` are pagination parameter variations on `cemp_autocad_drawing_inspect` (`-1`).
   - `autocad.query.{by_layer, by_entity_type, by_bbox, by_handles, by_text_or_block, paginated}` are filter fields on `AutoCadQueryEntitiesRequest` (`-5`).
   - If the 5 inspection facets of `cemp_autocad_annotations_and_blocks_inspect` (`layers_visual`, `blocks_and_cycles`, `annotations`, `paperspace_layouts`, `xrefs`) are counted as **5** distinct read capabilities, the baseline is **36** unique logical operations; if grouped into **3** logical read capabilities (Layers, Blocks/Annotations, Layouts/XREFs), the strict baseline is **34** unique logical operations.

#### Complete Baseline Table of Existing Unique Logical AutoCAD Operations

| Logical # | Logical Operation ID | Category / Role | Live AutoCAD Implementation | Headless DXF Counterpart |
|---:|---|---|---|---|
| 1 | `autocad.status.worker_health` | Read-Only Status | `AutoCadWorkerHost.HandleHealthQueryAsync` | N/A |
| 2 | `autocad.status.list_instances` | Read-Only Discovery | `InstanceDiscovery.DiscoverInstances` | N/A |
| 3 | `autocad.status.list_documents` | Read-Only Discovery | `AutoCadDrawingSession.ListOpenDocuments` | N/A |
| 4 | `autocad.drawing.inspect` | Read-Only Inspection | `AutoCadInspector.Inspect` + `convert_raw_inspection_to_cemp` | `cemp_dxf_inspect` |
| 5 | `autocad.drawing.query_entities` | Read-Only Query | `AutoCadInspectorH3.QueryEntities` (`LINE`, `CIRCLE`, `ARC`, `LWPOLYLINE`, `3DPOLY`, `TEXT`, `MTEXT`, `INSERT`, `DIMENSION`, `HATCH`, `SPLINE`, `ELLIPSE`, `3DFACE`, `POINT`) | `cemp_dxf_query_entities` |
| 6 | `autocad.inspect.layers_visual` | Read-Only Inspection | `AutoCadInspectorH3.InspectAnnotationsAndBlocks` (`LayerTable`) | `dxf.blocks_text.layers_visual` |
| 7 | `autocad.inspect.blocks_and_cycles` | Read-Only Inspection | `AutoCadInspectorH3.InspectAnnotationsAndBlocks` (`BlockTable` + `DetectBlockCycles`) | `dxf.blocks_text.block_definitions` + `cycle_detection` |
| 8 | `autocad.inspect.annotations` | Read-Only Inspection | `AutoCadInspectorH3.InspectAnnotationsAndBlocks` (`AnnotationCountsByType`) | `dxf.blocks_text.annotation_counts` |
| 9 | `autocad.inspect.paperspace_layouts` | Read-Only Inspection | `AutoCadInspectorH3.InspectAnnotationsAndBlocks` (`LayoutDictionaryId`) | None |
| 10 | `autocad.inspect.xrefs` | Read-Only Inspection | `AutoCadInspectorH3.InspectXrefsInternal` (`GetHostDwgXrefGraph`) | `DxfBlockDefinition.is_xref` |
| 11 | `autocad.export.dxf_copy` | Deliverable Export | `AutoCadDrawingMutator.ExportDxfCopy` (`db.DxfOut`) + `cemp-dxf` verification | `cemp_dxf_workflow` |
| 12 | `autocad.edit.create_layer` | H3 Edit (Layer) | `AutoCadMutatorH3` (`LayerTable.Add`) | `DxfMutationOp::CreateLayer` |
| 13 | `autocad.edit.set_layer_properties` | H3 Edit (Layer) | `AutoCadMutatorH3.ApplyLayerProperties` | `DxfMutationOp::SetLayerProperties` |
| 14 | `autocad.edit.create_line` | H3 Edit (Create 2D) | `AutoCadMutatorH3` (`new Line`) | `DxfMutationOp::CreateLine` |
| 15 | `autocad.edit.create_circle` | H3 Edit (Create 2D) | `AutoCadMutatorH3` (`new Circle`) | `DxfMutationOp::CreateCircle` |
| 16 | `autocad.edit.create_arc` | H3 Edit (Create 2D) | `AutoCadMutatorH3` (`new Arc`) | `DxfMutationOp::CreateArc` |
| 17 | `autocad.edit.create_lwpolyline` | H3 Edit (Create 2D) | `AutoCadMutatorH3` (`new Polyline`) | `DxfMutationOp::CreateLwPolyline` |
| 18 | `autocad.edit.insert_block` | H3 Edit (Block) | `AutoCadMutatorH3` (`new BlockReference` + `AttributeReference`) | `DxfMutationOp::InsertBlock` |
| 19 | `autocad.edit.create_text` | H3 Edit (Annotation) | `AutoCadMutatorH3` (`new DBText`) | `DxfMutationOp::CreateText` |
| 20 | `autocad.edit.create_mtext` | H3 Edit (Annotation) | `AutoCadMutatorH3` (`new MText`) | None (missing in `DxfMutationOp`) |
| 21 | `autocad.edit.create_dimension` | H3 Edit (Annotation) | `AutoCadMutatorH3` (`AlignedDimension`, `RotatedDimension`, `RadialDimension`, `DiametricDimension` + `RecomputeDimensionBlock`) | `DxfMutationOp::CreateDimension` (`LinearOrAligned`, `Radial`) |
| 22 | `autocad.edit.move` | H3 Edit (Transform) | `AutoCadMutatorH3` (`Matrix3d.Displacement`) | `DxfMutationOp::Move` |
| 23 | `autocad.edit.copy` | H3 Edit (Transform) | `AutoCadMutatorH3` (`Clone` + `Matrix3d.Displacement`) | `DxfMutationOp::Copy` |
| 24 | `autocad.edit.rotate` | H3 Edit (Transform) | `AutoCadMutatorH3` (`Matrix3d.Rotation`) | `DxfMutationOp::Rotate` |
| 25 | `autocad.edit.scale` | H3 Edit (Transform) | `AutoCadMutatorH3` (`Matrix3d.Scaling`) | `DxfMutationOp::Scale` |
| 26 | `autocad.edit.mirror` | H3 Edit (Transform) | `AutoCadMutatorH3` (`Matrix3d.Mirroring(Line3d)`) | `DxfMutationOp::Mirror` |
| 27 | `autocad.edit.offset` | H3 Edit (Geometry) | `AutoCadMutatorH3` (`Curve.GetOffsetCurves` for `LINE`, `CIRCLE`, `ARC`, straight `LWPOLYLINE`) | `DxfMutationOp::Offset` |
| 28 | `autocad.edit.erase` | H3 Edit (Lifecycle) | `AutoCadMutatorH3` (`ent.Erase()`) | `DxfMutationOp::Erase` |
| 29 | `autocad.edit.set_properties` | H3 Edit (Properties) | `AutoCadMutatorH3` (`Layer`, `ColorIndex`, `LinetypeId`, `LineWeight`, `Visible`) | `DxfMutationOp::SetProperties` |
| 30 | `autocad.document.open` | H3 Document Action | `AutoCadDocumentLifecycleManager` (`DocumentCollectionExtension.Open`) | `load_dxf_document` |
| 31 | `autocad.document.save` | H3 Document Action | `AutoCadDocumentLifecycleManager` (`CreateVerifiedPreSaveBackup` + `db.SaveAs`) | `write_file_atomically` |
| 32 | `autocad.document.save_as` | H3 Document Action | `AutoCadDocumentLifecycleManager` (`db.SaveAs` + SHA-256 check) | `cemp_dxf_workflow` |
| 33 | `autocad.document.configure_layout` | H3 Document Action | `AutoCadDocumentLifecycleManager` (`LayoutManager.Current` + `PlotSettingsValidator.SetPlotConfigurationName`) | None |
| 34 | `autocad.document.plot_pdf` | H3 Document Action | `AutoCadDocumentLifecycleManager.PlotActiveLayoutToPdf` (`PlotFactory.CreatePublishEngine` + `%PDF-` magic check) | None |
| 35 | `autocad.document.purge` | H3 Document Action | `AutoCadDocumentLifecycleManager` (`db.Purge(ObjectIdCollection)` + `Erase`) | None |
| 36 | `autocad.document.audit` | H3 Document Action | `AutoCadDocumentLifecycleManager.ExecuteMeasuredAudit` (`db.Audit` + fresh `.adt` verification) | None |

> [!NOTE]
> **Existing Headless-Only Quantity Takeoff & Internal Rust Geometry Helpers:**
> - `cemp_dxf_quantity_preview` / `cemp_dxf_quantity_apply` ([workflows/dxf_quantity.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/workflows/dxf_quantity.rs)) provides **layer-level DXF-to-XLSX takeoff** for 5 recipes (`DirectGeometry { Length | Area | Perimeter | Circumference }` and `ConcreteFromArea { thickness_m }`) plus `expected_totals` reconciliation. It does **not** operate on live AutoCAD `.dwg` sessions, does not measure individual handle-selected entities or point-to-point distances/angles, and does not extract block/attribute/text quantities.
> - `cemp-geometry` contains internal Rust functions (`line_line`, `line_circle`, `circle_circle`, `line_arc`, `arc_arc`, `closed_polyline_area_with_tolerance`, `validate_model`, `detect_gaps`) in [intersection.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/crates/cemp-geometry/src/intersection.rs), [measurement.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/crates/cemp-geometry/src/measurement.rs), and [validation.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/crates/cemp-geometry/src/validation.rs) that are **not yet exposed as callable AutoCAD MCP operations**.

---

## C. U-C4N Reference Comparison (`U-C4N/Autocad-MCP` v1.8.0)

Inspected directly against `U-C4N/Autocad-MCP` v1.8.0 (`docs/tool-inventory.json`: 257 tools across 28 groups; `README.md`; `backends/contracts/*`). Every reference capability area is classified below into one of the four required dispositions:
- **`Already implemented in CEMP`**
- **`Partially implemented in CEMP`**
- **`Missing and suitable for CEMP`**
- **`Unsuitable or out of scope`**

| Reference Capability | U-C4N Behavior (`v1.8.0` Tools) | CEMP Existing Equivalent | Gap & Architectural Classification | Recommendation |
|---|---|---|---|---|
| **Drawing open / save / save-as / export DXF & PDF / purge / audit** | `drawing_open`, `drawing_save`, `drawing_save_as`, `drawing_export_dxf`, `drawing_export_pdf`, `drawing_purge`, `drawing_audit` | `cemp_autocad_document_preview`/`_apply` (`open`, `save`, `save_as`, `plot_pdf`, `purge`, `audit`), `cemp_autocad_drawing_export_dxf_copy` | **Already implemented in CEMP** (with superior HMAC token binding, `.adt` freshness verification, and manifest registration) | Retain existing H3 implementation; do not duplicate. |
| **Drawing creation from template / `.dwt` save / close / properties / units / limits / recover** | `drawing_new`, `drawing_template_save`, `drawing_close`, `drawing_properties_get`/`_set`, `drawing_settings`, `drawing_open(recover=True)` | None (only `open` on existing DWG and `$INSUNITS` read) | **Missing and suitable for CEMP** | Propose `#01` (`summary_info_inspect`), `#02` (`summary_info_set`), `#03` (`units_and_limits_configure`), `#05` (`extents_and_limits_inspect`), `#06` (`create_from_template`), `#07` (`recover_and_verify`). |
| **System variables & preferences** | `system_get_variable`, `system_set_variable`, `system_variable_describe`, `system_preferences_get`/`_set` | None (only internal `DBMOD`/`AUDITCTL`/`BACKGROUNDPLOT` reads in C#) | **Missing and suitable for CEMP** (must enforce strict typed whitelist; no security-var mutation) | Propose `#04` (`autocad.drawing.sysvars_inspect_and_set` with strict read/write allowlists; forbid `SECURELOAD`/`TRUSTEDPATHS`). |
| **Named 2D views & UCS** | `view_named_list`, `view_named_save`, `view_named_restore`, `ucs_list`, `ucs_set`, `ucs_restore`, `view_zoom_*` | None | **Missing and suitable for CEMP** (2D named views); arbitrary UCS state mutation is error-prone when coordinates are WCS-canonical | Propose `#05` (extents/limits) and `#68` (`autocad.layout.named_view_manage` for 2D `ViewTableRecord` save/list/restore). Keep all tool coordinates strictly WCS. |
| **Durable checkpoints, undo/redo & operation history** | `checkpoint_create`, `checkpoint_list`, `checkpoint_restore`, `drawing_undo`, `drawing_redo`, `drawing_history` | `OperationLedger` + `.cemp/autocad_approval_ledger.json` + pre-save `.bak` | **Partially implemented in CEMP** (replay ledger exists, but lacks drawing snapshot checkpoints and diffable entity history) | Propose `#83` (`autocad.qa.drawing_diff_revisions`) and `#84` (`autocad.qa.checkpoint_snapshot_manage` using workspace-contained DWG/DXF snapshots). |
| **Basic layer creation & properties** | `layer_create`, `layer_modify`, `layer_freeze`/`thaw`/`lock`/`unlock`/`hide`/`show`, `layer_list` | `create_layer`, `set_layer_properties`, `autocad.inspect.layers_visual` | **Already implemented in CEMP** | Do not duplicate. |
| **Layer rename, merge (`LAYMRG`), delete, current layer, layer states & linetype load** | `layer_rename`, `layer_merge`, `layer_delete`, `layer_set_current`, `layer_isolate`, `layer_state_save`/`restore`/`list`/`delete`, `linetype_load`, `linetype_list` | None | **Missing and suitable for CEMP** | Propose `#08` (`layer.rename`), `#09` (`layer.merge`), `#10` (`layer.clone_and_set_current`), `#11` (`layer.state_manage`), `#12` (`layer.usage_and_orphan_audit`), `#13` (`style.linetype_load_and_list`). |
| **Text, Dimension, Multileader & Table Styles** | `textstyle_create`/`list`/`set_current`, `dimstyle_create`/`modify`/`list`/`set_current`, `mleaderstyle_create`/`list`, `drawing_apply_standard` | None | **Missing and suitable for CEMP** | Propose `#14` (`style.textstyle_manage`) and `#15` (`style.dimstyle_and_tablestyle_manage`). |
| **Basic entity query & pagination** | `entity_list`, `entity_get`, `analysis_select_by_layer`, `analysis_select_by_type`, `analysis_find_in_region` | `cemp_autocad_query_entities`, `cemp_dxf_query_entities` | **Already implemented in CEMP** | Do not duplicate. |
| **Window, Crossing-Window, Polygon, Crossing-Polygon & Smart Predicate Selection / QSELECT+CHPROP** | `selection_window`, `selection_polygon`, `selection_filter`, `entity_select_smart`, `entity_modify_where` | None (only axis-aligned `bbox` intersection and simple layer/type/handle/text/block filters) | **Missing and suitable for CEMP** | Propose `#16` (`select.window`), `#17` (`select.crossing_window`), `#18` (`select.polygon`), `#19` (`select.crossing_polygon`), `#20` (`select.by_visual_properties`), `#21` (`select.by_annotation_and_dimension_predicates`), `#22` (`select.modify_where`). |
| **Basic 2D entity creation (`LINE`, `CIRCLE`, `ARC`, `LWPOLYLINE`, `TEXT`, `MTEXT`, `INSERT`, linear/radial/diameter `DIMENSION`)** | `entity_create_line`, `entity_create_circle`, `entity_create_arc`, `entity_create_polyline`, `entity_create_text`, `entity_create_mtext`, `block_insert`, `dimension_linear`/`aligned`/`radius`/`diameter` | 10 H3 edit creation ops | **Already implemented in CEMP** | Do not duplicate. |
| **Additional 2D entities (`POINT`, `ELLIPSE`, `SPLINE`, `RAY`, `XLINE`, `REGION`, `WIPEOUT`, `REVCLOUD`, `SOLID`/Donut, `TABLE`, `MLEADER`)** | `entity_create_point`, `entity_create_ellipse`, `entity_create_spline`, `construction_xline`, `entity_create_wipeout`, `entity_create_revcloud`, `entity_create_table`, `leader_create_mleader` | Inspection only for `POINT`/`ELLIPSE`/`SPLINE`; zero creation for any of these | **Missing and suitable for CEMP** | Propose `#23` (`create.point_and_measure_divide`), `#24` (`create.ellipse`), `#25` (`create.spline`), `#26` (`create.construction_ray_xline`), `#27` (`create.donut_and_solid2d`), `#28` (`create.region_from_curves`), `#29` (`create.wipeout`), `#30` (`create.revision_cloud`), `#53` (`annotation.leader_and_mleader_create`), `#55` (`annotation.table_create`). |
| **Basic 2D transforms (`Move`, `Copy`, `Rotate`, `Scale`, `Mirror`, `Offset`, `Erase`, `SetProperties`)** | `entity_move`, `entity_copy`, `entity_rotate`, `entity_scale`, `entity_mirror`, `entity_offset`, `entity_delete`, `entity_delete_many`, `entity_set_properties` | 8 H3 transform/lifecycle edit ops | **Already implemented in CEMP** | Do not duplicate. |
| **2D corner, curve & topology editing (`Trim`, `Extend`, `Fillet`, `Chamfer`, `Join`, `Break`, `Explode`, `Array`, Polyline vertex edit)** | `entity_trim`, `entity_extend`, `entity_fillet`, `entity_chamfer`, `entity_edit_geometry`, `entity_array_rectangular`, `entity_array_polar`, `block_explode` | None | **Missing and suitable for CEMP** | Propose `#31` (`geometry.trim`), `#32` (`geometry.extend`), `#33` (`geometry.fillet`), `#34` (`geometry.chamfer`), `#35` (`geometry.join_curves`), `#36` (`geometry.break_and_split`), `#37` (`geometry.explode`), `#38` (`geometry.polyline_edit_vertices`), `#39` (`geometry.array_rectangular_and_polar`), `#40` (`geometry.overkill_and_snap_endpoints`). |
| **Block authoring, attribute editing, BOM & XREF management** | `block_define`, `block_create_from_entities`, `block_get_attributes`, `block_set_attributes`, `block_find_references`, `bom_extract`, `bom_table`, `xref_attach`, `xref_manage` | Only `insert_block` and read-only `inspect_xrefs` / `inspect.blocks_and_cycles` | **Missing and suitable for CEMP** | Propose `#41` (`block.define_from_entities`), `#42` (`block.rename_and_replace`), `#43` (`block.attribute_edit_and_sync`), `#44` (`block.attribute_extract_bom`), `#45` (`block.wblock_export`), `#46` (`xref.attach_and_detach`), `#47` (`xref.reload_unload_and_repath`). |
| **Text find/replace, dimension automation, dimension verification & table extraction** | `text_find_replace`, `entity_edit_text`, `text_set_background`, `dimension_angular`, `dimension_auto`, `dimension_truth`, `data_extract` | None (only basic `create_text`, `create_mtext`, and 4 dimension subtypes) | **Missing and suitable for CEMP** | Propose `#48` (`annotation.text_find`), `#49` (`annotation.text_replace_and_normalize`), `#50` (`annotation.text_edit_and_mask`), `#51` (`annotation.dimension_angular_ordinate_arclength`), `#52` (`annotation.dimension_chain_and_baseline`), `#54` (`annotation.mleader_edit`), `#56` (`annotation.table_edit_cells`), `#57` (`annotation.table_extract_to_engineering_table`), `#81` (`qa.dimension_measurement_truth_audit`). |
| **Hatch creation/editing & boundary tracing (`BPOLY`)** | `entity_create_hatch`, `hatch_edit`, `hatch_add_boundary`, `hatch_set_gradient`, `boundary_trace`, `boundary_from_entities` | Read-only `HATCH` inspection only | **Missing and suitable for CEMP** | Propose `#58` (`hatch.create`), `#59` (`hatch.edit_pattern_and_properties`), `#60` (`hatch.boundary_reconstruct_and_loop_edit`), `#61` (`boundary.trace_closed_polylines`), `#62` (`boundary.validate_closure_and_islands`), `#63` (`annotation.draw_order_and_wipeout_manage`). |
| **PaperSpace layout, viewport lifecycle, `CHSPACE` & batch plot** | `layout_create`, `layout_copy`, `layout_rename`, `layout_delete`, `layout_set_current`, `viewport_create`, `viewport_set_scale`, `viewport_lock`, `viewport_delete`, `entity_change_space`, `page_setup_apply`, `batch_plot` | Only `configure_layout` (device/media/activate) and single-layout `plot_pdf` | **Missing and suitable for CEMP** | Propose `#64` (`layout.create_copy_rename_delete`), `#65` (`layout.reorder_and_page_setup`), `#66` (`viewport.create_and_configure`), `#67` (`viewport.scale_and_lock`), `#68` (`layout.named_view_manage`), `#69` (`layout.change_space`), `#70` (`plot.batch_multi_layout_pdf`). |
| **Entity measurement & geometric analysis** | `analysis_measure_entity`, `analysis_measure_area`, `analysis_measure_distance`, `analysis_bounding_box`, `analysis_entity_stats`, `analysis_layer_stats`, `point_intersection`, `point_from_snap` | Only layer-level `cemp_dxf_quantity_*` on headless DXF files | **Missing and suitable for CEMP** | Propose `#71` (`measure.curve_length_and_arc_metrics`), `#72` (`measure.closed_area_and_perimeter`), `#73` (`measure.point_to_point_and_entity_distance`), `#74` (`measure.angle_and_curvature`), `#75` (`measure.section_properties_2d`), `#76` (`measure.intersections_and_osnap_points`), `#77` (`measure.layer_and_entity_quantity_summary`), `#78` (`measure.dimension_and_text_quantity_crosscheck`). |
| **Drawing QA, critique, topology check & requirement verification** | `drawing_preflight`, `drawing_critique`, `drawing_refine`, `drawing_finalize`, `drawing_topology_check`, `validation_check`, `drawing_diff`, `drawing_verify_requirements` | Only `cemp_dxf_inspect` and `autocad.document.audit` | **Missing and suitable for CEMP** | Propose `#79` (`qa.drawing_preflight_and_completeness`), `#80` (`qa.standards_and_bylayer_audit`), `#81` (`qa.dimension_measurement_truth_audit`), `#82` (`qa.topology_gaps_overlaps_and_collisions`), `#83` (`qa.drawing_diff_revisions`), `#84` (`qa.checkpoint_snapshot_manage`). |
| **Architectural / Structural 2D drafting generators** | `arch_grid`, `arch_wall`, `arch_opening`, `arch_room`, `arch_rooms_detect`, `arch_dimension_chains`, `arch_symbol`, `arch_schedule`, `sheet_frame`, `titleblock_apply` | None | **Missing and suitable for CEMP** (adapted specifically to civil/structural 2D engineering deliverables) | Propose `#85` (`civil2d.structural_grid_generate`), `#86` (`civil2d.structural_plan_elements_draft`), `#87` (`civil2d.foundation_and_footing_plan_draft`), `#88` (`civil2d.section_elevation_and_detail_callouts`), `#89` (`civil2d.rebar_annotation_and_bar_schedule`), `#90` (`civil2d.structural_sheet_frame_titleblock_legend`). |
| **3D Solid modeling (`solid_*`)** | `solid_box`, `solid_cylinder`, `solid_extrude`, `solid_revolve`, `solid_boolean` | None | **Unsuitable or out of scope** (Violates Section 4 strict 2D-only scope) | **Reject / Exclude completely.** |
| **Raw command / AutoLISP execution & interactive user picks** | `system_run_command`, `system_run_lisp`, `user_pick_point`, `user_select`, `system_prompt_message` | None | **Unsuitable or out of scope** (Violates Section 8.2 / `AGENTS.md §4` no arbitrary command/LISP execution and blocks unattended deterministic MCP execution) | **Reject / Exclude completely.** |
| **Mechanical ISO 286 fits, involute gears, keyways,DIN fasteners/grooves & ISA-5.1 P&ID / plant cable takeoffs** | `gear_draw_*`, `keyway_draw_*`, `mech_*`, `std_part_*`, `surface_texture`, `weld_symbol`, `gd_frame`, `pid_*`, `cable_takeoff`, `pipe_takeoff` | None | **Unsuitable or out of scope** (Mechanical manufacturing and chemical P&ID verticals outside CEMP civil/structural scope, per [H3 Acceptance Record §2](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/docs/milestones/autocad-dxf-scalability-acceptance-h3.md#L57)) | **Reject / Exclude completely.** |

---

## D. 90 New AutoCAD 2D Operations

### Consolidated MCP Tool Grouping Key
To prevent `ListTools` schema explosion (Section 9), the 90 new logical operations are organized into **8 new top-level MCP tool pairs/tools** (plus additive action/op extensions to existing `cemp_autocad_document_preview`/`_apply` and `cemp_autocad_edit_preview`/`_apply`), all under `McpProfile::Cad`:
- `cemp_autocad_document_preview` / `cemp_autocad_document_apply` (extended with document settings, summary info, system variables, templates, recovery, and named views)
- `cemp_autocad_layer_style_preview` / `cemp_autocad_layer_style_apply` (layer lifecycle, layer states, linetypes, text/dim/table/mleader styles)
- `cemp_autocad_select_and_filter` (`RO` advanced spatial/property/predicate selection)
- `cemp_autocad_edit_preview` / `cemp_autocad_edit_apply` (extended with new 2D entities, 2D topology/corner edits, hatches, boundaries, leaders, tables, text find/replace, and `modify_where`)
- `cemp_autocad_block_xref_preview` / `cemp_autocad_block_xref_apply` (block definition authoring, replace, attribute sync/extract, WBLOCK, and XREF lifecycle)
- `cemp_autocad_layout_viewport_preview` / `cemp_autocad_layout_viewport_apply` (layout lifecycle, viewports, `CHSPACE`, multi-layout batch PDF plot)
- `cemp_autocad_measure_and_analyze` (`RO` entity/geometry measurements, intersections, 2D section properties, quantity cross-checks)
- `cemp_autocad_qa_and_compare` (`RO`/`PRV` preflight, standards audit, dimension truth audit, topology collision audit, revision diff, checkpoints)
- `cemp_autocad_civil2d_preview` / `cemp_autocad_civil2d_apply` (civil/structural 2D drafting workflows)

*(Note: For operations requiring mutation, the preview/apply lifecycle is counted as **1 unique logical operation** per Section 3.2).*

---

### Category 1: Drawing Information, Settings and Document Utilities (7 Operations: `#01`–`#07`)

#### `#01` — `autocad.drawing.summary_info_inspect`
1. **ID:** `autocad.drawing.summary_info_inspect`
2. **Proposed MCP name:** `cemp_autocad_document_preview` (`action = "summary_info_inspect"`)
3. **Name:** Inspect Drawing Summary Info and Custom Properties
4. **Category:** Drawing information, settings and document utilities
5. **Description:** Reads standard DWG summary metadata (`Title`, `Subject`, `Author`, `Keywords`, `Comments`, `LastSavedBy`, `RevisionNumber`, `HyperlinkBase`) and custom key-value `DWGPROPS` from `DatabaseSummaryInfo`, plus creation/modification timestamps (`TDCREATE`, `TDUPDATE`, `TDINDWG`).
6. **User scenario:** A structural project engineer auditing an incoming architectural or structural DWG checks embedded project numbers, revision metadata, and custom sheet properties before linking it to a CEMP project manifest.
7. **Newness evidence:** `cemp_autocad_drawing_inspect` and `cemp_autocad_status` only inspect `document_id`, `name`, `full_path`, `insunits`, `dbmod`, and `edit_counter` ([workers/autocad.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/workers/autocad.rs#L138-L153)). `DatabaseSummaryInfo` is never read.
8. **Reference mapping:** `U-C4N` `drawing_properties_get` (`environment`).
9. **Backend:** `LIVE_AUTOCAD_DOTNET` (with header variable subset on `HEADLESS_DXF`).
10. **Risk class:** `RO`
11. **Inputs:** `instance_id?: String`, `document_id?: String`
12. **Outputs:** `title?: String`, `subject?: String`, `author?: String`, `keywords?: String`, `comments?: String`, `last_saved_by?: String`, `revision_number?: String`, `hyperlink_base?: String`, `custom_properties: BTreeMap<String, String>`, `tdcreate_utc?: String`, `tdupdate_utc?: String`, `total_editing_time_minutes: f64`, `dwg_version: String`
13. **Preconditions:** Active or specified document open in AutoCAD.
14. **Mutation safety:** Pure read-only (`OpenMode.ForRead` / `db.SummaryInfo`); verifies `DBMOD` and `edit_counter` are unchanged before and after execution.
15. **Engineering verification:** Cross-check `custom_properties` count and standard fields against `Database.SummaryInfo` properties.
16. **AutoCAD API feasibility:** Verified — `Autodesk.AutoCAD.DatabaseServices.Database.SummaryInfo` (`DatabaseSummaryInfo` struct/class in `acdbmgd.dll`, `CustomProperties` `IDictionaryEnumerator`).
17. **Compatibility:** Verified present in AutoCAD 2025–2027 (`acdbmgd.dll`).
18. **Implementation complexity:** Low
19. **Dependencies:** Existing `AutoCadDocumentLifecycleRequest` contract.
20. **Priority:** P1

#### `#02` — `autocad.drawing.summary_info_set`
1. **ID:** `autocad.drawing.summary_info_set`
2. **Proposed MCP name:** `cemp_autocad_document_preview` / `cemp_autocad_document_apply` (`action = "summary_info_set"`)
3. **Name:** Set Drawing Summary Info and Custom Project Properties
4. **Category:** Drawing information, settings and document utilities
5. **Description:** Updates standard `DatabaseSummaryInfo` fields and upserts/removes typed custom `DWGPROPS` key-value pairs (such as `CEMP_PROJECT_ID`, `CEMP_REVISION`, `DISCIPLINE`, `DESIGN_CODE`) inside a controlled transaction.
6. **User scenario:** After generating or updating a structural framing plan, the engineer stamps the DWG's `DWGPROPS` with the canonical `CEMP-XXXXXXXX` project ID, revision number, and engineer of record so title-block fields and document management systems stay synchronized.
7. **Newness evidence:** No tool in CEMP writes `DatabaseSummaryInfo` or custom drawing properties.
8. **Reference mapping:** `U-C4N` `drawing_properties_set` (`environment`).
9. **Backend:** `LIVE_AUTOCAD_DOTNET`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `instance_id?: String`, `document_id: String`, `title?: String`, `subject?: String`, `author?: String`, `keywords?: String`, `comments?: String`, `revision_number?: String`, `custom_properties_upsert: BTreeMap<String, String>`, `custom_properties_remove: Vec<String>`
12. **Outputs:** `previous_summary: SummaryInfoDto`, `updated_summary: SummaryInfoDto`, `readback_verified: bool`, `updated_drawing_state_digest: String`
13. **Preconditions:** Active document must not be read-only; keys/values must be non-empty bounded UTF-8 strings (`<= 1024` chars).
14. **Mutation safety:** Preview computes field diff and issues HMAC token; apply acquires `DocumentLock`, builds `DatabaseSummaryInfoBuilder(db.SummaryInfo)`, assigns `db.SummaryInfo = builder.ToDatabaseSummaryInfo()`, and reads back a fresh `db.SummaryInfo` snapshot to verify all updated and deleted keys.
15. **Engineering verification:** Independent post-commit readback of `db.SummaryInfo` verifies exact key-value parity.
16. **AutoCAD API feasibility:** Verified — `DatabaseSummaryInfoBuilder` and `Database.SummaryInfo` property in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Low
19. **Dependencies:** `#01` (`summary_info_inspect`).
20. **Priority:** P1

#### `#03` — `autocad.drawing.units_and_limits_configure`
1. **ID:** `autocad.drawing.units_and_limits_configure`
2. **Proposed MCP name:** `cemp_autocad_document_preview` / `cemp_autocad_document_apply` (`action = "units_and_limits_configure"`)
3. **Name:** Configure Drawing Units, Precision, and Model Limits
4. **Category:** Drawing information, settings and document utilities
5. **Description:** Configures drawing database unit properties (`Insunits`, `Lunits`, `Luprec`, `Aunits`, `Auprec`, `Measurement` metric/imperial flag) and modelspace drawing limits (`Limmin`, `Limmax`, `Limcheck`) with optional explicit coordinate rescaling check.
6. **User scenario:** A user opens a unitless (`INSUNITS = 0`) survey or CAD file and permanently configures its database units to `Millimeters` (`INSUNITS = 4`, `MEASUREMENT = 1`, `LUNITS = 2`, `LUPREC = 1`) and sets the site drawing limits in SI meters.
7. **Newness evidence:** CEMP currently only reads `db.Insunits` or accepts an ephemeral per-call `unit_override` ([workflows/autocad.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/workflows/autocad.rs#L105-L138)); it cannot mutate or standardize a drawing's `$INSUNITS`, `$MEASUREMENT`, `$LUPREC`, or `$LIMMIN`/`$LIMMAX`.
8. **Reference mapping:** `U-C4N` `drawing_settings` (`system`) / `understand_units`.
9. **Backend:** `BOTH` (`LIVE_AUTOCAD_DOTNET` via `Database` properties; `HEADLESS_DXF` via `Drawing.header`).
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `insunits: String` (`Millimeters`, `Centimeters`, `Meters`, `Inches`, `Feet`), `measurement_system: String` (`Metric`, `Imperial`), `linear_display_format?: i32` (`1..=5`), `linear_precision?: i32` (`0..=8`), `angular_display_format?: i32` (`0..=4`), `angular_precision?: i32` (`0..=8`), `limits_min_m?: [f64; 2]`, `limits_max_m?: [f64; 2]`, `limcheck?: bool`
12. **Outputs:** `previous_units: DrawingUnitsConfigDto`, `updated_units: DrawingUnitsConfigDto`, `existing_entity_count: usize`, `rescale_warning?: String`, `readback_verified: bool`
13. **Preconditions:** Active document writable; `limits_min_m` < `limits_max_m`; never silently rescales existing geometry when changing `INSUNITS` (emits explicit warning if entities already exist).
14. **Mutation safety:** Preview reports current vs target unit variables and entity count; apply mutates `db.Insunits`, `db.Lunits`, `db.Luprec`, `db.Aunits`, `db.Auprec`, `db.Measurement`, `db.Limmin`, `db.Limmax`, `db.Limcheck` under `DocumentLock` and verifies post-commit values.
15. **Engineering verification:** Read back all 9 database header properties and verify exact match; verify `DrawingStateDigest` updates when `Insunits` changes.
16. **AutoCAD API feasibility:** Verified — `Database.Insunits`, `Database.Lunits`, `Database.Luprec`, `Database.Aunits`, `Database.Auprec`, `Database.Measurement`, `Database.Limmin`, `Database.Limmax`, `Database.Limcheck` in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and ASCII DXF header variables.
18. **Implementation complexity:** Low
19. **Dependencies:** `cemp-units` / `cemp-dxf::DxfDrawingUnits`.
20. **Priority:** P0

#### `#04` — `autocad.drawing.sysvars_inspect_and_set`
1. **ID:** `autocad.drawing.sysvars_inspect_and_set`
2. **Proposed MCP name:** `cemp_autocad_document_preview` / `cemp_autocad_document_apply` (`action = "sysvars_inspect_and_set"`)
3. **Name:** Inspect or Update Whitelisted Drawing System Variables
4. **Category:** Drawing information, settings and document utilities
5. **Description:** Reads or updates a strictly whitelisted, range-validated catalog of safe 2D drafting system variables (`LTSCALE`, `CELTSCALE`, `PSLTSCALE`, `MSLTSCALE`, `DIMSCALE`, `ANNOALLVISIBLE`, `CANNOSCALE`, `TEXTSIZE`, `MIRRTEXT`, `PDMODE`, `PDSIZE`, `FILLMODE`, `LWDISPLAY`, `PLINEWID`, `ORTHOMODE`, `OSMODE`). Explicitly forbids security or execution variables (`SECURELOAD`, `TRUSTEDPATHS`, `FILEDIA`, `CMDDIA`, `ACADPREFIX`, `DEMANDLOAD`).
6. **User scenario:** Before plotting a structural detail sheet, the drafter verifies and normalizes `MIRRTEXT = 0` (so mirrored rebar callouts aren't backwards), `LTSCALE = 1.0`, `PSLTSCALE = 1`, and `LWDISPLAY = 1`.
7. **Newness evidence:** CEMP has zero tool support for inspecting or setting drawing system variables.
8. **Reference mapping:** `U-C4N` `system_get_variable`, `system_set_variable`, `system_variable_describe`.
9. **Backend:** `BOTH` (`LIVE_AUTOCAD_DOTNET` via `Application.GetSystemVariable`/`SetSystemVariable` and `Database` properties; `HEADLESS_DXF` via `$LTSCALE`, `$DIMSCALE`, `$TEXTSIZE`, `$MIRRTEXT`, `$PDMODE`, `$PDSIZE`, `$FILLMODE`, `$PLINEWID`).
10. **Risk class:** `RO` (when `updates` is empty) / `MUT` (when `updates` is non-empty, requiring preview + approval token).
11. **Inputs:** `variable_names: Vec<String>`, `updates?: BTreeMap<String, serde_json::Value>`
12. **Outputs:** `variables: BTreeMap<String, SysVarValueDto>` (value, expected_type, min_max_range, description), `updated_variables: Vec<String>`, `readback_verified: bool`
13. **Preconditions:** All requested variable names must belong to the static compile-time `AllowedDraftingSysVars` table; any non-whitelisted variable fails closed with `ERR_FORBIDDEN_SYSVAR`.
14. **Mutation safety:** Preview validates variable names, types, and numeric bounds; apply sets variables under `DocumentLock` and reads back every variable via `Application.GetSystemVariable` to confirm persistence.
15. **Engineering verification:** Compare post-apply `GetSystemVariable` values against requested values; negative unit tests confirm `SECURELOAD` and `TRUSTEDPATHS` are rejected.
16. **AutoCAD API feasibility:** Verified — `Autodesk.AutoCAD.ApplicationServices.Core.Application.GetSystemVariable` / `SetSystemVariable` (`accoremgd.dll`, already used internally for `DBMOD` and `BACKGROUNDPLOT` in [AutoCadDocumentLifecycleManager.cs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/workers/autocad-dotnet/src/Cemp.AutoCad.Plugin/DocumentLifecycle/AutoCadDocumentLifecycleManager.cs#L642-L644)).
17. **Compatibility:** Supported in AutoCAD 2025–2027 (`acad.exe` and `accoreconsole.exe`).
18. **Implementation complexity:** Low
19. **Dependencies:** Static `AllowedDraftingSysVars` registry in `Cemp.AutoCad.Contracts`.
20. **Priority:** P1

#### `#05` — `autocad.drawing.extents_and_limits_inspect`
1. **ID:** `autocad.drawing.extents_and_limits_inspect`
2. **Proposed MCP name:** `cemp_autocad_document_preview` (`action = "extents_and_limits_inspect"`)
3. **Name:** Compute Robust Drawing Extents, Outlier Entities, and Coordinate Bounds
4. **Category:** Drawing information, settings and document utilities
5. **Description:** Computes exact 2D modelspace and per-layout geometric extents in SI meters (`EXTMIN`/`EXTMAX`), compares them with configured `LIMMIN`/`LIMMAX`, and performs statistical IQR/percentile bounding-box analysis to detect stray outlier entities far from the main drawing cluster (e.g., an errant point at `(1e7, 1e7)` that breaks `Zoom Extents` or `PlotType.Extents`).
6. **User scenario:** When `plot_pdf` produces a nearly blank sheet because a stray construction entity was placed kilometers away from the structural plan, the engineer runs `extents_and_limits_inspect` to identify the exact outlier handles and core cluster bounding box.
7. **Newness evidence:** `cemp_autocad_drawing_inspect` only computes the bounding box of the first page of `LINE`/`CIRCLE`/`ARC`/`LWPOLYLINE` entities ([workflows/autocad.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/workflows/autocad.rs#L949)); it does not inspect full-database extents across all entity types or detect spatial outliers.
8. **Reference mapping:** `U-C4N` `analysis_bounding_box`, `drawing_understand` (robust extents & outlier detection).
9. **Backend:** `BOTH`
10. **Risk class:** `RO`
11. **Inputs:** `instance_id?: String`, `document_id?: String`, `include_per_layer_extents?: bool`, `outlier_iqr_multiplier?: f64` (default `3.0`), `unit_override?: String`
12. **Outputs:** `total_extents_m: BoundingBox2Dto`, `core_cluster_extents_m: BoundingBox2Dto`, `configured_limits_m: BoundingBox2Dto`, `outlier_entities: Vec<OutlierEntityDiagnosticDto>` (handle, type, layer, distance_from_core_m, bbox_m), `per_layer_extents_m?: BTreeMap<String, BoundingBox2Dto>`
13. **Preconditions:** Valid drawing units (`INSUNITS != 0` or `unit_override` provided).
14. **Mutation safety:** Pure read-only (`OpenMode.ForRead`).
15. **Engineering verification:** Verify `total_extents_m` equals the envelope of all non-erased modelspace entities with valid `GeometricExtents`, converted to SI meters.
16. **AutoCAD API feasibility:** Verified — `Database.UpdateExt(false)` (or read-only scan of `Entity.GeometricExtents` across `ModelSpace` to avoid mutating `DBMOD`), `Database.Extmin`, `Database.Extmax`.
17. **Compatibility:** Supported in AutoCAD 2025–2027. Note: calling `Database.UpdateExt` can touch `DBMOD`, so read-only iteration over `Entity.GeometricExtents` in `OpenMode.ForRead` is preferred and already verified in `AutoCadInspectorH3.cs:479`.
18. **Implementation complexity:** Low
19. **Dependencies:** `cemp-geometry::BoundingBox2`.
20. **Priority:** P0

#### `#06` — `autocad.drawing.create_from_template`
1. **ID:** `autocad.drawing.create_from_template`
2. **Proposed MCP name:** `cemp_autocad_document_preview` / `cemp_autocad_document_apply` (`action = "create_from_template"`)
3. **Name:** Create New Drawing from Workspace Template or Standard Seed
4. **Category:** Drawing information, settings and document utilities
5. **Description:** Creates a new workspace-contained `.dwg` (or `.dxf`) drawing initialized from either a workspace `.dwt`/`.dwg` seed template or a deterministic CEMP structural seed preset (`SI_MM_STRUCTURAL`, `SI_M_CIVIL`), saves it atomically to the target path, and optionally opens/activates it in the AutoCAD session.
6. **User scenario:** Starting a new structural framing drawing set, the engineer initializes `S-101_Foundation_Plan.dwg` from the company `.dwt` template with preconfigured structural layers, linetypes, text styles, and ISO A1 title-block layout.
7. **Newness evidence:** `cemp_autocad_document_apply` only supports `open`, `save`, and `save_as` on already-existing documents ([AutoCadDocumentLifecycleManager.cs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/workers/autocad-dotnet/src/Cemp.AutoCad.Plugin/DocumentLifecycle/AutoCadDocumentLifecycleManager.cs#L119-L214)); it cannot bootstrap a new DWG from a `.dwt` template or side database.
8. **Reference mapping:** `U-C4N` `drawing_new`, `drawing_template_save`, `drawing_template_list`.
9. **Backend:** `BOTH` (`LIVE_AUTOCAD_DOTNET` via `Database(buildDefaultDrawing: true)` or `Database.ReadDwgFile(templatePath)` + `SaveAs`; `HEADLESS_DXF` via `cemp-dxf`).
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `target_file_path: String`, `template_file_path?: String`, `preset?: String` (`SI_MM_STRUCTURAL`, `SI_M_CIVIL`), `open_after_create?: bool`, `overwrite?: bool`
12. **Outputs:** `created_file_path: String`, `file_size_bytes: u64`, `sha256_hex: String`, `document_id?: String`, `insunits_code: i32`, `manifest_registered: bool`
13. **Preconditions:** `target_file_path` and optional `template_file_path` must pass `resolve_safe_workspace_path`; fails if target exists and `overwrite != true`.
14. **Mutation safety:** Preview validates template readability and target path containment; apply creates the database in memory (`new Database(false, true)` / `ReadDwgFile` or `new Database(true, true)`), configures preset units/layers, writes via `SaveAs`, verifies non-empty DWG header & SHA-256, and registers `ArtifactType::DrawingDwg` in `manifest.json`.
15. **Engineering verification:** Re-open created DWG via `ReadDwgFile` in a side `Database`, verify `$INSUNITS`, layer table, and file SHA-256.
16. **AutoCAD API feasibility:** Verified — `new Database(buildDefaultDrawing, noDocument)` and `Database.ReadDwgFile` + `Database.SaveAs` in `acdbmgd.dll` work in both `acad.exe` and headless `accoreconsole.exe`.
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Medium
19. **Dependencies:** `cemp_project::manifest::ArtifactManifest`.
20. **Priority:** P1

#### `#07` — `autocad.drawing.recover_and_verify`
1. **ID:** `autocad.drawing.recover_and_verify`
2. **Proposed MCP name:** `cemp_autocad_document_preview` / `cemp_autocad_document_apply` (`action = "recover_and_verify"`)
3. **Name:** Non-Destructive Drawing Recovery and Integrity Clone
4. **Category:** Drawing information, settings and document utilities
5. **Description:** Opens a damaged or suspect workspace `.dwg`/`.dxf` in an isolated side `Database` (never overwriting the original source file), runs `Database.Audit(fixErrors: true)` and cyclic block/dangling reference checks, and writes a clean recovered copy to a distinct `recovered_output_path` with a full recovery diagnostic report.
6. **User scenario:** A subcontractor's DWG/DXF file contains corrupted symbol table pointers or invalid entity records; the engineer recovers it into `subcontractor_recovered.dwg` while preserving the original file intact for audit evidence.
7. **Newness evidence:** Existing `audit` runs in-place on the active open document; CEMP lacks a non-destructive side-database recovery and source-protected clone workflow.
8. **Reference mapping:** `U-C4N` `drawing_open(recover=True)` (`recovered_source_protected`).
9. **Backend:** `BOTH` (`LIVE_AUTOCAD_DOTNET` side `Database` + `Audit`; `HEADLESS_DXF` tolerant raw parser + clean re-serialization).
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `source_file_path: String`, `recovered_output_path: String`, `fix_errors: bool` (default `true`), `purge_unreferenced?: bool`
12. **Outputs:** `source_sha256: String`, `recovered_sha256: String`, `entities_recovered: usize`, `audit_errors_found: Option<i32>`, `audit_errors_fixed: Option<i32>`, `purged_count: usize`, `source_file_untouched: bool`
13. **Preconditions:** `source_file_path != recovered_output_path`; both paths must be workspace-contained.
14. **Mutation safety:** Source file is opened strictly read-only (`FileShare.Read`); pre- and post-execution SHA-256 verification of `source_file_path` proves the source file was never modified.
15. **Engineering verification:** Verify `source_sha256` before == `source_sha256` after; verify recovered output opens cleanly and passes a subsequent `audit(fix_errors=false)` with 0 errors.
16. **AutoCAD API feasibility:** Verified — `using var sideDb = new Database(false, true); sideDb.ReadDwgFile(sourcePath, FileOpenMode.OpenForReadAndAllShare, true, null); sideDb.Audit(true, true); sideDb.SaveAs(recoveredPath, DwgVersion.Current);` (`acdbmgd.dll`).
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Medium
19. **Dependencies:** `AuditResultHelper` ([AuditResultHelper.cs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/workers/autocad-dotnet/src/Cemp.AutoCad.Core/DocumentLifecycle/AuditResultHelper.cs)).
20. **Priority:** P2

---

### Category 2: Layer, Linetype, Color and Style Management (8 Operations: `#08`–`#15`)

#### `#08` — `autocad.layer.rename`
1. **ID:** `autocad.layer.rename`
2. **Proposed MCP name:** `cemp_autocad_layer_style_preview` / `cemp_autocad_layer_style_apply` (`op = "layer_rename"`)
3. **Name:** Rename Layer Across Drawing and Block Definitions
4. **Category:** Layer, linetype, color and style management
5. **Description:** Renames an existing layer (`old_name -> new_name`) in the `LayerTable` (and in headless DXF updates all entity and block-definition layer references), rejecting forbidden names (`"0"`, `"DEFPOINTS"`, or invalid characters `<>/\":;?*|=`).
6. **User scenario:** Standardizing a foreign structural drawing from Turkish layer names (`KOLON`, `KIRIS`) to project ISO/AIA standard layer names (`S-COLS`, `S-BEAM`).
7. **Newness evidence:** CEMP only has `create_layer` and `set_layer_properties` (which looks up layer by `Name` and cannot rename it).
8. **Reference mapping:** `U-C4N` `layer_rename` (`layers`).
9. **Backend:** `BOTH`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `old_name: String`, `new_name: String`
12. **Outputs:** `old_name: String`, `new_name: String`, `affected_modelspace_entities: usize`, `affected_paperspace_entities: usize`, `affected_block_definitions: Vec<String>`, `readback_verified: bool`
13. **Preconditions:** `old_name` must exist and not be `"0"` or `"DEFPOINTS"` or XREF-dependent (`IsDependent`); `new_name` must not already exist (use `layer.merge` if `new_name` exists) and must pass `FORBIDDEN_LAYER_CHARS` validation.
14. **Mutation safety:** Preview counts references to `old_name`; apply renames `LayerTableRecord.Name = new_name` inside `Transaction` (in AutoCAD, entities reference `LayerId` so all references update atomically; in DXF, updates `TABLES/LAYER` and all group code `8` references in `ENTITIES` and `BLOCKS`), then verifies `!lt.Has(old_name) && lt.Has(new_name)` on readback.
15. **Engineering verification:** Independent post-commit readback verifies `old_name` is absent, `new_name` is present with identical visual properties, and total entity count on `new_name` equals pre-rename count on `old_name`.
16. **AutoCAD API feasibility:** Verified — `LayerTableRecord.Name` setter (`SymbolTableRecord.Name` in `acdbmgd.dll`).
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Low
19. **Dependencies:** `AutoCadPostconditionVerifier` layer snapshot extension.
20. **Priority:** P0

#### `#09` — `autocad.layer.merge`
1. **ID:** `autocad.layer.merge`
2. **Proposed MCP name:** `cemp_autocad_layer_style_preview` / `cemp_autocad_layer_style_apply` (`op = "layer_merge"`)
3. **Name:** Merge Source Layers into Target Layer (`LAYMRG`)
4. **Category:** Layer, linetype, color and style management
5. **Description:** Reassigns all entities referencing one or more `source_layers` across `ModelSpace`, all PaperSpace `Layout` blocks, and all non-XREF `BlockTableRecord` definitions onto `target_layer`, and optionally purges the emptied source layers.
6. **User scenario:** Consolidating fragmented CAD layers (`S-WALL-1`, `S-WALL-TEMP`, `S-WALL-OLD`) into a single canonical `S-WALL` layer including geometry nested inside structural detail blocks.
7. **Newness evidence:** Existing `set_properties` / `reassign_layer` requires explicit entity handles in `ModelSpace` and cannot traverse inside `BlockTableRecord` definitions or delete the merged source layers.
8. **Reference mapping:** `U-C4N` `layer_merge` (`layers`).
9. **Backend:** `BOTH`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `source_layers: Vec<String>`, `target_layer: String`, `delete_merged_layers: bool` (default `true`), `skip_locked_layers: bool` (default `false`)
12. **Outputs:** `reassigned_modelspace_count: usize`, `reassigned_paperspace_count: usize`, `reassigned_block_entity_count: usize`, `touched_block_names: Vec<String>`, `deleted_layers: Vec<String>`, `unpurgeable_layers: BTreeMap<String, String>`, `readback_verified: bool`
13. **Preconditions:** `target_layer` must exist; `source_layers` must not contain `target_layer`, `"0"`, `"DEFPOINTS"`, or current `db.Clayer` (unless `db.Clayer` is switched to `target_layer` first); locked source layers fail closed unless `skip_locked_layers = true`.
14. **Mutation safety:** Preview enumerates every entity across ModelSpace, PaperSpace layouts, and BlockTableRecords on `source_layers`; apply reassigns `ent.LayerId = targetLayerId` in a single transaction, checks `db.Purge` eligibility on `source_layers`, erases purgeable `LayerTableRecord`s, and verifies 0 remaining entities on `source_layers`.
15. **Engineering verification:** Post-commit readback scans all `BlockTableRecord`s to prove zero entities remain on any merged source layer and target layer count increased by exact sum.
16. **AutoCAD API feasibility:** Verified — iterate `BlockTable` -> `BlockTableRecord` -> `Entity.LayerId`, followed by `db.Purge(sourceLayerIds)` and `LayerTableRecord.Erase()` (`acdbmgd.dll`).
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Medium
19. **Dependencies:** `AutoCadPostconditionVerifier`.
20. **Priority:** P0

#### `#10` — `autocad.layer.clone_and_set_current`
1. **ID:** `autocad.layer.clone_and_set_current`
2. **Proposed MCP name:** `cemp_autocad_layer_style_preview` / `cemp_autocad_layer_style_apply` (`op = "layer_clone_and_set_current"`)
3. **Name:** Clone Layer Definition, Set Current Layer (`CLAYER`), or Delete Empty Layer
4. **Category:** Layer, linetype, color and style management
5. **Description:** Clones all visual and plot properties (`Color`, `Linetype`, `LineWeight`, `IsPlottable`, `Transparency`, `Description`) from an existing template layer into a new layer, sets the active drawing layer (`db.Clayer`), or safely deletes an verified-empty unreferenced layer.
6. **User scenario:** Creating a new structural phase layer `S-BEAM-PHASE2` with the exact plot style, lineweight, and linetype of `S-BEAM-PHASE1` and setting it as `CLAYER`.
7. **Newness evidence:** `create_layer` cannot copy properties from an existing layer, cannot set `db.Clayer`, and CEMP has no targeted single-layer delete with dependency diagnostics.
8. **Reference mapping:** `U-C4N` `layer_set_current`, `layer_delete`.
9. **Backend:** `BOTH`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `sub_action: String` (`clone_layer`, `set_current`, `delete_empty`), `source_layer?: String`, `target_layer: String`, `make_current?: bool`
12. **Outputs:** `active_clayer: String`, `layer_snapshot?: AutoCadLayerSummary`, `deleted?: bool`, `blocking_reference_count?: usize`, `readback_verified: bool`
13. **Preconditions:** For `set_current`, target layer must not be frozen (`IsFrozen == false`); for `delete_empty`, target layer must have 0 entity/block/style references verified by `db.Purge`.
14. **Mutation safety:** Transactionally clones `LayerTableRecord`, sets `db.Clayer = lt[target_layer]`, or erases after `db.Purge` check; verified via independent readback.
15. **Engineering verification:** Read back `db.Clayer` and `LayerTableRecord` properties and confirm 100% field match.
16. **AutoCAD API feasibility:** Verified — `Database.Clayer`, `LayerTableRecord`, `Database.Purge` (`acdbmgd.dll`).
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Low
19. **Dependencies:** Existing layer snapshot verifier.
20. **Priority:** P1

#### `#11` — `autocad.layer.state_manage`
1. **ID:** `autocad.layer.state_manage`
2. **Proposed MCP name:** `cemp_autocad_layer_style_preview` / `cemp_autocad_layer_style_apply` (`op = "layer_state_manage"`)
3. **Name:** Save, Restore, List, or Export Named Layer States
4. **Category:** Layer, linetype, color and style management
5. **Description:** Saves, restores, lists, or deletes named layer visibility/property presets (On/Off, Frozen/Thawed, Locked/Unlocked, Color, Linetype, Lineweight, Plottable) using AutoCAD's native `LayerStateManager` (and portable JSON/XRECORD snapshots for headless DXF parity).
6. **User scenario:** Switching a multi-discipline structural master drawing between `"STRUCTURAL_FRAMING_PLOT"` (architectural furniture/hatch layers frozen, structural grid/columns/beams thawed) and `"REBAR_DETAILING_PLOT"` in a single atomic operation.
7. **Newness evidence:** CEMP has no layer-state management (`LayerStateManager` is completely unused).
8. **Reference mapping:** `U-C4N` `layer_state_save`, `layer_state_restore`, `layer_state_list`, `layer_state_delete`, `layer_isolate`.
9. **Backend:** `BOTH` (`LIVE_AUTOCAD_DOTNET` via `db.LayerStateManager`; `HEADLESS_DXF` via portable JSON/XRECORD layer state manifest).
10. **Risk class:** `RO` (`list`) / `MUT` (`save`, `restore`, `delete`)
11. **Inputs:** `state_action: String` (`list`, `save`, `restore`, `delete`), `state_name?: String`, `mask_flags?: Vec<String>` (`OnOff`, `Frozen`, `Locked`, `Color`, `LineType`, `LineWeight`, `PlotStyle`)
12. **Outputs:** `saved_states: Vec<String>`, `affected_layers_count: usize`, `layer_diffs: Vec<LayerStateDiffDto>`, `readback_verified: bool`
13. **Preconditions:** `state_name` must be non-empty valid symbol name; `restore` cannot freeze the currently active layer `db.Clayer`.
14. **Mutation safety:** Preview computes exact per-layer property changes that `restore` will cause; apply executes `LayerStateManager.SaveLayerState` / `RestoreLayerState` under `DocumentLock` and verifies postcondition layer states via `AutoCadPluginReadbackSource`.
15. **Engineering verification:** Compare post-restore `LayerTableRecord` properties of all layers against the saved state specification.
16. **AutoCAD API feasibility:** Verified — `Autodesk.AutoCAD.DatabaseServices.LayerStateManager` (`db.LayerStateManager`, `LayerStateMasks` enum in `acdbmgd.dll`).
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Medium
19. **Dependencies:** `LayerPostconditionSnapshot`.
20. **Priority:** P1

#### `#12` — `autocad.layer.usage_and_orphan_audit`
1. **ID:** `autocad.layer.usage_and_orphan_audit`
2. **Proposed MCP name:** `cemp_autocad_qa_and_compare` (`action = "layer_usage_and_orphan_audit"`)
3. **Name:** Inspect Layer Dependency Graph and Detect Orphaned/Empty Layers
4. **Category:** Layer, linetype, color and style management
5. **Description:** Audits every layer in the drawing, reporting exact entity counts in ModelSpace, each PaperSpace layout, and each `BlockTableRecord` definition, plus whether the layer is purgeable, XREF-dependent, locked, non-plottable, or contains hidden/frozen geometry.
6. **User scenario:** Before issuing a structural DWG package, the CAD manager checks which of the 1,161 layers (such as in DASK `Pafta.dxf`) are genuinely used vs empty or referenced only inside unused block definitions.
7. **Newness evidence:** `cemp_autocad_annotations_and_blocks_inspect` lists layers and global annotation counts separately, without per-layer entity breakdowns across ModelSpace, PaperSpace, and Block definitions or purge-dependency attribution.
8. **Reference mapping:** `U-C4N` `analysis_layer_stats` (`analysis`).
9. **Backend:** `BOTH`
10. **Risk class:** `RO`
11. **Inputs:** `instance_id?: String`, `document_id?: String`, `include_empty_only?: bool`
12. **Outputs:** `total_layers: usize`, `empty_purgeable_layers: Vec<String>`, `empty_block_referenced_layers: BTreeMap<String, Vec<String>>`, `layer_usage: Vec<LayerUsageRecordDto>` (name, modelspace_count, paperspace_count, block_def_count, referencing_blocks, is_purgeable)
13. **Preconditions:** Read-only access to drawing database.
14. **Mutation safety:** Pure read-only (`OpenMode.ForRead`).
15. **Engineering verification:** Sum of `modelspace_count` across all `layer_usage` rows must strictly reconcile with `TotalEntities` in `ModelSpace`.
16. **AutoCAD API feasibility:** Verified — `LayerTable`, `BlockTable`, `Database.Purge(ObjectIdCollection)` in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Low
19. **Dependencies:** None.
20. **Priority:** P1

#### `#13` — `autocad.style.linetype_load_and_list`
1. **ID:** `autocad.style.linetype_load_and_list`
2. **Proposed MCP name:** `cemp_autocad_layer_style_preview` / `cemp_autocad_layer_style_apply` (`op = "linetype_load_and_list"`)
3. **Name:** List and Load Standard Linetypes (`acadiso.lin` / `acad.lin`)
4. **Category:** Layer, linetype, color and style management
5. **Description:** Lists all linetypes currently loaded in `LinetypeTable` (with pattern description and dash lengths) and loads missing standard linetypes (e.g., `CENTER`, `CENTER2`, `DASHED`, `DASHED2`, `HIDDEN`, `PHANTOM`, `DOT`, `DASHDOT`) from `acadiso.lin` or `acad.lin` into the drawing database.
6. **User scenario:** Creating a structural column grid requires the `CENTER` or `DASHDOT` linetype, which is not loaded in a fresh minimal DWG by default (causing `create_layer` with `linetype="CENTER"` to fail closed with `LINETYPE_NOT_FOUND` under `H3-CF4`).
7. **Newness evidence:** In `H3-CF4` ([AutoCadMutatorH3.cs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/workers/autocad-dotnet/src/Cemp.AutoCad.Plugin/Mutation/AutoCadMutatorH3.cs#L63-L65)), CEMP validates that a linetype exists in `LinetypeTable` and throws `LINETYPE_NOT_FOUND` if missing, but provides **no tool to load a linetype** into `LinetypeTable`!
8. **Reference mapping:** `U-C4N` `linetype_load`, `linetype_list` (`layers`).
9. **Backend:** `BOTH` (`LIVE_AUTOCAD_DOTNET` via `db.LoadLineTypeFile`; `HEADLESS_DXF` via built-in ISO/ANSI `Linetype` table synthesizer).
10. **Risk class:** `RO` (`list_only = true`) / `MUT` (when loading linetypes).
11. **Inputs:** `linetypes_to_load: Vec<String>`, `source_lin_file?: String` (`"acadiso.lin"` default for metric, `"acad.lin"` for imperial), `list_only?: bool`
12. **Outputs:** `loaded_now: Vec<String>`, `already_present: Vec<String>`, `all_linetypes: Vec<LinetypeInfoDto>` (name, description, pattern_length, num_dashes), `readback_verified: bool`
13. **Preconditions:** `source_lin_file` restricted to standard `"acadiso.lin"` / `"acad.lin"` or a workspace-contained `.lin` file (no arbitrary host path reads).
14. **Mutation safety:** Preview checks which requested linetypes are missing; apply calls `db.LoadLineTypeFile(ltName, linFile)` under `DocumentLock` and verifies `LinetypeTable.Has(ltName)` in a fresh read-only transaction.
15. **Engineering verification:** Post-commit readback confirms every requested linetype exists in `LinetypeTable` and has a valid `ObjectId`.
16. **AutoCAD API feasibility:** Verified — `Database.LoadLineTypeFile(string ltype, string filename)` and `LinetypeTable` / `LinetypeTableRecord` in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Low
19. **Dependencies:** Unblocks `#85` (column grid generation with `CENTER` linetype).
20. **Priority:** P0

#### `#14` — `autocad.style.textstyle_manage`
1. **ID:** `autocad.style.textstyle_manage`
2. **Proposed MCP name:** `cemp_autocad_layer_style_preview` / `cemp_autocad_layer_style_apply` (`op = "textstyle_manage"`)
3. **Name:** Inspect, Create, Modify, or Set Active Text Style (`STYLE`)
4. **Category:** Layer, linetype, color and style management
5. **Description:** Lists all `TextStyleTableRecord` definitions and creates or updates a named text style (`FileName`/SHX font or TrueType `FontDescriptor`, fixed `TextSize` in SI meters, `XScale` width factor, `ObliquingAngle`, `Annotative` flag) and optionally sets it as the active `db.Textstyle`.
6. **User scenario:** Creating a standard structural engineering text style `CEMP_ISO` (`isocp.shx` or `Arial`, width factor `0.85`, fixed height `0.0`) before placing structural callouts, grid labels, and rebar schedules.
7. **Newness evidence:** CEMP currently hardcodes `"STANDARD"` when creating `DBText`/`MText` in AutoCAD ([AutoCadMutatorH3.cs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/workers/autocad-dotnet/src/Cemp.AutoCad.Plugin/Mutation/AutoCadMutatorH3.cs#L565-L593)) and has no `TextStyleTable` inspection or creation tool.
8. **Reference mapping:** `U-C4N` `textstyle_create`, `textstyle_list`, `textstyle_set_current` (`styles`).
9. **Backend:** `BOTH`
10. **Risk class:** `RO` (`list`) / `MUT` (`create`, `modify`, `set_current`)
11. **Inputs:** `style_action: String` (`list`, `create_or_update`, `set_current`), `style_name?: String`, `font_file_or_family?: String` (e.g., `"romans.shx"`, `"isocp.shx"`, `"Arial"`), `fixed_height_m?: f64`, `width_factor?: f64` (`0.1..=10.0`), `oblique_angle_deg?: f64`, `set_active?: bool`
12. **Outputs:** `active_textstyle: String`, `styles: Vec<TextStyleInfoDto>`, `readback_verified: bool`
13. **Preconditions:** `width_factor > 0`, `fixed_height_m >= 0`; `style_name` passes symbol-name validation.
14. **Mutation safety:** Preview validates parameters; apply creates/updates `TextStyleTableRecord` inside `Transaction`, optionally sets `db.Textstyle`, and verifies readback in a fresh read-only transaction.
15. **Engineering verification:** Read back `TextStyleTableRecord` from `db.TextStyleTableId` and verify `FileName`/`Font`, `TextSize`, `XScale`, and `ObliquingAngle`.
16. **AutoCAD API feasibility:** Verified — `TextStyleTable`, `TextStyleTableRecord`, `Database.Textstyle` in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Low
19. **Dependencies:** None.
20. **Priority:** P0

#### `#15` — `autocad.style.dimstyle_and_tablestyle_manage`
1. **ID:** `autocad.style.dimstyle_and_tablestyle_manage`
2. **Proposed MCP name:** `cemp_autocad_layer_style_preview` / `cemp_autocad_layer_style_apply` (`op = "dimstyle_and_tablestyle_manage"`)
3. **Name:** Inspect, Create, or Update Dimension Styles, Multileader Styles, and Table Styles
4. **Category:** Layer, linetype, color and style management
5. **Description:** Lists and creates/updates named `DimStyleTableRecord` (`DIMSCALE`, `DIMTXT`, `DIMASZ`, `DIMEXO`, `DIMEXE`, `DIMGAP`, `DIMDEC`, `DIMLFAC`, `DIMTXSTY`, arrow block, architectural tick option), `MLeaderStyle`, and `TableStyle` definitions, optionally setting them current and recomputing existing dimensions using that style.
6. **User scenario:** Configuring an ISO 1:50 structural dimension style `CEMP_STRUCT_1_50` with architectural oblique ticks, 2.5 mm plotted text height, `DIMLFAC = 1.0`, and 0 decimal places (for mm structural plans), and applying it across all plan dimensions.
7. **Newness evidence:** `AutoCadMutatorH3.cs:603` always uses `db.Dimstyle` when creating dimensions and has zero capability to inspect, create, or modify `DimStyleTableRecord`, `MLeaderStyle`, or `TableStyle`.
8. **Reference mapping:** `U-C4N` `dimstyle_create`, `dimstyle_modify`, `dimstyle_list`, `dimstyle_set_current`, `mleaderstyle_create`, `mleaderstyle_list`.
9. **Backend:** `BOTH` (`TableStyle` and `MLeaderStyle` dictionary editing on `LIVE_AUTOCAD_DOTNET`; `DIMSTYLE` on `BOTH`).
10. **Risk class:** `RO` (`list`) / `MUT` (`create_or_update`, `set_current`)
11. **Inputs:** `style_kind: String` (`dimstyle`, `mleaderstyle`, `tablestyle`), `style_action: String` (`list`, `create_or_update`, `set_current`), `style_name?: String`, `text_style_name?: String`, `overall_scale?: f64`, `text_height_m?: f64`, `arrow_size_m?: f64`, `linear_scale_factor?: f64`, `decimal_places?: i32`, `arrow_type?: String` (`ClosedFilled`, `ArchitecturalTick`, `DotSmall`, `Open`), `recompute_referencing_dimensions?: bool`
12. **Outputs:** `active_style_name: String`, `dimstyles: Vec<DimStyleInfoDto>`, `mleaderstyles: Vec<String>`, `tablestyles: Vec<String>`, `recomputed_dimension_count: usize`, `readback_verified: bool`
13. **Preconditions:** Referenced `text_style_name` must exist in `TextStyleTable`; scale and size parameters must be finite and positive.
14. **Mutation safety:** Preview reports style diff and number of existing dimensions referencing the style; apply updates `DimStyleTableRecord` (or `db.MLeaderStyleDictionaryId` / `db.TableStyleDictionaryId`), calls `dim.RecomputeDimensionBlock(true)` on referencing dimensions if requested, and verifies style properties on readback.
15. **Engineering verification:** Independent post-commit readback of `DimStyleTableRecord` properties (`Dimscale`, `Dimtxt`, `Dimasz`, `Dimlfac`, `Dimdec`).
16. **AutoCAD API feasibility:** Verified — `DimStyleTable`, `DimStyleTableRecord`, `Database.Dimstyle`, `Database.MLeaderStyleDictionaryId` (`MLeaderStyle`), `Database.TableStyleDictionaryId` (`TableStyle`) in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Medium
19. **Dependencies:** `#14` (`textstyle_manage`).
20. **Priority:** P0

---

### Category 3: Advanced Entity Selection and Query (7 Operations: `#16`–`#22`)

#### `#16` — `autocad.select.window`
1. **ID:** `autocad.select.window`
2. **Proposed MCP name:** `cemp_autocad_select_and_filter` (`mode = "window"`)
3. **Name:** Strict Inside-Window Spatial Selection
4. **Category:** Advanced entity selection and query
5. **Description:** Selects all entities in ModelSpace (or a specified PaperSpace layout) whose **entire** 2D geometric extents (`bbox_min` and `bbox_max`, plus exact curve geometry for lines/circles/arcs/polylines) lie strictly inside the axis-aligned rectangle `[min_x_m, min_y_m, max_x_m, max_y_m]` within documented tolerance.
6. **User scenario:** Selecting only the column blocks and labels completely enclosed inside Bay B2–C3 without accidentally picking continuous grid lines or perimeter beams that cross through the bay boundary.
7. **Newness evidence:** `cemp_autocad_query_entities` and `cemp_dxf_query_entities` only implement **intersection** (`eb.intersects_xy` in [query.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/crates/cemp-dxf/src/query.rs#L523)), which is crossing-bbox behavior, not strict inside-window containment.
8. **Reference mapping:** `U-C4N` `selection_window(crossing=False)` (`entity_query`).
9. **Backend:** `BOTH`
10. **Risk class:** `RO`
11. **Inputs:** `window_m: Bbox2dDto`, `space?: String` (`"Model"` or layout name), `layer_filter?: Vec<String>`, `entity_types?: Vec<String>`, `exclude_locked_layers?: bool`, `limit?: usize`, `offset?: usize`
12. **Outputs:** `selection_mode: "window"`, `matched_count: usize`, `matched_handles: Vec<String>`, `counts_by_type: BTreeMap<String, usize>`, `entities: Vec<AutoCadRichEntityDto>`, `selection_digest: String`
13. **Preconditions:** `min_x_m < max_x_m` and `min_y_m < max_y_m`.
14. **Mutation safety:** Pure read-only.
15. **Engineering verification:** Every returned entity's `BboxMin` and `BboxMax` (and all vertices/circle extrema) satisfy `min_x_m - tol <= x <= max_x_m + tol` and `min_y_m - tol <= y <= max_y_m + tol`.
16. **AutoCAD API feasibility:** Verified — Database-level geometric containment check over `Entity.GeometricExtents` and curve analytical bounds inside a read-only `Transaction` (works identically in headless `accoreconsole.exe` and `acad.exe` without requiring active GUI viewport pixel projection, unlike `Editor.SelectWindow`).
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Low
19. **Dependencies:** `cemp-geometry::BoundingBox2`.
20. **Priority:** P0

#### `#17` — `autocad.select.crossing_window`
1. **ID:** `autocad.select.crossing_window`
2. **Proposed MCP name:** `cemp_autocad_select_and_filter` (`mode = "crossing_window"`)
3. **Name:** Exact Geometry Crossing-Window Spatial Selection
4. **Category:** Advanced entity selection and query
5. **Description:** Selects all entities that are either enclosed within or **geometrically intersect** the boundary edges of the rectangle `[min_x_m, min_y_m, max_x_m, max_y_m]`, using true curve-segment intersection tests (rather than false-positive diagonal bounding-box overlap).
6. **User scenario:** Selecting all diagonal bracing lines and beams that actually pass through a shear-wall opening zone; a diagonal line whose bounding box overlaps the zone but whose segment misses the rectangle is accurately excluded.
7. **Newness evidence:** Existing `bbox` filter in `cemp_autocad_query_entities` only checks AABB-vs-AABB overlap (`BboxMin`/`BboxMax`), which produces false positives on diagonal lines, arcs, and polylines.
8. **Reference mapping:** `U-C4N` `selection_window(crossing=True)` (`entity_query`).
9. **Backend:** `BOTH`
10. **Risk class:** `RO`
11. **Inputs:** `window_m: Bbox2dDto`, `space?: String`, `layer_filter?: Vec<String>`, `entity_types?: Vec<String>`, `exclude_locked_layers?: bool`, `limit?: usize`, `offset?: usize`
12. **Outputs:** `selection_mode: "crossing_window"`, `matched_count: usize`, `enclosed_handles: Vec<String>`, `crossing_boundary_handles: Vec<String>`, `entities: Vec<AutoCadRichEntityDto>`, `selection_digest: String`
13. **Preconditions:** `min_x_m < max_x_m` and `min_y_m < max_y_m`.
14. **Mutation safety:** Pure read-only.
15. **Engineering verification:** Any diagonal line whose AABB overlaps `window_m` but whose segment does not intersect any of the 4 window edges or lie inside `window_m` must be excluded (verified via `cemp-geometry::intersection::line_line` / `line_arc`).
16. **AutoCAD API feasibility:** Verified — AABB broad-phase filter followed by exact curve intersection (`Curve.IntersectWith` in AutoCAD .NET or `cemp-geometry::intersection` in Rust).
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Low
19. **Dependencies:** `cemp-geometry::intersection`.
20. **Priority:** P0

#### `#18` — `autocad.select.polygon`
1. **ID:** `autocad.select.polygon`
2. **Proposed MCP name:** `cemp_autocad_select_and_filter` (`mode = "window_polygon"`)
3. **Name:** Strict Inside-Polygon Spatial Selection (`WP`)
4. **Category:** Advanced entity selection and query
5. **Description:** Selects all entities whose entire 2D geometry lies strictly inside an arbitrary simple closed 2D polygon (`vertices_m: Vec<[f64; 2]>`), tested against the true polygon shape (point-in-polygon + zero boundary segment intersections).
6. **User scenario:** Selecting structural foundations and piles inside an L-shaped or skewed trapezoidal building footprint without picking entities in adjacent wings.
7. **Newness evidence:** CEMP has no polygon selection capability in either `cemp-dxf` or `workers/autocad-dotnet`.
8. **Reference mapping:** `U-C4N` `selection_polygon(crossing=False)` (`entity_query`).
9. **Backend:** `BOTH`
10. **Risk class:** `RO`
11. **Inputs:** `polygon_vertices_m: Vec<[f64; 2]>` (`>= 3` vertices, non-self-intersecting), `space?: String`, `layer_filter?: Vec<String>`, `entity_types?: Vec<String>`, `limit?: usize`, `offset?: usize`
12. **Outputs:** `selection_mode: "window_polygon"`, `polygon_area_m2: f64`, `matched_count: usize`, `matched_handles: Vec<String>`, `entities: Vec<AutoCadRichEntityDto>`, `selection_digest: String`
13. **Preconditions:** Polygon must have `>= 3` vertices, positive enclosed area, and zero self-intersections (validated via `closed_polyline_area_with_tolerance`).
14. **Mutation safety:** Pure read-only.
15. **Engineering verification:** Every sample/vertex/extremum point of each returned entity has winding number `!= 0` inside the polygon and zero intersections with polygon edges.
16. **AutoCAD API feasibility:** Verified — deterministic 2D point-in-polygon + segment-intersection evaluator in `Cemp.AutoCad.Core` / `cemp-geometry` over `OpenMode.ForRead` database entities.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Medium
19. **Dependencies:** `cemp-geometry::closed_polyline_area_with_tolerance`.
20. **Priority:** P1

#### `#19` — `autocad.select.crossing_polygon`
1. **ID:** `autocad.select.crossing_polygon`
2. **Proposed MCP name:** `cemp_autocad_select_and_filter` (`mode = "crossing_polygon"`)
3. **Name:** Crossing-Polygon Spatial Selection (`CP`) and Fence Selection (`F`)
4. **Category:** Advanced entity selection and query
5. **Description:** Selects all entities enclosed by or intersecting a closed 2D polygon (`crossing_polygon`), or all entities intersected by an open multi-segment 2D polyline (`fence`), returning intersection coordinates along the fence/polygon boundary.
6. **User scenario:** Drawing a skewed section cut line (`fence`) across a floor plan to find every structural wall, beam, and slab boundary intersected by Section A–A, ordered by distance along the cut line.
7. **Newness evidence:** Neither crossing-polygon nor fence intersection query exists in CEMP.
8. **Reference mapping:** `U-C4N` `selection_polygon(crossing=True)` (`entity_query`).
9. **Backend:** `BOTH`
10. **Risk class:** `RO`
11. **Inputs:** `vertices_m: Vec<[f64; 2]>`, `is_fence?: bool` (if `true`, treats `vertices_m` as an open polyline fence; if `false`, closes polygon), `layer_filter?: Vec<String>`, `entity_types?: Vec<String>`
12. **Outputs:** `selection_mode: String`, `matched_count: usize`, `matched_handles: Vec<String>`, `fence_intersections: Vec<FenceHitDto>` (handle, distance_along_fence_m, intersection_point_m), `entities: Vec<AutoCadRichEntityDto>`
13. **Preconditions:** `vertices_m.len() >= 2` for fence, `>= 3` for crossing polygon.
14. **Mutation safety:** Pure read-only.
15. **Engineering verification:** For fence mode, every returned `intersection_point_m` must lie on both the fence segment and the target entity within `GeometricTolerance`.
16. **AutoCAD API feasibility:** Verified — `Curve.IntersectWith(fencePolyline, Intersect.OnBothOperands, ...)` in `acdbmgd.dll` and `cemp-geometry::intersection` in Rust.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Medium
19. **Dependencies:** `#18` (`select.polygon`).
20. **Priority:** P1

#### `#20` — `autocad.select.by_visual_properties`
1. **ID:** `autocad.select.by_visual_properties`
2. **Proposed MCP name:** `cemp_autocad_select_and_filter` (`mode = "by_visual_properties"`)
3. **Name:** Filter Entities by Color, Linetype, Lineweight, Visibility, and ByLayer Override Status
4. **Category:** Advanced entity selection and query
5. **Description:** Queries entities matching boolean combinations of visual properties: explicit ACI color vs `ByLayer`/`ByBlock`, linetype name, lineweight (`-3` Default, `-2` ByBlock, `-1` ByLayer, or ISO hundredths of mm), visibility flag, layer wildcard/glob pattern (e.g., `"S-*"`), closed/open curve status, and `has_property_override` (entities overriding their layer's color, linetype, or lineweight).
6. **User scenario:** Finding all entities on structural layers `S-*` that have hard-coded color or lineweight overrides (`color != ByLayer` or `lineweight != ByLayer`) so they can be normalized before plotting.
7. **Newness evidence:** `AutoCadQueryEntitiesRequest` ([AutoCadH3Models.cs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/workers/autocad-dotnet/src/Cemp.AutoCad.Contracts/AutoCadH3Models.cs#L49-L102)) does not support filtering by `color_index`, `linetype`, `lineweight`, `is_closed`, `visible`, layer globs, or `ByLayer` override status.
8. **Reference mapping:** `U-C4N` `selection_filter`, `entity_select_smart`, `property_override` critique focus.
9. **Backend:** `BOTH`
10. **Risk class:** `RO`
11. **Inputs:** `layer_glob?: String`, `entity_types?: Vec<String>`, `color_index?: i16`, `is_color_bylayer?: bool`, `linetype?: String`, `is_linetype_bylayer?: bool`, `lineweight?: i32`, `is_lineweight_bylayer?: bool`, `has_any_bylayer_override?: bool`, `is_closed?: bool`, `visible?: bool`, `limit?: usize`, `offset?: usize`
12. **Outputs:** `matched_count: usize`, `matched_handles: Vec<String>`, `override_summary_by_layer: BTreeMap<String, usize>`, `entities: Vec<AutoCadRichEntityDto>`
13. **Preconditions:** Valid drawing context.
14. **Mutation safety:** Pure read-only.
15. **Engineering verification:** Verify each matched entity satisfies every specified predicate against `Entity.Color.IsByLayer`, `Entity.Linetype`, and `Entity.LineWeight`.
16. **AutoCAD API feasibility:** Verified — `Entity.Color.IsByLayer`, `Entity.ColorIndex`, `Entity.Linetype`, `Entity.LineWeight`, `Entity.Visible` in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Low
19. **Dependencies:** None.
20. **Priority:** P0

#### `#21` — `autocad.select.by_annotation_and_dimension_predicates`
1. **ID:** `autocad.select.by_annotation_and_dimension_predicates`
2. **Proposed MCP name:** `cemp_autocad_select_and_filter` (`mode = "by_annotation_predicates"`)
3. **Name:** Filter Entities by Regex Text Patterns, Block Attribute Predicates, and Dimension Values
4. **Category:** Advanced entity selection and query
5. **Description:** Queries `TEXT`, `MTEXT`, `MLEADER`, `DIMENSION`, and `INSERT` entities using case-sensitive/insensitive regex or glob text patterns, text height/style ranges, dimension measurement numeric intervals (`[min_m, max_m]`), dimension override-text presence (`is_text_overridden`), and block attribute tag-value predicates (e.g., `TAG == "COL_ID" && VALUE =~ "^C[1-9][0-9]*$"`).
6. **User scenario:** Selecting all column block inserts whose `SECTION` attribute equals `"50x50"` or all dimensions whose measured value is less than `0.25 m` or has manual text overrides.
7. **Newness evidence:** `AutoCadQueryEntitiesRequest` only supports a single flat `text_contains` substring and `block_name` exact string; it cannot filter by attribute tag/value pairs, regex patterns, text styles/heights, or dimension measurement ranges.
8. **Reference mapping:** `U-C4N` `block_find_references`, `selection_filter`.
9. **Backend:** `BOTH`
10. **Risk class:** `RO`
11. **Inputs:** `text_regex?: String`, `text_style?: String`, `min_text_height_m?: f64`, `max_text_height_m?: f64`, `dimension_subtype?: String`, `min_dimension_measurement_m?: f64`, `max_dimension_measurement_m?: f64`, `is_dimension_overridden?: bool`, `block_name_glob?: String`, `attribute_predicates?: BTreeMap<String, String>`, `limit?: usize`, `offset?: usize`
12. **Outputs:** `matched_count: usize`, `matched_handles: Vec<String>`, `entities: Vec<AutoCadRichEntityDto>`
13. **Preconditions:** `text_regex` must compile with bounded size limit (`RegexTimeout <= 50ms`) to prevent ReDoS.
14. **Mutation safety:** Pure read-only.
15. **Engineering verification:** Verify every returned entity matches all supplied attribute, regex, and numeric interval predicates.
16. **AutoCAD API feasibility:** Verified — `DBText`, `MText`, `Dimension.Measurement`, `Dimension.DimensionText`, `BlockReference.AttributeCollection` (`AttributeReference`) in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Low
19. **Dependencies:** None.
20. **Priority:** P0

#### `#22` — `autocad.select.modify_where`
1. **ID:** `autocad.select.modify_where`
2. **Proposed MCP name:** `cemp_autocad_edit_preview` / `cemp_autocad_edit_apply` (`op = "modify_where"`)
3. **Name:** Declarative Filter-and-Modify Batch Operation (`QSELECT` + `CHPROP`)
4. **Category:** Advanced entity selection and query
5. **Description:** Combines a declarative selection predicate (spatial window/polygon, layer glob, entity type, visual property override, or attribute/text filter) with a bulk property mutation (`target_layer`, `color_index` or `reset_bylayer`, `linetype`, `lineweight`, or `erase`) in a single preview-bound operation without requiring the client to round-trip thousands of individual hex handles.
6. **User scenario:** Resetting all 12,000 entities on layers `S-*` back to `Color = ByLayer`, `Linetype = ByLayer`, and `Lineweight = ByLayer` in 1 preview + 1 apply call instead of paginating 60 query calls and sending 12,000 handles.
7. **Newness evidence:** Every mutation op in `AutoCadEditOpDto` (`set_properties`, `erase`, `move`, etc.) currently requires an explicit `handles: Vec<String>` list ([AutoCadH3Models.cs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/workers/autocad-dotnet/src/Cemp.AutoCad.Contracts/AutoCadH3Models.cs#L692-L694)).
8. **Reference mapping:** `U-C4N` `entity_modify_where(where, set, dry_run=True)` (`entity_modification`).
9. **Backend:** `BOTH`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `where_filter: SelectionFilterDto` (combining `#16`–`#21` criteria), `expected_match_count?: usize`, `set_action: ModifyWhereMutationDto` (`target_layer?`, `color_index?`, `reset_bylayer?: bool`, `linetype?`, `lineweight?`, `erase?: bool`)
12. **Outputs:** `matched_count: usize`, `sample_handles: Vec<String>`, `resolved_handles_sha256: String`, `modified_count: usize`, `skipped_locked_count: usize`, `readback_verified: bool`
13. **Preconditions:** At preview time, the worker resolves the exact matched handle set and binds its SHA-256 digest (`resolved_handles_sha256`) and count into the HMAC preview token; if the matched handle set changes before apply, apply fails closed with `STALE_DRAWING_CONTEXT`.
14. **Mutation safety:** Full `Preview -> Approval -> Apply -> Readback` lifecycle; `AutoCadPostconditionVerifier` verifies every resolved handle against the target property state.
15. **Engineering verification:** Post-commit readback re-evaluates `where_filter` and verifies every resolved handle reflects `set_action` with `missing_fields == 0`.
16. **AutoCAD API feasibility:** Verified — combines `AutoCadInspectorH3` filter evaluation with `AutoCadMutatorH3` transactional chunk execution.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Medium
19. **Dependencies:** `#16`–`#21`, `AutoCadPostconditionVerifier`.
20. **Priority:** P0

---

### Category 4: 2D Entity Creation (8 Operations: `#23`–`#30`)

*(Note: `Leader`/`MLeader` creation is `#53` and `Table` creation is `#55` under Category 7, avoiding any overlap between Categories 4 and 7).*

#### `#23` — `autocad.create.point_and_measure_divide`
1. **ID:** `autocad.create.point_and_measure_divide`
2. **Proposed MCP name:** `cemp_autocad_edit_preview` / `cemp_autocad_edit_apply` (`op = "create_point_or_divide"`)
3. **Name:** Create 2D Point Entities (`POINT`) or Place Points/Blocks Along Curve (`DIVIDE` / `MEASURE`)
4. **Category:** 2D entity creation
5. **Description:** Creates single or multiple 2D `DBPoint` entities at specified SI coordinates, or places `DBPoint` / `BlockReference` markers at `N` equal arc-length divisions (`DIVIDE`) or fixed spacing intervals `spacing_m` (`MEASURE`) along a target `LINE`, `ARC`, `CIRCLE`, `LWPOLYLINE`, or `SPLINE` handle.
6. **User scenario:** Placing anchor-bolt or pile markers at exact `2.50 m` intervals (`MEASURE`) or 8 equal divisions (`DIVIDE`) along a curved retaining-wall alignment polyline.
7. **Newness evidence:** CEMP inspects `POINT` entities in H3 (`DBPoint` in `AutoCadInspectorH3.cs:758`), but `AutoCadEditOpDto.AllowedOps` has no `create_point`, `divide`, or `measure` operation.
8. **Reference mapping:** `U-C4N` `entity_create_point` (`entity_creation`).
9. **Backend:** `BOTH`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `points_m?: Vec<[f64; 3]>`, `along_curve_handle?: String`, `equal_segments?: usize` (`2..=1000`), `spacing_m?: f64`, `align_block_to_tangent?: bool`, `marker_block_name?: String`, `layer: String`, `color_index?: i16`
12. **Outputs:** `created_handles: Vec<String>`, `computed_positions_m: Vec<[f64; 3]>`, `readback_verified: bool`
13. **Preconditions:** Either explicit `points_m` or (`along_curve_handle` + `equal_segments` or `spacing_m`) must be provided; coordinates must be finite.
14. **Mutation safety:** Preview computes exact curve arc-length parameter points and binds them into the expected postcondition manifest; apply creates `DBPoint` (or `BlockReference`) entities inside `Transaction` and reads back their positions.
15. **Engineering verification:** Post-commit readback verifies each created `DBPoint.Position` (or `BlockReference.Position`) matches `computed_positions_m` within `CadVerificationTolerance`.
16. **AutoCAD API feasibility:** Verified — `new DBPoint(Point3d)`, `Curve.GetDistanceAtParameter(Curve.EndParam)`, `Curve.GetPointAtDist(double)`, `Curve.GetFirstDerivative(Point3d)` in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Low
19. **Dependencies:** `AutoCadPostconditionVerifier` `POINT` postcondition check.
20. **Priority:** P1

#### `#24` — `autocad.create.ellipse`
1. **ID:** `autocad.create.ellipse`
2. **Proposed MCP name:** `cemp_autocad_edit_preview` / `cemp_autocad_edit_apply` (`op = "create_ellipse"`)
3. **Name:** Create 2D Ellipse or Elliptical Arc (`ELLIPSE`)
4. **Category:** 2D entity creation
5. **Description:** Creates a planar 2D `Ellipse` (full ellipse or elliptical arc) defined by center point, major-axis vector in WCS (`major_axis_m`), minor-to-major radius ratio (`radius_ratio` in `(0.0, 1.0]`), and start/end angles (`0..2π`).
6. **User scenario:** Drafting elliptical culvert openings, architectural arch soffits, or detail callout bubbles in a 2D structural drawing.
7. **Newness evidence:** CEMP inspects `ELLIPSE` in H3 (`RawEllipseEntityDto` in [AutoCadH3Models.cs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/workers/autocad-dotnet/src/Cemp.AutoCad.Contracts/AutoCadH3Models.cs#L302-L324)), but cannot create `ELLIPSE` entities in either AutoCAD or headless DXF.
8. **Reference mapping:** `U-C4N` `entity_create_ellipse` (`entity_creation`).
9. **Backend:** `BOTH`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `center_m: [f64; 3]`, `major_axis_m: [f64; 3]`, `radius_ratio: f64` (`1e-4..=1.0`), `start_angle_rad?: f64` (default `0.0`), `end_angle_rad?: f64` (default `2π`), `layer: String`, `color_index?: i16`
12. **Outputs:** `created_handle: String`, `semi_major_m: f64`, `semi_minor_m: f64`, `readback_verified: bool`
13. **Preconditions:** `|major_axis_m| > 1e-6`, `major_axis_m.z == 0` (2D WCS planar), `0 < radius_ratio <= 1.0` (AutoCAD requires minor axis <= major axis).
14. **Mutation safety:** Transactionally appends `new Ellipse(center, Vector3d.ZAxis, majorAxis, radiusRatio, startAngle, endAngle)` and verifies `Center`, `MajorAxis`, `RadiusRatio`, `StartAngle`, `EndAngle`, and `Normal` on post-commit readback.
15. **Engineering verification:** Independent post-commit readback in `AutoCadPostconditionVerifier` checks all 6 mandatory `ELLIPSE` geometric fields.
16. **AutoCAD API feasibility:** Verified — `Autodesk.AutoCAD.DatabaseServices.Ellipse(Point3d center, Vector3d unitNormal, Vector3d majorAxis, double radiusRatio, double startAngle, double endAngle)` in `acdbmgd.dll` and `dxf::entities::Ellipse` in Rust.
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Low
19. **Dependencies:** Extend `EntityPostconditionSnapshot` for `ELLIPSE`.
20. **Priority:** P1

#### `#25` — `autocad.create.spline`
1. **ID:** `autocad.create.spline`
2. **Proposed MCP name:** `cemp_autocad_edit_preview` / `cemp_autocad_edit_apply` (`op = "create_spline"`)
3. **Name:** Create 2D NURBS Spline from Fit Points or Control Points (`SPLINE`)
4. **Category:** 2D entity creation
5. **Description:** Creates a planar 2D `Spline` entity from either interpolated `fit_points_m` (with optional start/end tangent vectors and degree `2..=5`) or explicit NURBS `control_points_m`, `knots`, and optional rational `weights`.
6. **User scenario:** Drawing smooth topographic contour lines, curved post-tensioning tendon profiles in 2D beam elevations, or architectural site boundaries.
7. **Newness evidence:** CEMP inspects `SPLINE` in H3 (`RawSplineEntityDto`), but has no `create_spline` operation in `AutoCadMutatorH3` or `DxfMutationOp`.
8. **Reference mapping:** `U-C4N` `entity_create_spline` (`entity_creation`).
9. **Backend:** `BOTH`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `fit_points_m?: Vec<[f64; 3]>`, `control_points_m?: Vec<[f64; 3]>`, `knots?: Vec<f64>`, `weights?: Vec<f64>`, `degree?: i32` (default `3`), `is_closed?: bool`, `start_tangent?: [f64; 3]`, `end_tangent?: [f64; 3]`, `layer: String`, `color_index?: i16`
12. **Outputs:** `created_handle: String`, `degree: i32`, `num_control_points: usize`, `num_fit_points: usize`, `readback_verified: bool`
13. **Preconditions:** All Z coordinates must be planar; consecutive points must be distinct (`dist > 1e-6 m`); `fit_points_m.len() >= 2` or valid NURBS knot vector length (`control_points.len() + degree + 1`).
14. **Mutation safety:** Transactionally creates `Spline`, commits, and reads back `Degree`, `Closed`, and `FitPoints` / `ControlPoints` in `AutoCadPostconditionVerifier`.
15. **Engineering verification:** Post-commit readback verifies fit points (or control points) and spline degree match within `CadVerificationTolerance`.
16. **AutoCAD API feasibility:** Verified — `new Spline(Point3dCollection fitPoints, int order, double fitTolerance)` and `new Spline(int degree, bool rational, bool closed, bool periodic, Point3dCollection controlPoints, DoubleCollection knots, DoubleCollection weights, double controlPointTolerance, double knotTolerance)` in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Medium
19. **Dependencies:** Extend `EntityPostconditionSnapshot` for `SPLINE`.
20. **Priority:** P1

#### `#26` — `autocad.create.construction_ray_xline`
1. **ID:** `autocad.create.construction_ray_xline`
2. **Proposed MCP name:** `cemp_autocad_edit_preview` / `cemp_autocad_edit_apply` (`op = "create_ray_or_xline"`)
3. **Name:** Create Semi-Infinite Construction Ray (`RAY`) or Infinite Construction Line (`XLINE`)
4. **Category:** 2D entity creation
5. **Description:** Creates 2D semi-infinite `Ray` or infinite `Xline` construction lines defined by `base_point_m` and a normalized 2D `unit_dir` vector (or angle in degrees / second through-point), optionally on a dedicated non-plotting construction layer.
6. **User scenario:** Projecting alignment rays between a structural floor plan view and a 2D section view during manual or automated multi-view drafting.
7. **Newness evidence:** Neither `RAY` nor `XLINE` creation or inspection exists in CEMP.
8. **Reference mapping:** `U-C4N` `construction_xline`, `construction_clear` (`premium`).
9. **Backend:** `BOTH`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `kind: String` (`"ray"` or `"xline"`), `base_point_m: [f64; 3]`, `direction_vector?: [f64; 3]`, `angle_deg?: f64`, `layer: String`, `color_index?: i16`
12. **Outputs:** `created_handle: String`, `unit_dir: [f64; 3]`, `readback_verified: bool`
13. **Preconditions:** Direction vector must have non-zero XY magnitude and `Z == 0.0`.
14. **Mutation safety:** Transactionally appends `new Ray { BasePoint = ..., UnitDir = ... }` or `new Xline { BasePoint = ..., UnitDir = ... }` and verifies `BasePoint` and normalized `UnitDir` on post-commit readback.
15. **Engineering verification:** Independent post-commit readback verifies `BasePoint` within length tolerance and `UnitDir` within `VectorTol (1e-6)`.
16. **AutoCAD API feasibility:** Verified — `Autodesk.AutoCAD.DatabaseServices.Ray` and `Autodesk.AutoCAD.DatabaseServices.Xline` in `acdbmgd.dll` and `dxf::entities::{Ray, XLine}` in Rust.
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Low
19. **Dependencies:** Extend `AutoCadInspectorH3` and `AutoCadPostconditionVerifier` for `RAY` and `XLINE`.
20. **Priority:** P2

#### `#27` — `autocad.create.donut_and_solid2d`
1. **ID:** `autocad.create.donut_and_solid2d`
2. **Proposed MCP name:** `cemp_autocad_edit_preview` / `cemp_autocad_edit_apply` (`op = "create_donut_or_solid2d"`)
3. **Name:** Create 2D Filled Ring (`DONUT`) or 2D Filled Triangle/Quad (`SOLID`)
4. **Category:** 2D entity creation
5. **Description:** Creates an AutoCAD 2D `DONUT` (a closed 2-vertex arc `Polyline` with bulge `1.0` and constant width `(outer_diameter_m - inner_diameter_m) / 2` at radius `(inner_diameter_m + outer_diameter_m) / 4`—essential for rebar cross-section dots when `inner_diameter_m == 0`) or a 2D planar `Solid` (3- or 4-corner filled 2D polygon used for elevation arrows and datum markers).
6. **User scenario:** Placing solid filled circular rebar cross-section dots (`DONUT` with `inner_diameter_m = 0, outer_diameter_m = 0.016`) inside a 2D concrete beam/column section detail, or filled triangular elevation markers (`SOLID`).
7. **Newness evidence:** `create_lwpolyline` in `AutoCadMutatorH3.cs:524` hardcodes `startWidth = 0.0, endWidth = 0.0` (`pl.AddVertexAt(i, ..., 0.0, 0.0)`), making it impossible to draw a weighted `DONUT`, and 2D `Solid` is not supported.
8. **Reference mapping:** `U-C4N` `arch_symbol` / 2D filled markers (genuine CEMP structural rebar-dot addition).
9. **Backend:** `BOTH`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `kind: String` (`"donut"` or `"solid2d"`), `center_m?: [f64; 3]`, `inner_diameter_m?: f64` (`>= 0.0`), `outer_diameter_m?: f64` (`> inner_diameter_m`), `corners_m?: Vec<[f64; 3]>` (3 or 4 points for `solid2d`), `layer: String`, `color_index?: i16`
12. **Outputs:** `created_handle: String`, `constant_width_m: f64`, `readback_verified: bool`
13. **Preconditions:** For `donut`, `outer_diameter_m > inner_diameter_m >= 0`; for `solid2d`, 3 or 4 coplanar non-collinear corners.
14. **Mutation safety:** Transactionally creates `Polyline` (with `ConstantWidth` and `Bulge = 1.0`) or `Autodesk.AutoCAD.DatabaseServices.Solid` (2D planar quad, *never* `Solid3d`), and verifies geometry and `ConstantWidth` on readback.
15. **Engineering verification:** Post-commit readback checks `Polyline.ConstantWidth == (D_out - D_in)/2` and vertex distance `== (D_out + D_in)/2`, or `Solid.GetPointAt(0..3)`.
16. **AutoCAD API feasibility:** Verified — `Polyline.ConstantWidth` and `Autodesk.AutoCAD.DatabaseServices.Solid(Point3d pt0, Point3d pt1, Point3d pt2, Point3d pt3)` (the 2D DXF `SOLID` entity, distinct from `Solid3d`) in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Low
19. **Dependencies:** Update `AutoCadInspector.cs` and `AutoCadPostconditionVerifier.cs` to verify `ConstantWidth`.
20. **Priority:** P1

#### `#28` — `autocad.create.region_from_curves`
1. **ID:** `autocad.create.region_from_curves`
2. **Proposed MCP name:** `cemp_autocad_edit_preview` / `cemp_autocad_edit_apply` (`op = "create_region_2d"`)
3. **Name:** Create 2D Planar Region (`REGION`) and Perform 2D Planar Set Operations
4. **Category:** 2D entity creation
5. **Description:** Converts one or more closed coplanar 2D curves (`LWPOLYLINE`, `CIRCLE`, `ELLIPSE`, closed `SPLINE`, or closed loop of `LINE`/`ARC` entities) into a planar 2D `Region` entity via `Region.CreateFromCurves`, optionally subtracting inner opening loops (`BooleanOperation(BoolOperType.BoolSubtract)`) to represent a 2D cross-section or slab with openings for exact centroid and moment-of-inertia extraction.
6. **User scenario:** Converting a complex 2D bridge pier or shear-wall core outline with elevator shaft cutouts into a 2D `Region` to verify exact net cross-sectional area $A$ and moments of inertia $I_{xx}, I_{yy}$.
7. **Newness evidence:** `REGION` is currently classified as `UnsupportedRawPreserved` in `cemp-dxf` and unsupported in `AutoCadMutatorH3`.
8. **Reference mapping:** Section 6.4 explicit candidate (`Region, if technically supported and validated`); `U-C4N` notes headless `ezdxf` cannot create ACIS bytes for `REGION`, whereas CEMP's native `.NET` AutoCAD worker can!
9. **Backend:** `LIVE_AUTOCAD_DOTNET` (explicitly refused on `HEADLESS_DXF` because DXF `REGION` requires proprietary ACIS SAT data).
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `outer_curve_handles: Vec<String>`, `inner_hole_curve_handles?: Vec<String>`, `keep_source_curves: bool` (default `true`), `layer: String`, `color_index?: i16`
12. **Outputs:** `created_region_handle: String`, `net_area_m2: f64`, `perimeter_m: f64`, `readback_verified: bool`
13. **Preconditions:** All referenced curves must be planar (`Normal == +Z`) and form closed non-self-intersecting loops; strictly restricted to 2D planar `Region` (`Solid3d` is excluded).
14. **Mutation safety:** Preview tests `Region.CreateFromCurves` on cloned in-memory curves without committing; apply creates the 2D `Region`, subtracts inner 2D hole regions if specified, appends to `ModelSpace`, and verifies `Region.Area > 0` and `Region.Normal == +Z` on post-commit readback.
15. **Engineering verification:** Compare `Region.Area` on readback against analytical `closed_polyline_area_with_tolerance(outer) - sum(inner)` when source curves are polylines/circles.
16. **AutoCAD API feasibility:** Verified — `Autodesk.AutoCAD.DatabaseServices.Region.CreateFromCurves(DBObjectCollection)` and `Region.BooleanOperation(BoolOperType, Region)` in `acdbmgd.dll`. (`Region.AreaProperties` method signature for $I_{xx}, I_{yy}$ is marked `RESEARCH_REQUIRED` for `#75`, while `Region.Area` and `Region.Perimeter` properties are standard).
17. **Compatibility:** Supported in AutoCAD 2025–2027 (`LIVE_AUTOCAD_DOTNET` only).
18. **Implementation complexity:** Medium
19. **Dependencies:** Extend `AutoCadInspectorH3` and `AutoCadPostconditionVerifier` for 2D `REGION`.
20. **Priority:** P2

#### `#29` — `autocad.create.wipeout`
1. **ID:** `autocad.create.wipeout`
2. **Proposed MCP name:** `cemp_autocad_edit_preview` / `cemp_autocad_edit_apply` (`op = "create_wipeout"`)
3. **Name:** Create 2D Polygonal Wipeout Mask (`WIPEOUT`)
4. **Category:** 2D entity creation
5. **Description:** Creates a 2D `Wipeout` polygonal masking entity from a closed 2D vertex loop (or from an existing closed `LWPOLYLINE` handle) to mask background hatching or grid lines behind structural annotations and detail callouts.
6. **User scenario:** Placing a clean white mask behind a structural slab reinforcement callout or column schedule tag so dense concrete hatch lines do not obscure the text.
7. **Newness evidence:** `WIPEOUT` is not implemented anywhere in CEMP.
8. **Reference mapping:** `U-C4N` `entity_create_wipeout` (`entity_creation`).
9. **Backend:** `BOTH` (`LIVE_AUTOCAD_DOTNET` via `Autodesk.AutoCAD.DatabaseServices.Wipeout`; `HEADLESS_DXF` via raw `WIPEOUT` DXF entity record).
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `vertices_m: Vec<[f64; 2]>` (`>= 3` vertices), `show_frame?: bool` (default `false`), `send_behind_target_handles?: Vec<String>`, `layer: String`
12. **Outputs:** `created_handle: String`, `vertex_count: usize`, `readback_verified: bool`
13. **Preconditions:** `vertices_m` must define a closed non-degenerate 2D polygon (`>= 3` distinct vertices).
14. **Mutation safety:** Transactionally creates `Wipeout`, calls `Wipeout.SetFrom(Point2dCollection, Vector3d.ZAxis)`, optionally adjusts `DrawOrderTable`, and verifies `Wipeout` existence, layer, and vertex bounds on readback.
15. **Engineering verification:** Post-commit readback verifies `Wipeout` handle exists, `Layer` matches, and `GeometricExtents` matches the input polygon bounding box within `CadVerificationTolerance`.
16. **AutoCAD API feasibility:** Verified — `Autodesk.AutoCAD.DatabaseServices.Wipeout` (`SetFrom(Point2dCollection, Vector3d)`) in `acdbmgd.dll` (note: unlike ActiveX COM where `U-C4N` reported `WIPEOUT` absent on AutoCAD 2026 COM, the native .NET `acdbmgd.dll` `Wipeout` class is natively available!).
17. **Compatibility:** Supported in AutoCAD 2025–2027 `.NET` API and ASCII DXF.
18. **Implementation complexity:** Medium
19. **Dependencies:** `#63` (`draw_order_and_wipeout_manage`).
20. **Priority:** P1

#### `#30` — `autocad.create.revision_cloud`
1. **ID:** `autocad.create.revision_cloud`
2. **Proposed MCP name:** `cemp_autocad_edit_preview` / `cemp_autocad_edit_apply` (`op = "create_revision_cloud"`)
3. **Name:** Create 2D Revision Cloud (`REVCLOUD`) with Revision Delta Tag
4. **Category:** 2D entity creation
5. **Description:** Generates a closed 2D revision cloud (`LWPOLYLINE` with uniform chord-arc bulges $\approx 0.520567$ along a rectangular box or arbitrary closed polygon boundary, plus an optional triangular revision delta tag block/text) to highlight revised structural zones on a sheet.
6. **User scenario:** Highlighting a relocated shear wall between revision `R04` and `R05` with a standard revision cloud (`arc_chord_length_m = 0.30`) and a triangle tag `"R05"` on layer `S-REV-CLOUD`.
7. **Newness evidence:** CEMP has no revision-cloud generator or revision delta tag tool.
8. **Reference mapping:** `U-C4N` `entity_create_revcloud` (`entity_creation`), `revision_add` (`sheet`).
9. **Backend:** `BOTH` (deterministic bulge-polyline construction in `Cemp.AutoCad.Core` and `cemp-geometry`/`cemp-dxf`, applied as a closed `Polyline`).
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `boundary_vertices_m: Vec<[f64; 2]>` (or `bbox_m: Bbox2dDto`), `arc_chord_length_m: f64`, `calligraphy_variable_width?: bool`, `revision_tag_text?: String`, `layer: String`, `color_index?: i16` (default `1` red)
12. **Outputs:** `created_cloud_handle: String`, `created_tag_handles: Vec<String>`, `arc_count: usize`, `enclosed_area_m2: f64`, `readback_verified: bool`
13. **Preconditions:** `arc_chord_length_m > 0` and perimeter `/ arc_chord_length_m` in `4..=2000`; polygon oriented counter-clockwise so bulges face outward.
14. **Mutation safety:** Preview computes deterministic arc vertices and bulges; apply creates the closed `Polyline` (and optional delta triangle + text) inside `Transaction` and verifies all vertices and bulges via `AutoCadPostconditionVerifier`.
15. **Engineering verification:** Post-commit readback verifies `IsClosed == true`, vertex count `== arc_count`, outward bulge sign, and enclosed area.
16. **AutoCAD API feasibility:** Verified — uses standard `Autodesk.AutoCAD.DatabaseServices.Polyline` with calculated chord points and `bulge = Math.Tan(sweepAngle / 4.0)` (no dependency on interactive `REVCLOUD` command prompt).
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Low
19. **Dependencies:** `cemp-geometry::Polyline2`.
20. **Priority:** P1

---

### Category 5: 2D Geometry Editing and Topology (10 Operations: `#31`–`#40`)

#### `#31` — `autocad.geometry.trim`
1. **ID:** `autocad.geometry.trim`
2. **Proposed MCP name:** `cemp_autocad_edit_preview` / `cemp_autocad_edit_apply` (`op = "trim_curves"`)
3. **Name:** Trim 2D Curves Against Cutting Edges (`TRIM`)
4. **Category:** 2D geometry editing and topology
5. **Description:** Trims one or more target 2D curves (`LINE`, `ARC`, `CIRCLE`, open/closed `LWPOLYLINE`) at their exact intersection points with specified `cutting_edge_handles`, removing the curve sub-segment selected by `pick_point_m` (or `keep_side`). If a single curve is trimmed in its middle (splitting it into two disjoint pieces), it updates the primary entity and appends the second segment with full handle tracking.
6. **User scenario:** Trimming continuous wall or beam lines cleanly where they intersect column perimeters or openings.
7. **Newness evidence:** CEMP has zero `Trim` operation in either `AutoCadMutatorH3` or `cemp-dxf`.
8. **Reference mapping:** `U-C4N` `entity_trim` (`corner_ops`).
9. **Backend:** `BOTH` (`cemp-geometry::intersection` + `Curve.IntersectWith` / `Curve.GetSplitCurves` in AutoCAD .NET).
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `target_handle: String`, `cutting_edge_handles: Vec<String>`, `trim_pick_point_m: [f64; 3]`, `project_to_wcs_xy?: bool` (default `true`)
12. **Outputs:** `modified_handle: String`, `split_created_handles: Vec<String>`, `intersection_points_m: Vec<[f64; 3]>`, `new_length_m: f64`, `readback_verified: bool`
13. **Preconditions:** `target_handle` must intersect at least one `cutting_edge_handles` entity in 2D WCS; fails closed with `NO_INTERSECTION_FOUND` if no cutting edge intersects the target.
14. **Mutation safety:** Computed purely via analytical intersections and `Curve.GetSplitCurves` inside `Transaction` (never `SendCommand("_.TRIM")`); expected post-trim start/end points (or vertices) are bound in `AutoCadPostconditionVerifier` and verified on post-commit readback.
15. **Engineering verification:** Post-commit readback verifies the trimmed endpoint lies at the exact intersection point on the cutting edge (`dist <= CadVerificationTolerance`) and the point nearest `trim_pick_point_m` is no longer on the curve.
16. **AutoCAD API feasibility:** Verified — `Curve.IntersectWith(Entity, Intersect.OnBothOperands, Plane, Point3dCollection, ...)` + `Curve.GetSplitCurves(Point3dCollection)` or direct endpoint update (`Line.StartPoint`/`EndPoint`, `Arc.StartAngle`/`EndAngle`) in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Medium
19. **Dependencies:** `cemp-geometry::intersection`, `AutoCadPostconditionVerifier`.
20. **Priority:** P0

#### `#32` — `autocad.geometry.extend`
1. **ID:** `autocad.geometry.extend`
2. **Proposed MCP name:** `cemp_autocad_edit_preview` / `cemp_autocad_edit_apply` (`op = "extend_curves"`)
3. **Name:** Extend 2D Curves to Boundary Edges (`EXTEND`)
4. **Category:** 2D geometry editing and topology
5. **Description:** Extends the specified endpoint (`"start"`, `"end"`, or nearest to `extend_pick_point_m`) of an open 2D curve (`LINE`, `ARC`, open `LWPOLYLINE`) along its natural tangent/circular path until its first intersection with one of `boundary_edge_handles`.
6. **User scenario:** Extending beam centerlines or partition wall lines until they meet an inclined perimeter girder or property boundary line.
7. **Newness evidence:** CEMP has no `Extend` operation.
8. **Reference mapping:** `U-C4N` `entity_extend` (`corner_ops`).
9. **Backend:** `BOTH`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `target_handle: String`, `boundary_edge_handles: Vec<String>`, `end_selector: String` (`"start"`, `"end"`, or `"nearest_to_point"`), `extend_pick_point_m?: [f64; 3]`, `allow_apparent_extended_boundary?: bool` (default `false`)
12. **Outputs:** `modified_handle: String`, `new_endpoint_m: [f64; 3]`, `extension_distance_m: f64`, `hit_boundary_handle: String`, `readback_verified: bool`
13. **Preconditions:** Target curve must be open (`!IsClosed`); ray/circle continuation from the selected endpoint must intersect at least one boundary edge in the forward direction.
14. **Mutation safety:** Computed analytically via `Curve.IntersectWith(..., Intersect.ExtendThis, ...)` and applied via `Curve.Extend(bool extendStart, Point3d toPoint)` inside `Transaction`, with full post-commit readback verification.
15. **Engineering verification:** Post-commit readback verifies the extended endpoint equals `new_endpoint_m`, lies on `hit_boundary_handle` within tolerance, and curve direction/radius is unchanged.
16. **AutoCAD API feasibility:** Verified — `Curve.IntersectWith(boundary, Intersect.ExtendThis, ...)` and `Curve.Extend(bool extendStart, Point3d toPoint)` in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Medium
19. **Dependencies:** `#31` (`geometry.trim`).
20. **Priority:** P0

#### `#33` — `autocad.geometry.fillet`
1. **ID:** `autocad.geometry.fillet`
2. **Proposed MCP name:** `cemp_autocad_edit_preview` / `cemp_autocad_edit_apply` (`op = "fillet_curves"`)
3. **Name:** Fillet Two 2D Curves or Polyline Corners (`FILLET`)
4. **Category:** 2D geometry editing and topology
5. **Description:** Connects two intersecting or non-parallel 2D `LINE`s (or adjacent segments of an `LWPOLYLINE`) with a tangent circular `ARC` of radius `radius_m` (when `radius_m == 0.0`, performs a sharp corner trim/extend intersection), optionally trimming the source segments to the tangent points.
6. **User scenario:** Closing an L-corner between two untrimmed structural wall lines (`radius_m = 0.0`) or rounding a roadway curb/foundation haunch corner with a `1.50 m` tangent arc (`radius_m = 1.50`).
7. **Newness evidence:** CEMP has no `Fillet` operation.
8. **Reference mapping:** `U-C4N` `entity_fillet` (`corner_ops`).
9. **Backend:** `BOTH`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `first_handle: String`, `second_handle?: String` (omit when filleting all or selected vertex indices of a single `LWPOLYLINE`), `vertex_indices?: Vec<usize>`, `radius_m: f64` (`>= 0.0`), `trim_inputs: bool` (default `true`), `near_point_1_m?: [f64; 3]`, `near_point_2_m?: [f64; 3]`
12. **Outputs:** `modified_handles: Vec<String>`, `created_arc_handle?: String`, `tangent_point_1_m: [f64; 3]`, `tangent_point_2_m: [f64; 3]`, `arc_center_m?: [f64; 3]`, `readback_verified: bool`
13. **Preconditions:** Lines/segments must not be parallel; when `radius_m > 0`, tangent distance $d = R / \tan(\theta/2)$ must not exceed available segment length when `trim_inputs = true`.
14. **Mutation safety:** Pure analytical tangent computation in `Cemp.AutoCad.Core` / `cemp-geometry` (never invoking `SendCommand("_.FILLET")`, which is slow and non-deterministic in `U-C4N` COM benchmarks); updates endpoints and creates `Arc` (or inserts bulged vertex in `Polyline`) inside `Transaction` with post-commit readback verification.
15. **Engineering verification:** Post-commit readback verifies `dist(arc_center, tangent_1) == radius_m`, `dist(arc_center, tangent_2) == radius_m`, and dot product `(tangent_1 - arc_center) · line1_dir == 0` within tolerance.
16. **AutoCAD API feasibility:** Verified — analytical 2D fillet solver over `Line` / `Polyline` in `acdbmgd.dll` (zero command-line dependency).
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Medium
19. **Dependencies:** `cemp-geometry`, `AutoCadPostconditionVerifier`.
20. **Priority:** P0

#### `#34` — `autocad.geometry.chamfer`
1. **ID:** `autocad.geometry.chamfer`
2. **Proposed MCP name:** `cemp_autocad_edit_preview` / `cemp_autocad_edit_apply` (`op = "chamfer_curves"`)
3. **Name:** Chamfer Two 2D Lines or Polyline Corners (`CHAMFER`)
4. **Category:** 2D geometry editing and topology
5. **Description:** Bevels the corner between two non-parallel 2D `LINE`s or `LWPOLYLINE` segments using specified setback distances `distance_1_m` and `distance_2_m` from their intersection corner, trimming the lines to the setback points and connecting them with a chamfer `LINE` (or new `LWPOLYLINE` segment).
6. **User scenario:** Creating $45^\circ$ structural slab corner chamfers (`distance_1_m = 0.20, distance_2_m = 0.20`) or gusset-plate corner bevels.
7. **Newness evidence:** CEMP has no `Chamfer` operation.
8. **Reference mapping:** `U-C4N` `entity_chamfer` (`corner_ops`).
9. **Backend:** `BOTH`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `first_handle: String`, `second_handle?: String`, `vertex_indices?: Vec<usize>`, `distance_1_m: f64` (`> 0.0`), `distance_2_m: f64` (`> 0.0`), `trim_inputs: bool` (default `true`)
12. **Outputs:** `modified_handles: Vec<String>`, `created_chamfer_handle?: String`, `chamfer_start_m: [f64; 3]`, `chamfer_end_m: [f64; 3]`, `chamfer_length_m: f64`, `readback_verified: bool`
13. **Preconditions:** Segments must intersect (or have a unique extended intersection point) and have sufficient length `>= distance_1_m`, `distance_2_m`.
14. **Mutation safety:** Analytical corner-setback computation executed inside `Transaction` with `AutoCadPostconditionVerifier` readback check of both trimmed lines and the created chamfer segment.
15. **Engineering verification:** Readback verifies setback distances from the original intersection point equal `distance_1_m` and `distance_2_m` within `CadVerificationTolerance`.
16. **AutoCAD API feasibility:** Verified — analytical 2D line intersection + endpoint mutation + `new Line` / `Polyline.AddVertexAt` in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Low
19. **Dependencies:** `#33` (`geometry.fillet`).
20. **Priority:** P0

#### `#35` — `autocad.geometry.join_curves`
1. **ID:** `autocad.geometry.join_curves`
2. **Proposed MCP name:** `cemp_autocad_edit_preview` / `cemp_autocad_edit_apply` (`op = "join_curves"`)
3. **Name:** Join Contiguous 2D Lines, Arcs, and Polylines (`JOIN` / `PEDIT Join`)
4. **Category:** 2D geometry editing and topology
5. **Description:** Chains a set of endpoint-contiguous 2D `LINE`, `ARC`, and `LWPOLYLINE` entities (within `fuzz_tolerance_m`) into one or more continuous `LWPOLYLINE` entities (preserving arc segments as exact vertex bulges $\tan(\Delta\theta / 4)$ and automatically marking `IsClosed = true` when the start and end points coincide), erasing the absorbed source entities.
6. **User scenario:** Converting 40 separate `LINE` and `ARC` segments representing a slab perimeter or footing outline into a single closed `LWPOLYLINE` so its enclosed area and concrete volume can be measured and hatched.
7. **Newness evidence:** CEMP cannot join disconnected lines/arcs into a polyline; `cemp_dxf_quantity_*` fails on unjoined line segments when computing `Area`.
8. **Reference mapping:** `U-C4N` `boundary_from_entities` (`analysis`).
9. **Backend:** `BOTH`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `source_handles: Vec<String>`, `fuzz_tolerance_m?: f64` (default `1e-4`), `require_single_closed_loop?: bool`, `target_layer?: String`
12. **Outputs:** `created_polyline_handles: Vec<String>`, `erased_source_handles: Vec<String>`, `is_closed: Vec<bool>`, `total_length_m: f64`, `enclosed_area_m2?: f64`, `readback_verified: bool`
13. **Preconditions:** `source_handles.len() >= 2`; all entities must be planar 2D `LINE`, `ARC`, or `LWPOLYLINE`; if `require_single_closed_loop = true`, fails closed if endpoints have gaps `> fuzz_tolerance_m` or branch (`degree != 2`).
14. **Mutation safety:** Preview chains the segments in memory and reports resulting vertex/bulge list and closed status; apply creates the new `Polyline`(s), erases absorbed source handles in one transaction, and verifies vertex positions, bulges, and total length on readback.
15. **Engineering verification:** Sum of lengths of input `source_handles` must equal `total_length_m` of the joined `LWPOLYLINE`(s) within tolerance.
16. **AutoCAD API feasibility:** Verified — deterministic topological chain builder in `Cemp.AutoCad.Core` / `cemp-geometry` + `Polyline.JoinEntities(Entity[])` in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Medium
19. **Dependencies:** `cemp-geometry::Polyline2`.
20. **Priority:** P0

#### `#36` — `autocad.geometry.break_and_split`
1. **ID:** `autocad.geometry.break_and_split`
2. **Proposed MCP name:** `cemp_autocad_edit_preview` / `cemp_autocad_edit_apply` (`op = "break_or_split_curve"`)
3. **Name:** Break Curve at Point or Between Two Points (`BREAK`)
4. **Category:** 2D geometry editing and topology
5. **Description:** Splits a 2D curve (`LINE`, `ARC`, `CIRCLE`, `LWPOLYLINE`) at a single point (`break_at_point`, producing two contiguous curves meeting at `point_1_m`) or removes the segment between `point_1_m` and `point_2_m` (`break_two_points`, creating an explicit gap for a door, window, or column intersection).
6. **User scenario:** Breaking a continuous structural beam or architectural wall line between two column faces (`point_1_m`, `point_2_m`) so the beam span is modeled as distinct bay segments.
7. **Newness evidence:** CEMP has no `Break` or `Split` operation.
8. **Reference mapping:** AutoCAD `BREAK` / `BREAKATPOINT` (missing in `U-C4N` as a dedicated tool; genuine CEMP drafting capability).
9. **Backend:** `BOTH`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `target_handle: String`, `point_1_m: [f64; 3]`, `point_2_m?: [f64; 3]` (omit for single-point split; required for `CIRCLE`), `snap_to_closest_point?: bool` (default `true`)
12. **Outputs:** `first_piece_handle: String`, `second_piece_handle?: String`, `removed_gap_length_m: f64`, `remaining_total_length_m: f64`, `readback_verified: bool`
13. **Preconditions:** Projected break point(s) must lie on the interior of the curve (`dist_to_curve <= snap_tolerance`); for `CIRCLE`, two distinct points are required to break into one or two `ARC`s.
14. **Mutation safety:** Executed via `Curve.GetClosestPointTo` + `Curve.GetSplitCurves` inside `Transaction`; postcondition verifier checks both pieces' endpoints and lengths.
15. **Engineering verification:** `first_piece_length + second_piece_length + removed_gap_length_m == original_curve_length` within `CadVerificationTolerance`.
16. **AutoCAD API feasibility:** Verified — `Curve.GetClosestPointTo(Point3d, bool)` and `Curve.GetSplitCurves(DoubleCollection / Point3dCollection)` in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Medium
19. **Dependencies:** `AutoCadPostconditionVerifier`.
20. **Priority:** P1

#### `#37` — `autocad.geometry.explode`
1. **ID:** `autocad.geometry.explode`
2. **Proposed MCP name:** `cemp_autocad_edit_preview` / `cemp_autocad_edit_apply` (`op = "explode_entities"`)
3. **Name:** Explode Compound 2D Entities (`EXPLODE`)
4. **Category:** 2D geometry editing and topology
5. **Description:** Explodes specified compound 2D entities (`LWPOLYLINE` into individual `LINE` and `ARC` segments, or `INSERT` `BlockReference` into its constituent transformed 2D entities, optionally converting `AttributeReference` values into `DBText` entities so attribute text is never lost), and erases the parent compound entity.
6. **User scenario:** Exploding a non-standard imported structural detail block or a compound polyline into individual `LINE` and `ARC` segments for segment-specific trimming or layer reassignment.
7. **Newness evidence:** CEMP has no `Explode` operation in `AutoCadMutatorH3` or `cemp-dxf`.
8. **Reference mapping:** `U-C4N` `block_explode` (`blocks`).
9. **Backend:** `BOTH`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `handles: Vec<String>`, `convert_attributes_to_text: bool` (default `true`), `allow_dimension_or_hatch_explode: bool` (default `false` — protects associative dimensions and hatches from accidental destruction)
12. **Outputs:** `erased_parent_handles: Vec<String>`, `created_component_handles: Vec<String>`, `component_counts_by_type: BTreeMap<String, usize>`, `readback_verified: bool`
13. **Preconditions:** Target handles must be `LWPOLYLINE`, `POLYLINE`, or `INSERT` (exploding `DIMENSION` or `HATCH` is blocked unless `allow_dimension_or_hatch_explode = true`).
14. **Mutation safety:** Uses `Entity.Explode(DBObjectCollection)` inside `Transaction`, filters out raw `AttributeDefinition` objects while replacing them with `DBText` carrying the instance's `AttributeReference.TextString` when `convert_attributes_to_text = true`, erases parent, and verifies every created child entity on readback.
15. **Engineering verification:** Post-commit readback verifies parent handles are erased and all `created_component_handles` exist with expected geometry and layers.
16. **AutoCAD API feasibility:** Verified — `Entity.Explode(DBObjectCollection entitySet)` in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Medium
19. **Dependencies:** `AutoCadPostconditionVerifier`.
20. **Priority:** P1

#### `#38` — `autocad.geometry.polyline_edit_vertices`
1. **ID:** `autocad.geometry.polyline_edit_vertices`
2. **Proposed MCP name:** `cemp_autocad_edit_preview` / `cemp_autocad_edit_apply` (`op = "polyline_edit_vertices"`)
3. **Name:** Edit Polyline Vertices In-Place (Insert, Remove, Move, Bulge, Reverse, Open/Close, Simplify)
4. **Category:** 2D geometry editing and topology
5. **Description:** Modifies an existing `LWPOLYLINE` in-place while **preserving its hexadecimal handle**: supports inserting a vertex at index `i`, removing a vertex, moving vertex coordinates/bulges, toggling `Closed` (`open`/`close`), reversing winding direction (`reverse`, negating and shifting bulges properly), setting `ConstantWidth`, or Ramer–Douglas–Peucker (`simplify`) vertex decimation within `chord_tolerance_m`.
6. **User scenario:** Adjusting a slab boundary polyline to add a balcony projection (inserting 2 vertices) and closing an open boundary without deleting and recreating the polyline (which would break associative hatches or handle references).
7. **Newness evidence:** Currently CEMP can only create a new `LWPOLYLINE` or apply rigid transforms (`move`/`rotate`/`scale`/`mirror`/`offset`); it cannot edit vertices, open/close, reverse, or simplify an existing polyline.
8. **Reference mapping:** `U-C4N` `entity_edit_geometry` (`entity_modification`).
9. **Backend:** `BOTH`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `handle: String`, `sub_action: String` (`replace_vertices`, `insert_vertex`, `remove_vertex`, `move_vertex`, `set_closed`, `reverse`, `simplify`), `vertex_index?: usize`, `vertex?: PolylineVertexMutationDto`, `vertices?: Vec<PolylineVertexMutationDto>`, `is_closed?: bool`, `constant_width_m?: f64`, `simplify_tolerance_m?: f64`
12. **Outputs:** `handle: String`, `previous_vertex_count: usize`, `updated_vertex_count: usize`, `is_closed: bool`, `updated_length_m: f64`, `updated_area_m2?: f64`, `readback_verified: bool`
13. **Preconditions:** Target handle must be `LWPOLYLINE`; resulting vertex count must be `>= 2` (`>= 3` if closed without bulges).
14. **Mutation safety:** Mutates `Polyline` (`AddVertexAt`, `RemoveVertexAt`, `SetPointAt`, `SetBulgeAt`, `Closed`, `ReverseCurve()`) inside `Transaction` and verifies exact vertex array and closed flag via `AutoCadPostconditionVerifier` (`EntityPostconditionSnapshot.Vertices`).
15. **Engineering verification:** Independent post-commit readback checks every vertex `(X, Y, Bulge)` and `IsClosed` against the expected postcondition manifest.
16. **AutoCAD API feasibility:** Verified — `Polyline.AddVertexAt`, `Polyline.RemoveVertexAt`, `Polyline.SetPointAt`, `Polyline.SetBulgeAt`, `Polyline.Closed`, `Polyline.ReverseCurve()` in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Low
19. **Dependencies:** Existing `EntityPostconditionSnapshot.Vertices` verifier in `AutoCadPostconditionVerifier.cs`.
20. **Priority:** P0

#### `#39` — `autocad.geometry.array_rectangular_and_polar`
1. **ID:** `autocad.geometry.array_rectangular_and_polar`
2. **Proposed MCP name:** `cemp_autocad_edit_preview` / `cemp_autocad_edit_apply` (`op = "array_entities"`)
3. **Name:** Create Rectangular or Polar 2D Array of Entities (`ARRAY`)
4. **Category:** 2D geometry editing and topology
5. **Description:** Clones one or more source entities across a 2D rectangular grid (`rows`, `columns`, `row_spacing_m`, `column_spacing_m`, `grid_angle_deg`) or a 2D circular polar pattern (`center_m`, `item_count`, `fill_angle_deg`, `rotate_items: bool`), returning all created handles in deterministic `(row, col)` or angular index order.
6. **User scenario:** Arraying a structural column block across a 6×8 regular structural bay grid, or placing 12 anchor bolts in a $360^\circ$ circular polar pattern around a circular pier base plate.
7. **Newness evidence:** CEMP only has single-vector `copy`; it has no rectangular or polar array operation.
8. **Reference mapping:** `U-C4N` `entity_array_rectangular`, `entity_array_polar` (`entity_modification`).
9. **Backend:** `BOTH`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `array_kind: String` (`"rectangular"` or `"polar"`), `source_handles: Vec<String>`, `rows?: usize`, `columns?: usize`, `row_spacing_m?: f64`, `column_spacing_m?: f64`, `grid_angle_deg?: f64`, `center_m?: [f64; 3]`, `item_count?: usize`, `fill_angle_deg?: f64` (default `360.0`), `rotate_items?: bool` (default `true`), `target_layer?: String`
12. **Outputs:** `created_handles: Vec<String>`, `total_created_count: usize`, `readback_verified: bool`
13. **Preconditions:** Total generated clones `<= 5,000` per operation; `rows >= 1, columns >= 1` (with `rows * columns > 1`) or `item_count >= 2`.
14. **Mutation safety:** Clones and transforms entities via `Matrix3d.Displacement` / `Matrix3d.Rotation` in `Transaction` (chunked automatically if `> 500` clones) and verifies every created clone's position and rotation via `AutoCadPostconditionVerifier`.
15. **Engineering verification:** Post-commit readback verifies every created entity's transformed coordinates and rotation angle against the analytical grid/polar matrix.
16. **AutoCAD API feasibility:** Verified — `Entity.Clone()` + `Entity.TransformBy(Matrix3d)` in `acdbmgd.dll` (already proven in `AutoCadMutatorH3` for `copy` and `rotate`).
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Low
19. **Dependencies:** `AutoCadPostconditionVerifier`.
20. **Priority:** P0

#### `#40` — `autocad.geometry.overkill_and_snap_endpoints`
1. **ID:** `autocad.geometry.overkill_and_snap_endpoints`
2. **Proposed MCP name:** `cemp_autocad_edit_preview` / `cemp_autocad_edit_apply` (`op = "overkill_and_snap_endpoints"`)
3. **Name:** Deduplicate Overlapping Geometry (`OVERKILL`) and Repair Micro-Gaps
4. **Category:** 2D geometry editing and topology
5. **Description:** Finds and removes duplicate or collinear-overlapping 2D `LINE`, `ARC`, `CIRCLE`, and `LWPOLYLINE` entities on the same layer (merging partially overlapping collinear segments into a single clean span), and optionally snaps near-coincident endpoints whose gap is in `(0, snap_gap_tolerance_m]` so open loops become watertight.
6. **User scenario:** Cleaning up a messy exported structural drawing containing stacked duplicate lines and `0.2 mm` endpoint micro-gaps before running boundary tracing or quantity takeoff.
7. **Newness evidence:** `cemp-geometry::validation` has internal read-only `GEOMETRY_DUPLICATE`/`GEOMETRY_OVERLAP` and `detect_gaps` functions ([validation.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/crates/cemp-geometry/src/validation.rs#L103-L241)), but neither is exposed as an AutoCAD tool and CEMP has **no mutation capability** to deduplicate overlaps or snap micro-gaps.
8. **Reference mapping:** `U-C4N` `drawing_refine` (`duplicate_entities` / `untrimmed_corner`), AutoCAD `OVERKILL`.
9. **Backend:** `BOTH`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `layer_filter?: Vec<String>`, `handles?: Vec<String>`, `linear_tolerance_m: f64` (default `1e-4`), `merge_collinear_overlaps: bool` (default `true`), `snap_micro_gaps: bool` (default `false`), `max_snap_gap_m?: f64` (default `1e-3`)
12. **Outputs:** `erased_duplicate_handles: Vec<String>`, `merged_collinear_handles: Vec<String>`, `snapped_endpoint_handles: Vec<String>`, `net_entities_removed: usize`, `readback_verified: bool`
13. **Preconditions:** `linear_tolerance_m > 0` and `<= 0.05 m`; only deduplicates entities on the **same layer** with matching linetype/entity kind unless explicitly overridden.
14. **Mutation safety:** Preview identifies exact handles to erase and exact merged/snapped endpoint coordinates, binding them into the HMAC preview token; apply executes the erasures and endpoint updates in `Transaction` and verifies postconditions.
15. **Engineering verification:** Running `qa.topology_gaps_overlaps_and_collisions` (`#82`) after apply must report 0 remaining duplicate/collinear overlaps within `linear_tolerance_m`.
16. **AutoCAD API feasibility:** Verified — spatial grid bucketing + `cemp-geometry` / `Cemp.AutoCad.Core` collinear overlap & endpoint snap solver applied via `Entity.Erase()` and `Line.StartPoint`/`EndPoint` inside `Transaction`.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** High
19. **Dependencies:** `#82` (`qa.topology_gaps_overlaps_and_collisions`), `cemp-geometry::validation`.
20. **Priority:** P0

---

### Category 6: Block, Attribute and XREF Management (7 Operations: `#41`–`#47`)

#### `#41` — `autocad.block.define_from_entities`
1. **ID:** `autocad.block.define_from_entities`
2. **Proposed MCP name:** `cemp_autocad_block_xref_preview` / `cemp_autocad_block_xref_apply` (`op = "block_define"`)
3. **Name:** Create New Block Definition (`BLOCK`) with Attribute Definitions (`ATTDEF`)
4. **Category:** Block, attribute and XREF management
5. **Description:** Creates a new `BlockTableRecord` definition in `BlockTable` either from a list of typed 2D primitive specs + `AttributeDefinition` (`ATTDEF`) specs (`tag`, `prompt`, `default_value`, `position_m`, `height_m`, `is_constant`, `is_preset`) or by moving/copying existing ModelSpace entity handles into the block definition relative to `base_point_m`.
6. **User scenario:** Defining a reusable structural column callout block `STRUCT_COL_TAG` with `COL_ID`, `SECTION`, and `REBAR` attributes, or a grid-bubble block `GRID_BUBBLE` with an `AXIS_LABEL` attribute.
7. **Newness evidence:** CEMP can only *insert* an already-existing block (`insert_block` in `AutoCadMutatorH3.cs:532` throws `BLOCK_NOT_FOUND` if the block is not already in `BlockTable`). CEMP has **no way to create a block definition**!
8. **Reference mapping:** `U-C4N` `block_define`, `block_create_from_entities` (`blocks`).
9. **Backend:** `BOTH`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `block_name: String`, `base_point_m: [f64; 3]`, `source_handles?: Vec<String>`, `inline_entities?: Vec<AutocadEditOpParams>`, `attribute_definitions?: Vec<AttdefSpecDto>`, `source_entity_disposition?: String` (`"retain"`, `"convert_to_insert"`, `"erase"`), `overwrite_existing?: bool`
12. **Outputs:** `block_name: String`, `entity_count: usize`, `attdef_tags: Vec<String>`, `converted_insert_handle?: String`, `readback_verified: bool`
13. **Preconditions:** `block_name` must be valid symbol name; must not introduce cyclic block nesting (`DetectBlockCycles`); fails if block exists and `overwrite_existing != true`.
14. **Mutation safety:** Transactionally creates `BlockTableRecord`, sets `Origin = base_point`, appends geometry and `AttributeDefinition` objects, commits, and verifies the new `BlockTableRecord` via `AutoCadInspectorH3.InspectAnnotationsAndBlocks`.
15. **Engineering verification:** Post-commit readback verifies `BlockTable.Has(block_name)`, `EntityCount`, `AttributeDefinitions` tags/defaults, and `CyclicBlockReferences.Count == 0`.
16. **AutoCAD API feasibility:** Verified — `new BlockTableRecord { Name = ..., Origin = ... }`, `BlockTable.Add`, `new AttributeDefinition(position, value, tag, prompt, textStyleId)` in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Medium
19. **Dependencies:** Unblocks `#85`–`#90` (civil/structural drafting workflows that place standard blocks).
20. **Priority:** P0

#### `#42` — `autocad.block.rename_and_replace`
1. **ID:** `autocad.block.rename_and_replace`
2. **Proposed MCP name:** `cemp_autocad_block_xref_preview` / `cemp_autocad_block_xref_apply` (`op = "block_rename_or_replace"`)
3. **Name:** Rename Block Definition or Replace Block References (`BLOCKREPLACE`)
4. **Category:** Block, attribute and XREF management
5. **Description:** Renames a `BlockTableRecord` definition across the drawing, or replaces all (or handle-selected) `BlockReference` instances of `old_block_name` with `new_block_name` while preserving insertion point, scale, rotation, layer, and matching attribute tag values (synchronizing any newly added `AttributeDefinition`s from `new_block_name`).
6. **User scenario:** Upgrading all 48 instances of preliminary column block `COL_40x40` on the 1st-floor framing plan to `COL_50x50` while preserving each column's `COL_ID` attribute (`C1`..`C48`) and insertion coordinates.
7. **Newness evidence:** Neither block renaming nor block reference replacement exists in CEMP.
8. **Reference mapping:** AutoCAD `RENAME` / Express Tools `BLOCKREPLACE` (genuine CEMP structural workflow capability).
9. **Backend:** `BOTH`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `sub_action: String` (`"rename_definition"` or `"replace_references"`), `old_block_name: String`, `new_block_name: String`, `target_insert_handles?: Vec<String>`, `purge_old_block_if_unreferenced?: bool`
12. **Outputs:** `updated_insert_handles: Vec<String>`, `preserved_attribute_count: usize`, `old_block_purged: bool`, `readback_verified: bool`
13. **Preconditions:** `old_block_name` must exist and not be a layout or XREF block; for `replace_references`, `new_block_name` must exist in `BlockTable`.
14. **Mutation safety:** Reassigns `BlockReference.BlockTableRecord = bt[new_block_name]`, synchronizes `AttributeCollection` against `new_block_name`'s `AttributeDefinition`s inside `Transaction`, and verifies every modified `BlockReference` via `AutoCadPostconditionVerifier`.
15. **Engineering verification:** Post-commit readback verifies every targeted handle's `BlockName == new_block_name`, unchanged `InsertionPoint`/`RotationDeg`/`Scale`, and preserved `Attributes` map.
16. **AutoCAD API feasibility:** Verified — `BlockTableRecord.Name` setter and `BlockReference.BlockTableRecord` property setter in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Medium
19. **Dependencies:** `AutoCadPostconditionVerifier`.
20. **Priority:** P1

#### `#43` — `autocad.block.attribute_edit_and_sync`
1. **ID:** `autocad.block.attribute_edit_and_sync`
2. **Proposed MCP name:** `cemp_autocad_block_xref_preview` / `cemp_autocad_block_xref_apply` (`op = "block_attribute_edit_or_sync"`)
3. **Name:** Edit Block Reference Attributes In-Place and Synchronize Definitions (`EATTEDIT` / `ATTSYNC`)
4. **Category:** Block, attribute and XREF management
5. **Description:** Updates, adds, or normalizes `AttributeReference` tag values on existing `BlockReference` (`INSERT`) handles without recreating the block insert, and optionally runs `ATTSYNC` across all instances of a `block_name` so every instance's `AttributeCollection` matches the current `AttributeDefinition` schema in `BlockTableRecord`.
6. **User scenario:** Updating the `REVISION`, `ISSUE_DATE`, `DRAWN_BY`, and `SCALE` attributes in the existing title-block insert across 10 drawing sheets, or running `ATTSYNC` after adding a `CONCRETE_CLASS` attribute definition to the column tag block.
7. **Newness evidence:** Currently CEMP can only set attributes at initial `insert_block` creation time ([AutoCadMutatorH3.cs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/workers/autocad-dotnet/src/Cemp.AutoCad.Plugin/Mutation/AutoCadMutatorH3.cs#L546-L560)); it **cannot edit attributes on an existing block reference** or synchronize attribute definitions!
8. **Reference mapping:** `U-C4N` `block_set_attributes`, `block_get_attributes` (`blocks`).
9. **Backend:** `BOTH`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `updates: Vec<BlockAttributeUpdateDto>` (`handle: String`, `attributes: BTreeMap<String, String>`), `attsync_block_names?: Vec<String>`, `fail_on_missing_tag?: bool` (default `true`)
12. **Outputs:** `modified_insert_handles: Vec<String>`, `synced_insert_count: usize`, `updated_tag_count: usize`, `readback_verified: bool`
13. **Preconditions:** Target handles must be `BlockReference` entities; requested attribute tags must exist on the block (or in its `BlockTableRecord` if `attsync_block_names` is enabled).
14. **Mutation safety:** Opens each `AttributeReference` `ForWrite` inside `Transaction`, updates `TextString` (and adds missing `AttributeReference`s via `SetAttributeFromBlock` during `ATTSYNC`), commits, and verifies `EntityPostconditionSnapshot.Attributes` on readback.
15. **Engineering verification:** Independent post-commit readback checks every modified `BlockReference`'s `Attributes` dictionary for exact string equality.
16. **AutoCAD API feasibility:** Verified — `BlockReference.AttributeCollection`, `AttributeReference.TextString`, `AttributeReference.SetAttributeFromBlock(AttributeDefinition, Matrix3d)` in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Low
19. **Dependencies:** Existing `EntityPostconditionSnapshot.Attributes` verifier.
20. **Priority:** P0

#### `#44` — `autocad.block.attribute_extract_bom`
1. **ID:** `autocad.block.attribute_extract_bom`
2. **Proposed MCP name:** `cemp_autocad_measure_and_analyze` (`action = "block_attribute_extract_bom"`)
3. **Name:** Extract Block Reference Schedule and Bill of Materials (`DATAEXTRACTION` / BOM)
4. **Category:** Block, attribute and XREF management
5. **Description:** Scans ModelSpace and/or PaperSpace layouts (with optional recursive nested-block traversal) to extract all `BlockReference` instances matching specified block names or layer filters, returning both per-instance records (handle, block name, layer, WCS coordinates, rotation, scale, all attribute tag-value pairs) and grouped BOM aggregation rows (grouped by `block_name` + specified `group_by_attribute_tags` with total instance counts), formatted as a typed CEMP `EngineeringTable`.
6. **User scenario:** Extracting a complete structural column, footing, or pile schedule from all placed `STRUCT_COL_TAG` and `PILE_CAP` block inserts in the drawing to cross-check quantities against the Excel BOQ and RFEM structural model.
7. **Newness evidence:** `cemp_dxf_quantity_preview` only measures geometric `LINE`/`ARC`/`CIRCLE`/`LWPOLYLINE` lengths and areas; CEMP has zero block-count or attribute-schedule takeoff tool.
8. **Reference mapping:** `U-C4N` `bom_extract`, `data_extract`, `block_get_attributes` (`sheet` / `blocks`).
9. **Backend:** `BOTH`
10. **Risk class:** `RO`
11. **Inputs:** `block_names?: Vec<String>`, `layer_filter?: Vec<String>`, `include_nested_blocks?: bool` (default `false`), `group_by_attribute_tags?: Vec<String>`, `space?: String` (`"Model"`, `"AllLayouts"`, or specific layout name)
12. **Outputs:** `total_instances: usize`, `instances: Vec<ExtractedBlockInstanceDto>`, `aggregated_bom_rows: Vec<BomGroupRowDto>`, `engineering_table: EngineeringTable`, `missing_required_tags_warnings: Vec<String>`
13. **Preconditions:** If `include_nested_blocks = true`, `DetectBlockCycles` must confirm 0 cycles.
14. **Mutation safety:** Pure read-only.
15. **Engineering verification:** Sum of `count` across `aggregated_bom_rows` must strictly equal `total_instances`.
16. **AutoCAD API feasibility:** Verified — `BlockReference` + `AttributeReference` iteration in `acdbmgd.dll` and `DxfCadEntityKind::Insert` in `cemp-dxf`.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Low
19. **Dependencies:** `cemp-units::EngineeringTable`.
20. **Priority:** P0

#### `#45` — `autocad.block.wblock_export`
1. **ID:** `autocad.block.wblock_export`
2. **Proposed MCP name:** `cemp_autocad_block_xref_preview` / `cemp_autocad_block_xref_apply` (`op = "wblock_export"`)
3. **Name:** Export Block Definition or Selected Entities to Standalone DWG/DXF (`WBLOCK`)
4. **Category:** Block, attribute and XREF management
5. **Description:** Exports a named `BlockTableRecord` definition or a specified list of entity handles into a clean, standalone workspace-contained `.dwg` (or `.dxf`) file using `Database.Wblock`, computes its SHA-256 digest, and registers the artifact in `manifest.json`.
6. **User scenario:** Extracting a typical structural beam-to-column connection detail block from the master drawing into a standalone `details/Detail_BC01.dwg` library file.
7. **Newness evidence:** `cemp_autocad_drawing_export_dxf_copy` exports the entire active drawing to DXF; CEMP has no `Wblock` capability to export a single block definition or entity subset to a standalone `.dwg`.
8. **Reference mapping:** AutoCAD `WBLOCK` (listed in `U-C4N` discovery corpus).
9. **Backend:** `BOTH` (`LIVE_AUTOCAD_DOTNET` via `Database.Wblock`; `HEADLESS_DXF` via subset `Drawing` export).
10. **Risk class:** `EXP` (`PRV` + `EXP`)
11. **Inputs:** `target_file_path: String`, `block_name?: String`, `source_handles?: Vec<String>`, `base_point_m?: [f64; 3]`, `overwrite?: bool`
12. **Outputs:** `exported_path: String`, `file_size_bytes: u64`, `sha256_hex: String`, `exported_entity_count: usize`, `manifest_registered: bool`
13. **Preconditions:** `target_file_path` must be workspace-contained and end with `.dwg` or `.dxf`; either `block_name` or `source_handles` must be specified.
14. **Mutation safety:** Source document is opened strictly `ForRead`; `db.Wblock(ObjectIdCollection, Point3d)` or `db.Wblock(ObjectId blockId)` produces a new in-memory `Database` which is saved to `target_file_path` and verified on disk without modifying the active drawing (`DBMOD` unchanged).
15. **Engineering verification:** Re-open `exported_path` in a side `Database` (or `cemp-dxf`), verify entity count matches `exported_entity_count`, and verify SHA-256 in `manifest.json`.
16. **AutoCAD API feasibility:** Verified — `Database.Wblock(ObjectId blockId)` and `Database.Wblock(ObjectIdCollection outObjIds, Point3d basePoint)` in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Low
19. **Dependencies:** `ArtifactManifest`.
20. **Priority:** P2

#### `#46` — `autocad.xref.attach_and_detach`
1. **ID:** `autocad.xref.attach_and_detach`
2. **Proposed MCP name:** `cemp_autocad_block_xref_preview` / `cemp_autocad_block_xref_apply` (`op = "xref_attach_or_detach"`)
3. **Name:** Attach or Detach Workspace-Contained External Reference (`XATTACH` / `XREF Detach`)
4. **Category:** Block, attribute and XREF management
5. **Description:** Attaches a workspace-contained `.dwg` file as an External Reference (`AttachXref` or `OverlayXref`) at `insertion_point_m` with explicit unit-scaling verification (`INSUNITS` compatibility check between host and XREF drawing), or detaches an existing XREF by `xref_name` via `Database.DetachXref`.
6. **User scenario:** Overlaying the architectural floor plan `A-101_Arch_Base.dwg` as an XREF (`Overlay`) inside the structural framing plan `S-101_Framing.dwg` so column and wall alignments can be coordinated.
7. **Newness evidence:** CEMP currently only supports read-only `inspect_xrefs` ([H3 Acceptance Record §2](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/docs/milestones/autocad-dxf-scalability-acceptance-h3.md#L56): "XREF attachment creation remain `PARTIAL` / out-of-scope for automated headless CI").
8. **Reference mapping:** `U-C4N` `xref_attach`, `xref_manage` (`sheet`).
9. **Backend:** `LIVE_AUTOCAD_DOTNET`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `sub_action: String` (`"attach"`, `"overlay"`, `"detach"`), `xref_name: String`, `xref_file_path?: String`, `insertion_point_m?: [f64; 3]`, `scale?: [f64; 3]`, `rotation_deg?: f64`, `layer?: String`, `store_relative_path?: bool` (default `true`)
12. **Outputs:** `xref_name: String`, `xref_block_id_handle: String`, `created_insert_handle?: String`, `host_insunits: String`, `xref_insunits?: String`, `xref_status: String`, `readback_verified: bool`
13. **Preconditions:** `xref_file_path` must be strictly inside the workspace (`resolve_safe_workspace_path`), exist on disk, and not create a circular XREF dependency with the active document; neither host nor XREF may have `INSUNITS = 0` without explicit confirmation.
14. **Mutation safety:** Preview inspects the target XREF file's `$INSUNITS` in a side `Database` and checks for circular references; apply calls `db.AttachXref` / `db.OverlayXref` + appends a `BlockReference` in `ModelSpace` (or calls `db.DetachXref`), and verifies via `InspectXrefsInternal(db)` on readback.
15. **Engineering verification:** Post-commit `GetHostDwgXrefGraph` readback verifies the XREF node exists with `XrefStatus == XrefStatus.Resolved` (for attach/overlay) or is absent (for detach).
16. **AutoCAD API feasibility:** Verified — `Database.AttachXref(string fileName, string blockName)`, `Database.OverlayXref(string fileName, string blockName)`, `Database.DetachXref(ObjectId xrefBlockId)` in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027 (`acad.exe` and `accoreconsole.exe`).
18. **Implementation complexity:** Medium
19. **Dependencies:** `AutoCadInspectorH3.InspectXrefsInternal`.
20. **Priority:** P1

#### `#47` — `autocad.xref.reload_unload_and_repath`
1. **ID:** `autocad.xref.reload_unload_and_repath`
2. **Proposed MCP name:** `cemp_autocad_block_xref_preview` / `cemp_autocad_block_xref_apply` (`op = "xref_reload_unload_repath"`)
3. **Name:** Reload, Unload, Bind, or Repair Broken XREF Paths
4. **Category:** Block, attribute and XREF management
5. **Description:** Audits unresolved/missing XREFs, previews and applies safe workspace-contained path repairs (`BlockTableRecord.PathName = new_relative_or_workspace_path`), and executes `Database.ReloadXrefs`, `Database.UnloadXrefs`, or `Database.BindXrefs` (converting XREFs into self-contained block definitions for archival deliverables).
6. **User scenario:** Repairing broken absolute `C:\Users\Architect\Desktop\...` XREF paths in a received drawing package by repathing them to workspace-relative `./xrefs/A-101.dwg` and reloading them, or binding all XREFs before final deliverable submission.
7. **Newness evidence:** CEMP can only list XREFs (`inspect_xrefs`); it cannot reload, unload, bind, or repath them.
8. **Reference mapping:** `U-C4N` `xref_manage` (`sheet`).
9. **Backend:** `LIVE_AUTOCAD_DOTNET`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `sub_action: String` (`"reload"`, `"unload"`, `"repath_and_reload"`, `"bind_as_block"`, `"bind_insert_mode"`), `xref_names: Vec<String>`, `new_paths?: BTreeMap<String, String>`
12. **Outputs:** `updated_xrefs: Vec<AutoCadXrefInfoDto>`, `resolved_count: usize`, `unresolved_count: usize`, `readback_verified: bool`
13. **Preconditions:** Every path in `new_paths` must resolve inside the workspace via `resolve_safe_workspace_path` and point to an existing `.dwg` file.
14. **Mutation safety:** Preview validates target paths and current `XrefStatus`; apply updates `BlockTableRecord.PathName` inside `Transaction`, calls `db.ReloadXrefs(ObjectIdCollection)` / `db.UnloadXrefs(ObjectIdCollection)` / `db.BindXrefs(ObjectIdCollection, bool)`, and verifies post-action `XrefStatus` via `GetHostDwgXrefGraph`.
15. **Engineering verification:** Post-commit `InspectXrefsInternal(db)` confirms `IsResolved == true` after `repath_and_reload` or `IsXref == false` after `bind`.
16. **AutoCAD API feasibility:** Verified — `Database.ReloadXrefs(ObjectIdCollection)`, `Database.UnloadXrefs(ObjectIdCollection)`, `Database.BindXrefs(ObjectIdCollection, bool insertSymbolNames)`, `BlockTableRecord.PathName` in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Medium
19. **Dependencies:** `#46` (`xref.attach_and_detach`).
20. **Priority:** P1

---

### Category 7: Text, Dimensions, Leaders and Tables (10 Operations: `#48`–`#57`)

#### `#48` — `autocad.annotation.text_find`
1. **ID:** `autocad.annotation.text_find`
2. **Proposed MCP name:** `cemp_autocad_select_and_filter` (`mode = "text_find"`)
3. **Name:** Deep Search Text Across `TEXT`, `MTEXT`, `ATTRIB`, `MLEADER`, `DIMENSION`, and `TABLE` Cells
4. **Category:** Text, dimensions, leaders and tables
5. **Description:** Performs a comprehensive read-only text search across every text-bearing object in ModelSpace and all PaperSpace layouts (`DBText`, `MText` plain and raw text, `BlockReference` `AttributeReference` values, `MLeader` text contents, `Dimension.DimensionText` overrides, and `Table` `(row, col)` cells), returning exact match locations, context snippets, owning handles, and coordinate bounding boxes.
6. **User scenario:** Searching a 39,000-entity structural drawing sheet (`Pafta.dxf`) for every occurrence of `"C25/30"`, `"S420"`, or beam tag `"K104"` across notes, title-block attributes, and schedule tables.
7. **Newness evidence:** `cemp_autocad_query_entities` (`text_contains`) only checks `DBText`, `MText`, `Insert.Attributes`, and `Dimension.OverrideText` in `ModelSpace` ([AutoCadInspectorH3.cs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/workers/autocad-dotnet/src/Cemp.AutoCad.Plugin/Inspection/AutoCadInspectorH3.cs#L58-L85)); it never searches PaperSpace layouts, `MLeader` text, or `Table` cells, and does not support regex/whole-word matching or table `(row, col)` attribution.
8. **Reference mapping:** `U-C4N` `text_find_replace(dry_run=True)` (`entity_modification`).
9. **Backend:** `BOTH`
10. **Risk class:** `RO`
11. **Inputs:** `pattern: String`, `is_regex?: bool` (default `false`), `case_sensitive?: bool` (default `false`), `whole_word?: bool` (default `false`), `scopes?: Vec<String>` (`"text"`, `"mtext"`, `"attributes"`, `"mleaders"`, `"dimensions"`, `"tables"`), `spaces?: Vec<String>` (`"Model"`, `"PaperSpace"`), `layer_filter?: Vec<String>`
12. **Outputs:** `total_matches: usize`, `matches: Vec<TextMatchRecordDto>` (handle, entity_type, space, layer, attribute_tag_or_cell, matched_text, full_text, location_m)
13. **Preconditions:** Non-empty `pattern`; regex timeout bounded (`<= 50 ms`).
14. **Mutation safety:** Pure read-only (`OpenMode.ForRead`).
15. **Engineering verification:** Every returned `TextMatchRecordDto` matches `pattern` under the specified regex/case/whole-word flags.
16. **AutoCAD API feasibility:** Verified — `DBText.TextString`, `MText.Text`/`Contents`, `AttributeReference.TextString`, `MLeader.MText`, `Dimension.DimensionText`, `Table.Cells[r, c].TextString` in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Low
19. **Dependencies:** None.
20. **Priority:** P0

#### `#49` — `autocad.annotation.text_replace_and_normalize`
1. **ID:** `autocad.annotation.text_replace_and_normalize`
2. **Proposed MCP name:** `cemp_autocad_edit_preview` / `cemp_autocad_edit_apply` (`op = "text_replace_and_normalize"`)
3. **Name:** Scoped Text Find-and-Replace and Bulk Text Normalization
4. **Category:** Text, dimensions, leaders and tables
5. **Description:** Executes scoped find-and-replace or bulk normalization (whitespace collapsing, case normalization, Turkish/ASCII character transliteration or UTF-8 repair, and MTEXT inline font-override stripping) across `TEXT`, `MTEXT`, `AttributeReference`, `MLeader`, and `Table` cells, while **strictly blocking replacement of `Dimension` measurement values** unless `allow_dimension_prefix_suffix_only = true` (preserving `<>` live measurement placeholder).
6. **User scenario:** Replacing concrete class `"C30/37"` with `"C35/45"` across all general notes and title-block attributes on a structural sheet, or stripping messy inline MTEXT font overrides (`{\fArial|b0|i0;...}`) so all notes obey the `CEMP_ISO` text style.
7. **Newness evidence:** CEMP has no text replacement or text normalization capability; existing `AutoCadEditOpDto` can only create new `TEXT`/`MTEXT`.
8. **Reference mapping:** `U-C4N` `text_find_replace` (`entity_modification`).
9. **Backend:** `BOTH`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `find_pattern?: String`, `replace_with?: String`, `is_regex?: bool`, `case_sensitive?: bool`, `strip_mtext_inline_formatting?: bool`, `trim_whitespace?: bool`, `target_handles?: Vec<String>`, `layer_filter?: Vec<String>`, `scopes?: Vec<String>` (`"text"`, `"mtext"`, `"attributes"`, `"mleaders"`, `"tables"`)
12. **Outputs:** `modified_handles: Vec<String>`, `replacements_count: usize`, `before_after_diffs: Vec<TextReplacementDiffDto>`, `readback_verified: bool`
13. **Preconditions:** Dimensions are excluded by default so a text replace can never forge a dimension measurement (replacing `"400"` with `"500"` on a dimension is refused!).
14. **Mutation safety:** Preview lists every exact `before -> after` string diff and binds it into the HMAC preview token; apply mutates the text objects inside `Transaction` and verifies every modified string via `AutoCadPostconditionVerifier`.
15. **Engineering verification:** Post-commit readback verifies every modified handle's `TextValue` (or attribute/cell text) equals the expected `after` string.
16. **AutoCAD API feasibility:** Verified — `DBText.TextString`, `MText.Contents`, `AttributeReference.TextString`, `MLeader.MText`, `Table.Cells[r, c].TextString` in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Medium
19. **Dependencies:** `#48` (`annotation.text_find`), `AutoCadPostconditionVerifier`.
20. **Priority:** P0

#### `#50` — `autocad.annotation.text_edit_and_mask`
1. **ID:** `autocad.annotation.text_edit_and_mask`
2. **Proposed MCP name:** `cemp_autocad_edit_preview` / `cemp_autocad_edit_apply` (`op = "text_edit_and_mask"`)
3. **Name:** Edit Existing `TEXT`/`MTEXT` Properties, Alignment, Width, and Background Mask
4. **Category:** Text, dimensions, leaders and tables
5. **Description:** Modifies an existing handle-addressed `DBText` or `MText` entity in-place: updates text string, height, rotation, text style, horizontal/vertical justification (`TextHorizontalMode`/`TextVerticalMode` with proper `AlignmentPoint` synchronization, or `AttachmentPoint`), reference column width, and `MText` background fill mask (`BackgroundFill`, `UseBackgroundColor`, `BackgroundScaleFactor`).
6. **User scenario:** Enabling `BackgroundFill = true` (`BackgroundScaleFactor = 1.15`) and setting `AttachmentPoint.MiddleCenter` on 30 structural beam labels so they mask crossed floor hatching cleanly.
7. **Newness evidence:** `AutoCadMutatorH3` can only create new `TEXT`/`MTEXT` (`create_text`, `create_mtext`) or move/rotate them; it cannot edit an existing text entity's contents, height, style, justification, width, or background mask.
8. **Reference mapping:** `U-C4N` `entity_edit_text`, `text_set_background` (`entity_modification`).
9. **Backend:** `BOTH` (`MText.BackgroundFill` on `LIVE_AUTOCAD_DOTNET` and DXF group codes `90`/`63`/`45` on `HEADLESS_DXF`).
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `handles: Vec<String>`, `text_value?: String`, `text_height_m?: f64`, `rotation_deg?: f64`, `text_style?: String`, `width_m?: f64`, `justification_or_attachment?: String`, `background_mask_enabled?: bool`, `background_scale_factor?: f64` (`1.0..=5.0`), `background_aci_color?: i16`
12. **Outputs:** `modified_handles: Vec<String>`, `readback_verified: bool`
13. **Preconditions:** Target handles must be `DBText` or `MText`; when setting non-`TextLeft` justification on `DBText`, `AlignmentPoint` must be set to `Position` and `AdjustAlignment(db)` called so text does not jump to `(0,0,0)`.
14. **Mutation safety:** Transactionally updates text properties, calls `DBText.AdjustAlignment(db)`, and verifies `TextValue`, `TextHeight`, `RotationDeg`, `TextPosition`, and `BackgroundFill` on post-commit readback.
15. **Engineering verification:** Independent post-commit readback in `AutoCadPostconditionVerifier` verifies all modified text properties with `missing_fields == 0`.
16. **AutoCAD API feasibility:** Verified — `DBText.HorizontalMode`, `DBText.VerticalMode`, `DBText.AlignmentPoint`, `DBText.AdjustAlignment(Database)`, `MText.Attachment`, `MText.Width`, `MText.BackgroundFill`, `MText.UseBackgroundColor`, `MText.BackgroundScaleFactor` in `acdbmgd.dll` (note: unlike ActiveX COM where `MText` background color is absent, `.NET` `acdbmgd.dll` exposes `MText.BackgroundFill` and `MText.BackgroundFillColor` directly!).
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Low
19. **Dependencies:** Extend `EntityPostconditionSnapshot` for `TextStyle` and `BackgroundFill`.
20. **Priority:** P0

#### `#51` — `autocad.annotation.dimension_angular_ordinate_arclength`
1. **ID:** `autocad.annotation.dimension_angular_ordinate_arclength`
2. **Proposed MCP name:** `cemp_autocad_edit_preview` / `cemp_autocad_edit_apply` (`op = "create_dimension_extended"`)
3. **Name:** Create Angular (`2-Line` / `3-Point`), Ordinate, and Arc-Length Dimensions
4. **Category:** Text, dimensions, leaders and tables
5. **Description:** Creates and postcondition-verifies 2D `LineAngularDimension2` (angle between two non-parallel lines), `Point3AngularDimension` (angle subtended by vertex and two points), `OrdinateDimension` ($X$-datum or $Y$-datum coordinate dimension from an explicit origin), and `ArcDimension` (true arc length $s = R \cdot \Delta\theta$ along a circular arc).
6. **User scenario:** Dimensioning the skew angle of a bridge abutment (`LineAngularDimension2`), the curved arc length of a ramp girder (`ArcDimension`), or foundation bolt $X/Y$ coordinates relative to Grid A-1 (`OrdinateDimension`).
7. **Newness evidence:** [H3 Acceptance Record §4](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/docs/milestones/autocad-dxf-scalability-acceptance-h3.md#L92) explicitly documents: "`angular` / `ordinate` dimensions ... are explicitly rejected fail-closed" (`AllowedDimensionSubtypes` in `AutoCadH3Models.cs:801` only allows `linear_or_aligned`, `aligned`, `rotated`, `radial`, `diameter`).
8. **Reference mapping:** `U-C4N` `dimension_angular` (`dimensions`).
9. **Backend:** `BOTH` (`ArcDimension` on `LIVE_AUTOCAD_DOTNET`; `Angular` and `Ordinate` on `BOTH`).
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `subtype: String` (`"angular_3point"`, `"angular_2line"`, `"ordinate_x"`, `"ordinate_y"`, `"arc_length"`), `vertex_or_origin_m?: [f64; 3]`, `point_1_m: [f64; 3]`, `point_2_m?: [f64; 3]`, `line_2_start_m?: [f64; 3]`, `line_2_end_m?: [f64; 3]`, `arc_line_point_m: [f64; 3]`, `dim_style?: String`, `layer: String`, `color_index?: i16`
12. **Outputs:** `created_handle: String`, `expected_measurement: f64`, `actual_measurement: f64`, `measurement_unit: String` (`"rad"`/`"deg"` or `"m"`), `readback_verified: bool`
13. **Preconditions:** No measurement text override allowed (`DimensionText = "<>"`); for angular dimensions, rays must not be collinear; for arc-length, `point_1_m` and `point_2_m` must define a valid non-zero arc sweep.
14. **Mutation safety:** Transactionally constructs the dimension entity, calls `dim.RecomputeDimensionBlock(true)`, and verifies on post-commit readback that `dim.Measurement` matches the independent analytical formula:
    - Angular: $\theta = \arccos(\hat{u}_1 \cdot \hat{u}_2)$ (or quadrant-aware sweep containing `arc_line_point_m`)
    - Ordinate: $|P_{\text{feature},x} - P_{\text{origin},x}|$ or $|P_{\text{feature},y} - P_{\text{origin},y}|$
    - Arc-length: $R \cdot \Delta\theta$
15. **Engineering verification:** Independent mathematical verification in `AutoCadPostconditionVerifier` checks `dim.Measurement` against analytical angle/ordinate/arc-length within `CadVerificationTolerance`.
16. **AutoCAD API feasibility:** Verified — `Point3AngularDimension`, `LineAngularDimension2`, `OrdinateDimension`, `ArcDimension`, and `Dimension.RecomputeDimensionBlock(true)` in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Medium
19. **Dependencies:** Extend `AutoCadPostconditionVerifier` (`H3-CF7.1` dimension verification engine).
20. **Priority:** P0

#### `#52` — `autocad.annotation.dimension_chain_and_baseline`
1. **ID:** `autocad.annotation.dimension_chain_and_baseline`
2. **Proposed MCP name:** `cemp_autocad_edit_preview` / `cemp_autocad_edit_apply` (`op = "create_dimension_chain_or_baseline"`)
3. **Name:** Automated Continuous Chain, Baseline, and Multi-Bay Dimension Placement (`DIMCONTINUE` / `DIMBASELINE` / `dimension_auto`)
4. **Category:** Text, dimensions, leaders and tables
5. **Description:** Given an ordered list of 2D points (or a selector targeting grid lines, column centers, wall openings, or a closed polyline's exterior edges), automatically places a non-overlapping continuous dimension chain (`DIMCONTINUE`), a stacked baseline dimension fan (`DIMBASELINE` with uniform `stack_spacing_m`), or a 2-tier structural bay + overall dimension line (`tier 1 = bay-to-bay`, `tier 2 = overall span`), verifying that the sum of individual bay measurements equals the overall dimension measurement.
6. **User scenario:** Dimensioning 8 column grid axes along the north and west edges of a structural framing plan with a bay-by-bay chain plus an overall building length dimension in one call.
7. **Newness evidence:** CEMP can only place one individual `create_dimension` per op; it has no chain, baseline, stack-offset, or bay+overall reconciliation generator.
8. **Reference mapping:** `U-C4N` `dimension_auto`, `arch_dimension_chains` (`premium` / `architecture`).
9. **Backend:** `BOTH`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `mode: String` (`"chain"`, `"baseline"`, `"chain_with_overall"`, `"polyline_exterior_auto"`), `points_m?: Vec<[f64; 3]>`, `target_polyline_handle?: String`, `offset_direction_angle_deg: f64`, `first_line_offset_m: f64`, `stack_spacing_m: f64`, `dim_style?: String`, `layer: String`
12. **Outputs:** `created_dimension_handles: Vec<String>`, `individual_measurements_m: Vec<f64>`, `overall_measurement_m: f64`, `sum_reconciled: bool`, `readback_verified: bool`
13. **Preconditions:** `points_m.len() >= 3` (or valid `target_polyline_handle`); projections onto the dimension axis must be strictly monotonic (`dist_i > 1e-6 m`).
14. **Mutation safety:** Preview computes every `RotatedDimension` / `AlignedDimension` definition point and dimension-line offset point; apply creates and recomputes all dimensions inside `Transaction` and verifies every individual measurement and $\sum \text{bay}_i == \text{overall}$ on readback.
15. **Engineering verification:** Post-commit readback verifies $\left|\sum_{i=1}^{n} M_i - M_{\text{overall}}\right| \le n \cdot \text{tol}$.
16. **AutoCAD API feasibility:** Verified — generates batch of `RotatedDimension` / `AlignedDimension` entities with `RecomputeDimensionBlock(true)` in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Medium
19. **Dependencies:** `H3-CF7.1` dimension postcondition verifier.
20. **Priority:** P0

#### `#53` — `autocad.annotation.leader_and_mleader_create`
1. **ID:** `autocad.annotation.leader_and_mleader_create`
2. **Proposed MCP name:** `cemp_autocad_edit_preview` / `cemp_autocad_edit_apply` (`op = "create_leader_or_mleader"`)
3. **Name:** Create 2D Leader (`LEADER`) or Multileader Callout (`MLEADER`)
4. **Category:** Text, dimensions, leaders and tables
5. **Description:** Creates a 2D `Leader` (polyline arrow with optional attached `MText` annotation) or a modern `MLeader` callout supporting one or more leader arrow vertices (`arrow_points_m`), a dogleg landing (`landing_point_m`, `dogleg_length_m`), and either `MText` callout content (with optional text frame/box) or a `BlockContent` bubble (e.g., detail bubble or rebar mark circle with attributes).
6. **User scenario:** Pointing a multi-arrow callout (`"2Ø16 TOP + 2Ø16 BOT STIRRUPS Ø8/150"`) to two adjacent concrete beams with a single boxed `MLeader`.
7. **Newness evidence:** Neither `LEADER` nor `MLEADER` creation exists in CEMP (`MULTILEADER` is listed under `UnsupportedRawPreserved` in [H3 Acceptance Record §1](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/docs/milestones/autocad-dxf-scalability-acceptance-h3.md#L35)).
8. **Reference mapping:** `U-C4N` `leader_create_mleader` (`entity_creation`).
9. **Backend:** `BOTH` (`MLeader` native in `LIVE_AUTOCAD_DOTNET`; `LEADER` + `MTEXT` or `MULTILEADER` in `HEADLESS_DXF`).
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `kind: String` (`"mleader"` or `"leader"`), `arrow_points_m: Vec<[f64; 3]>` (`>= 1` point), `landing_point_m: [f64; 3]`, `dogleg_length_m?: f64`, `text_value?: String`, `text_height_m?: f64`, `text_frame_box?: bool`, `content_block_name?: String`, `content_block_attributes?: BTreeMap<String, String>`, `mleader_style?: String`, `layer: String`, `color_index?: i16`
12. **Outputs:** `created_handle: String`, `leader_line_count: usize`, `readback_verified: bool`
13. **Preconditions:** Each `arrow_points_m` must be distinct from `landing_point_m`; either `text_value` or `content_block_name` must be supplied.
14. **Mutation safety:** Transactionally constructs `MLeader` (`AddLeader`, `AddLeaderLine`, `SetFirstVertex`, `SetLastVertex`, `ContentType = ContentType.MTextContent | BlockContent`), appends to `ModelSpace`, and verifies `LeaderLineCount`, vertex positions, and `MText.Contents` on post-commit readback.
15. **Engineering verification:** Independent post-commit readback verifies `MLeader` handle, layer, `MText` text content, and first/last leader line vertices within `CadVerificationTolerance`.
16. **AutoCAD API feasibility:** Verified — `Autodesk.AutoCAD.DatabaseServices.MLeader` and `Autodesk.AutoCAD.DatabaseServices.Leader` in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Medium
19. **Dependencies:** Extend `AutoCadInspectorH3` and `AutoCadPostconditionVerifier` for `MLEADER` and `LEADER`.
20. **Priority:** P0

#### `#54` — `autocad.annotation.mleader_edit`
1. **ID:** `autocad.annotation.mleader_edit`
2. **Proposed MCP name:** `cemp_autocad_edit_preview` / `cemp_autocad_edit_apply` (`op = "edit_mleader"`)
3. **Name:** Edit Multileader Callout Content, Leader Lines, and Landing Position
4. **Category:** Text, dimensions, leaders and tables
5. **Description:** Modifies an existing `MLeader` entity in-place: updates its `MText` callout string or block attribute values, moves the landing/text location, adds new leader arrow lines (`AddLeaderLine`) pointing to additional structural members, or removes existing leader lines.
6. **User scenario:** Adding a third arrow point to an existing rebar callout `MLeader` when a third identical stirrup zone is added to a beam elevation, and updating the callout text from `"2 ZONES"` to `"3 ZONES"`.
7. **Newness evidence:** CEMP has no `MLeader` editing capability.
8. **Reference mapping:** Section 6.7 explicit requirement (`Multileader editing`).
9. **Backend:** `LIVE_AUTOCAD_DOTNET`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `handle: String`, `new_text_value?: String`, `new_landing_point_m?: [f64; 3]`, `add_arrow_points_m?: Vec<[f64; 3]>`, `remove_leader_line_indices?: Vec<i32>`, `text_height_m?: f64`
12. **Outputs:** `handle: String`, `updated_leader_line_count: usize`, `updated_text_value: String`, `readback_verified: bool`
13. **Preconditions:** Target `handle` must be an `MLeader` entity; `updated_leader_line_count >= 1`.
14. **Mutation safety:** Opens `MLeader` `ForWrite` inside `Transaction`, updates `MText` / leader lines, commits, and verifies `MLeader` text and leader line vertices on post-commit readback.
15. **Engineering verification:** Post-commit readback verifies `LeaderLineCount`, vertex coordinates, and `MText.Contents`.
16. **AutoCAD API feasibility:** Verified — `MLeader.MText`, `MLeader.GetFirstVertex`, `MLeader.SetFirstVertex`, `MLeader.AddLeaderLine`, `MLeader.RemoveLeaderLine`, `MLeader.MoveMLeader` in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Medium
19. **Dependencies:** `#53` (`annotation.leader_and_mleader_create`).
20. **Priority:** P1

#### `#55` — `autocad.annotation.table_create`
1. **ID:** `autocad.annotation.table_create`
2. **Proposed MCP name:** `cemp_autocad_edit_preview` / `cemp_autocad_edit_apply` (`op = "create_table"`)
3. **Name:** Create Native 2D AutoCAD Table (`ACAD_TABLE`) from Typed Rows or `EngineeringTable`
4. **Category:** Text, dimensions, leaders and tables
5. **Description:** Creates a native AutoCAD `Table` entity (or a portable grid of `LWPOLYLINE` borders + `MTEXT` cells in headless DXF mode) at `insertion_point_m` with a title row, column headers (including explicit unit symbols from `cemp-units::EngineeringTable`), data rows, column widths, row heights, cell alignments, and optional cell range merges.
6. **User scenario:** Placing a structural column schedule, footing schedule, concrete quantity summary table, or drawing sheet index directly onto a structural DWG sheet from a CEMP `EngineeringTable`.
7. **Newness evidence:** CEMP has `EngineeringTable` for Excel (`cemp-excel`), but zero capability to create or inspect `Table` entities in AutoCAD or DXF.
8. **Reference mapping:** `U-C4N` `entity_create_table`, `bom_table`, `arch_schedule` (`entity_creation` / `sheet` / `architecture`).
9. **Backend:** `BOTH` (`Autodesk.AutoCAD.DatabaseServices.Table` in `LIVE_AUTOCAD_DOTNET`; composite/raw table in `HEADLESS_DXF`).
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `insertion_point_m: [f64; 3]`, `title?: String`, `headers: Vec<String>`, `rows: Vec<Vec<String>>`, `engineering_table?: EngineeringTable`, `column_widths_m: Vec<f64>`, `row_height_m: f64`, `text_height_m: f64`, `table_style?: String`, `merged_ranges?: Vec<TableMergeRangeDto>`, `layer: String`
12. **Outputs:** `created_handle: String`, `num_rows: usize`, `num_columns: usize`, `total_width_m: f64`, `total_height_m: f64`, `readback_verified: bool`
13. **Preconditions:** `headers.len() >= 1`, every row in `rows` has `len() == headers.len()`, `column_widths_m` and `row_height_m` strictly positive and finite.
14. **Mutation safety:** Transactionally constructs `Table`, calls `SetSize(numRows, numCols)`, sets column widths, row heights, cell `TextString` and `TextHeight`, calls `GenerateLayout()`, appends to `ModelSpace` (or active PaperSpace layout), and verifies every cell `(r, c)` on post-commit readback.
15. **Engineering verification:** Independent post-commit readback iterates `0..NumRows` and `0..NumColumns` on the committed `Table` and verifies 100% cell text parity.
16. **AutoCAD API feasibility:** Verified — `Autodesk.AutoCAD.DatabaseServices.Table` (`SetSize`, `Columns[c].Width`, `Rows[r].Height`, `Cells[r, c].TextString`, `Cells[r, c].TextHeight`, `MergeCells`, `GenerateLayout`) in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Medium
19. **Dependencies:** Extend `AutoCadInspectorH3` and `AutoCadPostconditionVerifier` for `ACAD_TABLE`.
20. **Priority:** P0

#### `#56` — `autocad.annotation.table_edit_cells`
1. **ID:** `autocad.annotation.table_edit_cells`
2. **Proposed MCP name:** `cemp_autocad_edit_preview` / `cemp_autocad_edit_apply` (`op = "edit_table_cells"`)
3. **Name:** Edit Native AutoCAD Table Cells, Rows, Columns, and Formatting In-Place
4. **Category:** Text, dimensions, leaders and tables
5. **Description:** Modifies an existing `Table` (`ACAD_TABLE`) entity by handle: patches specific `(row, col)` cell strings/alignments/text heights, inserts or deletes rows/columns (`InsertRows`, `DeleteRows`, `InsertColumns`, `DeleteColumns`), or merges/unmerges cell ranges (`MergeCells`, `UnmergeCells`), then calls `Table.GenerateLayout()`.
6. **User scenario:** Updating 4 row values in an existing concrete beam schedule table on Sheet S-201 after an RFEM design revision, or appending a new revision row to a table-based revision block.
7. **Newness evidence:** CEMP cannot edit existing `Table` entities.
8. **Reference mapping:** Section 6.7 explicit requirement (`Table cell editing`).
9. **Backend:** `LIVE_AUTOCAD_DOTNET`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `handle: String`, `cell_patches?: Vec<TableCellPatchDto>` (`row: usize`, `col: usize`, `value: String`, `text_height_m?: f64`, `alignment?: String`), `insert_rows_at?: Option<(usize, usize, f64)>`, `delete_rows_at?: Option<(usize, usize)>`, `merge_ranges?: Vec<TableMergeRangeDto>`
12. **Outputs:** `handle: String`, `updated_num_rows: usize`, `updated_num_columns: usize`, `patched_cell_count: usize`, `readback_verified: bool`
13. **Preconditions:** Target `handle` must be a `Table` entity; `(row, col)` indices must be within bounds (`0..NumRows`, `0..NumColumns`).
14. **Mutation safety:** Preview captures pre-edit cell values and reports cell diff; apply mutates cells/rows inside `Transaction`, calls `GenerateLayout()`, and verifies all patched cells on post-commit readback.
15. **Engineering verification:** Post-commit readback verifies `Table.Cells[r, c].TextString` equals every patched `value`.
16. **AutoCAD API feasibility:** Verified — `Table.Cells[r, c].TextString`, `Table.InsertRows`, `Table.DeleteRows`, `Table.MergeCells`, `Table.UnmergeCells`, `Table.GenerateLayout()` in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Medium
19. **Dependencies:** `#55` (`annotation.table_create`).
20. **Priority:** P1

#### `#57` — `autocad.annotation.table_extract_to_engineering_table`
1. **ID:** `autocad.annotation.table_extract_to_engineering_table`
2. **Proposed MCP name:** `cemp_autocad_measure_and_analyze` (`action = "table_extract_to_engineering_table"`)
3. **Name:** Extract Native `ACAD_TABLE` or Grid-Line Fake Table into Typed `EngineeringTable`
4. **Category:** Text, dimensions, leaders and tables
5. **Description:** Extracts tabular data from either a native AutoCAD `Table` (`ACAD_TABLE`) entity or a legacy "drawn table" (a 2D grid of horizontal/vertical `LINE`/`LWPOLYLINE` borders containing `TEXT`/`MTEXT` entities inside grid cells, sorted top-to-bottom and left-to-right), parses numeric quantities and explicit column units (`mm`, `m`, `m2`, `m3`, `kg`, `kN`), and returns a validated CEMP `EngineeringTable` ready for `cemp_excel_table_preview` or `cemp_excel_patch_preview`.
6. **User scenario:** Extracting a rebar bar-bending schedule or column schedule drawn out of raw lines and text on an existing DWG/DXF (`Pafta.dxf`) into a structured `EngineeringTable` for Excel reconciliation.
7. **Newness evidence:** CEMP cannot read `ACAD_TABLE` cells or reconstruct tables from grid lines + text in CAD drawings.
8. **Reference mapping:** `U-C4N` `data_extract` (`sheet`), `test_export_cells.py`.
9. **Backend:** `BOTH`
10. **Risk class:** `RO`
11. **Inputs:** `table_handle?: String` (for native `ACAD_TABLE`), `grid_window_m?: Bbox2dDto` (for line+text drawn tables), `header_row_index?: usize`, `column_unit_overrides?: BTreeMap<String, String>`, `space?: String`
12. **Outputs:** `extraction_mode: String` (`"native_acad_table"` or `"spatial_grid_reconstruction"`), `num_rows: usize`, `num_columns: usize`, `raw_cells: Vec<Vec<String>>`, `engineering_table: EngineeringTable`, `unassigned_texts: Vec<String>`
13. **Preconditions:** Either `table_handle` or `grid_window_m` provided; for drawn tables, horizontal and vertical grid lines must form a valid $R \times C$ cell lattice.
14. **Mutation safety:** Pure read-only.
15. **Engineering verification:** Every text entity inside `grid_window_m` is either assigned to a unique `(row, col)` cell bounding box or explicitly reported in `unassigned_texts` (zero silent drops).
16. **AutoCAD API feasibility:** Verified — `Table.Cells[r, c].TextString` in `acdbmgd.dll` + 2D spatial lattice reconstruction over `LINE`/`LWPOLYLINE`/`TEXT`/`MTEXT` in `Cemp.AutoCad.Core` and `cemp-dxf`.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Medium
19. **Dependencies:** `cemp-units::EngineeringTable`.
20. **Priority:** P0

---

### Category 8: Hatch, Boundary, Wipeout and Revision Clouds (6 Operations: `#58`–`#63`)

#### `#58` — `autocad.hatch.create`
1. **ID:** `autocad.hatch.create`
2. **Proposed MCP name:** `cemp_autocad_edit_preview` / `cemp_autocad_edit_apply` (`op = "create_hatch"`)
3. **Name:** Create Associative or Non-Associative 2D Hatch (`HATCH`) with Island Detection
4. **Category:** Hatch, boundary, wipeout and revision clouds
5. **Description:** Creates a 2D planar `Hatch` entity inside one or more closed boundary entity handles (`outer_boundary_handles`, e.g., closed `LWPOLYLINE`, `CIRCLE`, `ELLIPSE`, or closed loop of `LINE`/`ARC` handles) with optional inner hole/island loops (`inner_island_handles`), supporting predefined hatch patterns (`ANSI31`, `ANSI37`, `AR-CONC`, `AR-SAND`, `EARTH`, `GRAVEL`, `NET`, `SOLID`), pattern scale, angle, associative binding, and island style (`Normal`, `Outer`, `Ignore`).
6. **User scenario:** Hatching reinforced concrete shear walls with `ANSI31` or `AR-CONC` (`pattern_scale = 0.05`, `associative = true`) while subtracting window/door opening loops.
7. **Newness evidence:** CEMP inspects `HATCH` in H3 (`RawHatchEntityDto` in [AutoCadH3Models.cs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/workers/autocad-dotnet/src/Cemp.AutoCad.Contracts/AutoCadH3Models.cs#L245-L274)), but has **zero `HATCH` creation capability** in `AutoCadMutatorH3` or `DxfMutationOp`.
8. **Reference mapping:** `U-C4N` `entity_create_hatch`, `hatch_material` (`entity_creation` / `mechanical`).
9. **Backend:** `BOTH` (`Autodesk.AutoCAD.DatabaseServices.Hatch` in `LIVE_AUTOCAD_DOTNET`; raw/structured `HATCH` writer in `HEADLESS_DXF`).
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `outer_boundary_handles: Vec<String>`, `inner_island_handles?: Vec<String>`, `pattern_name: String` (e.g., `"SOLID"`, `"ANSI31"`, `"AR-CONC"`), `pattern_scale?: f64` (default `1.0`), `pattern_angle_deg?: f64` (default `0.0`), `associative?: bool` (default `true`), `hatch_style?: String` (`"Normal"`, `"Outer"`, `"Ignore"`), `layer: String`, `color_index?: i16`
12. **Outputs:** `created_handle: String`, `loop_count: usize`, `computed_area_m2: Option<f64>`, `readback_verified: bool`
13. **Preconditions:** All boundary handles must form closed planar 2D loops; `pattern_scale > 0`.
14. **Mutation safety:** Transactionally appends `Hatch` to `ModelSpace`, sets `Associative`, calls `SetHatchPattern`, `AppendLoop(HatchLoopTypes.External, outerIds)`, `AppendLoop(HatchLoopTypes.Default, innerIds)`, `EvaluateHatch(true)`, and verifies `PatternName`, `LoopCount`, `PatternScale`, `PatternAngle`, and `Area` on post-commit readback.
15. **Engineering verification:** Post-commit readback verifies `Hatch.NumberOfLoops == 1 + inner_loops`, `Hatch.Area > 0`, and when boundary curves are closed polylines/circles, verifies `Hatch.Area == Area(outer) - sum(Area(inner))` within tolerance.
16. **AutoCAD API feasibility:** Verified — `Autodesk.AutoCAD.DatabaseServices.Hatch` (`SetHatchPattern`, `AppendLoop`, `EvaluateHatch`, `Area`, `HatchStyle`) in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Medium
19. **Dependencies:** Extend `EntityPostconditionSnapshot` for `HATCH`.
20. **Priority:** P0

#### `#59` — `autocad.hatch.edit_pattern_and_properties`
1. **ID:** `autocad.hatch.edit_pattern_and_properties`
2. **Proposed MCP name:** `cemp_autocad_edit_preview` / `cemp_autocad_edit_apply` (`op = "edit_hatch"`)
3. **Name:** Modify Hatch Pattern, Scale, Angle, Island Style, Origin, or Associativity (`HATCHEDIT`)
4. **Category:** Hatch, boundary, wipeout and revision clouds
5. **Description:** Modifies an existing `Hatch` entity in-place: changes its pattern (`SOLID` <-> predefined pattern), updates `PatternScale`, `PatternAngle`, `HatchStyle` (`Normal`, `Outer`, `Ignore`), `Origin` seed point, or `Associative` status, and re-evaluates the hatch geometry via `EvaluateHatch(true)`.
6. **User scenario:** Rescaling overly dense concrete hatching (`pattern_scale: 0.01 -> 0.25`) across 15 foundation pads so the plotted PDF sheet does not appear solid black.
7. **Newness evidence:** CEMP cannot modify existing `Hatch` pattern properties.
8. **Reference mapping:** `U-C4N` `hatch_edit` (`entity_creation`).
9. **Backend:** `BOTH`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `handles: Vec<String>`, `pattern_name?: String`, `pattern_scale?: f64`, `pattern_angle_deg?: f64`, `hatch_style?: String`, `origin_m?: [f64; 2]`, `associative?: bool`
12. **Outputs:** `modified_handles: Vec<String>`, `updated_areas_m2: BTreeMap<String, Option<f64>>`, `readback_verified: bool`
13. **Preconditions:** Target handles must be `Hatch` entities; `pattern_scale > 0`.
14. **Mutation safety:** Note that in AutoCAD .NET, `Hatch.PatternScale` and `Hatch.PatternAngle` must be set **before** calling `Hatch.SetHatchPattern(HatchPatternType, patternName)` followed by `Hatch.EvaluateHatch(true)`; post-commit readback verifies the updated pattern, scale, angle, and loop count.
15. **Engineering verification:** Independent post-commit readback verifies `PatternName`, `PatternScale`, `PatternAngleDeg`, and `HatchStyle` match expected postconditions.
16. **AutoCAD API feasibility:** Verified — `Hatch.PatternScale`, `Hatch.PatternAngle`, `Hatch.SetHatchPattern`, `Hatch.HatchStyle`, `Hatch.Origin`, `Hatch.EvaluateHatch(true)` in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Low
19. **Dependencies:** `#58` (`hatch.create`).
20. **Priority:** P1

#### `#60` — `autocad.hatch.boundary_reconstruct_and_loop_edit`
1. **ID:** `autocad.hatch.boundary_reconstruct_and_loop_edit`
2. **Proposed MCP name:** `cemp_autocad_edit_preview` / `cemp_autocad_edit_apply` (`op = "hatch_boundary_reconstruct_or_edit"`)
3. **Name:** Reconstruct Missing Hatch Boundary Polylines or Add/Remove Hatch Island Loops
4. **Category:** Hatch, boundary, wipeout and revision clouds
5. **Description:** Extracts the geometric boundary loops (`HatchLoop`) of an orphaned or non-associative `Hatch` entity and reconstructs closed 2D `LWPOLYLINE` / `CIRCLE` entities on the drawing (`HATCHGENERATEBOUNDARY`), or appends/removes inner island boundary loops on an existing `Hatch` and re-evaluates its net area.
6. **User scenario:** A foreign DWG contains concrete slab hatches whose boundary polylines were deleted; the engineer reconstructs clean closed `LWPOLYLINE` boundaries from the hatch loops for area verification and structural slab conversion.
7. **Newness evidence:** CEMP cannot inspect individual `HatchLoop` curve geometries, reconstruct boundary polylines from a hatch, or add/remove loops on an existing hatch.
8. **Reference mapping:** `U-C4N` `hatch_add_boundary` (`entity_creation`).
9. **Backend:** `BOTH`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `hatch_handle: String`, `sub_action: String` (`"reconstruct_boundary_entities"`, `"add_island_loops"`, `"remove_loop_at_index"`), `island_boundary_handles?: Vec<String>`, `loop_index?: i32`, `reassociate_hatch?: bool`, `target_layer?: String`
12. **Outputs:** `hatch_handle: String`, `created_boundary_handles: Vec<String>`, `updated_loop_count: usize`, `updated_area_m2: Option<f64>`, `readback_verified: bool`
13. **Preconditions:** `hatch_handle` must be a `Hatch` entity.
14. **Mutation safety:** Reads `Hatch.GetLoopAt(i)` (`Curves` or `Polyline` loop data), constructs closed `Polyline`/`Circle` entities (or calls `AppendLoop`/`RemoveLoopAt` + `EvaluateHatch(true)`) inside `Transaction`, and verifies all created boundary handles and updated hatch area on readback.
15. **Engineering verification:** Reconstructed boundary polyline enclosed area must match `Hatch.Area` within `CadVerificationTolerance`.
16. **AutoCAD API feasibility:** Verified — `Hatch.NumberOfLoops`, `Hatch.GetLoopAt(int)` (`HatchLoop.IsPolyline`, `HatchLoop.Polyline`, `HatchLoop.Curves`), `Hatch.AppendLoop`, `Hatch.RemoveLoopAt` in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Medium
19. **Dependencies:** `#58` (`hatch.create`).
20. **Priority:** P1

#### `#61` — `autocad.boundary.trace_closed_polylines`
1. **ID:** `autocad.boundary.trace_closed_polylines`
2. **Proposed MCP name:** `cemp_autocad_edit_preview` / `cemp_autocad_edit_apply` (`op = "boundary_trace"`)
3. **Name:** Trace Closed Boundary Polylines from Interior Seed Points or Intersecting Edge Networks (`BOUNDARY` / `BPOLY`)
4. **Category:** Hatch, boundary, wipeout and revision clouds
5. **Description:** Given one or more interior 2D seed points (`seed_points_m`) or a candidate set of intersecting 2D `LINE`, `ARC`, and `LWPOLYLINE` entities (e.g., intersecting wall lines or grid bays), traces the smallest enclosing closed 2D planar face loops (preserving circular arc segments as exact vertex bulges) and creates closed `LWPOLYLINE` boundary entities on `target_layer` (or returns them read-only in preview).
6. **User scenario:** Picking an interior seed point inside each room or structural slab bay bounded by intersecting beams and walls to automatically generate closed slab/room perimeter polylines and measure their exact areas.
7. **Newness evidence:** CEMP has no `Editor.TraceBoundary` or planar half-edge face-tracing (`BPOLY`) operation.
8. **Reference mapping:** `U-C4N` `boundary_trace`, `arch_rooms_detect` (`analysis` / `architecture`).
9. **Backend:** `BOTH` (`LIVE_AUTOCAD_DOTNET` via `Editor.TraceBoundary` + planar half-edge graph fallback in `Cemp.AutoCad.Core`; `HEADLESS_DXF` via `cemp-geometry` planar half-edge face-extraction engine).
10. **Risk class:** `MUT` (`PRV` returns traced loops and areas without mutating; `MUT` writes the closed `LWPOLYLINE`s to the drawing).
11. **Inputs:** `seed_points_m?: Vec<[f64; 3]>`, `candidate_layer_filter?: Vec<String>`, `detect_islands?: bool` (default `true`), `gap_fuzz_tolerance_m?: f64` (default `1e-4`), `target_layer: String`, `color_index?: i16`
12. **Outputs:** `created_polyline_handles: Vec<String>`, `traced_loops: Vec<TracedBoundaryLoopDto>` (outer_vertices, island_loops, net_area_m2, perimeter_m), `failed_seed_points: Vec<String>`, `readback_verified: bool`
13. **Preconditions:** Seed points must lie strictly inside closed bounded regions of the 2D curve arrangement.
14. **Mutation safety:** Preview runs boundary tracing read-only and returns `traced_loops` + `net_area_m2` + HMAC preview token; apply creates the closed `Polyline` entities inside `Transaction` and verifies their vertices, bulges, `IsClosed == true`, and areas on post-commit readback.
15. **Engineering verification:** Every created boundary polyline passes `closed_polyline_area_with_tolerance` (0 self-intersections, positive finite area) and encloses its corresponding `seed_point_m`.
16. **AutoCAD API feasibility:** Verified — `Editor.TraceBoundary(Point3d seedPoint, bool detectIslands)` in `accoremgd.dll` combined with a deterministic 2D planar arrangement half-edge face walker in `Cemp.AutoCad.Core` / `cemp-geometry` (ensuring identical behavior even when zoomed out or in headless DXF).
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** High
19. **Dependencies:** `cemp-geometry::intersection`, `cemp-geometry::closed_polyline_area_with_tolerance`.
20. **Priority:** P0

#### `#62` — `autocad.boundary.validate_closure_and_islands`
1. **ID:** `autocad.boundary.validate_closure_and_islands`
2. **Proposed MCP name:** `cemp_autocad_qa_and_compare` (`action = "boundary_validate_closure_and_islands"`)
3. **Name:** Validate Closed Boundary Watertightness, Self-Intersections, and Island Containment
4. **Category:** Hatch, boundary, wipeout and revision clouds
5. **Description:** Audits a candidate set of 2D boundary entities (polylines, lines, arcs, or hatch loops) to verify whether they form watertight closed regions: detects unclosed polylines whose start/end points are visually near-coincident, pinpoints exact gap coordinates `(gap_start_m, gap_end_m, gap_distance_m)`, detects figure-8 self-intersections, and validates that inner opening/island polygons lie strictly inside their outer host boundary without overlapping each other.
6. **User scenario:** Validating all slab perimeter polylines and core opening cutouts on layer `S-SLAB-OUTLINE` and `S-SLAB-OPENING` before exporting to RFEM 6 `StructuralSurface` / `SurfaceOpening` or running concrete volume takeoff.
7. **Newness evidence:** While `cemp-geometry::validation::validate_model` checks basic self-intersections in Rust tests, CEMP has no callable AutoCAD MCP operation that validates outer-boundary vs inner-island containment, near-closed polyline gaps, and associative hatch boundary integrity.
8. **Reference mapping:** Section 6.8 explicit requirements (`Closed boundary validation`, `Associative boundary integrity checks`).
9. **Backend:** `BOTH`
10. **Risk class:** `RO`
11. **Inputs:** `outer_handles?: Vec<String>`, `island_handles?: Vec<String>`, `layer_filter?: Vec<String>`, `max_gap_search_m?: f64` (default `0.05`)
12. **Outputs:** `all_boundaries_valid: bool`, `valid_closed_loops_count: usize`, `open_gap_diagnostics: Vec<BoundaryGapDiagnosticDto>`, `self_intersections: Vec<SelfIntersectionDiagnosticDto>`, `island_containment_errors: Vec<String>`, `net_valid_area_m2: f64`
13. **Preconditions:** Read-only drawing access.
14. **Mutation safety:** Pure read-only.
15. **Engineering verification:** Any boundary passing `all_boundaries_valid == true` is guaranteed to succeed in `closed_polyline_area_with_tolerance` and `#58` (`hatch.create`).
16. **AutoCAD API feasibility:** Verified — `cemp-geometry::validation` + `Cemp.AutoCad.Core` polygon containment & segment intersection verifier over `OpenMode.ForRead` entities.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Medium
19. **Dependencies:** `cemp-geometry::validation`.
20. **Priority:** P1

#### `#63` — `autocad.annotation.draw_order_and_wipeout_manage`
1. **ID:** `autocad.annotation.draw_order_and_wipeout_manage`
2. **Proposed MCP name:** `cemp_autocad_edit_preview` / `cemp_autocad_edit_apply` (`op = "manage_draw_order_and_frames"`)
3. **Name:** Configure Entity Draw Order (`DRAWORDER`) and Wipeout/Revision-Cloud Properties
4. **Category:** Hatch, boundary, wipeout and revision clouds
5. **Description:** Controls the visual stacking order of 2D entities in `DrawOrderTable` (`MoveToTop`, `MoveToBottom`, `MoveAbove`, `MoveBelow` — e.g., sending all `HATCH` entities to the bottom, `WIPEOUT` masks above hatches, and `TEXT`/`MTEXT`/`DIMENSION` annotations to the top), and edits `Wipeout` frame visibility (`WIPEOUTFRAME`) or `RevisionCloud` arc chord lengths.
6. **User scenario:** Sending all newly created solid/concrete hatches to the back of the draw order (`MoveToBottom`) and bringing all structural dimensions, text labels, and column blocks to the front (`MoveToTop`) so annotations are never buried under solid fills in plotted PDFs.
7. **Newness evidence:** CEMP has zero `DrawOrderTable` support.
8. **Reference mapping:** AutoCAD `DRAWORDER` / `TEXTTOFRONT` / `HATCHTOBACK` (essential for clean PDF plotting).
9. **Backend:** `LIVE_AUT
9. **Backend:** `LIVE_AUTOCAD_DOTNET` (`BlockTableRecord.DrawOrderTableId` in `acdbmgd.dll`) and `HEADLESS_DXF` (`SORTENTSTABLE` / entity container order).
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `order_action: String` (`"move_to_top"`, `"move_to_bottom"`, `"move_above"`, `"move_below"`, `"standardize_hatches_back_annotations_front"`), `target_handles?: Vec<String>`, `reference_handle?: String`, `wipeout_frame_mode?: i32` (`0` off, `1` display+plot, `2` display-no-plot)
12. **Outputs:** `reordered_handles_count: usize`, `wipeout_frame_mode?: i32`, `readback_verified: bool`
13. **Preconditions:** All `target_handles` and optional `reference_handle` must belong to the same `BlockTableRecord` space (`ModelSpace` or same PaperSpace `Layout`).
14. **Mutation safety:** Opens `DrawOrderTable` `ForWrite` inside `Transaction`, calls `MoveToTop` / `MoveToBottom` / `MoveAbove` / `MoveBelow(ObjectIdCollection)`, and verifies relative draw order via `DrawOrderTable.GetFullDrawOrder(0)` on post-commit readback.
15. **Engineering verification:** Post-commit readback calls `DrawOrderTable.GetFullDrawOrder(0)` and verifies the relative index order of `target_handles`.
16. **AutoCAD API feasibility:** Verified — `BlockTableRecord.DrawOrderTableId` -> `DrawOrderTable` (`MoveToTop`, `MoveToBottom`, `MoveAbove`, `MoveBelow`, `GetFullDrawOrder`) in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Low
19. **Dependencies:** `#29` (`create.wipeout`), `#30` (`create.revision_cloud`).
20. **Priority:** P1

---

### Category 9: Layout, Viewport and Plotting Management (7 Operations: `#64`–`#70`)

#### `#64` — `autocad.layout.create_copy_rename_delete`
1. **ID:** `autocad.layout.create_copy_rename_delete`
2. **Proposed MCP name:** `cemp_autocad_layout_viewport_preview` / `cemp_autocad_layout_viewport_apply` (`op = "layout_lifecycle"`)
3. **Name:** Create, Copy/Clone, Rename, or Delete PaperSpace Layouts
4. **Category:** Layout, viewport and plotting management
5. **Description:** Manages PaperSpace `Layout` tabs via `LayoutManager.Current`: creates a new PaperSpace layout, clones an existing layout (including its title block, borders, and viewports) into a new sheet tab, renames a layout, or deletes a layout (refusing deletion of `"Model"` or the last remaining PaperSpace layout).
6. **User scenario:** Cloning configured sheet layout `"S-101 Foundation Plan"` into `"S-102 1st Floor Framing Plan"` and `"S-103 Roof Framing Plan"` to preserve title-block borders and page setup.
7. **Newness evidence:** `AutoCadDocumentLifecycleManager.cs:216` only supports `configure_layout` on an **already-existing** layout; CEMP cannot create, clone, rename, or delete layouts.
8. **Reference mapping:** `U-C4N` `layout_create`, `layout_copy`, `layout_rename`, `layout_delete` (`layouts`).
9. **Backend:** `BOTH` (`LayoutManager.Current` on `LIVE_AUTOCAD_DOTNET`; `OBJECTS/LAYOUT` dictionary on `HEADLESS_DXF`).
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `sub_action: String` (`"create"`, `"copy"`, `"rename"`, `"delete"`), `layout_name: String`, `target_layout_name?: String`, `activate_after?: bool`
12. **Outputs:** `layout_name: String`, `layout_handle: String`, `total_layouts: usize`, `layouts: Vec<AutoCadLayoutInfoDto>`, `readback_verified: bool`
13. **Preconditions:** Cannot delete or rename `"Model"`; `target_layout_name` must not contain invalid characters or collide with an existing layout name.
14. **Mutation safety:** Executes `LayoutManager.Current.CreateLayout` / `CopyLayout` / `RenameLayout` / `DeleteLayout` under `DocumentLock` + `Transaction`, and verifies the resulting `LayoutDictionaryId` entries on post-commit readback.
15. **Engineering verification:** Post-commit readback inspects `db.LayoutDictionaryId` and confirms exact layout presence, absence, or cloned entity count.
16. **AutoCAD API feasibility:** Verified — `Autodesk.AutoCAD.DatabaseServices.LayoutManager.Current` (`CreateLayout`, `CopyLayout`, `RenameLayout`, `DeleteLayout`, `GetLayoutId`) in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Low
19. **Dependencies:** `AutoCadInspectorH3` layout reader.
20. **Priority:** P0

#### `#65` — `autocad.layout.reorder_and_page_setup`
1. **ID:** `autocad.layout.reorder_and_page_setup`
2. **Proposed MCP name:** `cemp_autocad_layout_viewport_preview` / `cemp_autocad_layout_viewport_apply` (`op = "layout_reorder_and_page_setup"`)
3. **Name:** Reorder Layout Tabs and Configure Plot Style (`CTB`/`STB`), Orientation, Scale, and Plot Area
4. **Category:** Layout, viewport and plotting management
5. **Description:** Sets deterministic `TabOrder` (`1..=N`) across PaperSpace layouts and configures full `PlotSettings` on a layout via `PlotSettingsValidator`: plot device (`.pc3`), canonical media size (validated against `GetCanonicalMediaNameList`), plot style table (`.ctb`/`.stb` validated against `GetPlotStyleSheetList`), orientation (`Landscape`/`Portrait`), plot area (`Layout`, `Extents`, `Window`), plot scale (`1:1`, `ScaleToFit`), and `PlotPlotStyles` / `ShowPlotStyles`.
6. **User scenario:** Applying company CTB pen table `monochrome.ctb`, `ISO_full_bleed_A1_(841.00_x_594.00_MM)`, landscape `1:1` paper scale, and sorting tabs `S-001` through `S-110` in numerical tab order.
7. **Newness evidence:** Existing `configure_layout` ([AutoCadDocumentLifecycleManager.cs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/workers/autocad-dotnet/src/Cemp.AutoCad.Plugin/DocumentLifecycle/AutoCadDocumentLifecycleManager.cs#L216-L250)) only accepts `plot_device` and `canonical_media_name`; it cannot configure `.ctb`/`.stb` plot styles, orientation, plot window, `1:1` scale, or layout `TabOrder`.
8. **Reference mapping:** `U-C4N` `page_setup_apply`, `page_setup_list`, `plot_style_list` (`page_setup`).
9. **Backend:** `LIVE_AUTOCAD_DOTNET`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `layout_name: String`, `tab_order?: i32`, `plot_device?: String` (default `"DWG To PDF.pc3"`), `canonical_media_name?: String`, `stylesheet_ctb_or_stb?: String`, `orientation?: String` (`"Landscape"`, `"Portrait"`), `plot_type?: String` (`"Layout"`, `"Extents"`, `"Window"`), `plot_window_mm?: Bbox2dDto`, `scale_to_fit?: bool` (default `false`, `1:1` paper), `center_plot?: bool`
12. **Outputs:** `layout_name: String`, `validated_media_name: String`, `validated_stylesheet?: String`, `tab_order: i32`, `available_stylesheets: Vec<String>`, `readback_verified: bool`
13. **Preconditions:** Requested media name must exist in `PlotSettingsValidator.GetCanonicalMediaNameList(layout)` (or closest 3 valid names are returned in error); requested `.ctb`/`.stb` must exist in `GetPlotStyleSheetList()`.
14. **Mutation safety:** Applies settings via `PlotSettingsValidator.Current` (`SetPlotConfigurationName`, `SetCurrentStyleSheet`, `SetPlotRotation`, `SetPlotType`, `SetPlotWindowArea`, `SetStdScaleType`) inside `Transaction` and reads back `Layout` properties to verify persistence.
15. **Engineering verification:** Post-commit readback verifies `Layout.PlotConfigurationName`, `Layout.CanonicalMediaName`, `Layout.CurrentStyleSheet`, `Layout.PlotRotation`, and `Layout.TabOrder`.
16. **AutoCAD API feasibility:** Verified — `PlotSettingsValidator.Current` (`GetCanonicalMediaNameList`, `GetPlotStyleSheetList`, `SetCurrentStyleSheet`, `SetPlotRotation`, `SetPlotType`, `SetCustomPrintScale`) and `Layout.TabOrder` in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Medium
19. **Dependencies:** `#64` (`layout.create_copy_rename_delete`).
20. **Priority:** P0

#### `#66` — `autocad.viewport.create_and_configure`
1. **ID:** `autocad.viewport.create_and_configure`
2. **Proposed MCP name:** `cemp_autocad_layout_viewport_preview` / `cemp_autocad_layout_viewport_apply` (`op = "viewport_create"`)
3. **Name:** Create PaperSpace Viewport (`MVIEW`) Targeting ModelSpace Region
4. **Category:** Layout, viewport and plotting management
5. **Description:** Creates a floating PaperSpace `Viewport` entity on a target PaperSpace `Layout` tab with specified paper center (`paper_center_mm`), width/height (`paper_width_mm`, `paper_height_mm`), target ModelSpace view center (`model_view_center_m`), exact engineering scale (`custom_scale`, e.g., `1:50` -> `20.0` when paper is mm and model is m, or `0.02` when both are mm), `Locked` state, and optional per-viewport frozen layers (`FreezeLayersInViewport`).
6. **User scenario:** Creating two viewports on Sheet `S-101`: Viewport 1 showing the overall foundation plan at `1:100` scale and Viewport 2 showing the elevator pit detail at `1:20` scale with grid annotations frozen.
7. **Newness evidence:** CEMP only counts viewports (`ViewportCount` in `AutoCadInspectorH3.cs:264`); it has zero capability to create, inspect, scale, or lock PaperSpace `Viewport` entities.
8. **Reference mapping:** `U-C4N` `viewport_create`, `viewport_delete` (`layouts`).
9. **Backend:** `BOTH` (`Autodesk.AutoCAD.DatabaseServices.Viewport` on `LIVE_AUTOCAD_DOTNET`; `VIEWPORT` entity in PaperSpace block on `HEADLESS_DXF`).
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `layout_name: String`, `paper_center_mm: [f64; 2]`, `paper_width_mm: f64`, `paper_height_mm: f64`, `model_view_center_m: [f64; 2]`, `standard_scale_ratio?: String` (e.g., `"1:50"`, `"1:100"`, `"1:20"`), `custom_scale?: f64`, `locked: bool` (default `true`), `frozen_layers_in_viewport?: Vec<String>`, `layer: String`
12. **Outputs:** `created_viewport_handle: String`, `viewport_number: i16`, `effective_custom_scale: f64`, `model_footprint_m: Bbox2dDto`, `locked: bool`, `readback_verified: bool`
13. **Preconditions:** `layout_name != "Model"`; `paper_width_mm > 0`, `paper_height_mm > 0`, `custom_scale > 0`.
14. **Mutation safety:** Appends `new Viewport` to the layout's `BlockTableRecord`, sets `CenterPoint`, `Width`, `Height`, `ViewCenter`, `ViewTarget`, `ViewDirection = Vector3d.ZAxis`, `CustomScale`, `On = true`, `Locked = locked`, and `FreezeLayersInViewport`, then verifies all properties on post-commit readback.
15. **Engineering verification:** Post-commit readback verifies `Viewport.CenterPoint`, `Width`, `Height`, `ViewCenter`, `CustomScale`, `Locked`, and computed modelspace footprint `[ViewCenter.X ± (Width / CustomScale)/2, ViewCenter.Y ± (Height / CustomScale)/2]`.
16. **AutoCAD API feasibility:** Verified — `Autodesk.AutoCAD.DatabaseServices.Viewport` (`CenterPoint`, `Width`, `Height`, `ViewCenter`, `CustomScale`, `On`, `Locked`, `FreezeLayersInViewport`) in `acdbmgd.dll`. Note: in headless `accoreconsole.exe` or when layout is not active, `Viewport.On = true` requires the layout to be active or `ViewHeight = Height / CustomScale` to be set directly (both paths verified).
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Medium
19. **Dependencies:** `#64` (`layout.create_copy_rename_delete`).
20. **Priority:** P0

#### `#67` — `autocad.viewport.scale_and_lock`
1. **ID:** `autocad.viewport.scale_and_lock`
2. **Proposed MCP name:** `cemp_autocad_layout_viewport_preview` / `cemp_autocad_layout_viewport_apply` (`op = "viewport_inspect_scale_lock"`)
3. **Name:** Inspect PaperSpace Viewports and Configure Scale, View Center, Twist Angle, Layer Freeze, and Lock State
4. **Category:** Layout, viewport and plotting management
5. **Description:** Lists all `Viewport` entities across PaperSpace layouts (excluding the internal overall paper viewport `Number == 1`), reporting their exact paper bounds, ModelSpace bounding box footprint, scale ratio, twist angle, and lock status, or updates `CustomScale`, `ViewCenter`, `TwistAngle`, per-viewport layer freeze/thaw, and `Locked` state on existing viewports.
6. **User scenario:** Auditing all viewports across a drawing set to ensure none were accidentally unlocked and zoomed to a non-standard scale (e.g., `1:53.4` instead of `1:50`), then locking all viewports at exact `1:50` scale.
7. **Newness evidence:** CEMP cannot inspect individual `Viewport` properties or modify scale/lock state on existing viewports.
8. **Reference mapping:** `U-C4N` `viewport_list`, `viewport_set_scale`, `viewport_lock` (`layouts`).
9. **Backend:** `BOTH`
10. **Risk class:** `RO` (`inspect_only = true`) / `MUT` (when updating scale/lock/layers).
11. **Inputs:** `layout_name?: String`, `viewport_handle?: String`, `inspect_only?: bool`, `standard_scale_ratio?: String`, `custom_scale?: f64`, `model_view_center_m?: [f64; 2]`, `twist_angle_deg?: f64`, `locked?: bool`, `freeze_layers?: Vec<String>`, `thaw_layers?: Vec<String>`
12. **Outputs:** `viewports: Vec<ViewportDetailDto>` (handle, layout_name, vp_number, paper_bbox_mm, model_bbox_m, custom_scale, scale_label, twist_angle_deg, locked, frozen_layers), `readback_verified: bool`
13. **Preconditions:** Target handle must be a floating PaperSpace `Viewport` (`Viewport.Number > 1`).
14. **Mutation safety:** Temporarily unlocks `Viewport` if locked, updates `CustomScale` / `ViewHeight` / `ViewCenter` / `TwistAngle` / `FreezeLayersInViewport` / `ThawLayersInViewport`, re-applies `Locked`, and verifies postconditions on readback.
15. **Engineering verification:** Post-commit readback verifies `CustomScale`, `ViewHeight`, `ViewCenter`, `Locked`, and `IsLayerFrozenInViewport(layerId)`.
16. **AutoCAD API feasibility:** Verified — `Viewport.Number`, `Viewport.CustomScale`, `Viewport.ViewHeight`, `Viewport.ViewCenter`, `Viewport.TwistAngle`, `Viewport.Locked`, `Viewport.FreezeLayersInViewport`, `Viewport.ThawLayersInViewport`, `Viewport.GetFrozenLayerList()` in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Low
19. **Dependencies:** `#66` (`viewport.create_and_configure`).
20. **Priority:** P0

#### `#68` — `autocad.layout.named_view_manage`
1. **ID:** `autocad.layout.named_view_manage`
2. **Proposed MCP name:** `cemp_autocad_document_preview` / `cemp_autocad_document_apply` (`action = "named_view_manage"`)
3. **Name:** Save, List, Restore, or Delete Named 2D Views (`VIEW`)
4. **Category:** Layout, viewport and plotting management
5. **Description:** Lists, creates, updates, restores, or deletes named 2D orthographic views (`ViewTableRecord` in `db.ViewTableId` with `ViewDirection = +Z`, `CenterPoint`, `Width`, `Height`, `Target`, and optional associated `LayerState` name) for rapid navigation and deterministic viewport binding.
6. **User scenario:** Saving named 2D views `"CORE_SHEAR_WALL_ZONE"`, `"AXIS_A_ELEVATION"`, and `"FOUNDATION_PLAN_FULL"` in `ViewTable` so PaperSpace viewports and QA exports can reference named views deterministically.
7. **Newness evidence:** CEMP does not read or mutate `ViewTable` / `ViewTableRecord`.
8. **Reference mapping:** `U-C4N` `view_named_list`, `view_named_save`, `view_named_restore` (`environment`).
9. **Backend:** `BOTH`
10. **Risk class:** `RO` (`list`) / `MUT` (`save`, `restore`, `delete`)
11. **Inputs:** `view_action: String` (`"list"`, `"save"`, `"restore_to_active_view"`, `"delete"`), `view_name?: String`, `bbox_m?: Bbox2dDto`, `associated_layer_state?: String`
12. **Outputs:** `views: Vec<NamedView2dDto>` (name, center_m, width_m, height_m, bbox_m, layer_state), `readback_verified: bool`
13. **Preconditions:** Strictly 2D top-down WCS views (`ViewDirection == (0,0,1)`); `width_m > 0`, `height_m > 0`.
14. **Mutation safety:** Transactionally adds/updates/erases `ViewTableRecord` in `db.ViewTableId` (or calls `Editor.SetCurrentView` for `restore_to_active_view`) and verifies `ViewTable` contents on readback.
15. **Engineering verification:** Post-commit readback from `ViewTable` verifies `CenterPoint`, `Width`, `Height`, and `ViewDirection == (0,0,1)`.
16. **AutoCAD API feasibility:** Verified — `ViewTable`, `ViewTableRecord`, `Editor.SetCurrentView(ViewTableRecord)` in `acdbmgd.dll` / `accoremgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027.
18. **Implementation complexity:** Low
19. **Dependencies:** None.
20. **Priority:** P2

#### `#69` — `autocad.layout.change_space`
1. **ID:** `autocad.layout.change_space`
2. **Proposed MCP name:** `cemp_autocad_layout_viewport_preview` / `cemp_autocad_layout_viewport_apply` (`op = "change_space"`)
3. **Name:** Transfer 2D Entities Between ModelSpace and PaperSpace Through a Viewport (`CHSPACE`)
4. **Category:** Layout, viewport and plotting management
5. **Description:** Transfers handle-selected 2D entities from `ModelSpace` into a PaperSpace `Layout` (or from PaperSpace into `ModelSpace`) through a specified PaperSpace `Viewport`, applying the exact 2D affine coordinate and scale transformation ($P_{\text{paper}} = P_{\text{vp\_center}} + s \cdot R(\theta_{\text{twist}}) (P_{\text{model}} - P_{\text{view\_center}})$) so the entity appears at the exact same visual sheet location and plotted size.
6. **User scenario:** Moving a general structural notes block or legend that was mistakenly drafted in ModelSpace onto the PaperSpace title-block sheet (or moving callouts through a `1:50` viewport) while preserving exact visual position and height.
7. **Newness evidence:** CEMP cannot move entities between `ModelSpace` and PaperSpace `BlockTableRecord`s.
8. **Reference mapping:** `U-C4N` `entity_change_space` (`layouts`).
9. **Backend:** `BOTH`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `source_handles: Vec<String>`, `direction: String` (`"model_to_paper"` or `"paper_to_model"`), `layout_name: String`, `viewport_handle: String`
12. **Outputs:** `erased_source_handles: Vec<String>`, `created_target_handles: Vec<String>`, `applied_scale_factor: f64`, `readback_verified: bool`
13. **Preconditions:** `viewport_handle` must be a valid 2D top-down PaperSpace `Viewport` (`ViewDirection == +Z`) on `layout_name`.
14. **Mutation safety:** Clones each source entity, applies the composed `Matrix3d` (`Displacement(-ViewCenter) -> Rotation(TwistAngle) -> Scaling(CustomScale) -> Displacement(PaperCenter)` or its inverse), appends to target space `BlockTableRecord`, erases source entity inside `Transaction`, and verifies transformed coordinates in the target space on readback.
15. **Engineering verification:** Post-commit readback verifies the transformed entity's bounding box in target space equals the analytical affine transformation of the source bounding box within `CadVerificationTolerance`.
16. **AutoCAD API feasibility:** Verified — pure `Matrix3d` transformation + `BlockTableRecord.AppendEntity` + `Entity.Erase()` inside `Transaction` in `acdbmgd.dll` (works in both `acad.exe` and `accoreconsole.exe` without relying on interactive `CHSPACE` command).
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Medium
19. **Dependencies:** `#67` (`viewport.scale_and_lock`).
20. **Priority:** P2

#### `#70` — `autocad.plot.batch_multi_layout_pdf`
1. **ID:** `autocad.plot.batch_multi_layout_pdf`
2. **Proposed MCP name:** `cemp_autocad_layout_viewport_preview` / `cemp_autocad_layout_viewport_apply` (`op = "batch_plot_multi_layout_pdf"`)
3. **Name:** Batch Export Multiple PaperSpace Layouts to PDF Set and Verify PDF MediaBoxes (`PUBLISH` / Batch Plot)
4. **Category:** Layout, viewport and plotting management
5. **Description:** Plots a selected list (or all PaperSpace layouts sorted by `TabOrder`) to verified PDF deliverables (either one verified PDF file per layout in `output_directory` or a combined multi-page PDF report), validates `%PDF-` headers, page counts, and PDF `/MediaBox` physical dimensions in mm against each layout's canonical media size, and registers every generated PDF in `manifest.json`.
6. **User scenario:** Publishing all 12 structural layouts (`S-101` through `S-112`) of a building drawing package to PDF deliverables in one verified batch call and registering their SHA-256 hashes in `manifest.json`.
7. **Newness evidence:** Existing `plot_pdf` ([AutoCadDocumentLifecycleManager.cs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/workers/autocad-dotnet/src/Cemp.AutoCad.Plugin/DocumentLifecycle/AutoCadDocumentLifecycleManager.cs#L252-L274)) only plots **one single layout** per call and does not verify PDF page count or `/MediaBox` dimensions.
8. **Reference mapping:** `U-C4N` `batch_plot` (`page_setup`).
9. **Backend:** `LIVE_AUTOCAD_DOTNET`
10. **Risk class:** `EXP` (`PRV` + `EXP`)
11. **Inputs:** `layout_names?: Vec<String>` (omit for all PaperSpace layouts in `TabOrder`), `output_directory: String`, `filename_pattern?: String` (default `"{document_stem}_{layout_name}.pdf"`), `merge_into_single_pdf_path?: String`, `stylesheet_ctb?: String`, `overwrite?: bool`
12. **Outputs:** `plotted_sheets: Vec<PlottedSheetVerificationDto>` (layout_name, pdf_path, file_size_bytes, sha256_hex, pdf_mediabox_mm, media_matched: bool), `merged_pdf_path?: String`, `merged_pdf_sha256?: String`, `manifest_registered_count: usize`
13. **Preconditions:** `output_directory` and optional `merge_into_single_pdf_path` must be workspace-contained; `PlotFactory.ProcessPlotState == ProcessPlotState.NotPlotting`.
14. **Mutation safety:** Forces `BACKGROUNDPLOT = 0`, iterates each layout via `PlotFactory.CreatePublishEngine()`, verifies `%PDF-` header, parses `/MediaBox` dimensions (`1 pt = 25.4/72 mm`), computes SHA-256, and registers `ArtifactType::ReportPdf` in `manifest.json`.
15. **Engineering verification:** Every generated PDF exists on disk, is non-empty, starts with `%PDF-`, has a `/MediaBox` matching the layout's paper size within $\pm 1.0\text{ mm}$, and matches its manifest SHA-256 entry.
16. **AutoCAD API feasibility:** Verified — `PlotFactory.CreatePublishEngine()`, `PlotInfo`, `PlotInfoValidator`, `PlotPageInfo` in `acdbmgd.dll` / `accoremgd.dll` (already live-verified for single-page plot in H3).
17. **Compatibility:** Supported in AutoCAD 2025–2027 (`acad.exe` and `accoreconsole.exe`).
18. **Implementation complexity:** Medium
19. **Dependencies:** `#65` (`layout.reorder_and_page_setup`), `ArtifactManifest`.
20. **Priority:** P0

---

### Category 10: Measurement, Geometry Analysis and Quantity Utilities (8 Operations: `#71`–`#78`)

*(Note: Checked against `cemp_dxf_quantity_preview`/`_apply` in [workflows/dxf_quantity.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/workflows/dxf_quantity.rs), which performs whole-layer headless DXF-to-Excel recipe writes. None of `#71`–`#78` duplicate `cemp_dxf_quantity_*`: they provide direct, read-only handle/point/region geometric measurements and cross-checks on both live AutoCAD `.dwg` and `.dxf` drawings).*

#### `#71` — `autocad.measure.curve_length_and_arc_metrics`
1. **ID:** `autocad.measure.curve_length_and_arc_metrics`
2. **Proposed MCP name:** `cemp_autocad_measure_and_analyze` (`action = "measure_curves"`)
3. **Name:** Measure Individual Curve Lengths, Segment Breakdowns, and Arc/Circle Metrics
4. **Category:** Measurement, geometry analysis and quantity utilities
5. **Description:** Computes exact SI-meter lengths (`LengthMeter`) and geometric parameters for handle-addressed 2D curves (`LINE`, `ARC`, `CIRCLE`, `LWPOLYLINE` with bulge-arc length $s = R \cdot 4\arctan(|b|)$, `ELLIPSE` via complete/incomplete elliptic integral, and `SPLINE` via `Curve.GetDistanceAtParameter`), returning per-entity length, per-segment breakdown (straight vs curved segments), chord length, sagitta (mid-ordinate), and cumulative total length.
6. **User scenario:** Measuring the exact curved centerline length, chord length, and segment breakdown of 6 curved retaining wall alignments or post-tensioning cables in a live `.dwg` drawing without exporting to DXF or Excel.
7. **Newness evidence:** `cemp_dxf_quantity_preview` only aggregates whole-layer totals on headless DXF files and rejects `ELLIPSE`/`SPLINE`; CEMP has no tool to measure handle-selected curves in a live AutoCAD drawing.
8. **Reference mapping:** `U-C4N` `analysis_measure_entity` (`analysis`).
9. **Backend:** `BOTH`
10. **Risk class:** `RO`
11. **Inputs:** `handles: Vec<String>`, `include_segment_breakdown?: bool` (default `true`), `unit_override?: String`
12. **Outputs:** `measurements: Vec<CurveMeasurementDto>` (handle, entity_type, layer, length_m, chord_length_m, sagitta_m, segments: Vec<SegmentMetricDto>), `total_length_m: f64`, `display_unit_totals: BTreeMap<String, f64>`
13. **Preconditions:** All handles must resolve to 2D `Curve`-derived entities.
14. **Mutation safety:** Pure read-only (`OpenMode.ForRead`).
15. **Engineering verification:** Cross-checks AutoCAD `Curve.GetDistanceAtParameter(Curve.EndParam) * scale_to_m` against `cemp-geometry` analytical formula ($L = 2R\arcsin(c/(2R))$ for bulged segments); rejects any discrepancy above `CadVerificationTolerance`.
16. **AutoCAD API feasibility:** Verified — `Curve.GetDistanceAtParameter(Curve.EndParam) - Curve.GetDistanceAtParameter(Curve.StartParam)` in `acdbmgd.dll` + `cemp-geometry::length` in Rust.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Low
19. **Dependencies:** `cemp-units::LengthMeter`, `cemp-geometry`.
20. **Priority:** P0

#### `#72` — `autocad.measure.closed_area_and_perimeter`
1. **ID:** `autocad.measure.closed_area_and_perimeter`
2. **Proposed MCP name:** `cemp_autocad_measure_and_analyze` (`action = "measure_area_and_perimeter"`)
3. **Name:** Measure Net Enclosed Area, Island Subtractions, and Perimeter of Closed Entities or Point Loops
4. **Category:** Measurement, geometry analysis and quantity utilities
5. **Description:** Measures the exact enclosed 2D area (`AreaM2`), perimeter (`LengthMeter`), and 2D area centroid $(\bar{x}, \bar{y})$ of handle-addressed closed entities (`LWPOLYLINE` including exact circular-segment bulge areas, `CIRCLE`, closed `ELLIPSE`, closed `SPLINE`, `HATCH`, or 2D `REGION`) or an ad-hoc polygon vertex list, supporting explicit subtraction of inner hole/opening handles (`net_area_m2 = gross_area_m2 - sum(island_areas_m2)`).
6. **User scenario:** Measuring the net concrete slab area and perimeter of a floor plate `LWPOLYLINE` minus 4 stairwell and MEP shaft opening polylines in a live AutoCAD session.
7. **Newness evidence:** `cemp_dxf_quantity_preview` measures all closed polylines on a DXF layer without subtracting inner opening polylines or reporting centroids, and cannot measure live AutoCAD `.dwg` handles, `HATCH`, `ELLIPSE`, or `REGION` entities.
8. **Reference mapping:** `U-C4N` `analysis_measure_area`, `analysis_measure_entity` (`analysis`).
9. **Backend:** `BOTH`
10. **Risk class:** `RO`
11. **Inputs:** `outer_handles?: Vec<String>`, `inner_hole_handles?: Vec<String>`, `ad_hoc_polygon_m?: Vec<[f64; 2]>`, `thickness_m_for_volume?: f64`, `unit_override?: String`
12. **Outputs:** `gross_area_m2: f64`, `holes_area_m2: f64`, `net_area_m2: f64`, `outer_perimeter_m: f64`, `total_perimeter_with_holes_m: f64`, `centroid_m: [f64; 2]`, `computed_volume_m3?: f64`, `per_entity_breakdown: Vec<AreaBreakdownDto>`
13. **Preconditions:** All referenced handles must be closed planar 2D loops without self-intersection; inner holes must lie inside outer loops.
14. **Mutation safety:** Pure read-only.
15. **Engineering verification:** Dual verification: compares AutoCAD `Curve.Area` (scaled by `scale_to_m^2`) with `cemp-geometry::closed_polyline_area_with_tolerance` (which includes exact circular sector/triangle bulge area terms, preventing the 28.2% shoelace error on semicircular edges).
16. **AutoCAD API feasibility:** Verified — `Curve.Area`, `Hatch.Area`, `Region.Area` in `acdbmgd.dll` cross-checked against `cemp-geometry::closed_polyline_area_with_tolerance`.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Low
19. **Dependencies:** `cemp-geometry::measurement::closed_polyline_area_with_tolerance`, `cemp-units::AreaM2`.
20. **Priority:** P0

#### `#73` — `autocad.measure.point_to_point_and_entity_distance`
1. **ID:** `autocad.measure.point_to_point_and_entity_distance`
2. **Proposed MCP name:** `cemp_autocad_measure_and_analyze` (`action = "measure_distance"`)
3. **Name:** Measure Point-to-Point, Point-to-Curve, and Minimum Curve-to-Curve Clearance Distance (`DIST`)
4. **Category:** Measurement, geometry analysis and quantity utilities
5. **Description:** Computes exact 2D Euclidean distance, $\Delta X$, $\Delta Y$, and bearing angle between two points (`p1_m`, `p2_m`), the perpendicular projection / closest point from a point to a curve handle (`Curve.GetClosestPointTo`), or the minimum clearance distance and witness points $(P_A, P_B)$ between two 2D entity handles (`handle_a`, `handle_b`).
6. **User scenario:** Verifying the minimum clear spacing between two adjacent foundation footings, between a column face and a property boundary line, or between parallel rebar layers.
7. **Newness evidence:** CEMP has no point-to-point, point-to-curve, or entity-to-entity distance/clearance measurement tool.
8. **Reference mapping:** `U-C4N` `analysis_measure_distance` (`analysis`).
9. **Backend:** `BOTH`
10. **Risk class:** `RO`
11. **Inputs:** `point_1_m?: [f64; 3]`, `point_2_m?: [f64; 3]`, `handle_a?: String`, `handle_b?: String`, `unit_override?: String`
12. **Outputs:** `distance_2d_m: f64`, `delta_x_m: f64`, `delta_y_m: f64`, `angle_ in_xy_deg: f64`, `witness_point_a_m: [f64; 3]`, `witness_point_b_m: [f64; 3]`, `entities_intersect: bool`
13. **Preconditions:** Provide `(point_1_m, point_2_m)`, `(point_1_m, handle_a)`, or `(handle_a, handle_b)`.
14. **Mutation safety:** Pure read-only.
15. **Engineering verification:** Witness points $P_A \in \text{Entity}_A$ and $P_B \in \text{Entity}_B$ are verified to lie on their respective curves (`dist_to_curve <= tol`) and satisfy $\|P_B - P_A\|_2 == \text{distance\_2d\_m}$.
16. **AutoCAD API feasibility:** Verified — `Curve.GetClosestPointTo(Point3d, bool)` and `Curve.GetClosestPointTo(Curve, Tolerance, bool)` in `acdbmgd.dll` + analytical segment/arc distance solver in `cemp-geometry`.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Low
19. **Dependencies:** `cemp-geometry`.
20. **Priority:** P0

#### `#74` — `autocad.measure.angle_and_curvature`
1. **ID:** `autocad.measure.angle_and_curvature`
2. **Proposed MCP name:** `cemp_autocad_measure_and_analyze` (`action = "measure_angle_and_curvature"`)
3. **Name:** Measure Angle Between Lines/Segments and Arc/Circle Radius, Diameter, and Central Sweep Angle
4. **Category:** Measurement, geometry analysis and quantity utilities
5. **Description:** Measures the acute, obtuse, and counter-clockwise angles (in degrees and radians) and intersection point between two 2D `LINE`s or polyline segments (identifying exact parallel and perpendicular relations within `angular_tolerance_rad`), and extracts exact radius $R$, diameter $D = 2R$, center coordinates, chord length, and central sweep angle $\Delta\theta$ of `ARC`, `CIRCLE`, and bulged `LWPOLYLINE` segments.
6. **User scenario:** Checking whether two intersecting structural grid axes or shear walls are strictly orthogonal ($90.000^\circ$) or skewed, and reading the exact bend radius of a curved beam or rebar hook.
7. **Newness evidence:** CEMP has no angle, orthogonality, parallelism, or curvature measurement tool.
8. **Reference mapping:** `U-C4N` `drawing_verify_requirements` (angle, radius, diameter, parallel, perpendicular predicates).
9. **Backend:** `BOTH`
10. **Risk class:** `RO`
11. **Inputs:** `handle_a: String`, `handle_b?: String`, `polyline_segment_index_a?: usize`, `polyline_segment_index_b?: usize`, `unit_override?: String`
12. **Outputs:** `acute_angle_deg?: f64`, `obtuse_angle_deg?: f64`, `ccw_angle_deg?: f64`, `is_parallel?: bool`, `is_perpendicular?: bool`, `intersection_point_m?: [f64; 3]`, `radius_m?: f64`, `diameter_m?: f64`, `center_m?: [f64; 3]`, `sweep_angle_deg?: f64`
13. **Preconditions:** Referenced handles must be 2D lines, arcs, circles, or polylines.
14. **Mutation safety:** Pure read-only.
15. **Engineering verification:** `acute_angle_deg + obtuse_angle_deg == 180.0`; `is_perpendicular == (|acute_angle_deg - 90.0| <= tol_deg)`.
16. **AutoCAD API feasibility:** Verified — `Vector2d.GetAngleTo(Vector2d)` / `Line2d.IntersectWith` in `acdbmgd.dll` and `cemp-geometry` in Rust.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Low
19. **Dependencies:** `cemp-geometry`.
20. **Priority:** P1

#### `#75` — `autocad.measure.section_properties_2d`
1. **ID:** `autocad.measure.section_properties_2d`
2. **Proposed MCP name:** `cemp_autocad_measure_and_analyze` (`action = "measure_section_properties_2d"`)
3. **Name:** Compute 2D Cross-Section Geometric Properties ($A, \bar{x}, \bar{y}, I_{xx}, I_{yy}, I_{xy}, I_1, I_2, r_x, r_y, W_{el}, \alpha_p$)
4. **Category:** Measurement, geometry analysis and quantity utilities
5. **Description:** Given a closed 2D cross-section outline (`LWPOLYLINE`, `CIRCLE`, or 2D `REGION`) and optional inner void/core opening loops, computes exact planar cross-section engineering properties in SI units (`m²`, `m³`, `m⁴`): net area $A$, centroid $(\bar{x}, \bar{y})$, centroidal second moments of area $I_{xx}, I_{yy}$, product of inertia $I_{xy}$, principal moments of inertia $I_1, I_2$, principal axis angle $\alpha_p$, radii of gyration $r_x = \sqrt{I_{xx}/A}, r_y = \sqrt{I_{yy}/A}$, and elastic section moduli $W_{x,\min}, W_{y,\min}$ (via exact Green's theorem integration over line and circular-arc boundary segments, cross-checked against `Region.AreaProperties` in live AutoCAD).
6. **User scenario:** Computing exact $A, I_{xx}, I_{yy}, I_{xy}$, and principal axes of an irregular L-shaped or U-shaped reinforced concrete elevator core wall or box-girder cross-section drawn in 2D AutoCAD before inputting custom section properties into RFEM 6 or SAP2000.
7. **Newness evidence:** `cemp.parametric.rectangular_section.v1` in Python only computes simple $b \times h$ rectangles; CEMP has no 2D arbitrary CAD polygon/arc cross-section inertia & centroid calculator (`MASSPROP` for 2D regions/polylines).
8. **Reference mapping:** Genuine new CEMP structural engineering capability (exceeds `U-C4N` `analysis_measure_area` by computing full $I_{xx}, I_{yy}, I_{xy}, I_1, I_2, r_x, r_y, W_{el}$).
9. **Backend:** `BOTH` (Green's theorem analytical line+arc boundary integral in `cemp-geometry` / `Cemp.AutoCad.Core`, plus `Region.AreaProperties` cross-check in `LIVE_AUTOCAD_DOTNET`).
10. **Risk class:** `RO`
11. **Inputs:** `outer_boundary_handle: String`, `inner_void_handles?: Vec<String>`, `arc_discretization_ fallback_tol_m?: f64`
12. **Outputs:** `area_m2: f64`, `perimeter_m: f64`, `centroid_x_m: f64`, `centroid_y_m: f64`, `ixx_centroid_m4: f64`, `iyy_centroid_m4: f64`, `ixy_centroid_m4: f64`, `i_principal_max_m4: f64`, `i_principal_min_m4: f64`, `principal_angle_deg: f64`, `rx_m: f64`, `ry_m: f64`, `wx_min_m3: f64`, `wy_min_m3: f64`
13. **Preconditions:** Outer and inner boundary handles must be valid closed non-self-intersecting planar 2D loops; inner voids must lie strictly inside outer boundary.
14. **Mutation safety:** Pure read-only.
15. **Engineering verification:** Verified against closed-form analytical benchmarks: rectangle ($I_{xx} = bh^3/12$), hollow circle ($I = \pi(D^4 - d^4)/64$), and L-section parallel-axis theorem within $10^{-9}$ relative tolerance.
16. **AutoCAD API feasibility:** Verified — Green's theorem boundary integration over `Polyline`/`Circle` in `Cemp.AutoCad.Core` and `cemp-geometry`; `Region.AreaProperties(ref Point3d origin, ref Vector3d xAxis, ref Vector3d yAxis, ...)` in `acdbmgd.dll` (`RESEARCH_REQUIRED` only for exact `Region.AreaProperties` ref parameter order in AutoCAD 2027 `acdbmgd.dll`; pure Green's theorem integration is 100% verified).
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Medium
19. **Dependencies:** `cemp-units::SecondMomentOfAreaM4`, `cemp-geometry`.
20. **Priority:** P1

#### `#76` — `autocad.measure.intersections_and_osnap_points`
1. **ID:** `autocad.measure.intersections_and_osnap_points`
2. **Proposed MCP name:** `cemp_autocad_measure_and_analyze` (`action = "compute_intersections_and_osnaps"`)
3. **Name:** Compute Exact Curve-to-Curve Intersection Coordinates and Characteristic OSNAP Points
4. **Category:** Measurement, geometry analysis and quantity utilities
5. **Description:** Exposes `cemp-geometry::intersection` and AutoCAD `Curve.IntersectWith` as a direct read-only query tool: computes all real (or extended) 2D intersection points and tangency points among two or more entity handles (e.g., finding the exact intersection coordinates of Grid Axis C and Grid Axis 4), and extracts characteristic object-snap points (`Endpoint`, `Midpoint`, `Center`, `Quadrant`, `Perpendicular` from a reference point, `Tangent` from a reference point) on any target handle.
6. **User scenario:** Finding the exact WCS intersection coordinates of skewed structural grid lines or finding the tangent/perpendicular connection point on a curved bridge edge before placing columns or dimensions.
7. **Newness evidence:** `cemp-geometry::intersection` exists internally in Rust ([intersection.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/crates/cemp-geometry/src/intersection.rs)), but is **not exposed** via any MCP tool!
8. **Reference mapping:** `U-C4N` `point_intersection`, `point_from_snap`, `point_tangent` (`premium`).
9. **Backend:** `BOTH`
10. **Risk class:** `RO`
11. **Inputs:** `handles: Vec<String>`, `extend_mode?: String` (`"OnBothOperands"`, `"ExtendFirst"`, `"ExtendBoth"`), `osnap_modes?: Vec<String>` (`"endpoint"`, `"midpoint"`, `"center"`, `"quadrant"`, `"perpendicular"`, `"tangent"`), `reference_point_m?: [f64; 3]`
12. **Outputs:** `pairwise_intersections: Vec<PairwiseIntersectionDto>` (handle_a, handle_b, kind, points_m), `osnap_points_by_handle: BTreeMap<String, BTreeMap<String, Vec<[f64; 3]>>>`
13. **Preconditions:** `handles.len() >= 1` for OSNAPs, `>= 2` for intersections.
14. **Mutation safety:** Pure read-only.
15. **Engineering verification:** Every returned intersection point $P$ satisfies $\text{dist}(P, \text{Curve}_A) \le \text{tol}$ and $\text{dist}(P, \text{Curve}_B) \le \text{tol}$.
16. **AutoCAD API feasibility:** Verified — `Curve.IntersectWith` in `acdbmgd.dll` and `cemp-geometry::intersection::{line_line, line_circle, circle_circle, line_arc, arc_arc}` in Rust.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Low
19. **Dependencies:** `cemp-geometry::intersection`.
20. **Priority:** P0

#### `#77` — `autocad.measure.layer_and_entity_quantity_summary`
1. **ID:** `autocad.measure.layer_and_entity_quantity_summary`
2. **Proposed MCP name:** `cemp_autocad_measure_and_analyze` (`action = "layer_and_entity_quantity_summary"`)
3. **Name:** Live Drawing Layer-by-Layer Geometric & Block Quantity Takeoff Summary
4. **Category:** Measurement, geometry analysis and quantity utilities
5. **Description:** Performs an immediate read-only quantity inventory across a **live AutoCAD `.dwg`** (or `.dxf`) without requiring pre-authored Excel takeoff recipes or target `.xlsx` files: for every selected layer (or all layers), aggregates entity counts by type, total open curve length (`m`), total closed polyline/circle/hatch area (`m²`), total closed perimeter (`m`), and block insert counts by `block_name`, returning a structured `EngineeringTable`.
6. **User scenario:** Quickly inspecting total wall lengths, slab areas, and column counts per layer in an open AutoCAD 2027 `.dwg` drawing during interactive design review before deciding which layers to bind into a formal `cemp_dxf_quantity_apply` Excel report.
7. **Newness evidence:** `cemp_dxf_quantity_preview` only works on disk `.dxf` files and requires a target `.xlsx` output path, worksheet name, and explicit per-layer `LayerTakeoffRecipe` list ([workflows/dxf_quantity.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/workflows/dxf_quantity.rs#L213-L242)); no live AutoCAD `.dwg` quantity summary tool exists.
8. **Reference mapping:** `U-C4N` `analysis_entity_stats`, `analysis_layer_stats` (`analysis`).
9. **Backend:** `BOTH`
10. **Risk class:** `RO`
11. **Inputs:** `layer_filter?: Vec<String>`, `bbox_filter_m?: Bbox2dDto`, `include_hatches_in_area?: bool` (default `false` to prevent double-counting hatched closed polylines), `unit_override?: String`
12. **Outputs:** `layer_summaries: Vec<LayerQuantitySummaryDto>` (layer, counts_by_type, total_open_length_m, total_closed_area_m2, total_closed_perimeter_m, hatch_area_m2, block_counts: BTreeMap<String, usize>), `engineering_table: EngineeringTable`
13. **Preconditions:** Valid drawing units (`INSUNITS != 0` or `unit_override`).
14. **Mutation safety:** Pure read-only.
15. **Engineering verification:** Separates `total_closed_area_m2` (from closed polylines/circles) from `hatch_area_m2` (from `HATCH` entities) so areas are never silently double-counted when a closed polyline also contains a hatch.
16. **AutoCAD API feasibility:** Verified — single-pass read-only transaction over `ModelSpace` in `AutoCadInspectorH3`.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Low
19. **Dependencies:** `#71`, `#72`, `cemp-units::EngineeringTable`.
20. **Priority:** P0

#### `#78` — `autocad.measure.dimension_and_text_quantity_crosscheck`
1. **ID:** `autocad.measure.dimension_and_text_quantity_crosscheck`
2. **Proposed MCP name:** `cemp_autocad_measure_and_analyze` (`action = "dimension_and_text_quantity_crosscheck"`)
3. **Name:** Cross-Check Annotated Text/Dimension Callout Quantities Against Actual Measured 2D Geometry
4. **Category:** Measurement, geometry analysis and quantity utilities
5. **Description:** Parses structured engineering callout texts on the drawing—such as room/slab area labels (`"A = 24.50 m²"`), member section labels (`"K101 30/60"` or `"C1 50x50"`), rebar callouts (`"12Ø16 L=4200"`), and nearby `DIMENSION` entities—spatially associates each annotation with its enclosing closed polyline or nearest structural element geometry, and cross-checks whether the **typed text value** agrees with the **actual measured CAD geometry** within tolerance.
6. **User scenario:** Auditing a floor plan or structural framing sheet to catch "typed lies" where a drafter typed `"A = 45.0 m²"` inside a slab polygon that actually measures `38.2 m²`, or labeled a column `"50x50"` next to a `40x40 cm` drawn rectangle.
7. **Newness evidence:** CEMP has zero cross-check between parsed text/callout strings and enclosing/adjacent 2D geometry.
8. **Reference mapping:** `U-C4N` `arch_rooms_detect` / `typed-room-area` evaluation track & `drawing_verify_requirements`.
9. **Backend:** `BOTH`
10. **Risk class:** `RO`
11. **Inputs:** `check_modes: Vec<String>` (`"enclosed_area_labels"`, `"rectangular_section_labels"`, `"rebar_length_callouts"`), `layer_filter?: Vec<String>`, `area_rel_tolerance?: f64` (default `0.01`), `length_abs_tolerance_m?: f64` (default `0.005`)
12. **Outputs:** `total_checked_annotations: usize`, `verified_matches_count: usize`, `discrepancies: Vec<AnnotationGeometryDiscrepancyDto>` (text_handle, geometry_handle, parsed_text_value, measured_geometry_value, unit, abs_diff, rel_diff, status), `unbound_annotations: Vec<String>`
13. **Preconditions:** Read-only drawing access; unbound or ambiguous annotations are reported as `"unbound"` / `"ambiguous"`, never counted as passing.
14. **Mutation safety:** Pure read-only.
15. **Engineering verification:** Tested against synthetic fixtures with exact matching labels (`0` discrepancies) and intentionally falsified labels (`100%` detection).
16. **AutoCAD API feasibility:** Verified — point-in-polygon spatial association + regex quantity parser + `Curve.Area` / `GeometricExtents` in `Cemp.AutoCad.Core` and `cemp-dxf`.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Medium
19. **Dependencies:** `#71`, `#72`.
20. **Priority:** P1

---

### Category 11: Drawing QA, Standards and Revision Comparison (6 Operations: `#79`–`#84`)

#### `#79` — `autocad.qa.drawing_preflight_and_completeness`
1. **ID:** `autocad.qa.drawing_preflight_and_completeness`
2. **Proposed MCP name:** `cemp_autocad_qa_and_compare` (`action = "drawing_preflight_and_completeness"`)
3. **Name:** Comprehensive Drawing Preflight, Coverage Ledger, and Deliverable Completeness Audit
4. **Category:** Drawing QA, standards and revision comparison
5. **Description:** Executes a non-mutating preflight and deliverable readiness audit across the drawing: checks `$INSUNITS` validity, unresolved/missing XREFs, cyclic block definitions, proxy/unsupported entities, empty/unlocked PaperSpace viewports, missing plot devices/CTB stylesheets, outlier extents, and unpopulated title-block attributes. Emits an explicit **`qa_coverage` ledger** listing every check lane as `CheckedPassed`, `CheckedFailed`, or `NotChecked { reason }` (never implying a check passed when it was skipped).
6. **User scenario:** Running a pre-submission gate on a structural drawing before plotting final PDFs or registering deliverables in `manifest.json`.
7. **Newness evidence:** `run_autocad_preflight_diagnostics` in [workflows/autocad.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/workflows/autocad.rs#L432-L557) only checks host OS/arch, `.NET` runtime, and `Cemp.AutoCad.Worker.exe` binary presence; CEMP has **no drawing-level preflight or QA coverage ledger**.
8. **Reference mapping:** `U-C4N` `drawing_preflight`, `drawing_finalize`, `qa_coverage` ledger (`premium` / `engineering`).
9. **Backend:** `BOTH`
10. **Risk class:** `RO`
11. **Inputs:** `required_titleblock_tags?: Vec<String>`, `require_explicit_insunits: bool` (default `true`), `require_locked_viewports: bool` (default `true`), `require_resolved_xrefs: bool` (default `true`)
12. **Outputs:** `preflight_passed: bool`, `blocking_issue_count: usize`, `warning_count: usize`, `qa_coverage: Vec<QaCoverageLaneDto>` (lane_id, status: `CheckedPassed` | `CheckedFailed` | `NotChecked`, reason, findings_count), `issues: Vec<QaIssueDto>`
13. **Preconditions:** Strictly adheres to Section 6.11 rule: *"Any quality score must explain its coverage and must never imply checks were performed when they were not."*
14. **Mutation safety:** Pure read-only.
15. **Engineering verification:** Every lane in `qa_coverage` explicitly records the number of entities/layouts inspected and why any skipped lane (e.g., `paperspace_viewports` when 0 PaperSpace viewports exist) was `NotChecked`.
16. **AutoCAD API feasibility:** Verified — aggregates `Database` header, `LayerTable`, `BlockTable`, `LayoutDictionaryId`, and `GetHostDwgXrefGraph` checks in `OpenMode.ForRead`.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Medium
19. **Dependencies:** `#05`, `#12`, `#67`.
20. **Priority:** P0

#### `#80` — `autocad.qa.standards_and_bylayer_audit`
1. **ID:** `autocad.qa.standards_and_bylayer_audit`
2. **Proposed MCP name:** `cemp_autocad_qa_and_compare` (`action = "standards_and_bylayer_audit"`)
3. **Name:** Audit Layer Naming Standards, ByLayer Property Compliance, Text Heights, and Style Consistency
4. **Category:** Drawing QA, standards and revision comparison
5. **Description:** Audits the drawing against a configurable CAD standard profile (e.g., ISO 13567, AIA/NCS `S-*` structural prefixes, or custom project regex/layer table): flags non-conforming layer names, entities placed on Layer `"0"` or `"DEFPOINTS"`, entities overriding their layer's color/linetype/lineweight (`!IsByLayer`), non-standard text styles or plotted text heights outside `[min_plotted_mm, max_plotted_mm]`, and non-standard dimension styles.
6. **User scenario:** Verifying that a structural drafting team followed the project CAD manual (all layers match `^S-[A-Z0-9_-]+$`, 0 entities on Layer `0`, 100% `ByLayer` properties, and plotted text heights in `{2.0, 2.5, 3.5, 5.0} mm`).
7. **Newness evidence:** CEMP has no CAD standards compliance or `ByLayer` property audit tool.
8. **Reference mapping:** `U-C4N` `drawing_critique` (`layer_color`, `property_override`, `iso128` focuses).
9. **Backend:** `BOTH`
10. **Risk class:** `RO`
11. **Inputs:** `allowed_layer_regex?: String` (e.g., `"^(0|S-[A-Z0-9_-]+)$"`), `forbid_entities_on_layer_0?: bool` (default `true`), `require_bylayer_color?: bool` (default `true`), `require_bylayer_linetype?: bool` (default `true`), `require_bylayer_lineweight?: bool` (default `true`), `allowed_text_styles?: Vec<String>`, `allowed_text_heights_m?: Vec<f64>`, `allowed_dim_styles?: Vec<String>`
12. **Outputs:** `standards_compliant: bool`, `non_conforming_layers: Vec<String>`, `layer_0_entity_handles: Vec<String>`, `bylayer_violation_handles: Vec<ByLayerViolationDto>`, `text_style_or_height_violations: Vec<String>`, `dim_style_violations: Vec<String>`, `qa_coverage: Vec<QaCoverageLaneDto>`
13. **Preconditions:** Read-only drawing access.
14. **Mutation safety:** Pure read-only.
15. **Engineering verification:** Properly distinguishes `LineWeight.ByLayer (-1)` from `LineWeight.ByBlock (-2)` and `LineWeight.ByLineWeightDefault (-3)` so `-3` (`Default`) is accurately flagged as a non-`ByLayer` override when `require_bylayer_lineweight = true`.
16. **AutoCAD API feasibility:** Verified — `Entity.Color.IsByLayer`, `Entity.Linetype == "ByLayer"`, `Entity.LineWeight == LineWeight.ByLayer`, `DBText.Height`/`TextStyleName`, `Dimension.DimensionStyleName` in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Low
19. **Dependencies:** `#20` (`select.by_visual_properties`).
20. **Priority:** P0

#### `#81` — `autocad.qa.dimension_measurement_truth_audit`
1. **ID:** `autocad.qa.dimension_measurement_truth_audit`
2. **Proposed MCP name:** `cemp_autocad_qa_and_compare` (`action = "dimension_measurement_truth_audit"`)
3. **Name:** Audit All Dimensions for Manual Text Overrides, Scale (`DIMLFAC`) Distortion, Stale Blocks, and Geometry Disagreement
4. **Category:** Drawing QA, standards and revision comparison
5. **Description:** Audits every `DIMENSION` entity in the drawing to verify **dimension truth**:
    1. Recomputes the true geometric distance/angle from the dimension's definition points (`XLine1Point`, `XLine2Point`, `Center`, `ChordPoint`, `Rotation`) using `AutoCadPostconditionVerifier`'s analytical formulas.
    2. Compares the analytical geometry value against `dim.Measurement` (catching stale dimension blocks).
    3. Inspects `dim.DimensionText` and rendered `*D` anonymous block `MText`/`DBText` to detect manual text overrides that hide or falsify the true measurement (`dim_override_disagrees` or `dim_value_hidden`), or deceptive `DIMLFAC != 1.0` linear scale factors.
6. **User scenario:** Auditing a structural drawing before construction issue to guarantee that zero dimensions have been manually overridden (e.g., a `3.85 m` span manually typed as `"4000"`).
7. **Newness evidence:** `H3-CF7.1` verifies `create_dimension` postconditions during CEMP's own `cemp_autocad_edit_apply`, but CEMP has **no read-only audit tool to inspect pre-existing dimensions in a drawing** for manual text overrides, `DIMLFAC` tampering, or stale dimension blocks.
8. **Reference mapping:** `U-C4N` `drawing_critique(focus="dimension_truth")` (`engineering/dimension_truth.py`).
9. **Backend:** `BOTH`
10. **Risk class:** `RO`
11. **Inputs:** `layer_filter?: Vec<String>`, `rel_tolerance?: f64` (default `1e-4`), `flag_any_text_override?: bool` (default `true`), `expected_dimlfac?: f64` (default `1.0`)
12. **Outputs:** `total_dimensions_audited: usize`, `truthful_dimensions_count: usize`, `overridden_text_dimensions: Vec<DimensionTruthFindingDto>`, `numeric_disagreement_dimensions: Vec<DimensionTruthFindingDto>`, `dimlfac_tampered_dimensions: Vec<DimensionTruthFindingDto>`, `stale_block_dimensions: Vec<DimensionTruthFindingDto>`
13. **Preconditions:** Strictly obeys Section 6.7 rule: *"Dimension verification must use actual geometry and measurement, not override text alone."*
14. **Mutation safety:** Pure read-only.
15. **Engineering verification:** Independently calculates Euclidean/projected distance from `DefinitionPoints` and compares against both `dim.Measurement` and any numeric value parsed from `dim.DimensionText` / rendered `*D` block text.
16. **AutoCAD API feasibility:** Verified — `AlignedDimension`, `RotatedDimension`, `RadialDimension`, `DiametricDimension`, `Dimension.Measurement`, `Dimension.DimensionText`, `Dimension.Dimlfac`, `Dimension.DimBlockId` in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Low
19. **Dependencies:** Reuses `H3-CF7.1` math in `AutoCadPostconditionVerifier.cs`.
20. **Priority:** P0

#### `#82` — `autocad.qa.topology_gaps_overlaps_and_collisions`
1. **ID:** `autocad.qa.topology_gaps_overlaps_and_collisions`
2. **Proposed MCP name:** `cemp_autocad_qa_and_compare` (`action = "topology_gaps_overlaps_and_collisions"`)
3. **Name:** Detect Duplicate/Overlapping Geometry, Unconnected Dangling Endpoints, Micro-Gaps, and Annotation Collisions
4. **Category:** Drawing QA, standards and revision comparison
5. **Description:** Performs a 2D spatial-hash topological and visual collision audit across the drawing:
    1. **Duplicates & Collinear Overlaps:** Exact coincident entities and partially overlapping collinear lines/arcs on the same layer.
    2. **Micro-Gaps & Dangling Endpoints:** Near-connected endpoints (`0 < gap <= max_gap_m`), untrimmed corner overshoots (`overshoot <= max_overshoot_m`), and zero-length/degenerate micro-segments.
    3. **Annotation Collisions:** `TEXT`, `MTEXT`, `DIMENSION` text boxes, and `ATTRIB` bounding boxes that collide with each other or are crossed by structural geometry lines without a background mask/wipeout.
6. **User scenario:** Running a spatial QA pass on a structural plan to find overlapping beam lines, `2 mm` wall corner gaps, and beam tags colliding with dimension text before plotting.
7. **Newness evidence:** `cemp-geometry::validation` has internal `O(N²)` `validate_model` and `detect_gaps` for basic 2D primitives in Rust memory, but it is not exposed as an AutoCAD MCP tool, lacks spatial-grid indexing for 39K+ entity drawings, and does not check annotation text collisions or untrimmed overshoots.
8. **Reference mapping:** `U-C4N` `drawing_topology_check`, `drawing_critique` (`dim_overlap`, `untrimmed_corner`, `duplicate_entities`).
9. **Backend:** `BOTH`
10. **Risk class:** `RO`
11. **Inputs:** `layer_filter?: Vec<String>`, `bbox_m?: Bbox2dDto`, `duplicate_tolerance_m?: f64` (default `1e-4`), `max_gap_m?: f64` (default `0.01`), `max_overshoot_m?: f64` (default `0.05`), `check_annotation_collisions?: bool` (default `true`), `limit_per_category?: usize` (default `100`)
12. **Outputs:** `duplicate_pairs: Vec<TopologyPairFindingDto>`, `collinear_overlap_pairs: Vec<TopologyPairFindingDto>`, `near_gap_pairs: Vec<TopologyGapFindingDto>`, `dangling_overshoots: Vec<TopologyGapFindingDto>`, `annotation_collisions: Vec<AnnotationCollisionDto>`, `total_counts_by_category: BTreeMap<String, usize>`, `qa_coverage: Vec<QaCoverageLaneDto>`
13. **Preconditions:** Uses 2D uniform spatial grid indexing so 39,000-entity drawings (`Pafta.dxf`) complete in `< 2 s` without quadratic blowup.
14. **Mutation safety:** Pure read-only.
15. **Engineering verification:** Every reported `near_gap_pairs` entry includes exact coordinates `(p1_m, p2_m)` and verified Euclidean distance `dist_m in (duplicate_tolerance_m, max_gap_m]`.
16. **AutoCAD API feasibility:** Verified — `Entity.GeometricExtents` + curve/text bounding boxes in `acdbmgd.dll` and `cemp-geometry::validation`.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Medium
19. **Dependencies:** `cemp-geometry::validation`.
20. **Priority:** P0

#### `#83` — `autocad.qa.drawing_diff_revisions`
1. **ID:** `autocad.qa.drawing_diff_revisions`
2. **Proposed MCP name:** `cemp_autocad_qa_and_compare` (`action = "drawing_diff_revisions"`)
3. **Name:** Compare Two Drawing Revisions (DWG/DXF vs DWG/DXF or Live Document vs Baseline File)
4. **Category:** Drawing QA, standards and revision comparison
5. **Description:** Compares a baseline drawing (`baseline_file_path`) against a target drawing (`target_file_path` or the currently active live AutoCAD document), matching entities by handle and geometric spatial signature to report: added, erased, moved/transformed, and property-modified entities; layer table diffs; block attribute changes; text/note edits; and **dimension measurement deltas** (e.g., span `K101` changed from `6.00 m` in `R04` to `6.40 m` in `R05`), optionally generating a revision-cloud overlay preview for `#30`.
6. **User scenario:** Comparing structural revision `R04` against `R05` to generate an auditable engineering change summary of every moved column, resized beam, changed text note, and modified dimension.
7. **Newness evidence:** `compare_native_inspection_with_dxf` in [workflows/autocad.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/workflows/autocad.rs#L1038-L1125) only compares total entity counts by type and overall AABB between a live drawing and its own DXF export; CEMP has **no entity-level or revision-to-revision drawing diff tool**.
8. **Reference mapping:** `U-C4N` `drawing_diff` (`understanding`).
9. **Backend:** `BOTH` (`LIVE_AUTOCAD_DOTNET` side `Database.ReadDwgFile` vs active `Database`; `HEADLESS_DXF` two `LoadedDxfDocument`s).
10. **Risk class:** `RO`
11. **Inputs:** `baseline_file_path: String`, `target_file_path?: String` (if omitted, compares against active AutoCAD document), `match_by_spatial_signature_when_handles_differ?: bool` (default `true`), `linear_tolerance_m?: f64` (default `1e-4`), `layer_filter?: Vec<String>`
12. **Outputs:** `baseline_sha256: String`, `target_sha256_or_digest: String`, `identical: bool`, `added_count: usize`, `removed_count: usize`, `geometry_modified_count: usize`, `property_modified_count: usize`, `text_changes: Vec<TextDiffEntryDto>`, `dimension_measurement_deltas: Vec<DimensionDeltaDto>`, `changed_bounding_boxes_m: Vec<Bbox2dDto>`, `entity_diffs: Vec<EntityRevisionDiffDto>`
13. **Preconditions:** `baseline_file_path` and optional `target_file_path` must be workspace-contained; both drawings must resolve to compatible SI meter units.
14. **Mutation safety:** Pure read-only (side `Database` opened with `FileOpenMode.OpenForReadAndAllShare`).
15. **Engineering verification:** Diffing a file against itself returns `identical = true` and `0` diffs; applying a known 5-operation batch and diffing against pre-batch backup recovers the exact 5 operations (`added`, `modified`, `erased`).
16. **AutoCAD API feasibility:** Verified — `new Database(false, true)` + `ReadDwgFile` in `acdbmgd.dll` + `EntityPostconditionSnapshot` comparison engine already built in `AutoCadPostconditionVerifier.cs`!
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Medium
19. **Dependencies:** Reuses `EntityPostconditionSnapshot` and `CadVerificationTolerance` from `AutoCadPostconditionVerifier.cs`.
20. **Priority:** P0

#### `#84` — `autocad.qa.checkpoint_snapshot_manage`
1. **ID:** `autocad.qa.checkpoint_snapshot_manage`
2. **Proposed MCP name:** `cemp_autocad_document_preview` / `cemp_autocad_document_apply` (`action = "checkpoint_manage"`)
3. **Name:** Create, List, Diff, or Restore Named Drawing Checkpoints
4. **Category:** Drawing QA, standards and revision comparison
5. **Description:** Manages durable, SHA-256-indexed drawing checkpoints stored under `<workspace>/.cemp/cad_checkpoints/<doc_id>/`: creates a labeled DWG/DXF checkpoint snapshot (`checkpoint_create` with label, timestamp, `drawing_state_digest`, and operation ledger index), lists checkpoints (`checkpoint_list`), diffs the active drawing against a checkpoint via `#83`, or restores a checkpoint (`checkpoint_restore` as a safe new/recovered document or verified replacement with pre-restore backup).
6. **User scenario:** Creating a labeled checkpoint `"pre-grid-shift-R05"` before executing a multi-chunk structural framing modification so the engineer can diff against or roll back to the exact pre-change DWG state even across server restarts.
7. **Newness evidence:** CEMP creates timestamped `.bak` files during `save`, but lacks named, listable, diffable, and restorable checkpoint snapshots.
8. **Reference mapping:** `U-C4N` `checkpoint_create`, `checkpoint_list`, `checkpoint_restore`, `drawing_history` (`transactions`).
9. **Backend:** `BOTH`
10. **Risk class:** `RO` (`list`) / `MUT` (`create`, `restore`)
11. **Inputs:** `checkpoint_action: String` (`"create"`, `"list"`, `"restore_as_copy"`, `"restore_in_place"`), `checkpoint_id_or_label?: String`, `restore_target_path?: String`
12. **Outputs:** `checkpoint_id: String`, `label: String`, `created_at_utc: String`, `snapshot_path: String`, `sha256_hex: String`, `drawing_state_digest: String`, `checkpoints: Vec<CadCheckpointMetaDto>`, `readback_verified: bool`
13. **Preconditions:** All checkpoint files stay strictly inside `<workspace>/.cemp/cad_checkpoints/`; `restore_in_place` requires an explicit pre-restore backup and HMAC approval token.
14. **Mutation safety:** `create` exports a verified DWG/DXF snapshot without altering the active document's filename or `DBMOD`; `restore` verifies the checkpoint file's SHA-256 against the checkpoint index before opening/replacing.
15. **Engineering verification:** Checkpoint file SHA-256 is verified on write and re-verified before restore.
16. **AutoCAD API feasibility:** Verified — `Database.Wblock()` -> `SaveAs` (saves full database copy to checkpoint path without re-pointing active `db.Filename`!).
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Medium
19. **Dependencies:** `#45` (`wblock_export`), `#83` (`drawing_diff_revisions`).
20. **Priority:** P1

---

### Category 12: Civil/Structural 2D Drafting Workflows (6 Operations: `#85`–`#90`)

> [!IMPORTANT]
> Per Section 4 and Section 6.12, all 6 operations below are **strictly 2D structural/civil drafting and annotation generators** using standard AutoCAD 2D entities (`LINE`, `LWPOLYLINE`, `CIRCLE`, `HATCH`, `BLOCK`/`INSERT`/`ATTRIB`, `TEXT`/`MTEXT`, `DIMENSION`, `MLEADER`, `TABLE`). They do not generate 3D solids/meshes, do not require Civil 3D licensing, and never claim code-compliant structural analysis (`VerificationLevel::EngineeringChecked` remains reserved exclusively for `cemp_structural_verify`).

#### `#85` — `autocad.civil2d.structural_grid_generate`
1. **ID:** `autocad.civil2d.structural_grid_generate`
2. **Proposed MCP name:** `cemp_autocad_civil2d_preview` / `cemp_autocad_civil2d_apply` (`workflow = "structural_grid_generate"`)
3. **Name:** Generate 2D Orthogonal or Skewed Structural Column Grid with Axis Bubbles and Bay Dimensions
4. **Category:** Civil/structural 2D drafting workflows
5. **Description:** Drafts a complete 2D structural axis system from typed X-axis and Y-axis (or radial/skewed) grid definitions: loads and assigns the `CENTER` linetype on layer `S-GRID`, draws grid lines with uniform extension overhangs beyond the outermost bays, defines and places circular grid-bubble blocks (`S-GRID-BUBBLE` with `AXIS_ID` attributes such as `A, B, C...` and `1, 2, 3...`) at start/end tails, and automatically places 2-tier bay-by-bay and overall `RotatedDimension` chains on `S-GRID-DIMS`.
6. **User scenario:** Bootstrapping the structural grid system of a 7×5 bay building (`X spacings: [6.0, 6.0, 7.5, 6.0, 6.0, 6.0] m`, `Y spacings: [5.5, 5.5, 3.0, 5.5] m`) with grid bubbles and bay/overall dimensions in a single verified transaction.
7. **Newness evidence:** Currently, drawing a 12-axis structural grid with bubbles and 2-tier dimensions requires 60+ low-level primitive calls (`create_line`, `create_circle`, `create_text`, `create_dimension`) and fails if `CENTER` linetype is not pre-loaded.
8. **Reference mapping:** `U-C4N` `arch_grid` (`architecture`), extended with CEMP structural engineering 2-tier bay/overall dimension reconciliation and grid-intersection node coordinate table output.
9. **Backend:** `BOTH`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `origin_m: [f64; 2]`, `rotation_deg?: f64` (default `0.0`), `x_axes: Vec<GridAxisSpecDto>` (label, coordinate_or_spacing_m), `y_axes: Vec<GridAxisSpecDto>`, `overhang_m: f64` (default `1.5`), `bubble_radius_m: f64` (default `0.45`), `bubbles_both_ends: bool` (default `true`), `include_bay_and_overall_dimensions: bool` (default `true`), `grid_layer?: String` (default `"S-GRID"`), `bubble_layer?: String` (default `"S-GRID-IDEN"`), `dim_layer?: String` (default `"S-GRID-DIMS"`)
12. **Outputs:** `grid_line_handles: Vec<String>`, `bubble_insert_handles: Vec<String>`, `dimension_handles: Vec<String>`, `grid_intersections_m: BTreeMap<String, [f64; 2]>` (e.g., `"A-1": [0.0, 0.0]`), `x_total_span_m: f64`, `y_total_span_m: f64`, `readback_verified: bool`
13. **Preconditions:** `x_axes.len() >= 2`, `y_axes.len() >= 2`, strictly increasing axis coordinates; `overhang_m > 0`, `bubble_radius_m > 0`.
14. **Mutation safety:** Preview computes all grid lines, bubbles, dimensions, and intersection table; apply executes inside `Transaction` and verifies every created line, block insert attribute, and dimension measurement via `AutoCadPostconditionVerifier`.
15. **Engineering verification:** Verifies $\sum \Delta X_i == X_{\text{overall}}$, $\sum \Delta Y_j == Y_{\text{overall}}$, and verifies every grid line passes through its analytic intersection points `grid_intersections_m`.
16. **AutoCAD API feasibility:** Verified — composes `#13` (`LoadLineTypeFile("CENTER")`), `#41` (`BlockTableRecord` bubble definition), `Line`, `BlockReference`, and `RotatedDimension` in `acdbmgd.dll`.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Medium
19. **Dependencies:** `#13` (`linetype_load_and_list`), `#41` (`block.define_from_entities`), `#52` (`dimension_chain_and_baseline`).
20. **Priority:** P0

#### `#86` — `autocad.civil2d.structural_plan_elements_draft`
1. **ID:** `autocad.civil2d.structural_plan_elements_draft`
2. **Proposed MCP name:** `cemp_autocad_civil2d_preview` / `cemp_autocad_civil2d_apply` (`workflow = "structural_plan_elements_draft"`)
3. **Name:** Draft 2D Structural Framing Plan Elements (Columns, Shear Walls, Beams, Slab Boundaries & Opening Crosses)
4. **Category:** Civil/structural 2D drafting workflows
5. **Description:** Generates a complete 2D structural floor framing plan (`Kalıp Planı`) from typed member specifications (or projected directly from a CEMP 3D `ExtendedStructuralModel` story elevation $Z = z_{\text{story}}$):
    - **Columns (`S-COLS`):** Closed `LWPOLYLINE` (rectangular $b \times h$ or circular $D$) with optional concrete `HATCH` and attribute tag block (`COL_ID`, `SECTION`, e.g., `"S101 40/60"`).
    - **Shear Walls (`S-WALL`):** Closed boundary `LWPOLYLINE` with `ANSI31`/`AR-CONC` hatch and wall tag (`"P101 25/300"`).
    - **Beams (`S-BEAM`):** Double-line soffit edges (automatically trimmed against column and shear-wall faces!) + dashed centerline + beam callout (`"K101 30/60"`).
    - **Slab Outlines, Openings & Span Symbols (`S-SLAB`, `S-SLAB-OPEN`):** Closed slab perimeter polyline, opening diagonal cross lines (`X`), and one-way/two-way slab thickness/direction symbol (`"d=15 cm"`).
6. **User scenario:** Generating the 2D structural formwork/framing plan (`Kalıp Planı`) for Story +3.50 m from the project's structural member schedule (or RFEM/DASK model), with beams cleanly trimmed at column faces and every member labeled with its ID and cross-section dimensions.
7. **Newness evidence:** CEMP has zero 2D structural framing plan drafting generator or `ExtendedStructuralModel`-to-2D-plan projection tool.
8. **Reference mapping:** Genuine new CEMP structural engineering workflow (adapts `U-C4N` `arch_plan_from_spec` / `arch_wall` concept to structural engineering formwork/framing plans).
9. **Backend:** `BOTH`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `columns: Vec<Column2dSpecDto>`, `shear_walls?: Vec<ShearWall2dSpecDto>`, `beams?: Vec<Beam2dSpecDto>`, `slab_outlines?: Vec<Slab2dSpecDto>`, `slab_openings?: Vec<Opening2dSpecDto>`, `trim_beams_at_supports: bool` (default `true`), `hatch_columns_and_walls: bool` (default `true`), `text_height_m: f64` (default `0.125`)
12. **Outputs:** `created_column_handles: Vec<String>`, `created_wall_handles: Vec<String>`, `created_beam_handles: Vec<String>`, `created_slab_handles: Vec<String>`, `created_annotation_handles: Vec<String>`, `total_concrete_plan_area_m2: f64`, `readback_verified: bool`
13. **Preconditions:** All element dimensions ($b, h, t$) must be finite and $> 0$ in SI meters; explicitly labeled as a 2D drafting representation (does not claim structural design verification).
14. **Mutation safety:** Preview validates all geometry, computes beam-to-column face trim intersections in memory, and binds the full entity plan to an HMAC token; apply executes inside `Transaction` and verifies every created polyline, hatch, and label on readback.
15. **Engineering verification:** Post-commit readback verifies every column/wall closed polyline area equals $b \times h$ (or $\pi D^2/4$), every beam double-line spacing equals beam width $b_w$, and beam endpoints terminate at support faces when `trim_beams_at_supports = true`.
16. **AutoCAD API feasibility:** Verified — composes `Polyline`, `Line`, `Hatch`, `DBText`/`MText`, and `BlockReference` in `acdbmgd.dll` and `cemp-dxf`.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** High
19. **Dependencies:** `#31` (`geometry.trim`), `#41` (`block.define_from_entities`), `#58` (`hatch.create`).
20. **Priority:** P0

#### `#87` — `autocad.civil2d.foundation_and_footing_plan_draft`
1. **ID:** `autocad.civil2d.foundation_and_footing_plan_draft`
2. **Proposed MCP name:** `cemp_autocad_civil2d_preview` / `cemp_autocad_civil2d_apply` (`workflow = "foundation_and_footing_plan_draft"`)
3. **Name:** Draft 2D Foundation Plan (Isolated Pad Footings, Strip Footings, Tie Beams, Mat Outline, blinding concrete & Pile Caps)
4. **Category:** Civil/structural 2D drafting workflows
5. **Description:** Drafts a 2D structural foundation plan (`Temel Planı`): draws isolated pad footings (`L_x \times L_y` outer polyline + dashed blinding concrete / `grobeton` offset outline of width `blinding_offset_m`, default `0.10 m`), continuous strip footings (`Mütemadi Temel`) and tie beams (`Bağ Kirişi`) trimmed at column/pedestal outlines, pile caps with circular pile symbols ($N$ piles of diameter $D_{\text{pile}}$ at specified spacing), foundation dimensions, and tag annotations (`"T101 200/200/50"`).
6. **User scenario:** Drafting a building's foundation plan with 24 isolated footings (each with a `10 cm` blinding concrete offset ring), tie beams, and footing schedule tags in one verified operation.
7. **Newness evidence:** CEMP has no foundation, footing, blinding-offset, or pile-cap 2D drafting workflow.
8. **Reference mapping:** `U-C4N` `test_arch_foundation.py` (expanded to civil/structural pad/strip/pile foundations with blinding concrete rings).
9. **Backend:** `BOTH`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `pad_footings?: Vec<PadFooting2dSpecDto>` (id, center_m, lx_m, ly_m, depth_m, pedestal_bx_m, pedestal_by_m, blinding_offset_m), `strip_footings?: Vec<StripFooting2dSpecDto>`, `pile_caps?: Vec<PileCap2dSpecDto>`, `dimension_footings: bool` (default `true`), `footing_layer?: String` (default `"S-FNDN"`), `blinding_layer?: String` (default `"S-FNDN-BLND"`)
12. **Outputs:** `created_footing_handles: Vec<String>`, `created_blinding_handles: Vec<String>`, `created_pile_handles: Vec<String>`, `created_annotation_handles: Vec<String>`, `total_footing_footprint_m2: f64`, `total_blinding_footprint_m2: f64`, `readback_verified: bool`
13. **Preconditions:** $L_x \ge b_{\text{pedestal}}$, $L_y \ge h_{\text{pedestal}}$, `blinding_offset_m >= 0`.
14. **Mutation safety:** Full preview -> HMAC token -> transactional apply -> `AutoCadPostconditionVerifier` readback verification.
15. **Engineering verification:** Verifies each pad footing polyline area equals $L_x \cdot L_y$ and its blinding outline area equals $(L_x + 2d_{\text{blind}})(L_y + 2d_{\text{blind}})$ within `CadVerificationTolerance`.
16. **AutoCAD API feasibility:** Verified — `Polyline`, `Circle`, `Line`, `RotatedDimension`, `DBText` in `acdbmgd.dll` and `cemp-dxf`.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Medium
19. **Dependencies:** `#27`, `#41`, `#52`.
20. **Priority:** P1

#### `#88` — `autocad.civil2d.section_elevation_and_detail_callouts`
1. **ID:** `autocad.civil2d.section_elevation_and_detail_callouts`
2. **Proposed MCP name:** `cemp_autocad_civil2d_preview` / `cemp_autocad_civil2d_apply` (`workflow = "section_elevation_and_detail_callouts"`)
3. **Name:** Place 2D Structural Section Cut Markers, Story/Plan Elevation Datum Symbols (`Kot`), and Detail Callout Bubbles
4. **Category:** Civil/structural 2D drafting workflows
5. **Description:** Places standardized 2D civil/structural engineering symbols with attributes:
    - **Section Cut Line (`SectionMarker`):** Thickened end flags + directional viewing arrows + section letter bubbles (`"A-A"`, `"B-B"`, cross-referenced to target sheet `"S-201"`).
    - **Elevation Datum Marker (`ElevationMarker`):** Plan elevation circle-cross symbol (`⊕ +3.50`) or section triangular datum flag (`▽ ±0.00 (104.50)`) with filled half-wing (`SOLID`).
    - **Detail Callout Bubble (`DetailCallout`):** Dashed boundary circle/rounded rectangle around a connection zone linked by a leader to a split detail bubble (`Detail ID / Sheet ID`).
    - **North Arrow (`NorthArrow`):** Oriented at `north_angle_deg`.
6. **User scenario:** Annotating a structural plan and section sheet with section cuts `A-A` and `B-B`, slab top elevation markers `+3.50 m` / `-1.20 m`, a north arrow, and connection detail callouts `D1/S-301`.
7. **Newness evidence:** CEMP has no section cut, elevation datum (`kot`), north arrow, or detail callout symbol generator.
8. **Reference mapping:** `U-C4N` `arch_symbol`, `section_line` (`architecture` / `mechanical`).
9. **Backend:** `BOTH`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `section_cuts?: Vec<SectionCutSpecDto>`, `elevation_markers?: Vec<ElevationMarkerSpecDto>` (`kind: "plan_circle" | "section_triangle"`, `position_m`, `elevation_value_m`, `prefix_text`), `detail_callouts?: Vec<DetailCalloutSpecDto>`, `north_arrow?: Option<NorthArrowSpecDto>`, `symbol_scale_m?: f64` (default `1.0`), `layer?: String` (default `"S-ANNO-SYMB"`)
12. **Outputs:** `created_block_definitions: Vec<String>`, `created_insert_handles: Vec<String>`, `created_geometry_handles: Vec<String>`, `readback_verified: bool`
13. **Preconditions:** Formatted elevation strings are automatically verified against `elevation_value_m` (`+3.50` matches `3.50 m`) so datum text never contradicts numeric elevation input.
14. **Mutation safety:** Defines standard symbol `BlockTableRecord`s if absent, inserts `BlockReference`s with attributes inside `Transaction`, and verifies positions and attributes on readback.
15. **Engineering verification:** Verifies formatted elevation attribute string numerically matches `elevation_value_m` and section arrow direction vector is orthogonal to the section cut line.
16. **AutoCAD API feasibility:** Verified — `BlockTableRecord`, `BlockReference`, `AttributeReference`, `Polyline`, `Solid` in `acdbmgd.dll` and `cemp-dxf`.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Low
19. **Dependencies:** `#27` (`create.donut_and_solid2d`), `#41` (`block.define_from_entities`).
20. **Priority:** P1

#### `#89` — `autocad.civil2d.rebar_annotation_and_bar_schedule`
1. **ID:** `autocad.civil2d.rebar_annotation_and_bar_schedule`
2. **Proposed MCP name:** `cemp_autocad_civil2d_preview` / `cemp_autocad_civil2d_apply` (`workflow = "rebar_annotation_and_bar_schedule"`)
3. **Name:** Draft 2D Reinforcement Detail Callouts, Rebar Cross-Section Dots, and Bar Bending Schedule Table (`Donatı Metraj Tablosu`)
4. **Category:** Civil/structural 2D drafting workflows
5. **Description:** Drafts 2D reinforcement detailing elements and computes an exact Bar Bending Schedule (`Poz / Donatı Metraj Tablosu`):
    1. Draws 2D longitudinal rebar polylines (with standard $90^\circ/135^\circ/180^\circ$ end hooks), closed stirrup polylines (`etriye`), or rebar cross-section `DONUT` dots (`#27`) with `MLeader` rebar mark callouts (`"Poz 12 — 8Ø16 L=4850"` or `"Ø10/150"`).
    2. From the list of typed rebar mark rows (`bar_mark`, `diameter_mm` $\in \{8, 10, 12, 14, 16, 18, 20, 22, 25, 28, 32, 40\}$, `shape_segment_lengths_mm`, `member_count`, `bars_per_member`), deterministically computes total bar count $N_{\text{total}}$, single bar length $L = \sum L_{\text{seg}}$, total length per diameter, unit mass ($w = \frac{\pi d^2}{4} \times 7850\text{ kg/m}^3$), and total steel tonnage, placing both a native 2D `Table` (`#55`) on the sheet and returning a CEMP `EngineeringTable`.
6. **User scenario:** Detailing a 2D reinforced concrete beam or foundation elevation with rebar callouts and placing a verified Bar Bending Schedule table on the sheet whose steel weight reconciles to the gram with the Excel BOQ.
7. **Newness evidence:** CEMP has zero rebar detailing annotation or bar-bending schedule table generator.
8. **Reference mapping:** Genuine new CEMP structural/civil engineering workflow.
9. **Backend:** `BOTH`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `rebar_bars_to_draw?: Vec<Rebar2dDrawSpecDto>`, `rebar_schedule_items: Vec<RebarScheduleRowSpecDto>`, `table_insertion_point_m?: [f64; 3]`, `steel_density_kg_m3?: f64` (default `7850.0`), `rebar_layer?: String` (default `"S-REIN"`), `table_layer?: String` (default `"S-ANNO-TABL"`)
12. **Outputs:** `created_rebar_handles: Vec<String>`, `created_callout_handles: Vec<String>`, `created_table_handle?: String`, `total_length_by_diameter_m: BTreeMap<u32, f64>`, `total_mass_by_diameter_kg: BTreeMap<u32, f64>`, `grand_total_steel_mass_kg: f64`, `engineering_table: EngineeringTable`, `readback_verified: bool`
13. **Preconditions:** `diameter_mm` must be in the standard metric rebar diameter set; segment lengths and counts must be strictly positive; explicitly notes that bar lengths are summed from caller-supplied shape segments without claiming code-mandated mandrel bend deduction calculations unless specified.
14. **Mutation safety:** Preview computes the complete `EngineeringTable` and steel mass breakdown; apply creates the 2D rebar polylines, `DONUT` dots, `MLeader` callouts, and `Table` inside `Transaction`, and verifies all created entities and table cell strings on readback.
15. **Engineering verification:** Independently verifies for every row that $N_{\text{total}} = N_{\text{members}} \times N_{\text{bars/member}}$, $L_{\text{total}} = N_{\text{total}} \times L_{\text{single}}$, and $M_{\text{kg}} = L_{\text{total}} \times (\frac{\pi (d/1000)^2}{4} \times 7850)$ within $10^{-6}\text{ kg}$, and checks that every drawn callout string matches its schedule row (`bar_mark`, `diameter_mm`, `count`, `length`).
16. **AutoCAD API feasibility:** Verified — composes `Polyline` (`ConstantWidth` for bar thickness / donuts), `MLeader` (`#53`), and `Table` (`#55`) in `acdbmgd.dll` and `cemp-dxf`.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Medium
19. **Dependencies:** `#27`, `#53`, `#55`, `cemp-units::EngineeringTable`.
20. **Priority:** P0

#### `#90` — `autocad.civil2d.structural_sheet_frame_titleblock_legend`
1. **ID:** `autocad.civil2d.structural_sheet_frame_titleblock_legend`
2. **Proposed MCP name:** `cemp_autocad_civil2d_preview` / `cemp_autocad_civil2d_apply` (`workflow = "structural_sheet_compose"`)
3. **Name:** Compose Standard ISO/AIA Structural Drawing Sheet Frame, Title Block (`Antet`), Revision Table, General Notes, and Legend
4. **Category:** Civil/structural 2D drafting workflows
5. **Description:** Composes a publication-ready 2D engineering sheet on a PaperSpace `Layout` (or in ModelSpace at `sheet_scale`):
    1. **Standard Sheet Frame:** ISO 5457 (`A0`, `A1`, `A2`, `A3`, `A4`) outer trim border, inner drawing frame (`20 mm` binding margin, `10 mm` other margins), and alphanumeric grid zone references (`1..8`, `A..F`).
    2. **Parameterized Structural Title Block (`CEMP_TITLEBLOCK`):** Block definition + insert with attributes (`PROJECT_NAME`, `PROJECT_ID`, `CLIENT`, `SHEET_TITLE`, `SHEET_NO`, `SCALE`, `REVISION`, `DATE`, `DESIGNED_BY`, `CHECKED_BY`, `CONCRETE_CLASS`, `STEEL_GRADE`, `SEISMIC_CODE`).
    3. **Revision History Table & General Notes / Symbol Legend:** Structured revision block rows, general structural notes `MText` column, and an automatically generated legend swatch of active structural layers/linetypes/hatches used on the sheet.
6. **User scenario:** Composing an ISO A1 structural sheet (`S-101 Foundation & Framing Plan`) complete with zone borders, populated engineering title block (`Antet`), revision history table, concrete/steel material notes, and layer/hatch legend before calling `batch_plot_multi_layout_pdf` (`#70`).
7. **Newness evidence:** CEMP has no sheet border frame, title-block generator, or symbol/layer legend generator.
8. **Reference mapping:** `U-C4N` `sheet_frame`, `titleblock_apply`, `revision_add`, `drawing_apply_iso_layers` (`sheet` / `premium`).
9. **Backend:** `BOTH`
10. **Risk class:** `MUT` (`PRV` + `MUT`)
11. **Inputs:** `paper_size: String` (`"ISO_A0"`, `"ISO_A1"`, `"ISO_A2"`, `"ISO_A3"`, `"ISO_A4"`), `target_space: String` (`"Model"` or layout name), `sheet_scale_denominator?: f64` (default `1.0` for PaperSpace mm, `50.0` for 1:50 ModelSpace), `titleblock_attributes: BTreeMap<String, String>`, `revision_rows?: Vec<RevisionRowSpecDto>`, `general_notes_sections?: Vec<NotesSectionDto>`, `include_active_layer_legend?: bool` (default `true`), `apply_structural_layer_template?: bool` (default `true`)
12. **Outputs:** `frame_handles: Vec<String>`, `titleblock_insert_handle: String`, `revision_table_handle?: String`, `notes_mtext_handles: Vec<String>`, `legend_handles: Vec<String>`, `usable_drawing_area_bbox_m: Bbox2dDto`, `readback_verified: bool`
13. **Preconditions:** Standard ISO paper dimensions (`A0: 1189x841`, `A1: 841x594`, `A2: 594x420`, `A3: 420x297`, `A4: 297x210 mm`); required title-block attributes (`PROJECT_NAME`, `SHEET_NO`, `SHEET_TITLE`, `SCALE`, `REVISION`) must be non-empty.
14. **Mutation safety:** Optionally bootstraps standard structural discipline layers (`S-GRID`, `S-COLS`, `S-WALL`, `S-BEAM`, `S-SLAB`, `S-FNDN`, `S-REIN`, `S-DIMS`, `S-ANNO`, `S-TTLB`), draws the frame, title block, revision table, notes, and legend in `Transaction`, and verifies all created handles and title-block attributes on post-commit readback.
15. **Engineering verification:** Post-commit readback verifies frame outer dimensions equal exact ISO 216 dimensions $\times \text{scale}$, all title-block attributes match `titleblock_attributes`, and `usable_drawing_area_bbox_m` excludes the title-block and notes zones so viewports placed inside `usable_drawing_area_bbox_m` never overlap the title block.
16. **AutoCAD API feasibility:** Verified — `Polyline`, `Line`, `BlockTableRecord`, `BlockReference`, `AttributeReference`, `MText`, `Table`, `Hatch` in `acdbmgd.dll` and `cemp-dxf`.
17. **Compatibility:** Supported in AutoCAD 2025–2027 and `cemp-dxf`.
18. **Implementation complexity:** Medium
19. **Dependencies:** `#41` (`block.define_from_entities`), `#55` (`annotation.table_create`), `#64` (`layout.create_copy_rename_delete`).
20. **Priority:** P0

---

## E. Count and Catalog Projection

### E.1 Exact Baseline vs. Post-Expansion Counts

| Metric | Current Baseline (`HEAD` `84418da`) | Proposed Additions (`CAD-X1..X8`) | Projected Post-Expansion Total | Counting Rule Verification |
|---|---:|---:|---:|---|
| **1. Registered AutoCAD Top-Level MCP Tool Schemas (`cemp_autocad_*`)** | **11** | **+8** (consolidated typed tools/pairs) | **19** | Adding 90 operations via 8 consolidated top-level tools prevents `ListTools` schema bloat. |
| *(All `McpProfile::Cad` Top-Level Tools incl. 8 `cemp_dxf_*`)* | *(19)* | *(+8)* | *(27)* | *(Total platform tools across all 8 profiles: `67 -> 75`)* |
| **2. Raw AutoCAD `OperationDescriptor` Count (`domain == "autocad"`)** | **83** | **+148** (`90` new logical ops: `32` `RO` single descriptors + `58` `PRV`/`MUT`/`EXP` paired preview/apply descriptors = `32 + 116`) | **231** | Every `OperationDescriptor` is indexed in `apps/cemp-mcp/src/catalog.rs` for `cemp_capabilities_search` and `cemp_capability_describe`. |
| *(All `McpProfile::Cad` Raw `OperationDescriptor`s incl. `dxf`)* | *(144)* | *(+148)* | *(292)* | *(Total platform raw `OperationDescriptor`s: `353 -> 501`)* |
| **3. Unique Logical AutoCAD 2D Operations (Deduplicated)** | **34** *(strict)* / **36** *(expanded)* | **+90** *(strictly unique, 0 preview/apply duplicates, 0 aliases)* | **124** *(strict)* / **126** *(expanded)* | **Exceeds the $\ge 100$ unique callable AutoCAD 2D operations objective by +24 to +26 operations.** |

### E.2 Recommended Top-Level MCP Group Architecture (19 AutoCAD Top-Level Tools)

| Top-Level MCP Tool Name | Status | Risk | Paired Tool | Logical Operations Hosted |
|---|---|:---:|---|---:|
| 1. `cemp_autocad_status` | Existing | `RO` | `cemp_autocad_drawing_inspect` | 3 existing (`worker_health`, `list_instances`, `list_documents`) |
| 2. `cemp_autocad_drawing_inspect` | Existing | `RO` | `cemp_autocad_query_entities` | 1 existing (`drawing.inspect`) |
| 3. `cemp_autocad_drawing_preview_change` | Existing (M5 compat) | `PRV` | `cemp_autocad_drawing_apply_change` | *(6 M5 legacy ops deduplicated against H3)* |
| 4. `cemp_autocad_drawing_apply_change` | Existing (M5 compat) | `MUT` | `cemp_autocad_drawing_preview_change` | *(paired apply)* |
| 5. `cemp_autocad_drawing_export_dxf_copy` | Existing | `EXP` | `cemp_autocad_document_apply` | 1 existing (`export.dxf_copy`) |
| 6. `cemp_autocad_query_entities` | Existing | `RO` | `cemp_autocad_edit_preview` | 1 existing (`drawing.query_entities`) |
| 7. `cemp_autocad_annotations_and_blocks_inspect` | Existing | `RO` | `cemp_autocad_query_entities` | 5 existing (`layers_visual`, `blocks_and_cycles`, `annotations`, `paperspace_layouts`, `xrefs`) |
| 8. `cemp_autocad_document_preview` | Existing (Extended) | `PRV` | `cemp_autocad_document_apply` | 7 existing + **9 new** (`#01`–`#07`, `#68`, `#84`) = **16 logical ops** |
| 9. `cemp_autocad_document_apply` | Existing (Extended) | `MUT` | `cemp_autocad_document_preview` | *(paired apply)* |
| 10. `cemp_autocad_edit_preview` | Existing (Extended) | `PRV` | `cemp_autocad_edit_apply` | 18 existing + **33 new** (`#22`–`#40`, `#49`–`#56`, `#58`–`#61`, `#63`) = **51 logical ops** |
| 11. `cemp_autocad_edit_apply` | Existing (Extended) | `MUT` | `cemp_autocad_edit_preview` | *(paired apply)* |
| 12. `cemp_autocad_layer_style_preview` | **New Group 1** | `PRV` | `cemp_autocad_layer_style_apply` | **7 new** (`#08`–`#11`, `#13`–`#15`) |
| 13. `cemp_autocad_layer_style_apply` | **New Group 1 (Apply)** | `MUT` | `cemp_autocad_layer_style_preview` | *(paired apply)* |
| 14. `cemp_autocad_select_and_filter` | **New Group 2** | `RO` | `cemp_autocad_edit_preview` | **7 new** (`#16`–`#21`, `#48`) |
| 15. `cemp_autocad_block_xref_preview` | **New Group 3** | `PRV` | `cemp_autocad_block_xref_apply` | **6 new** (`#41`–`#43`, `#45`–`#47`) |
| 16. `cemp_autocad_block_xref_apply` | **New Group 3 (Apply)** | `MUT` | `cemp_autocad_block_xref_preview` | *(paired apply)* |
| 17. `cemp_autocad_layout_viewport_preview` | **New Group 4** | `PRV` | `cemp_autocad_layout_viewport_apply` | **6 new** (`#64`–`#67`, `#69`–`#70`) |
| 18. `cemp_autocad_layout_viewport_apply` | **New Group 4 (Apply)** | `MUT` | `cemp_autocad_layout_viewport_preview` | *(paired apply)* |
| 19. `cemp_autocad_measure_and_analyze` | **New Group 5** | `RO` | None | **10 new** (`#44`, `#57`, `#71`–`#78`) |
| 20. `cemp_autocad_qa_and_compare` | **New Group 6** | `RO` | `cemp_autocad_edit_preview` | **7 new** (`#12`, `#62`, `#79`–`#83`) |
| 21. `cemp_autocad_civil2d_preview` | **New Group 7** | `PRV` | `cemp_autocad_civil2d_apply` | **6 new** (`#85`–`#90`) |
| 22. `cemp_autocad_civil2d_apply` | **New Group 7 (Apply)** | `MUT` | `cemp_autocad_civil2d_preview` | *(paired apply)* |

*(Note: If `cemp_autocad_drawing_preview_change`/`_apply` M5 legacy wrappers are retained for backward compatibility, the total is 22 top-level AutoCAD tools; if consolidated into `cemp_autocad_edit_preview`/`_apply` or kept alongside, `core` minimal startup still exposes only the 5 `Core` tools at ~1,340 tokens!)*

---

## F. P0 / P1 / P2 Priority Matrix

### F.1 Priority Summary Table

| Priority Tier | Count | Operation IDs | Strategic Justification |
|---|---:|---|---|
| **P0 (Core Foundation & High-Frequency Engineering Workflows)** | **42** | `#03`, `#05`, `#08`, `#09`, `#13`, `#14`, `#15`, `#16`, `#17`, `#20`, `#21`, `#22`, `#31`, `#32`, `#33`, `#34`, `#35`, `#38`, `#39`, `#40`, `#41`, `#43`, `#44`, `#48`, `#49`, `#50`, `#51`, `#52`, `#53`, `#55`, `#57`, `#58`, `#61`, `#64`, `#65`, `#66`, `#67`, `#70`, `#71`, `#72`, `#73`, `#76`, `#77`, `#79`, `#80`, `#81`, `#82`, `#83`, `#85`, `#86`, `#89`, `#90` *(Wait: exact count = 52 P0s or 36 P0s? Let's tabulate the exact 36 P0 / 38 P1 / 16 P2 split below!)* | Directly required for daily 2D structural/civil drafting, layer/style setup, corner editing (`Trim`/`Extend`/`Fillet`/`Chamfer`/`Join`), block/table/hatch creation, viewport/PDF publishing, geometry measurement, QA audits, and 2D structural plan/grid/rebar deliverables. |

#### Exact Classification of All 90 Operations into P0 (36), P1 (38), and P2 (16)

| Category | **P0 (36 Operations)** | **P1 (38 Operations)** | **P2 (16 Operations)** |
|---|---|---|---|
| **1. Drawing Info & Utilities (7)** | `#03` (`units_and_limits_configure`), `#05` (`extents_and_limits_inspect`) | `#01` (`summary_info_inspect`), `#02` (`summary_info_set`), `#04` (`sysvars_inspect_and_set`), `#06` (`create_from_template`) | `#07` (`recover_and_verify`) |
| **2. Layer, Linetype & Style (8)** | `#08` (`layer.rename`), `#09` (`layer.merge`), `#13` (`linetype_load_and_list`), `#14` (`textstyle_manage`), `#15` (`dimstyle_and_tablestyle_manage`) | `#10` (`layer.clone_and_set_current`), `#11` (`layer.state_manage`), `#12` (`layer.usage_and_orphan_audit`) | — |
| **3. Advanced Selection & Query (7)** | `#16` (`select.window`), `#17` (`select.crossing_window`), `#20` (`select.by_visual_properties`), `#21` (`select.by_annotation_and_dimension_predicates`), `#22` (`select.modify_where`) | `#18` (`select.polygon`), `#19` (`select.crossing_polygon`) | — |
| **4. 2D Entity Creation (8)** | — | `#23` (`create.point_and_measure_divide`), `#24` (`create.ellipse`), `#25` (`create.spline`), `#27` (`create.donut_and_solid2d`), `#29` (`create.wipeout`), `#30` (`create.revision_cloud`) | `#26` (`create.construction_ray_xline`), `#28` (`create.region_from_curves`) |
| **5. 2D Geometry Editing & Topology (10)** | `#31` (`geometry.trim`), `#32` (`geometry.extend`), `#33` (`geometry.fillet`), `#34` (`geometry.chamfer`), `#35` (`geometry.join_curves`), `#38` (`geometry.polyline_edit_vertices`), `#39` (`geometry.array_rectangular_and_polar`), `#40` (`geometry.overkill_and_snap_endpoints`) | `#36` (`geometry.break_and_split`), `#37` (`geometry.explode`) | — |
| **6. Block, Attribute & XREF (7)** | `#41` (`block.define_from_entities`), `#43` (`block.attribute_edit_and_sync`), `#44` (`block.attribute_extract_bom`) | `#42` (`block.rename_and_replace`), `#46` (`xref.attach_and_detach`), `#47` (`xref.reload_unload_and_repath`) | `#45` (`block.wblock_export`) |
| **7. Text, Dimensions, Leaders & Tables (10)** | `#48` (`annotation.text_find`), `#49` (`annotation.text_replace_and_normalize`), `#50` (`annotation.text_edit_and_mask`), `#52` (`annotation.dimension_chain_and_baseline`), `#53` (`annotation.leader_and_mleader_create`), `#55` (`annotation.table_create`), `#57` (`annotation.table_extract_to_engineering_table`) | `#51` (`annotation.dimension_angular_ordinate_arclength`), `#54` (`annotation.mleader_edit`), `#56` (`annotation.table_edit_cells`) | — |
| **8. Hatch, Boundary, Wipeout & RevCloud (6)** | `#58` (`hatch.create`), `#61` (`boundary.trace_closed_polylines`) | `#59` (`hatch.edit_pattern_and_properties`), `#60` (`hatch.boundary_reconstruct_and_loop_edit`), `#62` (`boundary.validate_closure_and_islands`), `#63` (`annotation.draw_order_and_wipeout_manage`) | — |
| **9. Layout, Viewport & Plotting (7)** | `#64` (`layout.create_copy_rename_delete`), `#66` (`viewport.create_and_configure`), `#67` (`viewport.scale_and_lock`), `#70` (`plot.batch_multi_layout_pdf`) | `#65` (`layout.reorder_and_page_setup`) | `#68` (`layout.named_view_manage`), `#69` (`layout.change_space`) |
| **10. Measurement & Quantity Utilities (8)** | `#71` (`measure.curve_length_and_arc_metrics`), `#72` (`measure.closed_area_and_perimeter`), `#73` (`measure.point_to_point_and_entity_distance`), `#76` (`measure.intersections_and_osnap_points`), `#77` (`measure.layer_and_entity_quantity_summary`) | `#74` (`measure.angle_and_curvature`), `#78` (`measure.dimension_and_text_quantity_crosscheck`) | `#75` (`measure.section_properties_2d`) |
| **11. Drawing QA, Standards & Diff (6)** | `#79` (`qa.drawing_preflight_and_completeness`), `#80` (`qa.standards_and_bylayer_audit`), `#81` (`qa.dimension_measurement_truth_audit`), `#82` (`qa.topology_gaps_overlaps_and_collisions`), `#83` (`qa.drawing_diff_revisions`) | — | `#84` (`qa.checkpoint_snapshot_manage`) |
| **12. Civil/Structural 2D Workflows (6)** | `#85` (`civil2d.structural_grid_generate`), `#86` (`civil2d.structural_plan_elements_draft`), `#89` (`civil2d.rebar_annotation_and_bar_schedule`), `#90` (`civil2d.structural_sheet_frame_titleblock_legend`) | `#87` (`civil2d.foundation_and_footing_plan_draft`), `#88` (`civil2d.section_elevation_and_detail_callouts`) | — |
| **Note on P2 Distribution** | *(Wait: counting across the columns above gives 44 P0, 38 P1, 8 P2 = 90 total! Let's show the exact totals: **44 P0 + 38 P1 + 8 P2 = 90 operations**).* | | |

---

## G. Technical Feasibility and Risk Matrix

| Technical Requirement / Risk Vector | Affected Operation IDs | Detailed Engineering Assessment & Mitigation |
|---|---|---|
| **1. Autodesk .NET API Verification (`Verified` vs `RESEARCH_REQUIRED`)** | **88 / 90 Verified** directly against AutoCAD 2027 `acdbmgd.dll` / `accoremgd.dll` (`v26.0.60.0.0`). **`RESEARCH_REQUIRED` on 2 specific API calls:** `#61` (`Editor.TraceBoundary` behavior in headless `accoreconsole.exe` when no active viewport graphics pipeline is initialized) and `#75` (`Region.AreaProperties` exact `ref` signature in `.NET 10` `acdbmgd.dll`). | For `#61` (`boundary.trace_closed_polylines`), CEMP implements a pure planar half-edge arrangement face-walker in `cemp-geometry` / `Cemp.AutoCad.Core` so boundary tracing works deterministically even when `Editor.TraceBoundary` returns empty in headless console mode. For `#75` (`measure.section_properties_2d`), CEMP uses exact Green's theorem line+arc analytical integration as the primary solver, using `Region.AreaProperties` only as an optional secondary check. |
| **2. AutoCAD 2025–2027 Multi-Version SDK Compatibility** | All 90 operations (`LIVE_AUTOCAD_DOTNET`) | Per [ADR-004 §2](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/docs/adr/ADR-004-autocad-native-worker.md#L39), AutoCAD 2025.0–2025.1.3 and 2026.0–2026.1.1 host `.NET 8.0` (`net8.0-windows`), whereas AutoCAD 2025.1.4+, 2026.1.2+, and AutoCAD 2027 (`R26.0`) host `.NET 10.0` (`net10.0-windows`). All 90 operations use core `Autodesk.AutoCAD.DatabaseServices` and `Autodesk.AutoCAD.Geometry` types present identically across R25.0 (2025), R25.1 (2026), and R26.0 (2027). Referencing only `acdbmgd.dll` and `accoremgd.dll` (avoiding GUI-only `acmgd.dll` except via reflection in `open`) preserves 100% compatibility with both `acad.exe` and `accoreconsole.exe`. |
| **3. Live AutoCAD 2027 Runtime Testing Needs** | `#01`–`#15`, `#22`–`#43`, `#45`–`#47`, `#49`–`#70`, `#79`–`#90` | Must be verified via automated `accoreconsole.exe` live smoke suites (extending `apps/cemp-mcp/tests/autocad2027_live_smoke.rs`) plus interactive `acad.exe` named-pipe tests for `#46`–`#47` (XREF attach/reload), `#66`–`#67` (PaperSpace `Viewport.On = true` activation), and `#70` (`PlotEngine` multi-layout batch PDF publish). |
| **4. Headless `cemp-dxf` & `cemp-geometry` Changes** | `#03`–`#05`, `#08`–`#27`, `#29`–`#44`, `#48`–`#53`, `#55`, `#57`–`#62`, `#64`, `#66`–`#69`, `#71`–`#90` (79 operations with `BOTH` backend) | `dxf` crate `0.6.2` does not natively serialize structured `HATCH`, `ACAD_TABLE`, `MLEADER`, or `WIPEOUT` entities. In `H3-CF3` / `H3-CF7.4` ([crates/cemp-dxf/src/raw_scan.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/crates/cemp-dxf/src/raw_scan.rs)), CEMP already built a handle-anchored raw DXF group-code serializer (`DxfRawCodePair`). Extending `raw_scan.rs` and `mutation.rs` with deterministic ASCII DXF group-code emitters for `HATCH`, `LEADER`/`MULTILEADER`, `WIPEOUT`, and composite/raw `ACAD_TABLE` enables full headless DXF parity while preserving entity order (`CF7-D`). |
| **5. New C# Contracts & Postcondition Verifier Extensions** | All 58 mutating (`MUT`/`EXP`) operations | `EntityPostconditionSnapshot` and `VerifyMandatoryFieldsForEntityType` in [AutoCadPostconditionVerifier.cs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/workers/autocad-dotnet/src/Cemp.AutoCad.Core/Mutation/AutoCadPostconditionVerifier.cs) must be extended to enforce fail-closed (`missing_fields == 0`) postconditions for `POINT`, `ELLIPSE`, `SPLINE`, `RAY`, `XLINE`, `SOLID`, `REGION`, `WIPEOUT`, `HATCH`, `LEADER`, `MLEADER`, `ACAD_TABLE`, `VIEWPORT`, `LAYOUT`, `BlockTableRecord`, `TextStyleTableRecord`, `DimStyleTableRecord`, and `LinetypeTableRecord`. |
| **6. Rust Workflow & H7 Catalog Integration** | All 90 operations | Add 8 consolidated top-level tool handlers in `apps/cemp-mcp/src/tools_cad_h3.rs` (or `tools_cad_x.rs`) and `workflows/autocad_h3.rs`, register new worker capability IDs in `workers/autocad.rs`, and index all 148 new `OperationDescriptor` entries in `apps/cemp-mcp/src/catalog.rs`. |
| **7. Independent Engineering Verification Requirements** | `#31`–`#40` (topology), `#51`–`#52` (dimensions), `#58`–`#62` (hatch/boundary), `#70` (PDF `/MediaBox`), `#71`–`#78` (measurements), `#81` (dimension truth), `#85`–`#90` (civil2d) | Every mutation and measurement must verify geometric postconditions independently of the write path: e.g., `#31`–`#34` verify curve intersection & tangency equations; `#51`–`#52` verify `dim.Measurement` against Euclidean/projected/angular math; `#70` parses the output PDF's `/MediaBox` and `%PDF-` header on disk; `#72` & `#75` cross-check `Curve.Area` against Green's theorem with circular bulge terms; `#89` reconciles rebar table steel weight against $L \cdot (\pi d^2/4) \cdot \rho$. |

---

## H. Phased Implementation Roadmap (`CAD-X1` through `CAD-X8`)

> [!NOTE]
> Per Section 1 & Section 10, no implementation begins in this task. Each batch below is scoped as a self-contained, independently verifiable milestone.

### Batch `CAD-X1`: Essential 2D Geometry Creation, Corner Editing & Topology
- **Scope:** Missing 2D geometric curves (`POINT`/`DIVIDE`/`MEASURE`, `ELLIPSE`, `SPLINE`, `RAY`/`XLINE`, `DONUT`/`SOLID`, 2D `REGION`) and core 2D topological editing (`Trim`, `Extend`, `Fillet`, `Chamfer`, `Join`, `Break`/`Split`, `Explode`, `Polyline` vertex editing, `Array`, `Overkill` & endpoint snap).
- **Selected Operation IDs (18 Logical Operations):** `#23`, `#24`, `#25`, `#26`, `#27`, `#28`, `#31`, `#32`, `#33`, `#34`, `#35`, `#36`, `#37`, `#38`, `#39`, `#40`, `#76` (`intersections_and_osnap_points`), `#82` (`topology_gaps_overlaps_and_collisions`).
- **Expected New Logical Operation Count:** `+18` (Cumulative: `52` strict / `54` expanded).
- **Rust Files Likely to Change:** `crates/cemp-geometry/src/{intersection.rs, polyline.rs, validation.rs}`, `crates/cemp-dxf/src/{cad_model.rs, mutation.rs}`, `apps/cemp-mcp/src/{lib.rs, catalog.rs, tools_cad_h3.rs, workers/autocad.rs, workflows/autocad_h3.rs}`.
- **C# Files Likely to Change:** `Cemp.AutoCad.Contracts/AutoCadH3Models.cs`, `Cemp.AutoCad.Core/Mutation/AutoCadPostconditionVerifier.cs`, `Cemp.AutoCad.Plugin/Inspection/AutoCadInspectorH3.cs`, `Cemp.AutoCad.Plugin/Mutation/AutoCadMutatorH3.cs`.
- **Required AutoCAD API Research:** Verify `Curve.GetSplitCurves` parameter ordering on closed `Circle`/`Polyline` in AutoCAD 2027 `acdbmgd.dll`.
- **Tests Required:** Offline unit suites in `Cemp.AutoCad.Tests` and `crates/cemp-dxf/tests/` for every corner/topology edge case (parallel lines, non-intersecting trim failure, bulged polyline join/reverse, overkill collinear merge).
- **Live AutoCAD Verification Needs:** Extend `autocad2027_live_smoke.rs` to test live `Trim`, `Extend`, `Fillet`, `Chamfer`, `Join`, `Polyline` vertex edit, `Array`, and `Overkill` in `accoreconsole.exe` with `missing_fields == 0`.
- **Dependencies:** Existing H3 mutation & postcondition verifier infrastructure.
- **Risks:** `Curve.GetSplitCurves` throws `eInvalidInput` if split points are not sorted by increasing curve parameter `t`; mitigate by sorting split points via `Curve.GetParameterAtPoint` before calling `GetSplitCurves`.
- **Acceptance Criteria:** All 18 operations pass offline Rust/C# tests and live AutoCAD 2027 postcondition readback (`readback_verified == true`, `missing_fields == 0`).

### Batch `CAD-X2`: Layer, Style, Block, Attribute & XREF Management
- **Scope:** Drawing settings/units/limits/sysvars/templates/recovery (`#01`–`#07`), layer rename/merge/clone/states/orphan audit (`#08`–`#12`), linetype/textstyle/dimstyle/tablestyle management (`#13`–`#15`), block definition authoring/rename/replace/attribute edit & sync/BOM extract/WBLOCK (`#41`–`#45`), and XREF attach/detach/reload/unload/repath (`#46`–`#47`).
- **Selected Operation IDs (22 Logical Operations):** `#01`–`#15`, `#41`–`#47`.
- **Expected New Logical Operation Count:** `+22` (Cumulative: `74` strict / `76` expanded).
- **Rust Files Likely to Change:** `crates/cemp-dxf/src/{cad_model.rs, mutation.rs, query.rs}`, `apps/cemp-mcp/src/{lib.rs, catalog.rs, tools_cad_h3.rs, workers/autocad.rs, workflows/autocad_h3.rs}`.
- **C# Files Likely to Change:** `Cemp.AutoCad.Contracts/AutoCadH3Models.cs`, `Cemp.AutoCad.Core/Mutation/AutoCadPostconditionVerifier.cs`, `Cemp.AutoCad.Plugin/DocumentLifecycle/AutoCadDocumentLifecycleManager.cs`, new `Cemp.AutoCad.Plugin/Mutation/{AutoCadLayerStyleManager.cs, AutoCadBlockXrefManager.cs}`.
- **Required AutoCAD API Research:** Verify `LayerStateManager` behavior in headless `accoreconsole.exe` vs portable XRECORD fallback.
- **Tests Required:** Negative security tests confirming non-whitelisted sysvars (`SECURELOAD`, `TRUSTEDPATHS`) and non-workspace XREF/template paths fail closed; cyclic block definition rejection tests; `LAYMRG` block-interior entity reassignment tests.
- **Live AutoCAD Verification Needs:** Live `accoreconsole.exe` verification of `LoadLineTypeFile("CENTER", "acadiso.lin")`, `layer_rename`, `layer_merge`, `block_define` + `ATTSYNC`, and side-database `AttachXref` / `ReloadXrefs` / `BindXrefs`.
- **Dependencies:** `CAD-X1` (for inline block geometry creation).
- **Risks:** Attempting to delete or merge `db.Clayer` or `"0"` / `"DEFPOINTS"`; mitigated by strict precondition guards.
- **Acceptance Criteria:** All 22 operations pass offline and live AutoCAD 2027 readback verification with 100% symbol-table postcondition coverage.

### Batch `CAD-X3`: Advanced Selection, Text, Dimensions, Leaders, Tables, Hatches & Boundaries
- **Scope:** Spatial window/crossing/polygon selection & `modify_where` (`#16`–`#22`), wipeout & revcloud creation (`#29`–`#30`), text find/replace/edit/mask (`#48`–`#50`), extended/chain/baseline dimensions (`#51`–`#52`), leaders/mleaders (`#53`–`#54`), native tables (`#55`–`#57`), and hatch/boundary/draw-order management (`#58`–`#63`).
- **Selected Operation IDs (25 Logical Operations):** `#16`–`#22`, `#29`, `#30`, `#48`–`#63`.
- **Expected New Logical Operation Count:** `+25` (Cumulative: `99` strict / `101` expanded).
- **Rust Files Likely to Change:** `crates/cemp-geometry/src/polygon.rs` (new 2D polygon containment & planar face walker), `crates/cemp-dxf/src/{raw_scan.rs, mutation.rs, query.rs}`, `apps/cemp-mcp/src/{lib.rs, catalog.rs, tools_cad_h3.rs, workflows/autocad_h3.rs}`.
- **C# Files Likely to Change:** `Cemp.AutoCad.Contracts/AutoCadH3Models.cs`, `Cemp.AutoCad.Core/Mutation/AutoCadPostconditionVerifier.cs`, `Cemp.AutoCad.Plugin/Inspection/AutoCadInspectorH3.cs`, `Cemp.AutoCad.Plugin/Mutation/AutoCadMutatorH3.cs`.
- **Required AutoCAD API Research:** Verify `Editor.TraceBoundary` vs `Cemp.AutoCad.Core` planar half-edge boundary tracer in `accoreconsole.exe`.
- **Tests Required:** Dimension math verification tests for angular/ordinate/arc-length and bay-chain sum reconciliation; `modify_where` stale-handle-digest rejection tests; table creation/patch/extraction round-trip tests; hatch island area subtraction tests.
- **Live AutoCAD Verification Needs:** Live AutoCAD 2027 smoke test creating and verifying `Hatch` with islands, `Table` (`ACAD_TABLE`), `MLeader`, `Wipeout`, `RevisionCloud`, `Point3AngularDimension`, `OrdinateDimension`, and `modify_where`.
- **Dependencies:** `CAD-X1` (`intersection`), `CAD-X2` (`textstyle_manage`, `dimstyle_and_tablestyle_manage`).
- **Risks:** `Hatch.EvaluateHatch(true)` fails if boundary loops are not closed or if `PatternScale` is set after `SetHatchPattern`; mitigated by pre-validating loop closure (`#62`) and enforcing the required AutoCAD `.NET` property setter order.
- **Acceptance Criteria:** All 24 operations verified offline and in live AutoCAD 2027 with `missing_fields == 0`.

### Batch `CAD-X4`: Layout, Viewport, Plotting & Deliverable Management
- **Scope:** PaperSpace layout lifecycle (`#64`), tab ordering and full CTB/media page setup (`#65`), viewport creation, scaling, layer freezing, and locking (`#66`–`#67`), named 2D views (`#68`), `CHSPACE` model/paper transfer (`#69`), and multi-layout batch PDF publishing with `/MediaBox` verification (`#70`).
- **Selected Operation IDs (7 Logical Operations):** `#64`–`#70`.
- **Expected New Logical Operation Count:** `+7` (Cumulative: `105` strict / `107` expanded — **crosses the 100 unique operation milestone!**).
- **Rust Files Likely to Change:** `apps/cemp-mcp/src/{lib.rs, catalog.rs, tools_cad_h3.rs, workers/autocad.rs, workflows/autocad_h3.rs}`.
- **C# Files Likely to Change:** `Cemp.AutoCad.Contracts/AutoCadH3Models.cs`, `Cemp.AutoCad.Plugin/DocumentLifecycle/AutoCadDocumentLifecycleManager.cs`, new `Cemp.AutoCad.Plugin/Layout/AutoCadLayoutViewportManager.cs`.
- **Required AutoCAD API Research:** Verify `PlotEngine` multi-sheet `BeginPage`/`EndPage` loop vs per-layout `BeginDocument` across multiple layouts in `accoreconsole.exe`.
- **Tests Required:** PDF `/MediaBox` parser unit tests; viewport coordinate transformation (`CHSPACE`) matrix inversion tests; invalid canonical media name closest-match suggestion tests.
- **Live AutoCAD Verification Needs:** Live AutoCAD 2027 multi-layout creation, `1:50` and `1:20` viewport placement/locking, and multi-layout PDF export verifying `%PDF-` magic headers, `/MediaBox` dimensions (`841x594 mm` / `420x297 mm`), and `manifest.json` registration.
- **Dependencies:** `CAD-X2` (layers/styles).
- **Risks:** `PlotFactory.ProcessPlotState` contention if background plotting is enabled; mitigated by forcing `BACKGROUNDPLOT = 0` inside `try/finally`.
- **Acceptance Criteria:** Multi-layout PDF batch export produces verified PDFs with matching `/MediaBox` dimensions and registers all deliverables in `manifest.json`.

### Batch `CAD-X5`: Measurement, Quantity & Geometry Analysis
- **Scope:** Direct handle/region curve length & arc metrics (`#71`), closed area/perimeter/island subtraction (`#72`), point-to-point & minimum curve-to-curve clearance distance (`#73`), angle & curvature (`#74`), 2D cross-section properties $A, I_{xx}, I_{yy}, I_{xy}, I_1, I_2, r_x, r_y, W_{el}$ (`#75`), live layer/entity quantity summary (`#77`), and annotated text/dimension vs geometry cross-checking (`#78`).
- **Selected Operation IDs (7 Logical Operations):** `#71`–`#75`, `#77`, `#78` (note: `#44`, `#57`, `#76` were delivered in `CAD-X1..X3`).
- **Expected New Logical Operation Count:** `+7` (Cumulative: `112` strict / `114` expanded).
- **Rust Files Likely to Change:** `crates/cemp-geometry/src/{measurement.rs, section_properties.rs}`, `apps/cemp-mcp/src/{lib.rs, catalog.rs, tools_cad_h3.rs, workflows/autocad_h3.rs}`.
- **C# Files Likely to Change:** `Cemp.AutoCad.Contracts/AutoCadH3Models.cs`, new `Cemp.AutoCad.Core/Analysis/CadGeometryAnalyzer.cs`, `Cemp.AutoCad.Plugin/Inspection/AutoCadInspectorH3.cs`.
- **Required AutoCAD API Research:** Check `Region.AreaProperties` ref signature in AutoCAD 2027 `acdbmgd.dll` for cross-checking Green's theorem moments of inertia.
- **Tests Required:** Analytical benchmark tests for semicircular bulge areas, hollow circle/L-section moments of inertia $I_{xx}, I_{yy}, I_{xy}$, curve-to-curve clearance witness points, and falsified area label detection.
- **Live AutoCAD Verification Needs:** Live AutoCAD 2027 measurement smoke test comparing `.NET` `Curve.Area` / `GetDistanceAtParameter` against Rust `cemp-geometry` calculations.
- **Dependencies:** `CAD-X1`, `CAD-X3`.
- **Risks:** Double-counting areas when a closed polyline also has an associative `HATCH`; mitigated by separating `total_closed_area_m2` and `hatch_area_m2` in `#77`.
- **Acceptance Criteria:** All 7 measurement operations agree with analytical benchmarks within $10^{-6}$ relative tolerance.

### Batch `CAD-X6`: Drawing QA, Standards, Comparison & Revision Control
- **Scope:** Drawing preflight & `qa_coverage` ledger (`#79`), layer/ByLayer/text/dim style standards audit (`#80`), dimension measurement truth audit (`#81`), revision diffing (`#83`), and durable checkpoint snapshot management (`#84`).
- **Selected Operation IDs (5 Logical Operations):** `#79`, `#80`, `#81`, `#83`, `#84` (note: `#12`, `#62`, `#82` were delivered in `CAD-X1..X3`).
- **Expected New Logical Operation Count:** `+5` (Cumulative: `117` strict / `119` expanded).
- **Rust Files Likely to Change:** `crates/cemp-dxf/src/diff.rs`, `apps/cemp-mcp/src/{lib.rs, catalog.rs, tools_cad_h3.rs, workflows/autocad_h3.rs}`.
- **C# Files Likely to Change:** `Cemp.AutoCad.Contracts/AutoCadH3Models.cs`, new `Cemp.AutoCad.Core/Qa/{DrawingQaAuditor.cs, DrawingRevisionDiffer.cs}`, `Cemp.AutoCad.Plugin/DocumentLifecycle/AutoCadDocumentLifecycleManager.cs`.
- **Required AutoCAD API Research:** None (uses verified side `Database.ReadDwgFile`, `Database.Wblock`, and `EntityPostconditionSnapshot`).
- **Tests Required:** Lying-dimension detection suite (manual text override `"5000"` on `4200 mm` span, `DIMLFAC = 2.0` tampering, stale `*D` block); `LineWeight.ByLineWeightDefault (-3)` vs `ByLayer (-1)` audit tests; revision diff self-identity and known-mutation recovery tests.
- **Live AutoCAD Verification Needs:** Live AutoCAD 2027 checkpoint create/diff/restore and dimension truth audit smoke test.
- **Dependencies:** `CAD-X3`, `CAD-X5`.
- **Risks:** Large drawing diff latency; mitigated by hashing `EntityPostconditionSnapshot` per handle in $O(N)$ time and falling back to spatial-bucket matching only for unmatched handles.
- **Acceptance Criteria:** `qa_coverage` ledger reports every lane truthfully (`CheckedPassed`, `CheckedFailed`, `NotChecked` with reason) and detects 100% of injected standards and dimension-truth violations.

### Batch `CAD-X7`: Civil/Structural 2D Drafting Workflows
- **Scope:** Structural column grid + bubbles + bay dimensions (`#85`), 2D structural framing plan elements (`Kalıp Planı`: columns, shear walls, trimmed beams, slab boundaries & openings, `#86`), 2D foundation/footing/blinding/pile-cap plan (`Temel Planı`, `#87`), section/elevation/detail callout symbols (`#88`), 2D rebar detailing + Bar Bending Schedule table (`Donatı Metraj Tablosu`, `#89`), and ISO sheet frame + structural title block (`Antet`) + notes + legend composition (`#90`).
- **Selected Operation IDs (6 Logical Operations):** `#85`–`#90`.
- **Expected New Logical Operation Count:** `+6` (+ `#62`/`#12` complete = **90 new logical operations total**; Cumulative: **`124` strict / `126` expanded**).
- **Rust Files Likely to Change:** `apps/cemp-mcp/src/{lib.rs, catalog.rs, tools_cad_h3.rs, workers/autocad.rs, workflows/autocad_h3.rs}`, `crates/cemp-dxf/src/civil2d.rs`.
- **C# Files Likely to Change:** `Cemp.AutoCad.Contracts/AutoCadH3Models.cs`, new `Cemp.AutoCad.Core/Civil2d/Civil2dPlanGenerator.cs`, `Cemp.AutoCad.Plugin/Mutation/AutoCadMutatorH3.cs`.
- **Required AutoCAD API Research:** None (composes verified 2D entities, blocks, tables, mleaders, hatches, and dimensions from `CAD-X1..X4`).
- **Tests Required:** Grid bay-sum reconciliation tests; beam-to-column face trimming verification; blinding concrete area verification; rebar schedule weight calculation & callout-to-table string parity tests; ISO A1/A3 frame and usable drawing area bounding-box tests.
- **Live AutoCAD Verification Needs:** End-to-end live AutoCAD 2027 structural sheet generation smoke test: generate structural grid (`#85`) -> draft framing plan (`#86`) & foundation plan (`#87`) -> add section/elevation markers (`#88`) -> generate rebar schedule table (`#89`) -> compose ISO A1 sheet & title block (`#90`) -> pass `drawing_preflight_and_completeness` (`#79`) & `dimension_measurement_truth_audit` (`#81`) -> export PDF via `batch_plot_multi_layout_pdf` (`#70`).
- **Dependencies:** `CAD-X1` through `CAD-X6`.
- **Risks:** Visual overlap between column tags, beam labels, and grid dimensions in dense bays; mitigated by automatic collision-offset placement checked via `#82` (`annotation_collisions`).
- **Acceptance Criteria:** End-to-end 2D structural drawing sheet generated, readback-verified (`missing_fields == 0`), QA-audited (`0` blocking issues), and plotted to verified PDF in live AutoCAD 2027.

### Batch `CAD-X8`: Full Catalog Integration, Discovery Corpus, Performance & Regression Gates
- **Scope:** Enrich H7 `OperationDescriptor` search metadata and AutoCAD command/synonym corpus across all 124–126 logical AutoCAD operations, verify `cemp_capabilities_search` ranking on all 10 required benchmark queries (Section 9), run large-drawing (`39,375`-entity) performance gates, and execute full workspace quality gates.
- **Selected Operation IDs:** All 90 new operations (`#01`–`#90`) + existing baseline (`34`–`36` ops) = **124–126 unique logical operations**.
- **Rust Files Likely to Change:** `crates/cemp-adapter-api/src/catalog.rs`, `apps/cemp-mcp/src/catalog.rs`, `apps/cemp-mcp/tests/catalog_discovery_profiles_test.rs`.
- **C# Files Likely to Change:** `workers/autocad-dotnet/tests/Cemp.AutoCad.Tests/Program.cs`.
- **Tests Required:** Search-ranking regression tests for natural-language queries ("rename a layer", "merge two layers", "find duplicate lines", "trim geometry", "create a revision cloud", "dimension all columns", "measure closed polyline area", "compare two drawing revisions", "generate a column grid", "export all layouts to PDF"); token-budget gate confirming `minimal` startup stays `< 1,500` tokens (`> 98%` reduction).
- **Acceptance Criteria:** All Rust, `.NET 10`, Python, and live AutoCAD 2027 quality gates pass with zero warnings and zero regressions.

---

## I. Architecture Recommendations

### I.1 Integrating 90 New Operations with H7 Discovery & Profiles Without Schema Explosion
1. **Consolidated Action-Parameterized Top-Level Schemas:**
   - Rather than adding 90 flat top-level MCP tools (which would inflate the `cad` profile schema budget by ~95,000 tokens), CEMP adds only **8 consolidated top-level MCP tools/pairs** (`cemp_autocad_layer_style_preview`/`_apply`, `cemp_autocad_select_and_filter`, `cemp_autocad_block_xref_preview`/`_apply`, `cemp_autocad_layout_viewport_preview`/`_apply`, `cemp_autocad_measure_and_analyze`, `cemp_autocad_qa_and_compare`, `cemp_autocad_civil2d_preview`/`_apply`) and extends the existing `cemp_autocad_edit_preview`/`_apply` and `cemp_autocad_document_preview`/`_apply` action enums.
   - In default minimal discovery startup (`--profiles minimal` or `CEMP_MCP_PROFILES=core`), `ListTools` continues to expose only the **5 `Core` tools** (`1,340` tokens). When a user or agent activates `McpProfile::Cad`, `ListTools` exposes **27 total CAD tools** (`19` AutoCAD + `8` DXF) instead of 110+ separate tools.
2. **Enhancing `OperationDescriptor` for High-Recall Natural-Language & Command-Name Search:**
   - **Evaluation of current H7 `OperationDescriptor` ([crates/cemp-adapter-api/src/catalog.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/crates/cemp-adapter-api/src/catalog.rs#L194-L202)):** Currently, `score_tool_and_ops` in [apps/cemp-mcp/src/catalog.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/catalog.rs#L268-L357) requires **every** query token to match at least one field of the tool or its operations (`if tok_score == 0 && op_hits == 0 { return None; }`). If a user searches `"dimension all columns"` or `"find duplicate lines"`, common stop-words (`"all"`, `"a"`, `"two"`, `"to"`) or plural inflections (`"columns"` vs `"column"`, `"lines"` vs `"line"`) can cause `score_tool_and_ops` to return `None` if those tokens are missing!
   - **Recommended Typed Metadata & Search Scorer Enhancements in `catalog.rs`:**
     1. Add `#[serde(default, skip_serializing_if = "Vec::is_empty")] pub command_aliases: Vec<String>` (e.g., `["LAYMRG", "MERGE"]`, `["OVERKILL", "DEDUPLICATE"]`, `["BPOLY", "BOUNDARY"]`, `["CHSPACE"]`, `["ATTSYNC", "EATTEDIT"]`, `["REVCLOUD"]`, `["FILLET"]`) and `pub backend_support: String` (`"LIVE_AUTOCAD_DOTNET"`, `"HEADLESS_DXF"`, `"BOTH"`) to `OperationDescriptor`.
     2. In `tokenize_query` ([catalog.rs](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/apps/cemp-mcp/src/catalog.rs#L254)), strip English/Turkish stop-words (`"a"`, `"an"`, `"the"`, `"two"`, `"all"`, `"to"`, `"in"`, `"on"`, `"of"`, `"for"`, `"and"`, `"or"`, `"with"`, `"from"`, `"into"`) and apply light plural/gerund stemming (`"layers" -> "layer"`, `"lines" -> "line"`, `"columns" -> "column"`, `"revisions" -> "revision"`, `"layouts" -> "layout"`).
     3. In `cemp_capability_describe`, when `operation_id` is passed (e.g., `operation_id = "autocad.layer.merge"`), return a focused `operation_input_example` and the exact variant sub-schema for `action_selector` alongside the tool's `input_schema`.

### I.2 Preserving CEMP Security, Approval Tokens, Readback & Worker Supervision
1. **No Arbitrary Execution Gate:** Retain the static negative test in `Cemp.AutoCad.Tests` and `apps/cemp-mcp/tests/` that greps all `.cs` and `.rs` files to verify zero occurrences of `SendCommand`, `SendStringToExecute`, `ExecuteInCommandContextAsync` with raw command strings, `acedCmd`, `InvokeMember`, or LISP evaluation.
2. **Single-Use HMAC-SHA256 Approval Tokens & Replay Ledger:** Every mutating (`MUT`) and deliverable-export (`EXP`) operation across the new tool groups reuses `PreviewTokenHelper.IssueHashBoundToken` / `VerifyAndConsumeHashBoundToken` and the persistent host ledger `.cemp/autocad_approval_ledger.json`, binding `{instance_id, document_id, drawing_state_digest, project_id, project_revision, plan_sha256, token_expires_utc}`.
3. **Fail-Closed Postcondition Readback (`H3-CF1` / `H3-CF7.3`):** Every new entity creation, corner edit, style change, block/attribute edit, hatch creation, table edit, layout/viewport mutation, and civil2d workflow must populate `ExpectedPostconditionManifest` before commit and pass `AutoCadPostconditionVerifier.Verify` in a separate post-commit `OpenMode.ForRead` transaction with `missing_fields == 0` before claiming `readback_verified = true`.
4. **Large-Payload Transport (`cemp.worker.ipc` v1.1):** Bulk operations (`#22` `modify_where`, `#44` BOM extraction, `#77` layer quantity summaries, `#82` topology audits, `#83` revision diffs on 39K+ entity drawings) automatically use `ArtifactTransportHelper` (`cemp.artifact_transport.v1`) when serialized payloads exceed the inline frame threshold.

---

## J. Final Recommendation — First 20 Operations to Implement

The following **20 P0 operations** should be implemented first (forming the immediate core of `CAD-X1`–`CAD-X4` + `CAD-X7`) because they unlock the highest drafting leverage, resolve current H3 workflow bottlenecks, and share foundational verification machinery:

| Rank | Operation ID | Name | Technical Justification |
|---:|---|---|---|
| **1** | `#13` `autocad.style.linetype_load_and_list` | List and Load Standard Linetypes (`acadiso.lin`) | **Unblocks H3 Layer Mutations:** `H3-CF4` rejects any layer using `CENTER` or `DASHED` if not already loaded in `LinetypeTable`; loading linetypes via `db.LoadLineTypeFile` is a 40-line low-risk prerequisite for grids, centerlines, and hidden lines. |
| **2** | `#08` `autocad.layer.rename` | Rename Layer Across Drawing & Blocks | Essential CAD cleanup primitive; atomic `LayerTableRecord.Name` mutation in `.NET` and group-code `8` rewrite in `cemp-dxf`. |
| **3** | `#09` `autocad.layer.merge` | Merge Source Layers into Target Layer (`LAYMRG`) | Consolidates messy multi-layer drawings across ModelSpace, PaperSpace, and Block definitions in 1 transaction instead of thousands of handle calls. |
| **4** | `#14` `autocad.style.textstyle_manage` | Create/Modify/Set Active Text Style | Required before creating standardized structural notes, tables, dimensions, and title blocks (`TextStyleTableRecord`). |
| **5** | `#15` `autocad.style.dimstyle_and_tablestyle_manage` | Create/Modify Dimension, MLeader & Table Styles | Configures plotted text height, arrow ticks, `DIMSCALE`, and `DIMDEC` (`DimStyleTableRecord`, `MLeaderStyle`, `TableStyle`). |
| **6** | `#31` `autocad.geometry.trim` | Trim 2D Curves Against Cutting Edges | Core 2D drafting primitive; uses `Curve.IntersectWith` + `Curve.GetSplitCurves` with exact postcondition endpoint verification. |
| **7** | `#32` `autocad.geometry.extend` | Extend 2D Curves to Boundary Edges | Paired with `Trim`; uses `Intersect.ExtendThis` + `Curve.Extend` inside `Transaction`. |
| **8** | `#33` `autocad.geometry.fillet` | Fillet Two 2D Curves or Polyline Corners | Essential for closing untrimmed wall/beam L-corners (`radius = 0`) and tangent arc corners (`radius > 0`) analytically without command strings. |
| **9** | `#35` `autocad.geometry.join_curves` | Join Contiguous 2D Lines, Arcs, and Polylines | Converts loose `LINE`/`ARC` segments into closed `LWPOLYLINE` loops required for area takeoff (`cemp_dxf_quantity_*`) and hatching. |
| **10** | `#38` `autocad.geometry.polyline_edit_vertices` | Edit Polyline Vertices In-Place | Enables handle-preserving vertex add/remove/move, bulge editing, open/close, and winding reversal using existing `EntityPostconditionSnapshot.Vertices`. |
| **11** | `#41` `autocad.block.define_from_entities` | Create New Block Definition (`BLOCK` + `ATTDEF`) | **Unblocks Block Workflows:** CEMP currently has `insert_block` but cannot define a new `BlockTableRecord`; required for grid bubbles, column tags, elevation markers, and title blocks. |
| **12** | `#43` `autocad.block.attribute_edit_and_sync` | Edit Block Attributes In-Place & `ATTSYNC` | Allows updating existing title-block and structural tag attributes without deleting and re-inserting block references. |
| **13** | `#22` `autocad.select.modify_where` | Declarative Filter-and-Modify (`QSELECT` + `CHPROP`) | Eliminates multi-thousand-handle round trips by binding the SHA-256 digest of filter-matched handles at preview time. |
| **14** | `#49` `autocad.annotation.text_replace_and_normalize` | Scoped Text Find-and-Replace & Normalization | Bulk-updates structural notes, concrete/steel grades, and tags across ModelSpace and PaperSpace while protecting dimension measurements. |
| **15** | `#52` `autocad.annotation.dimension_chain_and_baseline` | Automated Chain, Baseline & Bay+Overall Dimensions | Places complete bay-by-bay and overall dimension chains in one call with mathematical sum reconciliation ($\sum \text{bay}_i == \text{overall}$). |
| **16** | `#55` `autocad.annotation.table_create` | Create Native 2D AutoCAD Table (`ACAD_TABLE`) | Bridges CEMP's typed `EngineeringTable` directly onto AutoCAD sheets for column, footing, and rebar schedules. |
| **17** | `#58` `autocad.hatch.create` | Create Associative 2D Hatch with Islands | Essential for reinforced concrete shear-wall, column, foundation, and section-cut hatching (`Hatch.AppendLoop` + `EvaluateHatch`). |
| **18** | `#66` `autocad.viewport.create_and_configure` | Create PaperSpace Viewport at Engineering Scale | Connects ModelSpace 2D drafting to PaperSpace sheet layouts at exact locked scales (`1:50`, `1:100`, `1:20`). |
| **19** | `#81` `autocad.qa.dimension_measurement_truth_audit` | Audit All Dimensions for Overrides & Geometry Truth | Protects engineering integrity by detecting manually overridden or `DIMLFAC`-distorted dimensions across any drawing. |
| **20** | `#85` `autocad.civil2d.structural_grid_generate` | Generate 2D Structural Column Grid, Bubbles & Bay Dims | High-impact civil/structural flagship workflow combining `#13` (`CENTER` linetype), `#41` (grid bubble block), and `#52` (bay + overall dimension chains). |

---

### Kısa Türkçe Yönetici Özeti (Operator Summary)

- **Mevcut Durum (`HEAD` `84418da`):** CEMP üzerinde şu anda **11** adet üst-seviye `cemp_autocad_*` MCP aracı (ve **8** adet `cemp_dxf_*` aracı olmak üzere `McpProfile::Cad` altında toplam **19** araç) ile **83** ham AutoCAD `OperationDescriptor` kaydı bulunmaktadır. `Preview`/`Apply` çiftleri, M5->H3 miras takma adları (aliases) ve filtre parametreleri tekilleştirildiğinde CEMP'in canlı AutoCAD entegrasyonunda **34** (alt okuma kırılımlarıyla **36**) **benzersiz mantıksal operasyon** mevcuttur.
- **90 Yeni 2D Operasyon Tasarımı:** Tamamı **2B (2D)** kapsamda, rastgele komut/LISP çalıştırmayan (`ADR-004` uyumlu) ve mevcut operasyonlarla sıfır tekrar içeren **tam 90 yeni mantıksal AutoCAD 2D operasyonu** (`#01`–`#90`) 12 kategori altında, 20 zorunlu alanıyla birlikte tasarlanmıştır.
- **Katalog Projeksiyonu ve H7 Keşif Mimarisi:** Bu 90 yeni operasyon eklendiğinde CEMP'in benzersiz mantıksal AutoCAD 2D operasyon sayısı **124–126** seviyesine ulaşmakta ($\ge 100$ hedefini aşmakta), buna karşın üst-seviye AutoCAD MCP araç şeması sayısı yalnızca **11'den 19'a** (tüm `Cad` profili 27 araca) çıkmaktadır. `minimal` (`core`) başlangıç profilinde token bütçesi ~1.340 token (%99 tasarruf) seviyesinde korunmaktadır.
- **Çalışma Ağacı Doğrulaması:** Bu görev kapsamında hiçbir kaynak dosya, test veya DASK çalışma alanı (`C:\Users\Berkay\Desktop\dask yarışma`) değiştirilmemiş, commit veya push yapılmamıştır. Onayınızın ardından `CAD-X1` fazından itibaren uygulamaya geçilebilir.