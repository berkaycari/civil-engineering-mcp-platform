# ADR-001: Headless DXF & Geometry Engine

**Status:** ACCEPTED for M2.1 and M2.2
**Date:** 2026-11-08
**Target:** M2 Headless CAD / DXF vertical slice

## Context

CEMP needs deterministic DXF interchange without AutoCAD, COM, GUI automation, native
CAD installations or application-specific objects in the engineering domain model.
The geometry model must remain usable and testable independently of the file format.

## Library evaluation

| Candidate | Version evaluated | License | Relevant capabilities | Decision |
|---|---:|---|---|---|
| `dxf` / `dxf-rs` (`dxf` crate) | 0.6.2 | MIT | Pure Rust; ASCII and binary DXF; R12 through R2018 versions; LINE, CIRCLE, ARC, LWPOLYLINE, layers, handles and blocks; structured load/save errors | **Selected** |
| `acadrust` | Current crate/repository candidate at evaluation time | MPL-2.0 | Promising broader CAD model surface, but less established release/API evidence for this slice and a copyleft file-level license obligation | Rejected |

The selected crate has a focused API for loading and saving `Drawing` values, supports
Windows, macOS and Linux through pure Rust, and avoids a new runtime or native build
dependency. The MIT license matches CEMP's licensing preference. The rejected MPL-2.0
option would require additional redistribution compliance; its advertised feature breadth
did not outweigh the integration and API stability uncertainty for this first slice.

## Decision

Use `dxf = "0.6.2"` only in `cemp-dxf`. `cemp-geometry` owns the public engineering
model and does not expose DXF types.

The canonical internal length unit is meters, represented by `cemp-units::LengthMeter`.
Angles are radians, counterclockwise from +X, and arcs sweep counterclockwise from
start to end, crossing 0 when needed. DXF degrees and drawing units are converted only
at the adapter boundary.

M2.1 supports planar modelspace LINE, CIRCLE and ARC entities. M2.2 extends the
same boundary to validated planar LWPOLYLINE and supported legacy 2D POLYLINE
entities, preserving layer,
source handle and indexed color metadata when available. `$INSUNITS` supports
millimeters, centimeters, meters, inches, feet and unitless drawings. Unitless input
requires an explicit caller override; unknown units are errors.

Non-zero Z coordinates and non-default extrusion/normal vectors are not projected.
They are rejected in strict mode or skipped with an entity/layer/handle diagnostic in
permissive mode. Unsupported entity types follow the same explicit strict/permissive policy.
Polyline widths, thickness, non-default OCS, 3D POLYLINE, mesh, polyface, and
curve-fit flags are explicitly rejected or warned rather than flattened.

## Known limitations

- M2.1 is planar XY only; arbitrary OCS/UCS transformations and 3D geometry are not supported.
- The adapter does not provide lossless preservation of all DXF styles, blocks or custom data.
- Block expansion, drawing validation and preview/apply remain future work.
- Semantic round-trip comparison uses geometric tolerances, not byte-for-byte DXF equality.

## Verification

`cemp-geometry` tests cover validation, vector operations, lengths, arc conventions,
bounding boxes and tolerance behavior. `cemp-dxf` tests cover fixture import, unit
conversion, strict/permissive diagnostics, malformed files, metadata, planar checks,
export and a LINE/CIRCLE/ARC file round trip. The dependency remains private to the
adapter crate at the workspace architecture boundary.
