# CAD-X7 Acceptance Record — Civil / Structural 2D Drafting Workflows

- **Milestone:** `CAD-X7`
- **Status:** Completed and verified
- **Date:** `2026-11-22`
- **Branch:** `main` (parent baseline commit `88fd76f`)
- **Roadmap Reference:** [CEMP_AUTOCAD_MCP_UPGRADE_ROADMAP.md](../../CEMP_AUTOCAD_MCP_UPGRADE_ROADMAP.md)

## 1. Delivered Scope (6 Logical Civil / Structural 2D Workflows: `#85`–`#90`)

`CAD-X7` delivered all **6** planned composite Civil/Structural 2D drafting workflows (`#85`–`#90`), hosted on a new top-level MCP preview/apply tool pair `cemp_autocad_civil2d_preview` and `cemp_autocad_civil2d_apply`, expanding the top-level platform catalog from `76` to `78` tools and executing cleanly in both Headless DXF (`crates/cemp-dxf`) and Live AutoCAD 2027 `.NET 10` (`workers/autocad-dotnet`).

> **Engineering Boundary:** All `CAD-X7` outputs represent **2D drafting geometry and tabulated takeoffs (`WorkflowVerified`)**, not structural code design compliance checks.

### Delivered Workflows
- **`#85` `structural_grid_generate`** (`autocad.civil2d.{preview,apply}.structural_grid_generate`):
  - Generates orthogonal or rotated (`origin_m`, `rotation_deg`) column grids (`S-GRID`, `CENTER` linetype), auto-defined circular axis bubbles (`S-GRID-BUBBLE` with `AXIS_ID` attribute at `"start"` or `"both"` ends on `S-GRID-IDEN`), and 2-tier bay-by-bay + overall dimension chains (`S-GRID-DIMS`).
  - Validates unique axis labels, monotonic spacing ($\ge 0.10\text{ m}$), and $\sum \Delta X_i = X_{\text{total}}, \sum \Delta Y_j = Y_{\text{total}}$, returning `grid_intersections_m`, `x_total_span_m`, `y_total_span_m`, and role-grouped handle vectors (`grid_line_handles`, `bubble_insert_handles`, `dimension_handles`).
- **`#86` `structural_plan_elements_draft`** (`autocad.civil2d.{preview,apply}.structural_plan_elements_draft`):
  - Drafts 2D structural floor framing plan (`Kalıp Planı`) elements: rectangular ($b \times h$, rotated) or circular ($D$) columns (`S-COLS`), shear walls (`S-WALL`), double-line beams (`S-BEAM` + dashed `S-BEAM-CNTR`), slab boundaries (`S-SLAB`), slab openings with diagonal `X` marks (`S-SLAB-OPEN`), optional 45° section hatch lines, and structural callout tags (`S-COLS-ANNO`).
  - Supports automatic beam-to-support face trimming (`trim_beams_at_supports = true`) against column and shear wall footprints and computes `total_concrete_plan_area_m2` plus role-grouped handle vectors.
- **`#87` `foundation_and_footing_plan_draft`** (`autocad.civil2d.{preview,apply}.foundation_and_footing_plan_draft`):
  - Drafts 2D foundation plan (`Temel Planı`) elements: isolated pad footings (`S-FNDN`) with pedestals and optional blinding concrete (`grobeton`, `DASHED` on `S-FNDN-BLND`) plus optional edge dimensions, strip footings / tie beams, and pile caps with circular pile symbols + center crosshairs (`S-FNDN-PILE`).
  - Enforces $L_x \ge b_{\text{pedestal}}, L_y \ge h_{\text{pedestal}}, d_{\text{blind}} \ge 0$, returning `total_footing_footprint_m2`, `total_blinding_footprint_m2`, and role-grouped handle vectors.
- **`#88` `section_elevation_and_detail_callouts`** (`autocad.civil2d.{preview,apply}.section_elevation_and_detail_callouts`):
  - Places 2D section cut markers (cut line, orthogonal `"left"`/`"right"` viewing arrows, section/sheet bubbles), elevation datum markers (`"plan_circle"` or `"section_triangle"` with filled half-wing via `CreateDonutOrSolid2d` `"solid2d"` and locale-invariant elevation formatting `±0.00` / `+3.50`), detail callout bubbles, and oriented north arrow symbols on `S-ANNO-SYMB`.
- **`#89` `rebar_annotation_and_bar_schedule`** (`autocad.civil2d.{preview,apply}.rebar_annotation_and_bar_schedule`):
  - Draws 2D longitudinal rebar polylines with end hooks (`S-REIN`), closed stirrup boxes (`S-REIN-STIR`), and rebar cross-section filled dots (`donut`) with bar mark callouts (`"Poz ..."` on `S-REIN-ANNO`).
  - Enforces allowed metric bar diameters ($\{8, 10, 12, 14, 16, 18, 20, 22, 25, 28, 32, 40\}\text{ mm}$), computes exact unit mass $w = \frac{\pi (d/1000)^2}{4} \cdot \rho_{\text{steel}}$, emits an in-drawing `ACAD_TABLE` / DXF grid schedule on `S-REIN-SCHD`, and returns `total_length_by_diameter_m`, `total_mass_by_diameter_kg`, `grand_total_steel_mass_kg`, and a validated `cemp_units::EngineeringTable`.
- **`#90` `structural_sheet_compose`** (`autocad.civil2d.{preview,apply}.structural_sheet_compose`):
  - Composes ISO 5457 sheets (`"ISO_A0"`–`"ISO_A4"`, `"landscape"`/`"portrait"`) at configurable drawing scale with outer cut frame, inner margin border (`20 mm` filing, `10 mm` other edges), grid zone tick marks (`1..8`, `A..F`), optional standard structural layer bootstrapping (`S-GRID`, `S-COLS`, `S-WALL`, `S-BEAM`, `S-SLAB`, `S-FNDN`, `S-REIN`, `S-DIMS`, `S-ANNO`, `S-TTLB`), `CEMP_TITLEBLOCK` insertion with mandatory attribute checks (`PROJECT_NAME`, `SHEET_NO`, `SHEET_TITLE`, `SCALE`), revision history `ACAD_TABLE`, general notes text column, and disjoint `usable_drawing_area_bbox_m`.

## 2. Implementation Inventory

- **Headless DXF & Shared Workflow Compiler (`crates/cemp-dxf`):**
  - `src/civil2d.rs`: Typed request/response DTOs (`Civil2dWorkflowRequest`, `Civil2dAnalyticalSummary`), compiler (`compile_civil2d_workflow`), role-based handle mapper (`CompiledCivil2dPlan::assign_handles`), and `preview_dxf_civil2d` / `apply_dxf_civil2d`.
  - `src/mutation.rs`: Added `strip_bogus_attribute_empty_mtext` in `serialize_drawing_with_preserved` to strip empty `0/MTEXT` sub-records (`handle == 0` and empty text) emitted by `dxf 0.6.2` after `ATTRIB`/`ATTDEF`, enabling reliable multi-step `apply_dxf_batch` roundtrips after attributed block insertions.
  - `src/lib.rs`: Re-exported `civil2d` public API.
  - `tests/drawing_mutation_tests.rs`: Added `cad_x7_dxf_structural_grid_plan_foundation_callouts_rebar_and_sheet_workflows`.
- **Native AutoCAD `.NET 10` (`workers/autocad-dotnet`):**
  - `src/Cemp.AutoCad.Plugin/Mutation/AutoCadMutatorH3.cs`: Added auto-loading of standard AutoCAD linetypes (`CENTER`, `DASHED`, `HIDDEN`, `PHANTOM`, `DASHDOT`, `DOT` from `acadiso.lin`/`acad.lin` with programmatic `LinetypeTableRecord` fallback while still rejecting unknown linetypes with `LINETYPE_NOT_FOUND`) and auto-creation of standard Civil2D symbol blocks (`S-GRID-BUBBLE`, `CEMP_TITLEBLOCK`, `CEMP_SECTION_BUBBLE`, `CEMP_ELEV_DATUM`, `CEMP_DETAIL_BUBBLE`, `CEMP_NORTH_ARROW`) with non-constant `AttributeDefinition`s (while still rejecting unknown missing blocks with `BLOCK_NOT_FOUND`).
  - `src/Cemp.AutoCad.Core/Geometry/CadGeometry2dSolver.CadX7.cs`: Added C# 2D structural grid, beam trimming, footing/blinding, invariant-culture elevation string formatting, rebar steel mass schedule, and ISO sheet layout helpers.
  - `tests/Cemp.AutoCad.Tests/CivilStructuralDraftingTests.cs` & `Program.cs`: Registered `CadX7CivilStructural2dDraftingWorkflowsSuite` (`35/35` suites).
- **Rust MCP Server (`apps/cemp-mcp`):**
  - `src/workflows/autocad_h3.rs`, `src/tools_cad_h3.rs`, `src/lib.rs`, `src/catalog.rs`: Exposed `cemp_autocad_civil2d_preview` & `cemp_autocad_civil2d_apply` supporting both live AutoCAD 2027 worker dispatch (`CAP_AUTOCAD_DRAWING_EDIT_PREVIEW`/`APPLY`) and workspace DXF fallback.
  - `tests/autocad_mcp_tests.rs`: Added `cad_x7_catalog_discovery_civil2d_grid_plan_foundation_callouts_rebar_and_sheet` and updated `cad_x2` entity count assertion (`3 -> 2` after fixing phantom `dxf 0.6` empty attribute MTEXT).
  - `tests/autocad2027_live_smoke.rs`: Added `cad_x7_live_autocad2027_civil2d_structural_grid_plan_foundation_rebar_and_sheet_smoke`.

## 3. Verification Evidence

- **Formatting & Static Analysis:** `cargo fmt --all -- --check` passed; `cargo clippy --workspace --all-targets -- -D warnings` passed with `0` warnings.
- **Native `.NET 10` Build & Suite:** `dotnet build workers/autocad-dotnet/Cemp.AutoCad.sln -c Release` (`0` warnings, `0` errors) and `Cemp.AutoCad.Tests` passed **35/35** suites (including `CadX7CivilStructural2dDraftingWorkflowsSuite`).
- **Workspace Debug & Release Tests:**
  - `cargo test --workspace --all-targets`: **577 passed, 0 failed** (`8` `#[ignore]` live smoke tests).
  - `cargo test --workspace --release --target-dir target/release-verify`: passed all workspace release test suites (`582` release tests + `8` live tests = `590 passed, 0 failed`).
- **Live AutoCAD 2027 Runtime (`accoreconsole.exe`):** `cargo test -p cemp-mcp --test autocad2027_live_smoke -- --ignored --nocapture --test-threads=1` passed **8/8** tests, including `[LIVE CAD-X7] All 6 Civil/Structural 2D Drafting Workflows (#85-#90) verified in live AutoCAD 2027 with readback_verified=true!`.
