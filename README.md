# CEMP — Civil Engineering MCP Platform

[![Rust CI](https://github.com/berkaycari/civil-engineering-mcp-platform/actions/workflows/rust-ci.yml/badge.svg)](https://github.com/berkaycari/civil-engineering-mcp-platform/actions/workflows/rust-ci.yml)
[![Model Context Protocol](https://img.shields.io/badge/MCP-stdio%20%26%20Streamable%20HTTP-0ea5e9.svg)](https://modelcontextprotocol.io/)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://opensource.org/licenses/MIT)
[![Rust](https://img.shields.io/badge/rust-2021%20edition-orange.svg)](https://www.rust-lang.org/)

**CEMP (Civil Engineering MCP Platform)** is a Rust-first, extensible civil and structural engineering automation platform powered by the [Model Context Protocol (MCP)](https://modelcontextprotocol.io/).

CEMP connects engineering project models, 2D CAD geometry, spreadsheets, CPM schedules, and structural finite-element solvers to AI coding agents through deterministic, dimensionally typed, and auditable operations — without relying on brittle GUI automation or unrestricted code execution.

---

## Key Features

- **Dimension-Safe Engineering Core:** Compile-time unit and physical dimension enforcement across length, area, volume, mass, force, moment, stress, inertia, density, and dynamic quantities (`cemp-units`, `cemp-geometry`, `cemp-structural`).
- **2-Phase Mutation Safety:** Consequential CAD, spreadsheet, and structural mutations follow an explicit `Preview -> Cryptographic Approval Token -> Atomic Apply -> Readback Verification` lifecycle.
- **Artifact Provenance & Containment:** SHA-256 artifact manifests (`cemp-project`), strict workspace path containment, symlink/junction escape rejection, and automatic rollback on failure.
- **84 Consolidated MCP Tools & Selective Profiles:** Organized across 8 profiles (`core`, `cad`, `excel`, `rfem`, `sap2000`, `schedule`, `python`, `dask`) with dynamic capability search (`cemp_capabilities_search`, `cemp_capability_describe`).
- **Desktop Control Center & One-Click Agent Setup:** **CEMP Desktop** (`apps/cemp-desktop`) provides graphical MCP server supervision, live tool & integration inspection, and one-click configuration for Google Antigravity, Claude Desktop, Cursor, and Visual Studio Code.

---

## Architecture

```mermaid
flowchart LR
    Agent["AI Agents<br/>(Antigravity, Claude, Cursor, VS Code)"] <-->|"MCP (Streamable HTTP / stdio)"| MCP["cemp-mcp<br/>(84 Tools, 8 Profiles)"]
    Desktop["CEMP Desktop<br/>(Tauri 2 + Rust + React)"] -->|"Supervises & Verifies"| MCP
    MCP --> Core["Rust Domain Crates<br/>(Units, Geometry, DXF, Excel, Schedule, Structural, Project)"]
    MCP <-->|"cemp.worker.ipc v1.0/1.1"| Workers["Isolated Workers<br/>(.NET AutoCAD / SAP2000, Python RFEM 6 / Scientific)"]
    Workers <--> Apps["Host Engineering Apps<br/>(AutoCAD, RFEM 6, SAP2000)"]
```

---

## Capabilities Overview

| Domain | Scope | External Software Required |
|---|---|---|
| **Project & Manifests** | Deterministic project init, SHA-256 artifact verification, locking | None (Rust native) |
| **Headless Geometry & DXF** | 2D geometry validation, DXF import/export/roundtrip, quantity takeoff | None (Rust native) |
| **Excel & OOXML** | Workbook inspection, typed table read/write, formula & format preservation | None (Rust native) |
| **Scheduling & Primavera P6** | Deterministic CPM scheduling, cash-flow/S-curve, XER/PMXML/PDF extraction | None (Rust native; optional P6 GUI) |
| **Autodesk AutoCAD** | Live DWG inspection, layer/block/layout governance, transactional edits, PDF plot | Licensed AutoCAD on Windows |
| **Dlubal RFEM 6** | Model inspection, batched creation, solver lifecycle, static & dynamic extraction | Licensed RFEM 6 + API key on Windows |
| **CSI SAP2000** | OAPI model inspection/creation, analysis lifecycle, response spectrum & results | Licensed SAP2000 on Windows |
| **Python Scientific Runtime** | Allowlisted parametric modeling and structural calculations | Python 3.10+ |
| **Structural Verification & DASK** | `CHK-01..CHK-15` verification gates, calibration, mass/stock & assembly workflows | None (Rust native) |

---

## CEMP Desktop (End-User Experience)

**CEMP Desktop** (`apps/cemp-desktop`) is the recommended way to run CEMP without managing Cargo builds, CLI flags, or JSON files manually:

- **Server Lifecycle Control:** Start, stop, and restart the local `cemp-mcp` Streamable HTTP server (`127.0.0.1`, Bearer-authenticated, DNS-rebinding protected) with real MCP handshake verification.
- **Live Tool Catalog:** Browse all `84` MCP tools (`624` sub-operations), parameter tables, and JSON input schemas.
- **Integration Readiness:** Inspect OS compatibility, detected engineering applications, worker binaries, and runtime prerequisites.
- **One-Click AI Agent Integration:** Automatically configure **Google Antigravity** (global or workspace scope) with timestamped backups, atomic writes, and safe disconnect.

See the [CEMP Desktop Documentation](docs/desktop/README.md) for architecture, security model, and installer build instructions.

---

## Repository Structure

```text
civil-engineering-mcp-platform/
├── apps/
│   ├── cemp-mcp/          # Rust MCP server (stdio & Streamable HTTP, 84 tools)
│   └── cemp-desktop/      # Tauri 2 + React desktop control center
├── crates/                # Core Rust domain crates (units, geometry, dxf, excel, project, schedule, primavera, structural, dask, adapter-api, python-runtime)
├── workers/               # Out-of-process .NET (AutoCAD, SAP2000) & Python (RFEM 6, scientific) workers
├── scripts/               # Build & staging helpers (install-cemp-bin.ps1, Package-CempDesktop.ps1)
├── docs/                  # Architecture specs, ADRs, desktop docs, and milestone acceptance records
├── ROADMAP.md             # Authoritative milestone progress & verification index
└── Cargo.toml             # Core Rust workspace manifest
```

---

## Quick Start (Developers)

### Prerequisites
- **Rust Toolchain** (`1.80+`, 2021 edition)
- **Node.js `20+`** (for CEMP Desktop UI / Tauri CLI)
- **Optional:** Python `3.12+` and `.NET 10 SDK` (for external workers)

### Build, Test & Run
```powershell
# 1. Build and test the core Rust workspace
cargo test --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings

# 2. Run CEMP MCP server directly over stdio
cargo run -p cemp-mcp -- --workspace ./my-engineering-project

# 3. Run CEMP Desktop in development mode
cd apps/cemp-desktop
npm install
npx tauri dev
```

For full desktop packaging (`NSIS`, `DMG`, `AppImage`, `DEB`), see [CEMP Desktop Documentation](docs/desktop/README.md).

---

## Security & Engineering Safety

- **Localhost Isolation & Auth:** Local HTTP endpoints bind strictly to `127.0.0.1` with `Host`/`Origin` validation and constant-time Bearer token authentication. Secrets are redacted from logs.
- **Path & Process Containment:** Workspace traversal and symlink/junction escapes fail closed; worker subprocesses run inside OS process-tree containment (Windows Job Objects / Unix process groups) with clean environment policies.
- **Engineering Review Required:** CEMP automates deterministic calculations and application interoperability; it **does not replace independent verification or stamping by a licensed professional engineer**.

---

## Documentation & License

- [Roadmap](ROADMAP.md) · [Architecture Decisions](docs/adr/) · [CEMP Desktop](docs/desktop/README.md)
- Licensed under the [MIT License](LICENSE).
