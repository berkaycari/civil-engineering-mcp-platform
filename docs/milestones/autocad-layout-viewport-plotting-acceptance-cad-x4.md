# CAD-X4 Acceptance Record — Layout, Viewport, Plotting & Deliverable Management

- **Milestone:** `CAD-X4`
- **Status:** Completed and verified
- **Date:** `2026-11-21`
- **Branch:** `main` (parent baseline commit `93388f5886278fae7d08eb3f61c8c6004857f645`)
- **Roadmap Reference:** [CEMP_AUTOCAD_MCP_UPGRADE_ROADMAP.md](file:///c:/Users/Berkay/Desktop/civil-engineering-mcp-platform/CEMP_AUTOCAD_MCP_UPGRADE_ROADMAP.md)

## 1. Delivered Scope (7 Logical AutoCAD 2D Operations)

`CAD-X4` delivered all **7** planned logical PaperSpace layout, viewport, named-view, `CHSPACE`, and multi-layout PDF batch plotting operations (`#64`–`#70`) across `crates/cemp-dxf`, the `.NET 10` AutoCAD worker (`workers/autocad-dotnet`), and the Rust MCP server (`apps/cemp-mcp`):

### A. Layout Lifecycle, Reorder & Validated Page Setup (`#64`–`#65`)
- **`#64` `layout_lifecycle`** (`cemp_autocad_layout_viewport_preview`/`apply`): Creates, copies, renames, deletes, and activates PaperSpace `Layout` tabs while protecting `"Model"` and the last remaining PaperSpace tab (`ERR_PROTECTED_LAYOUT`, `ERR_LAST_PAPERSPACE_LAYOUT`).
- **`#65` `layout_reorder_and_page_setup`** (`cemp_autocad_layout_viewport_preview`/`apply`): Contiguously reorders PaperSpace `TabOrder` (`>= 1`, keeping `"Model"` at `0`) and validates plot device (`PlotDevice`), canonical media name (`CanonicalMediaName` returning top-3 closest Levenshtein matches on mismatch), `.ctb`/`.stb` plot style sheet, orientation (matching physical `PlotPaperSize` width/height orientation), `PlotType` (`extents`, `layout`, `limits`, `window`, `display`), `scale_to_fit`, and `center_plot` via `PlotSettingsValidator` (`LIVE_AUTOCAD_DOTNET` only; fails closed in offline DXF mode).

### B. Floating PaperSpace Viewports & Named 2D Views (`#66`–`#68`)
- **`#66` `viewport_create`** (`cemp_autocad_layout_viewport_preview`/`apply`): Creates PaperSpace `Viewport` entities on target non-Model layouts with `paper_center_mm`, `paper_width_mm`, `paper_height_mm`, `model_view_center`, scale ratio (`"1:50"` -> `CustomScale = 20.0` in meters, `0.02` in millimeters, `ERR_UNITLESS_SCALE_AMBIGUOUS` on `INSUNITS = 0` without `custom_scale`), `twist_angle_deg`, `locked`, per-viewport `frozen_layers_in_viewport`, target `layer`, and computed `model_bbox`. Skips AutoCAD's overall PaperSpace layout viewport when reporting floating viewports (`i == 0 || vp.Number == 1`).
- **`#67` `viewport_inspect_scale_lock`** (`cemp_autocad_layout_viewport_preview`/`apply`): Inspects viewports (`inspect_only=true`) or updates scale, center, twist, per-viewport freeze/thaw layers, and `Locked` state with temporary unlock during edits and restored lock state on commit + readback verification.
- **`#68` `named_view_manage`** (`cemp_autocad_document_preview`/`apply`, `action="named_view_manage"`): Lists, saves, restores to active `*Active` `ViewportTableRecord` (`Editor.SetCurrentView` + `ViewportTableRecord` update + optional `LayerStateManager.RestoreLayerState`), and deletes 2D WCS top-down `ViewTableRecord` views (`ViewDirection == (0,0,1)`, `!IsPaperspaceView`).

### C. Space Transfer & Multi-Layout Batch PDF Export (`#69`–`#70`)
- **`#69` `change_space`** (`cemp_autocad_layout_viewport_preview`/`apply`): Transfers handle-selected entities (`model_to_paper` / `paper_to_model`) through a calibrated `Viewport` (`s = CustomScale`, `theta = TwistAngle`) via analytical 2D similarity matrix transformation (`Matrix3d` in AutoCAD `.NET` / 2D affine helper in `cemp-dxf`), preserving source entities on error and protecting the active `Viewport` handle from self-transfer (`ERR_CANNOT_CHSPACE_VIEWPORT`).
- **`#70` `batch_plot_multi_layout_pdf`** (`cemp_autocad_layout_viewport_preview`/`apply`): Plots selected PaperSpace layouts (or all non-Model tabs ordered by `TabOrder`) synchronously (`BACKGROUNDPLOT = 0` restored in `finally`) via `PlotFactory.CreatePublishEngine()`, supports workspace-contained per-sheet `output_directory` + optional `merge_into_single_pdf_path` via deterministic `AutoCadPdfCombiner`, verifies every generated PDF for `%PDF-` signature, SHA-256 hash, non-zero page count, and `/MediaBox` dimensions in mm (`1 pt = 25.4/72 mm`), and registers generated PDFs in `manifest.json` as `ArtifactType::ReportPdf` (`LIVE_AUTOCAD_DOTNET` only; fails closed in offline DXF mode).

## 2. Architecture & Platform Counts

- **Top-level MCP tool catalog (`apps/cemp-mcp/src/catalog.rs` & `lib.rs`):** Expanded from `74` to `76` tools (+`cemp_autocad_layout_viewport_preview`, +`cemp_autocad_layout_viewport_apply`).
- **AutoCAD worker IPC capabilities (`WorkerIpcModels.cs` & `workers/autocad.rs`):** Expanded from `19` to `21` capabilities (`autocad.layout_viewport.preview`, `autocad.layout_viewport.apply`).
- **Document lifecycle actions (`AUTOCAD_DOC_ACTIONS` & `AutoCadDocumentLifecycleRequest.AllowedActions`):** Expanded from `15` to `16` (+`named_view_manage`).
- **Layout/viewport operation suite (`AUTOCAD_LAYOUT_VIEWPORT_OP_SPECS`):** `6` discrete operations (`layout_lifecycle`, `layout_reorder_and_page_setup`, `viewport_create`, `viewport_inspect_scale_lock`, `change_space`, `batch_plot_multi_layout_pdf`).
- **Headless DXF `DxfMutationOp` variants (`crates/cemp-dxf/src/mutation.rs` & `DXF_MUTATION_OP_SPECS`):** Expanded from `63` to `70` variants (+`7` variants; `5` offline executable plus `2` fail-closed `LIVE_AUTOCAD_DOTNET` guards).

## 3. Implementation Inventory

- **Headless DXF (`crates/cemp-dxf`):**
  - `src/mutation.rs`, `src/lib.rs`: Added `7` `DxfMutationOp` variants (`63 -> 70`), `DxfLayoutRecord`, `DxfViewportRecord`, `DxfNamedView2dRecord`, `parse_cadx4_scale_ratio`, `list_dxf_layouts`, `list_dxf_viewports`, `list_dxf_named_views`, readback verification for `CEMP_VIEWPORT_PREFIX` records, analytical `change_space` transforms, and fail-closed `LIVE_AUTOCAD_DOTNET` guards for `LayoutReorderAndPageSetup` and `BatchPlotMultiLayoutPdf`.
  - `tests/drawing_mutation_tests.rs`: Added `cad_x4_dxf_layout_viewport_named_view_chspace_and_live_guards`.
- **Native AutoCAD `.NET 10` (`workers/autocad-dotnet`):**
  - Updated `WorkerIpcModels.cs`, `BridgeModels.cs`, `AutoCadH3Models.cs`, `IDrawingSession.cs`, `NamedPipeBridge.cs`, `AutoCadDrawingSession.cs`, `AutoCadDocumentLifecycleManager.cs`, `AutoCadWorkerHost.cs`, `Program.cs`, `GeometryTopologyTests.cs`, `LayersStylesBlocksXrefsTests.cs`, and `SelectionAnnotationsTablesHatchesTests.cs`.
  - Added `AutoCadCadX4Models.cs`, `AutoCadPdfCombiner.cs`, `AutoCadDocumentLifecycleManager.CadX4.cs`, `AutoCadLayoutViewportManager.cs`, and `LayoutsViewportsPlottingTests.cs`.
- **Rust MCP Server (`apps/cemp-mcp`):**
  - `src/workers/autocad.rs`: Added `CAP_AUTOCAD_LAYOUT_VIEWPORT_PREVIEW` and `CAP_AUTOCAD_LAYOUT_VIEWPORT_APPLY` (`19 -> 21`).
  - `src/workflows/autocad_h3.rs`, `src/tools_cad_h3.rs`, `src/lib.rs`: Extended `AutocadDocumentLifecycleParams` (`named_view_manage` + DXF fallback) and added `cemp_autocad_layout_viewport_preview` / `apply` (`contain_layout_viewport_ops`, `ArtifactType::ReportPdf` manifest registration, and DXF fallback).
  - `src/catalog.rs`: Extended `DXF_MUTATION_OP_SPECS` (`63 -> 70`), `AUTOCAD_DOC_ACTIONS` (`15 -> 16`), added `AUTOCAD_LAYOUT_VIEWPORT_OP_SPECS` (`6`), and added both new tools (`76` total tools).
  - `tests/`: Updated count assertions across `autocad_worker_test.rs`, `catalog_discovery_profiles_test.rs`, `dask_e2e_workflow_tests.rs`, `primavera_mcp_e2e_stdio_test.rs`, `stdio_handshake_test.rs`; added `cad_x4_catalog_discovery_layout_viewport_named_view_chspace_and_guards` in `autocad_mcp_tests.rs` and `cad_x4_live_autocad2027_layout_viewport_named_view_chspace_and_batch_pdf_smoke` in `autocad2027_live_smoke.rs`.

## 4. Verification Evidence

All checks below ran after the final code edit:

| Check / Suite | Command | Result |
|---|---|---|
| **.NET 10 Release build** | `dotnet build workers/autocad-dotnet/Cemp.AutoCad.sln -c Release -m:1 --disable-build-servers` | `Oluşturma başarılı oldu. 0 Uyarı, 0 Hata` |
| **C# unit & host suites** | `dotnet run --project workers/autocad-dotnet/tests/Cemp.AutoCad.Tests/Cemp.AutoCad.Tests.csproj --no-build -c Release` | `All 32/32 Cemp.AutoCad.Tests suites passed.` (includes `CadX4LayoutViewportPlotAndNamedViewsSuite` + `AutoCadPdfCombiner` tests) |
| **Live AutoCAD 2027 smoke (`accoreconsole.exe`)** | `cargo test -p cemp-mcp --test autocad2027_live_smoke -- --ignored --nocapture --test-threads=1` | `5 passed; 0 failed; 0 ignored` in `25.18s`; `[LIVE CAD-X4] All 7 logical CAD-X4 ops (#64-#70) verified in live AutoCAD 2027 (readback_verified=true, A3=420.16x297.04mm, A4=297.04x209.9mm, merged pages=2)!` |
| **Rust formatting** | `cargo fmt --all -- --check` | Passed (exit `0`) |
| **Rust workspace check** | `cargo check --workspace --all-targets` | Passed |
| **Rust Clippy lint** | `cargo clippy --workspace --all-targets -- -D warnings` | Passed (`0` warnings) |
| **Rust debug test suite** | `cargo test --workspace --all-targets` | `89` test blocks: `569` passed, `0` failed, `5` ignored (the 5 opt-in live AutoCAD 2027 tests verified separately above) |
| **Rust release test suite** | `cargo test --workspace --release --target-dir target/release-verify` | `100` test blocks: `574` passed, `0` failed, `5` ignored |
| **Patch hygiene** | `git diff --check` | Passed (exit `0`) |

## 5. Known Limitations & Scope Boundaries

- **Headless DXF vs. Live AutoCAD `.NET`:**
  - `layout_reorder_and_page_setup` (`#65`) and `batch_plot_multi_layout_pdf` (`#70`) fail closed with `LIVE_AUTOCAD_DOTNET` in offline headless DXF mode because PC3 plot device validation (`PlotSettingsValidator`) and AutoCAD vector PDF rasterization/plotting (`PlotFactory.CreatePublishEngine`) require the live AutoCAD host database and plotting engine.
  - Headless DXF stores PaperSpace layout metadata, floating viewport definitions, and 2D WCS named views in `CEMP_LAYOUT:`, `CEMP_VIEWPORT:`, and `ViewTableRecord` objects and verifies round-trip integrity via `verify_readback`.
- **Multi-Page Merged PDF Combiner Scope:**
  - `AutoCadPdfCombiner` deterministically merges classic `xref`-table PDF files (including `/FlateDecode` binary streams and per-page `/MediaBox` inheritance) produced by AutoCAD 2027 `DWG To PDF.pc3` (`%PDF-1.7`, `pdfplot18.hdi`) and rejects compressed PDF `/Type /XRef` streams (`ERR_UNSUPPORTED_PDF_XREF`) rather than silently dropping objects.
- **Safety & Environmental Boundaries:**
  - Zero `SendCommand`, AutoLISP, COM automation, or raw shell execution exists in production worker code.
  - Plot directories and merged PDF paths are strictly workspace-contained via `resolve_safe_workspace_path`, `"Model"` and the last remaining PaperSpace tab are protected against deletion/rename, and the active `Viewport` cannot be transferred through itself in `change_space`.
  - The interactive user `acad.exe` desktop session and `C:\Users\Berkay\Desktop\dask yarışma` remained untouched throughout implementation and verification.
