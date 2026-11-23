# M2.3 Acceptance Record — Geometry Validation and Measurement

**Status:** Completed
**Scope:** Deterministic planar geometry predicates, measurements, and reports

## Implemented

- Scale-aware `GeometricTolerance` with absolute linear, angular, and relative
  components plus validated construction through `try_new`.
- Typed intersection results for line-line, line-circle, line-arc, circle-circle,
  and arc-arc operations, including point, tangent, two-point, overlap, and
  coincident classifications.
- Exact length measurements for supported primitives and bulged polylines.
- Circle area and closed polyline area with signed circular-segment contributions
  from directed bulge arcs. Self-intersecting contours are rejected.
- Deterministic validation reports containing stable codes, severity, entity
  indices, source handles, layers, distances, and applied tolerance.
- Duplicate/overlap diagnostics, polyline self-intersection checks, and
  near-connectivity gap detection without modifying the input model.

M2.3.1 hardening adds dimensionally valid cross-product tolerances, arc interval
filtering, tangent preservation, mixed polyline/primitive dispatch, stricter
adjacent-segment topology checks, and a custom-tolerance area API.

M2.3.2 adds endpoint-safe line-circle filtering, Circle-Line validation
dispatch, reverse-directed arc duplicate classification, and focused regression
tests for each case.

M2.3.3 distinguishes single arc endpoint contact from positive-length overlap
using direction-independent angular interval intersection, while preserving
reverse-directed equivalence and adjacent bulge segment endpoint contacts.

## Mathematical conventions

Linear comparisons use `absolute_tolerance + relative_tolerance * max(|a|, |b|, 1)`.
Cross products and squared distances use a length-squared tolerance instead of
comparing metre-valued tolerances directly with metre-squared quantities.
Directed arc intersections preserve signed sweep direction. Closed polyline area
is returned as a non-negative `AreaM2`; open, self-intersecting, and overlapping
contours are indeterminate for area measurement.

## Verification

The geometry suite contains 25 passing tests covering tolerance dimensionality,
arc interval classification, tangent preservation, circle tangency, endpoint
intersections, single arc endpoint contacts, same-circle overlaps, disjoint
arcs, reverse-directed arcs, adjacent bulge arcs, orientation, bulge geometry,
measurements, gaps, and report metadata. Workspace debug/release tests,
formatting, checking, clippy, and diff hygiene passed for M2.3.3.

## Known limitations

Full spatial indexing, arbitrary OCS/UCS transformations, topology repair,
polygon Boolean operations, and MCP exposure remain deferred. Unsupported
primitive combinations are reported explicitly by validation rather than being
silently treated as no intersection.
