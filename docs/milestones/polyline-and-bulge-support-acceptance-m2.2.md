# M2.2 Acceptance Record — Polyline and Bulge Support

**Status:** Completed
**Scope:** Validated planar polyline geometry and DXF adapter support

## Implemented

- `Polyline2` and `PolylineVertex2` are format-independent domain types.
- Open/closed state, vertex order, finite bulges, duplicate vertices, and
  non-zero open trailing bulges are validated.
- DXF bulges use `theta = 4 atan(b)`, with signed directed circular segments.
- Length uses exact line chord and circular arc lengths. Bounding boxes include
  cardinal arc extrema and closed final-to-first segments.
- Reader support covers planar `LWPOLYLINE` and supported legacy 2D `POLYLINE`.
- Writer support defaults to `LWPOLYLINE` and also supports `Legacy2D`.
- Layer, indexed color, and source handle metadata are preserved.
- Non-zero widths/thickness, non-default OCS, 3D/mesh/polyface/curve-fit flags,
  malformed geometry, and unsupported entities remain explicit diagnostics.

## Verification

Targeted geometry and DXF tests pass, including signed bulge geometry,
arc-extrema bounding boxes, LWPOLYLINE import, and semantic round trips using
both output encodings. Full workspace debug/release tests, formatting, checking,
clippy, and diff hygiene passed.

## Deferred

Rendered polyline widths, arbitrary OCS/UCS transformations, block expansion,
text/dimensions, topology validation, and intersection operations remain
deferred to later milestones.
