# M2.4 Acceptance Record - DXF Workflow Integration

**Date:** 2026-11-08
**Status:** Implemented and reliability hardened through M2.4.2
**Milestone:** M2.4 of M2

## Implemented

- `cemp-dxf::DxfWorkflow` adds deterministic drawing inspection with optional layer
  filtering and stable entity-type counts.
- The workflow imports DXF into the existing geometry model, runs the existing
  tolerance-aware validation, exports supported geometry, and reopens the export
  for metadata and geometry readback verification.
- `$INSUNITS` and explicit unitless overrides remain handled by the existing DXF
  adapter; export units are explicit and canonical geometry remains metre-based.
- Strict and permissive policies preserve explicit unsupported-entity behavior.
  Permissive imports report entity type, layer, handle, and reason; no skipped
  entity is reported as converted.
- `cemp_dxf_inspect` and `cemp_dxf_workflow` expose typed MCP inputs and structured
  JSON reports. Both resolve paths through the existing workspace containment
  policy, reject output overwrites unless requested, and never execute shell or
  script commands.
- DXF exports are written beside the target, reopened and verified, then replaced
  with atomic rename when no target exists or rollback-based replacement when a
  target exists. Existing targets survive export, verification, and replacement
  failures.
- Temporary DXF and manifest files use exclusive creation. Replacement and
  restoration failures preserve recovery artifacts and report their exact paths.
- Manifest registration uses a temporary file and staged replacement with rollback.
  The workflow report explicitly returns `NotAttempted`, `Succeeded`, or `Failed`,
  including the replacement strategy.

## Supported and unsupported entities

Supported: planar LINE, CIRCLE, ARC, LWPOLYLINE, and supported planar legacy 2D
POLYLINE, including closed/open state, signed bulges, layer, color, and handle
metadata. Unsupported or lossy cases include arbitrary OCS/UCS, non-planar and
3D geometry, non-zero widths/thickness, blocks, text, dimensions, and other
advanced DXF entities. These produce strict errors or deterministic warnings.

## Verification

Added workflow integration tests cover deterministic and layer-filtered inspection,
unit conversion, import/validation/export/readback, permissive unsupported
diagnostics, exclusive temporary output, injected DXF write/replacement/
restoration failures, and output preservation. MCP integration tests cover
workspace path containment, overwrite protection, injected manifest write/
replacement/restoration failures, successful and failed atomic registration, and
registration status reporting. The existing geometry and DXF suites continue to
cover bulge, arc, closed/open polyline, malformed input, and round-trip behavior.

Quality gates passed on Windows:

```text
cargo fmt --check
cargo check --workspace --all-targets
cargo test --workspace
cargo test --workspace --release
cargo clippy --workspace --all-targets -- -D warnings
git diff --check
```

## Known limitations

Workflow reports validation diagnostics but does not repair invalid topology,
expand blocks, transform arbitrary coordinate systems, or claim engineering
compliance. Manifest registration is performed when the workspace contains an existing project
manifest; standalone workspaces report `NotAttempted` and remain usable without
one. Preview/diff/apply and revision-aware mutations remain outside M2.4.
