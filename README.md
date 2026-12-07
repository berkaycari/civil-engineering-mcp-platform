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
  <a href="https://github.com/berkaycari/civil-engineering-mcp-platform/releases/latest"><strong>Download CEMP Desktop</strong></a> ·
  <a href="#integrations">Integrations</a> ·
  <a href="#example-autocad-to-sap2000">AutoCAD → SAP2000 example</a> ·
  <a href="docs/desktop/README.md">Desktop guide</a>
</p>

CEMP gives AI agents [Model Context Protocol (MCP)](https://modelcontextprotocol.io/) tools for civil and structural engineering. Mutating workflows use typed operations, scoped approval, and readback appropriate to the backend.

## Integrations

CEMP Desktop enables **all profiles** by default. The full CEMP catalog contains **117 MCP tools**. Choose a smaller set in Desktop Settings or discover tools with `cemp_capabilities_search`.

| Application | Test status / version | Connection / profile | What it can do |
| --- | --- | --- | --- |
| <img src="docs/logo/apps/autocad.png" width="22" height="22" alt="" /> **Autodesk AutoCAD** | **Tested** · 2027 | In-process Windows .NET plug-in and worker · `cad` | Read and edit DWGs, layers, blocks, layouts, xrefs, and supported 3D solids. Plot to PDF. |
| <img src="docs/logo/apps/sap2000.png" width="22" height="22" alt="" /> **CSI SAP2000** | **Tested** · 27.1.0 | CSI OAPI / Windows STA COM · `sap2000` | Read and edit SDB models, run analyses and design checks, and extract static or modal results. |
| <img src="docs/logo/apps/rfem.png" width="22" height="22" alt="" /> **Dlubal RFEM 6** | **Tested** · 6.16 | Dlubal gRPC API via an isolated worker · `rfem` | Inspect and build models, run the solver, and extract results. Live calls require a Dlubal API key. |
| <img src="docs/logo/apps/excel.png" width="22" height="22" alt="" /> **Microsoft Excel** | **Tested** · Excel 16, XLSX and COM | OOXML file engine and optional Windows Office COM · `excel` | Read and patch XLSX files, audit formulas, recalculate and export PDF through Excel. |
| <img src="docs/logo/apps/primavera.png" width="22" height="22" alt="" /> **Oracle Primavera P6** | **Tested** · file round trips and re-exports | XER/PMXML exchange with P6 Professional · `schedule` | Audit and patch schedules, prepare reviewed handoff files, and compare P6 re-exports. |
| <img src="docs/logo/apps/python.png" width="22" height="22" alt="" /> **Python** | **Tested** · 3.12, worker and MCP IPC | Isolated CEMP worker · `python` | Run registered engineering calculations and parametric operations. |
| <img src="docs/logo/apps/dxf.png" width="22" height="22" alt="" /> **Headless DXF** | **Tested** · offline end to end | Built-in Rust file engine · `cad` | Read and author supported 2D geometry and reconcile quantity takeoffs. |
| <img src="docs/logo/apps/blender.png" width="22" height="22" alt="" /> **Blender** | **Tested** · Blender 5.1+ required | Blender Lab MCP bundled with Windows x64 Desktop · `blender` | Read the open scene's data-block counts, render engine, collections, and objects. |

## Workflow

![The AI agent exchanges MCP calls and application results with CEMP. Its Rust engineering core handles units, geometry, structural models, project data, schedules, and file processing. CEMP Desktop targets Windows, macOS, and Linux.](docs/logo/cemp-workflow.png)

## Platforms

CEMP Desktop and the local MCP server target **Windows**, **macOS**, and **Linux**. The Rust core provides DXF, XLSX, and schedule file workflows across these platforms. Integration availability depends on the host application and runtime.

| Platform | Desktop release targets |
| --- | --- |
| Windows | x64 NSIS (.exe) and MSI |
| macOS | Apple Silicon and Intel DMG |
| Linux | x64 AppImage and Debian package |

Live AutoCAD, SAP2000, and Excel COM integrations require Windows. The bundled Blender Lab MCP runtime and add-on ship with the Windows x64 installer.

<sub>Platform icons by <a href="https://fontawesome.com/license/free">Font Awesome</a>, <a href="https://creativecommons.org/licenses/by/4.0/">CC BY 4.0</a>. Colors adapted for the diagram.</sub>

## Install CEMP Desktop

1. Open [GitHub Releases](https://github.com/berkaycari/civil-engineering-mcp-platform/releases/latest) and check **Assets** for your platform's installer. When both Windows installers are listed, use the x64 file ending in `x64-setup.exe` for a standard installation.
2. Install and open **Civil Engineering MCP Platform**. In **Settings**, choose a workspace and enable the profiles for your applications.
3. On **Home**, click **Start**. In **Agents**, connect your MCP client. You can now send requests to that agent while CEMP Desktop manages the local server.

The Windows x64 installer includes the CEMP server, workers, Blender Lab MCP runtime, and Blender add-on ZIP. If you use Blender 5.1 or later, open **Settings → Show Blender add-on** to find the included ZIP. Live integrations use the supported host applications on your machine. See the [Desktop guide](docs/desktop/README.md) for setup details.

## Example: AutoCAD to SAP2000

> “Inspect the framing in `framing.dwg`. Show me what would transfer to SAP2000 and flag any missing inputs. After I approve the model, run the selected load cases and report the displacements.”

1. Inspect `framing.dwg` with `cemp_autocad_drawing_inspect`. Check drawing units, source objects, and unresolved external references.
2. Review the proposed joints and members. Confirm sections, supports, and loads before previewing a new model with `cemp_sap2000_model_preview`.
3. After approval, create a separate `.sdb` with `cemp_sap2000_model_apply` and verify that the reopened model matches the approved scope.
4. Preview and run the selected cases, then use `cemp_sap2000_results_extract` to report displacements with units and the source model revision.

## Build from source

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
