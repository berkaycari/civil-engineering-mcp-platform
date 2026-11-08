# ADR-001: Headless DXF & Geometry Engine Architecture for M2

**Status:** PROPOSED (Pre-M2 Decision Draft)
**Date:** 2026-11-08
**Target Milestone:** M2 (Headless CAD / DXF Vertical Slice)
**Author:** CEMP Architecture Team

---

## 1. Context & Problem Statement

Civil and structural engineering workflows frequently rely on Computer-Aided Design (CAD) drawings for geometry representation, structural framing plans, and detailing. AI agents interacting with engineering drawings typically face two extreme options:
1. **Fragile GUI Computer-Use:** Slow, non-deterministic screen-scraping of AutoCAD desktop windows.
2. **Proprietary Live COM Automation:** Heavy, Windows-only, licensed AutoCAD dependency requiring installed desktop instances.

For CEMP, the primary requirement is a **deterministic, headless, cross-platform engine** that can parse, generate, measure, and validate CAD drawings (DXF format) on Windows, macOS, and Linux without requiring an AutoCAD installation or license.

Before writing code or adding dependencies for Milestone M2, this ADR establishes the library selection criteria, domain modeling boundaries, unit system binding, and test verification strategies.

---

## 2. Decision Drivers

1. **Pure Rust Implementation:** No C/C++ build dependencies, no CMake requirements, and no external dynamic link libraries (`.dll` / `.so` / `.dylib`), ensuring seamless cross-platform compilation in CI.
2. **Permissive Open-Source License:** Must be compatible with CEMP's MIT license.
3. **Maturity & Active Maintenance:** Stable API with comprehensive coverage of standard AutoCAD DXF formats (R12 to R2018+), supporting both ASCII and binary formats.
4. **Clean Domain Boundary:** DXF entity models must not leak into CEMP's internal structural and geometric calculations.
5. **Strict Unit Discipline:** Binding dimensionless DXF coordinates to explicit, strongly typed CEMP units (`LengthMeter`, `LengthMm`).
6. **Robust Error Handling:** Resilient parsing that recovers from or reports unsupported entities without panics.

---

## 3. Evaluation of Candidate DXF Libraries in Rust

| Candidate Library | Maintenance & Version | License | Pure Rust? | Supported DXF Versions | Assessment |
|---|---|---|---|---|---|
| **`dxf` (`dxf-rs`)** (by Brett Bowman) | Active (v0.6.x), widely used in Rust CAD ecosystem. | MIT | **Yes** (100% Rust) | R12, R13, R14, R2000, R2004, R2007, R2010, R2013, R2018 (ASCII & Binary) | **Recommended.** Mature, comprehensive entity support (Line, Arc, Circle, LwPolyline, Polyline, Text, Insert, Block, Layer). Well-tested with Serde compatibility. |
| **`drawing` / custom parser** | N/A (In-house) | MIT | Yes | Fragmentary | **Rejected.** Writing a custom DXF specification parser from scratch incurs excessive technical debt and maintenance overhead for complex AutoCAD nuances. |
| **`libdxfrw` / `librepcb` bindings** | Low / C++ wrapper | GPL / LGPL | No (C++ FFI) | R12-R2018 | **Rejected.** C++ FFI breaks zero-dependency cross-compilation and introduces licensing friction. |

### Decision
Select **`dxf`** (`dxf-rs`) as the low-level DXF serialization and deserialization engine for CEMP.

---

## 4. Architectural Boundaries: Domain Geometry vs. DXF Entity Model

To protect CEMP's core from DXF format quirks, a strict architectural separation is mandated:

```text
[ DXF File on Disk ]
         |
         | (Low-level I/O via `dxf` crate)
         v
[ DXF Raw Entity Model ] (`dxf::entities::Entity`, `dxf::Drawing`)
         |
         | (Bidirectional Conversion & Unit Binding via `cemp-cad`)
         v
[ CEMP Domain Geometry ] (`cemp_geometry::Point3D`, `LineSegment`, `Polyline`, `Arc`)
         |
         | (Engineering Semantics & Physical Dimension Verification)
         v
[ CEMP Structural Model ] (Beams, Columns, Slabs, Grids, Clear Spans)
```

### Key Separation Rules:
1. **No DXF Types in Public Core API:** Types from the `dxf` crate shall not appear in `cemp-project`, `cemp-units`, or public MCP tool response models.
2. **Explicit Unit Binding:** DXF coordinates are dimensionless floats. When importing a DXF drawing, CEMP requires an explicit drawing unit context (e.g., `DrawingUnits::Millimeters` or `DrawingUnits::Meters`). Every imported entity is immediately converted to a strongly typed `Quantity<LengthDimension>`.
3. **Coordinate Systems:** CEMP uses a standard Cartesian World Coordinate System (WCS). User Coordinate Systems (UCS) within DXF files must be transformed to WCS during normalization.

---

## 5. Layer, Block, and Entity Model

1. **Entity Set for Initial M2 Slice:**
   - Geometric Primitives: `Line`, `Arc`, `Circle`, `LwPolyline` (2D lightweight polyline), `Polyline` (3D polyline).
   - Annotations & Metadata: `Text`, `MText` (read-only in initial slice), `Dimension` (inspection).
   - Structural Organization: `LayerTable` (layer name, color, linetype, visibility flag), `BlockTable` / `Insert` (reusable component instances).
2. **Handling Unsupported or Corrupted Entities:**
   - When encountering unsupported DXF entity types (e.g., proprietary proxy graphics, 3D solids, complex splines):
     - The parser **must not panic**.
     - The entity is logged as an `UnsupportedEntityWarning` detailing handle ID, entity type, and layer.
     - Known supported entities in the drawing must be successfully parsed and preserved.

---

## 6. Verification & Testing Strategy

M2 implementation will be verified through four complementary testing tiers:

1. **Deterministic Geometry Tests:**
   - In-memory creation of geometric entities, computing lengths, areas, intersections, and centroids using exact arithmetic.
2. **Round-Trip Tests (Memory $\to$ DXF $\to$ Memory):**
   - Create a CEMP geometry collection.
   - Export to a DXF byte buffer or temporary file.
   - Re-parse the exported DXF using an independent parsing path.
   - Assert that entity coordinates, counts, layers, and properties match within strict floating-point tolerance ($\epsilon = 10^{-6}\text{ mm}$).
3. **Golden-File Tests:**
   - Curate a suite of minimal, standard reference DXF files (e.g., simple beam section, multi-span portal frame grid, single-layer foundation layout).
   - Verify parsing stability, layer discovery, and entity extraction against baseline golden snapshots.
4. **Corrupted File & Security Tests:**
   - Feed truncated, corrupted, and maliciously crafted DXF files (e.g., deeply nested block definitions, circular block references) to ensure graceful error return (`CadError::ParseError`) without stack overflows or crashes.

---

## 7. Next Steps for M2 Execution

1. Introduce `crates/cemp-geometry` for pure domain primitives (`Point3D`, `LineSegment`, `Polyline2D`, `BoundingBox`).
2. Introduce `crates/cemp-cad` containing:
   - Dependency on `dxf` crate.
   - DXF reader/writer adapter implementing `cemp-adapter-api::AdapterContract`.
   - Drawing inspection, measurement, and validation logic.
3. Expose initial CAD MCP tools:
   - `cemp_cad_dxf_inspect`: Summary of drawing layers, entity counts, extents, and coordinate bounds.
   - `cemp_cad_dxf_generate`: Deterministic generation of framing drawings from project definitions.
   - `cemp_cad_dxf_validate`: Automated checking for duplicate lines, overlapping segments, and unclosed boundary polylines.
