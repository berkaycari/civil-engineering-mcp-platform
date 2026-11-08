# CEMP — Civil Engineering MCP Platform

[![Rust CI](https://github.com/berkaycari/civil-engineering-mcp-platform/actions/workflows/rust-ci.yml/badge.svg)](https://github.com/berkaycari/civil-engineering-mcp-platform/actions/workflows/rust-ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://opensource.org/licenses/MIT)
[![Rust Version](https://img.shields.io/badge/rust-2021%20edition-orange.svg)](https://www.rust-lang.org/)

**CEMP (Civil Engineering MCP Platform)** is a Rust-first, cross-platform [Model Context Protocol (MCP)](https://modelcontextprotocol.io/) server and engineering platform for civil and structural engineering workflows.

CEMP equips AI agents with bounded, strongly-typed, auditable engineering operations instead of relying on slow, brittle GUI screen-scraping or unbounded code execution.

---

## Current Status: M3.1 Completed

Milestones **M1 (Foundation)**, **M1.1 (Hardening)**, **M1.1.1 (Resilience & Seam Hardening)**, and **M1.2 (Architecture Audit & Baseline)** are complete and verified on the `main` branch.
M2.1 is implemented as a tested headless geometry and DXF vertical slice.
M2.2 adds validated planar polylines, signed bulges, and LWPOLYLINE/legacy
POLYLINE adapter support. M2.3 adds deterministic geometry validation,
intersection, gap, and measurement APIs. M3.1 adds typed XLSX inspection and
basic workbook creation; quantities, workbook mutation, and formula evaluation
remain future work.

### Core Principle
$$\text{Implemented} \neq \text{Planned} \neq \text{Partially Implemented} \neq \text{Verified}$$

Only features backed by automated tests in this repository are certified as implemented.

---

## Workspace Architecture

```text
civil-engineering-mcp-platform/
├── Cargo.toml
├── apps/
│   └── cemp-mcp/              # MCP Server executable & tool router (rmcp v0.3)
├── crates/
│   ├── cemp-units/            # Compile-time dimension-safe physical quantities
│   ├── cemp-geometry/         # Canonical meter-based 2D geometry domain
│   ├── cemp-dxf/              # Headless DXF import/export adapter
│   ├── cemp-excel/            # Typed XLSX inspection and creation adapter
│   ├── cemp-project/          # Project identity, atomic storage & artifact manifests
│   └── cemp-adapter-api/      # Multi-language worker contracts & 7-level verification
└── docs/
    ├── milestones/
    │   ├── M1-acceptance-record.md  # Official M1/M1.1/M1.1.1 verification record
    │   ├── M2.1-acceptance-record.md
    │   ├── M2.2-acceptance-record.md
    │   └── M2.3-acceptance-record.md
    ├── architecture/
    │   └── system-audit.md          # In-depth architectural audit & risk inventory
    └── adr/
        └── ADR-001-headless-dxf-geometry-engine.md  # DXF library and boundary decision
```

### Implemented MCP Tools
The `cemp-mcp` binary currently provides five verified tools over stdio JSON-RPC:
1. `cemp_system_info`: Inspects host OS, architecture, workspace directory, verified software executables (`acad.exe`, `SAP2000.exe`), and .NET runtime/SDK status.
2. `cemp_project_init`: Atomically initializes a new civil/structural project with deterministic canonical ID, revision 1, `cemp_project.json`, and initial `manifest.json`.
3. `cemp_manifest_verify`: Performs disk-level SHA-256 integrity verification and revision freshness checks on all registered artifacts in `manifest.json`.
4. `cemp_dxf_inspect`: Inspects supported DXF entities and explicit unsupported-entity diagnostics.
5. `cemp_dxf_workflow`: Imports, validates, exports, and reopens supported DXF geometry.

---

## Quick Start

### Prerequisites
- [Rust toolchain](https://rustup.rs/) (stable, 2021 edition)

### Build
```powershell
cargo build --workspace
```

### Run All Tests
```powershell
cargo test --workspace --all-targets
```

### Run MCP Server
```powershell
# Run with explicit workspace directory
cargo run -p cemp-mcp -- --workspace ./my-engineering-workspace

# Or inspect system info via CLI diagnostic flag
cargo run -p cemp-mcp -- --system-info
```

---

## Project Documentation

- [Unified Project Roadmap](ROADMAP.md)
- [Project plan redirect](PROJECT_PLAN.md)
- [M1 Milestone Acceptance Record](docs/milestones/M1-acceptance-record.md)
- [System Architecture Audit & Risk Inventory](docs/architecture/system-audit.md)
- [M2.1 Acceptance Record](docs/milestones/M2.1-acceptance-record.md)
- [M2.2 Acceptance Record](docs/milestones/M2.2-acceptance-record.md)
- [M2.3 Acceptance Record](docs/milestones/M2.3-acceptance-record.md)
- [M3.1 Acceptance Record](docs/milestones/M3.1-acceptance-record.md)
- [ADR-001: Headless DXF Geometry Engine](docs/adr/ADR-001-headless-dxf-geometry-engine.md)
- [ADR-002: Rust XLSX engine boundary](docs/adr/ADR-002-excel-engine.md)

---

## Engineering Safety Notice

> [!CAUTION]
> Outputs produced by CEMP (including drawing files, structural model definitions, analysis tables, and quantity schedules) **do not constitute certified engineering designs**.
> CEMP does not replace the professional judgment, code compliance checks, or formal stamping of a licensed professional engineer (PE / SE / İMO). All calculations and deliverables must undergo independent human engineering verification.

---

## License

This project is licensed under the MIT License. See [Cargo.toml](Cargo.toml) for details.
