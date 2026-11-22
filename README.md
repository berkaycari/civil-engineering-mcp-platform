# CEMP — Civil Engineering MCP Platform

[![Rust CI](https://github.com/berkaycari/civil-engineering-mcp-platform/actions/workflows/rust-ci.yml/badge.svg)](https://github.com/berkaycari/civil-engineering-mcp-platform/actions/workflows/rust-ci.yml)
[![Model Context Protocol](https://img.shields.io/badge/Model%20Context%20Protocol-MCP%20Server-0ea5e9.svg)](https://modelcontextprotocol.io/)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://opensource.org/licenses/MIT)
[![Rust Version](https://img.shields.io/badge/rust-2021%20edition-orange.svg)](https://www.rust-lang.org/)
[![Python Version](https://img.shields.io/badge/python-3.12%2B-blue.svg)](https://www.python.org/)
[![.NET Version](https://img.shields.io/badge/.NET-8.0%20%7C%2010.0-purple.svg)](https://dotnet.microsoft.com/)

**CEMP (Civil Engineering MCP Platform)** is a Rust-first, extensible civil and structural engineering automation platform powered by the [Model Context Protocol (MCP)](https://modelcontextprotocol.io/).

Its goal is to connect engineering data, geometry, CAD applications, spreadsheets, and structural analysis software through deterministic, typed, and auditable workflows. CEMP equips AI agents with bounded, strongly-typed operations instead of relying on brittle GUI screen-scraping or unrestricted arbitrary code execution.

---

## Core Engineering Principles

- **Engineering correctness over implementation speed:** Dimensions, units, and structural representations are strictly verified.
- **Data integrity over convenience:** Silent fallbacks, fabricated defaults, and unvalidated conversions are rejected fail-closed.
- **Deterministic behavior over implicit operations:** All mutations follow a 2-phase preview/apply lifecycle with cryptographic verification and automatic rollback.
- **Typed engineering models over unvalidated values:** Physical quantities cannot be silently mixed or coerced.
- **Traceability and recoverability over optimistic success:** Manifests track SHA-256 digests and revisions of all generated artifacts.

$$\text{Implemented} \neq \text{Planned} \neq \text{Partially Implemented} \neq \text{Verified}$$

Only capabilities backed by automated tests and documented acceptance records in this repository are certified as implemented.

---

## Architecture Overview

```mermaid
flowchart TD
    subgraph ClientLayer["AI Agent / IDE Client"]
        Agent["AI Coding Agent / Claude Desktop / Cursor"]
    end

    subgraph HostLayer["CEMP MCP Server (Rust)"]
        MCPServer["apps/cemp-mcp (rmcp v0.3)"]
        Supervisor["Worker Runtime & Process Supervisor"]
        Tools["29 Engineering MCP Tools"]
    end

    subgraph DomainLayer["Core Engineering Domain (Rust)"]
        Units["cemp-units (Dimension-safe quantities)"]
        Geometry["cemp-geometry (Canonical 2D geometry)"]
        Structural["cemp-structural (Vendor-neutral FEM domain)"]
        Project["cemp-project (Manifests, SHA-256, Revisions)"]
        DXF["cemp-dxf (Headless DXF engine)"]
        Excel["cemp-excel (Typed XLSX engine)"]
        AdapterAPI["cemp-adapter-api (cemp.worker.ipc v1.0 contracts)"]
    end

    subgraph WorkerLayer["External Application Workers"]
        AutoCadWorker["C# AutoCAD Worker (.NET 8) - workers/autocad-dotnet"]
        RfemWorker["Python RFEM 6 Worker (Python 3.12+) - workers/rfem-python"]
    end

    subgraph AppLayer["Host Engineering Applications"]
        AutoCADApp["Autodesk AutoCAD (DWG)"]
        RfemApp["Dlubal RFEM 6 (gRPC 127.0.0.1:9000)"]
    end

    Agent <-->|"MCP Protocol (stdio JSON-RPC)"| MCPServer
    MCPServer --> Tools
    Tools --> Units
    Tools --> Geometry
    Tools --> Structural
    Tools --> Project
    Tools --> DXF
    Tools --> Excel
    Tools --> Supervisor
    Supervisor <-->|"cemp.worker.ipc v1.0 (stdio JSONL)"| AutoCadWorker
    Supervisor <-->|"cemp.worker.ipc v1.0 (stdio JSONL)"| RfemWorker
    AutoCadWorker <-->|"Windows Named Pipe (cemp-autocad-bridge)"| AutoCADApp
    RfemWorker <-->|"Local gRPC (dlubal.api)"| RfemApp
```

---

## Current Status & Capabilities

### Capability Matrix

| Capability Area | Status | Milestones | Description |
|---|---|---|---|
| **Project Identity & Manifests** | **Implemented** | M1, M1.1, M1.1.1, M1.2 | Deterministic canonical IDs, atomic creation, SHA-256 artifact verification, path safety. |
| **Physical Quantities & Units** | **Implemented** | M1, M2.1, M6.2, M6.2.1 | Strongly-typed dimensions (length, area, volume, mass, force, moment, stress, $I$, $\gamma$, $\rho$) with exact conversions. |
| **Headless 2D Geometry & DXF** | **Implemented** | M2.1, M2.2, M2.3, M2.4 | Lines, arcs, circles, planar polylines with signed bulges, layer inspection, and closed-loop roundtrips. |
| **Excel Spreadsheets & BOQ** | **Implemented** | M3.1 – M3.5 | Typed table inspection, read/write, cell formatting preservation, fail-closed formula protection. |
| **DXF-to-Excel Quantity Takeoff** | **Implemented** | M3.5 (M3.5.1 – M3.5.5) | Measurement extraction correlated against Excel bill of quantities recipes with preview diffs. |
| **Worker Process Infrastructure** | **Implemented** | M4 (M4.1 – M4.4) | Out-of-process supervision, JSON Lines framing (`cemp.worker.ipc` v1.0), environment isolation, 7-level verification. |
| **AutoCAD Native Integration** | **Implemented** | M5 (M5.1 – M5.5) | C# .NET 8 standalone worker shim, in-process `.bundle` plugin, drawing inspection, and controlled 2-phase mutations. |
| **RFEM 6 Structural Analysis** | **Implemented** | M6.0 – M6.8 | Pilot structural adapter, read-only inspection, 2-phase model mutation, solver lifecycle, results extraction, generic `cemp_structural_verify`, DASK dynamic workflow, compatibility policy, diagnostics & packaging. |
| **Engineering Verification** | **Implemented** | M6.6, M6.7.6 | Generic `cemp_structural_verify` (`EngineeringChecked` Levels 1–7, `CHK-01`..`CHK-15`, property-level provenance). |
| **Primavera P6 & CPM Scheduling** | **Planned** | M7 | Rust-first deterministic CPM, calendar, budget/S-curve engine (`cemp-schedule`) and non-destructive XER/PMXML adapters. |
| **Python Engineering Worker Runtime** | **Planned** | M8 | Isolated Python worker runtime for allowlisted parametric modeling and scientific stack operations. |
| **CSI SAP2000 Integration** | **Planned** | M9 | OAPI-based structural adapter reusing CEMP's shared structural domain and units abstractions (deferred after M8). |
| **CSI ETABS Integration** | **Planned** | M10 | Building-system CSI OAPI structural adapter reusing M6/M9 domain and worker contracts. |

---

## Implemented MCP Tools

The `cemp-mcp` binary provides **19 verified engineering tools** over stdio JSON-RPC:

### 1. Project Management & Host Diagnostics
- `cemp_system_info`: Inspects host OS, architecture, workspace directory, detected software installations (`acad.exe`, `RFEM6.exe`, `SAP2000.exe`), and .NET/Python runtime status.
- `cemp_project_init`: Initializes a civil/structural engineering project definition with deterministic canonical ID, revision 1, and initial manifest.
- `cemp_manifest_verify`: Performs disk-level SHA-256 integrity verification and revision freshness checks on all registered artifacts.

### 2. Headless DXF & Geometry
- `cemp_dxf_inspect`: Inspects workspace-contained DXF files, reports supported entity counts/layers, and returns explicit unsupported-entity diagnostics.
- `cemp_dxf_workflow`: Imports, validates, exports, and re-verifies supported DXF geometry in a closed-loop workflow.

### 3. Excel Spreadsheets (.xlsx)
- `cemp_excel_inspect`: Inspects Excel workbooks, reporting worksheets, dimensions, managed status, and formula detections.
- `cemp_excel_read_table`: Reads structured tabular data with typed headers, column types, and units.
- `cemp_excel_table_preview`: Generates deterministic preview diffs and cryptographic preview tokens for proposed workbook modifications.
- `cemp_excel_table_apply`: Safely applies approved tabular modifications with backup creation and manifest integrity.

### 4. DXF-to-Excel Quantity Takeoff
- `cemp_dxf_quantity_preview`: Extracts geometry measurements from DXF layers, correlates against Excel bill of quantities recipes, and generates preview diffs.
- `cemp_dxf_quantity_apply`: Applies previewed and approved quantity takeoffs directly into project spreadsheets with rollback protection.

### 5. Autodesk AutoCAD Integration
- `cemp_autocad_status`: Checks AutoCAD installation, running process, C# IPC bridge status, and active document readiness.
- `cemp_autocad_drawing_inspect`: Inspects active AutoCAD DWG geometry (lines, circles, arcs, polylines), layers, and units.
- `cemp_autocad_drawing_preview_change`: Generates deterministic preview diffs for drawing entity additions, modifications, or deletions.
- `cemp_autocad_drawing_apply_change`: Executes approved transaction batches in AutoCAD via .NET bridge with rollback.
- `cemp_autocad_drawing_export_dxf_copy`: Exports read-only verified DXF copies of AutoCAD drawings directly into project manifest.

### 6. Dlubal RFEM 6 Structural Analysis
- `cemp_rfem_health`: Checks local RFEM 6 installation, process state, gRPC port 9000 reachability, and API key presence without secret leakage.
- `cemp_rfem_application_info`: Queries official Dlubal Service method `get_application_info()` (0 Core quota impact).
- `cemp_rfem_inspect_model`: Inspects active RFEM 6 structural models and normalizes into vendor-neutral CEMP structural domain representation with strict validation.
- `cemp_model_preview` (`cemp_rfem_model_preview`): Previews structural models, validates topology/loads, estimates Core API requests (7), and issues cryptographically signed approval token with 1-hr TTL.
- `cemp_model_apply` (`cemp_rfem_model_apply`): Executes human-authorized isolated model creation and batched entity insertion (nodes, lines, members, materials, cross-sections, supports, hinges, static loads) with closed-loop readback verification.

---

## Repository Structure

```text
civil-engineering-mcp-platform/
├── Cargo.toml                         # Workspace manifest (Rust 2021)
├── apps/
│   └── cemp-mcp/                      # MCP Server executable & tool router (rmcp v0.3)
├── crates/
│   ├── cemp-units/                    # Compile-time dimension-safe physical quantities
│   ├── cemp-geometry/                 # Canonical meter-based 2D geometry domain
│   ├── cemp-structural/               # Vendor-neutral structural analysis domain model
│   ├── cemp-dxf/                      # Headless DXF import/export adapter
│   ├── cemp-excel/                    # Typed XLSX inspection and creation adapter
│   ├── cemp-project/                  # Project identity, atomic storage & artifact manifests
│   └── cemp-adapter-api/              # Multi-language worker contracts & 7-level verification
├── workers/
│   ├── autocad-dotnet/                # C# .NET 8 AutoCAD worker shim and plugin bundle
│   │   ├── src/                       # AcCoreMgd/AcDbMgd bridge & named-pipe IPC host
│   │   ├── tests/                     # C# unit and contract tests
│   │   └── scripts/                   # Packaging and deployment scripts
│   └── rfem-python/                   # Python 3.12+ RFEM 6 API worker
│       ├── cemp_rfem_worker.py        # stdio JSON Lines worker host (cemp.worker.ipc v1.0)
│       ├── client.py                  # Dlubal gRPC client wrapper & data validation
│       ├── diagnostics.py             # Process inspection & endpoint security checks
│       └── tests/                     # Python unit and fault-injection test suite
├── docs/
│   ├── adr/                           # Architectural Decision Records (ADR-001 – ADR-005)
│   ├── architecture/                  # Deep-dive architecture and research specifications
│   └── milestones/                    # Acceptance records with verification evidence (M0 – M6.2.1)
└── .github/workflows/
    └── rust-ci.yml                    # Multi-platform CI matrix (Windows, Linux, macOS)
```

---

## Prerequisites

| Component | Required Version | Notes |
|---|---|---|
| **Rust Toolchain** | Stable (1.80+, 2021 edition) | Required to build `cemp-mcp` and all core crates. |
| **Python** | 3.12+ | Optional; required for RFEM 6 worker. Can use bundled RFEM Python (`D:\Dlubal\RFEM 6.16\bin\python.exe`). |
| **.NET SDK** | .NET 8.0 or .NET 10.0 | Optional; required to build C# AutoCAD worker on Windows. |
| **Autodesk AutoCAD** | 2025 / 2026 (Windows) | Optional; for live DWG integration. Headless DXF workflows do not require AutoCAD. |
| **Dlubal RFEM 6** | 6.16+ (Windows) | Optional; for live structural model inspection. Mock/fixture modes do not consume quota. |

---

## Quick Start & Development Setup

### 1. Clone Repository
```powershell
git clone https://github.com/berkaycari/civil-engineering-mcp-platform.git
cd civil-engineering-mcp-platform
```

### 2. Build Rust Workspace
```powershell
cargo build --workspace
```

### 3. Run Quality Gates & Tests
```powershell
# Run all workspace unit and integration tests
cargo test --workspace --all-targets

# Run tests in release mode
cargo test --workspace --release

# Check formatting and linting
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
```

### 4. Run External Worker Test Suites
```powershell
# Python RFEM Worker tests
python -m unittest discover -s workers/rfem-python/tests

# C# AutoCAD Worker tests (Windows)
dotnet test workers/autocad-dotnet/tests/Cemp.AutoCad.Tests/Cemp.AutoCad.Tests.csproj
```

### 5. Run CEMP MCP Server
```powershell
# Launch server over stdio with an active workspace directory
cargo run -p cemp-mcp -- --workspace ./my-engineering-project

# Or inspect system diagnostics directly via CLI flag
cargo run -p cemp-mcp -- --system-info
```

---

## CEMP Desktop

**CEMP Desktop** (`apps/cemp-desktop`) provides a native cross-platform GUI built with **Tauri 2, Rust, React, TypeScript, and Tailwind CSS** so engineers can manage the CEMP MCP server, browse the live tool catalog and host integration readiness, and configure AI coding agents such as **Google Antigravity** with one click — without needing Rust, Cargo, or manual JSON editing.

See [CEMP Desktop Documentation](docs/desktop/README.md) for architecture, security model, one-click agent integration, and build/packaging instructions.

---

## Security & Reliability Model

- **Local Loopback Enforcement:** All external application connections (RFEM gRPC on port 9000, AutoCAD named pipes) are strictly restricted to local loopback (`127.0.0.1`, `::1`, `localhost`). External IP addresses and remote hostnames fail closed by design.
- **Credential Protection:** API keys (`DLUBAL_API_KEY`) and sensitive tokens are automatically redacted via regex filters and never exposed in logs, error frames, MCP responses, or test snapshots.
- **2-Phase Mutation Lifecycle:** Any mutation affecting drawings or spreadsheets requires explicit user authorization:
  $$\text{Preview Request} \longrightarrow \text{Deterministic Diff + Cryptographic Token} \longrightarrow \text{User Approval} \longrightarrow \text{Atomic Apply}$$
- **Filesystem & Path Containment:** Traversal attacks (`../`), absolute paths outside the workspace, UNC paths, and Windows junction/symlink escapes are strictly blocked.
- **Atomic Rollback:** If an operation fails during artifact replacement or manifest registration, original files are restored from verified backups.

---

## Engineering Safety Notice

> [!CAUTION]
> Outputs produced by CEMP (including CAD drawings, structural analysis models, bill of quantities schedules, and design calculations) **do not constitute certified engineering designs**.
> CEMP is an automation and interoperability platform; it does not replace the professional judgment, statutory code compliance verification, or formal stamping of a licensed professional engineer (PE / SE / İMO). All deliverables must undergo independent human engineering review.

---

## License

This project is licensed under the [MIT License](LICENSE). See [Cargo.toml](Cargo.toml) for workspace metadata.
