<p align="center">
  <img src="docs/logo/cemp-transparent-logo.svg" alt="CEMP logo" width="240" />
</p>

<h1 align="center">Civil Engineering MCP Platform</h1>

<p align="center">
  <strong>CAD, structural analysis, spreadsheets, and project schedules for AI agents.</strong>
</p>

<p align="center">
  <a href="https://modelcontextprotocol.io/"><img src="https://img.shields.io/badge/MCP-Model_Context_Protocol-c3c0ff?style=flat-square&amp;labelColor=181b24" alt="MCP — Model Context Protocol" /></a>
  <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Rust-adc6ff?style=flat-square&amp;logo=rust&amp;logoColor=181b24" alt="Rust" /></a>
  <a href="https://github.com/berkaycari/civil-engineering-mcp-platform/actions/workflows/rust-ci.yml"><img src="https://github.com/berkaycari/civil-engineering-mcp-platform/actions/workflows/rust-ci.yml/badge.svg" alt="Rust CI" /></a>
</p>

<p align="center">
  <a href="#integrations">Integrations</a> ·
  <a href="#example-dxf-to-excel-quantity-takeoff">Example workflow</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="docs/desktop/README.md">Desktop guide</a> ·
  <a href="ROADMAP.md">Roadmap</a>
</p>

CEMP gives AI agents [Model Context Protocol (MCP)](https://modelcontextprotocol.io/) tools for civil and structural engineering. Ask an agent to inspect a drawing, calculate quantities, or work with a structural model. CEMP runs the selected tool and returns results with their source information.

## Integrations

| Integration | What you can do |
| --- | --- |
| **Autodesk AutoCAD MCP** | Inspect live DWGs, manage layers, blocks and layouts, and plot PDFs through the AutoCAD worker on Windows. |
| **CSI SAP2000 MCP** | Inspect and build structural models, run analyses, and extract results through the Windows OAPI worker. |
| **Dlubal RFEM 6 MCP** | Inspect and create models, run analyses, and extract static and dynamic results through the RFEM API. |
| **Oracle Primavera P6 MCP** | Work with XER and PMXML files, calculate CPM schedules, and report costs and cash flow. |
| **Microsoft Excel MCP** | Inspect XLSX workbooks, read and write typed engineering tables, and export quantity reports. |
| **DXF** | Validate 2D geometry, import or export drawings, and measure quantities using the headless DXF engine. |

CEMP also provides an isolated Python runtime for parametric and scientific calculations. Integration requirements vary by platform. See the [desktop guide](docs/desktop/README.md) and the [architecture decisions](docs/adr/) for host applications, worker requirements, and supported versions.

### From prompt to engineering tool

```mermaid
flowchart LR
    Prompt["Prompt"] --> Agent["AI agent"]
    Agent -->|"MCP tool call"| CEMP["CEMP MCP"]
    CEMP --> Files["File engine"]
    CEMP --> Host["Application worker"]
    classDef input fill:#adc6ff,stroke:#5073a8,color:#181b24
    classDef server fill:#c3c0ff,stroke:#6558a8,color:#181b24
    classDef integration fill:#92e6ce,stroke:#407c6f,color:#181b24
    class Prompt,Agent input
    class CEMP server
    class Files,Host integration
```

## Example: DXF-to-Excel quantity takeoff

> Calculate the quantities from this DXF and show me the totals before exporting them to Excel.

1. Put the source DXF in the project workspace and confirm its drawing units.
2. Call `cemp_dxf_quantity_preview` to inspect the proposed measurements, totals, and source references.
3. Review the quantities and approve the workbook export. Pass the preview token to `cemp_dxf_quantity_apply`.
4. Open the generated workbook and check the artifact record for its source and output hashes.

The headless DXF and Excel engines can perform this workflow on files. Live DWG and structural analysis operations use dedicated workers. Supported changes follow a preview, approval, and verification flow.

## Running CEMP

| Component | Role |
| --- | --- |
| **Desktop app** | Start and stop the local MCP server, browse tools, check integration readiness, and configure compatible AI clients. |
| **MCP server** | Expose engineering tools over standard input/output or local Streamable HTTP. Use profiles such as `cad`, `excel`, `sap2000`, and `schedule` to select the tools available to a client. |
| **Rust domain crates and application workers** | Validate typed engineering data and track artifacts. Workers bridge to host applications such as AutoCAD, RFEM 6, and SAP2000. |

## Quick start

Run the MCP server over standard input/output from a repository checkout with Rust installed. This example enables the CAD and Excel profiles.

```powershell
cargo run -p cemp-mcp -- --workspace ./my-engineering-project --profiles core,cad,excel
```

For the desktop app, install Node.js 20+ and the [Tauri platform prerequisites](https://v2.tauri.app/start/prerequisites/), then run the following from the repository root.

```powershell
cd apps/cemp-desktop
npm ci
npm run tauri -- dev
```

See the [desktop guide](docs/desktop/README.md) for packaging, client setup, and local Streamable HTTP configuration.

## Documentation

- [Roadmap](ROADMAP.md) tracks milestone scope, status, and verification.
- [Architecture decisions](docs/adr/) explain the engineering core, worker boundaries, and host integrations.
- [Acceptance records](docs/milestones/) document test evidence and known limitations.

CEMP workflows require independent professional engineering review.

The Rust workspace declares the [MIT license](Cargo.toml).
