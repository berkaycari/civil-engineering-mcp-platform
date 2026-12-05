<p align="center">
  <img src="docs/logo/cemp-transparent-logo.svg" alt="CEMP logo" width="220" />
</p>

<h1 align="center">Civil Engineering MCP Platform</h1>

<p align="center">
  <strong>Deterministic CAD, structural analysis, spreadsheets, and project schedules for AI agents.</strong>
</p>

<p align="center">
  <a href="https://modelcontextprotocol.io/"><img src="https://img.shields.io/badge/MCP-Model_Context_Protocol-c3c0ff?style=flat-square&amp;labelColor=181b24" alt="MCP — Model Context Protocol" /></a>
  <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Rust-adc6ff?style=flat-square&amp;logo=rust&amp;logoColor=181b24" alt="Rust" /></a>
  <a href="https://github.com/berkaycari/civil-engineering-mcp-platform/actions/workflows/rust-ci.yml"><img src="https://github.com/berkaycari/civil-engineering-mcp-platform/actions/workflows/rust-ci.yml/badge.svg" alt="Rust CI" /></a>
</p>

<p align="center">
  <a href="#integrations">Integrations</a> ·
  <a href="#support-matrix">Support matrix</a> ·
  <a href="#example-autocad-to-sap2000">Example workflow</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#diagnostics--troubleshooting">Diagnostics</a> ·
  <a href="docs/desktop/README.md">Desktop guide</a>
</p>

CEMP gives AI agents [Model Context Protocol (MCP)](https://modelcontextprotocol.io/) tools for civil and structural engineering. Mutating workflows use typed operations, scoped approval, and readback appropriate to the backend.

### How a prompt becomes a verified engineering workflow

```mermaid
flowchart LR
    Prompt["Prompt"] --> Agent["AI agent"]
    Agent -->|"MCP tool call"| CEMP["CEMP MCP"]
    CEMP --> Files["File engines"]
    CEMP --> Host["Application workers"]
    classDef input fill:#adc6ff,stroke:#5073a8,color:#181b24
    classDef server fill:#c3c0ff,stroke:#6558a8,color:#181b24
    classDef integration fill:#92e6ce,stroke:#407c6f,color:#181b24
    class Prompt,Agent input
    class CEMP server
    class Files,Host integration
```

## Integrations

CEMP starts with a minimal **5-tool `core` profile** and offers **116 MCP tools** through optional profiles for CAD, structural analysis, Excel, scheduling, and Python. Agents can find operations with `cemp_capabilities_search`.

| Integration | Profile | Capabilities |
| --- | --- | --- |
| **Headless DXF & Geometry** | `cad` | Inspect/author 2D geometry, compute reconciled quantity takeoffs, and track artifact hashes without external hosts. |
| **Autodesk AutoCAD** | `cad` | Drive live DWGs (layers, blocks, dynamic block properties, layouts/viewports, xrefs, bounded 3D extruded solids, multi-DWG PDF plotting) via `.NET` worker and in-process plug-in, with a DXF fallback for supported operations. |
| **CSI SAP2000** | `sap2000` | Inspect/build/edit `.sdb` structural models, run bounded table queries and analyses, run design checks, and extract verified static/modal results via STA COM `.NET` worker. |
| **Dlubal RFEM 6** | `rfem` | Inspect and author RFEM models and extract structural results through an isolated Python gRPC worker. |
| **Microsoft Excel & OOXML** | `excel` | Inspect workbook feature inventory (tables, named ranges, print setups, formula cache), enforce stale-formula guards, author/patch XLSX atomically, and optionally recalculate/export PDF via Office COM. |
| **Oracle Primavera P6** | `schedule` | Parse/audit CP1254/UTF-8 XER and PMXML, patch activities/WBS/calendars/constraints/actuals/resources, generate verified `OperatorHandoff` packages, and compare P6 GUI re-exports with ID-remap awareness. |

## Support matrix

| Host / Engine | Execution Mode | Status in v0.4.5 | Scope & Boundaries |
| --- | --- | --- | --- |
| **Headless DXF & Excel OOXML** | `FileEngine` | **Verified offline & e2e** | Deterministic Rust + Python (`openpyxl`) engines; blocks `.xlsb`, `.xlsm`/VBA, external workbook links, and encrypted OLE2 files fail-closed. |
| **Autodesk AutoCAD 2027** | `NativeHost` (Windows) | **Verified host runtime** | AutoCAD 2027 compatibility & Civil 3D `ClassDictionary` probing built in; live Civil 3D host execution unverified where Civil 3D is absent. |
| **CSI SAP2000 (v26)** | `NativeHost` (Windows) | **Verified contract & runtime gates** | Bounded table read/edit, multi-page design readback, and explicit `plan_only` mesh labeling; requires local SAP2000 license/OAPI for live host runs. |
| **Oracle Primavera P6** | `FileEngine` + `OperatorHandoff` | **File exchange and re-export comparison** | XER & PMXML preservation patching and P6 GUI comparator (`cemp_schedule_roundtrip_verify`); live EPPM execution requires an independently verified backend. |
| **Dlubal RFEM 6** | `NativeHost` (optional) | **Isolated worker contract** | Requires external Dlubal RFEM 6 gRPC runtime when targeting live RFEM sessions. |

## Example: AutoCAD to SAP2000

> “Inspect the framing in `framing.dwg`. Show me what would transfer to SAP2000 and flag any missing inputs. After I approve the model, run the selected load cases and report the displacements.”

1. Inspect `framing.dwg` with `cemp_autocad_drawing_inspect`. Check drawing units, source objects, and unresolved external references.
2. Review the proposed joints and members. Confirm sections, supports, and loads before previewing a new model with `cemp_sap2000_model_preview`.
3. After approval, create a separate `.sdb` with `cemp_sap2000_model_apply` and verify that the reopened model matches the approved scope.
4. Preview and run the selected cases, then use `cemp_sap2000_results_extract` to report displacements with units and the source model revision.

## Quick start

Run the MCP server directly over stdio with selective profiles enabled:

```powershell
cargo run -p cemp-mcp -- --workspace ./my-engineering-project --profiles core,cad,excel
```

Run the CEMP Desktop app in development (requires Node.js 20+ and [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/)):

```powershell
cd apps/cemp-desktop
npm ci
npm run tauri -- dev
```

Additional documentation:
- [Desktop guide](docs/desktop/README.md) — installer packaging, local Streamable HTTP, agent client wiring, and Windows signing notes.

## Diagnostics & troubleshooting

- **Local Support Summary:** In **Desktop -> Settings -> Server & System**, click **Copy Support Summary** to copy a redacted diagnostic bundle (versions, platform, active profiles, transport state, host detection results, and recent logs with user home paths and Bearer tokens scrubbed).
- **Private update feeds:** Unsigned or private-repo installs report clear `auth_required`, `feed_inaccessible`, or `offline` states in Settings instead of raw transport errors.
- **Session attribution:** HTTP `/health` and the Desktop **Agents** screen surface connected MCP client sessions and per-client Reload controls.

CEMP automation complements, and never replaces, independent professional engineering review.
