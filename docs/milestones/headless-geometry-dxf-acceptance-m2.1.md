# M2.1 Acceptance Record: Headless Geometry Core & DXF Vertical Slice

**Date:** 2026-11-08  
**Status:** Implemented and locally verified  
**Milestone:** M2.1 of M2 (M2 remains in progress)

## Implemented

- `cemp-geometry` provides validated `Point2`, `Vector2`, `LineSegment2`, `Circle2`,
  `Arc2`, `BoundingBox2`, `GeometryPrimitive`, `GeometryEntity` and `GeometryModel`.
- Geometry coordinates use `cemp-units::LengthMeter` internally. Inputs reject non-finite
  values, invalid radii and degenerate lines/arcs. Angles are normalized radians with
  documented counterclockwise sweep semantics and a configurable tolerance strategy.
- `cemp-dxf` owns `dxf` 0.6.2 and converts LINE, CIRCLE and ARC entities to/from the
  domain model.
- Import supports millimeters, centimeters, meters, inches, feet and explicit overrides
  for unitless drawings. Export writes the chosen drawing unit.
- Layer, source handle and indexed color metadata are preserved when available.
- Strict import rejects unsupported/non-planar geometry. Permissive import skips it only
  with structured warnings identifying entity type, layer, handle and reason.
- Actual DXF files are used for fixtures and the in-memory LINE/CIRCLE/ARC vertical slice.

## Coordinate and format boundary

Only planar XY modelspace geometry with default +Z extrusion/normal is supported. The
adapter never silently flattens non-zero Z or tilted OCS geometry. LWPOLYLINE and bulge
handling are explicitly deferred to M2.2. DXF library types do not appear in the
geometry domain API.

## Verification

Executed successfully on Windows:

```text
cargo check --workspace --all-targets
cargo test --workspace --all-targets
```

The test run passed all workspace targets, including 11 DXF adapter tests, 10 geometry
tests, and the existing M1 suites. The acceptance tests verify unit conversions,
unitless overrides, unknown units, supported entities, metadata, malformed input,
strict/permissive unsupported-entity behavior, OCS/planar rejection and semantic
export/import round-trip.

The full quality command set remains the release gate:
`cargo fmt --check`, release tests, clippy with `-D warnings`, and `git diff --check`.

## Remaining M2 work

M2.2 should add LWPOLYLINE and bulge handling. Later M2 work should add drawing
validation, preview/diff/apply and expanded readback verification. No MCP tools,
Python workers, C# workers or AutoCAD integration are added by M2.1.
