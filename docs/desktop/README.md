# CEMP Desktop

**CEMP Desktop** is the native cross-platform desktop control center for the **Civil Engineering MCP Platform (CEMP)** (`apps/cemp-desktop`). It enables engineers to install CEMP, supervise the local MCP server graphically, inspect the live tool catalog and host engineering integrations, and connect AI coding agents (starting with **Google Antigravity**) with one click — without requiring Rust, Cargo, Node.js, or manual JSON configuration editing.

---

## 1. Architecture Overview

| Layer | Technology | Responsibility |
|---|---|---|
| Desktop shell | **Tauri 2** | Native window, restrictive capabilities, app lifecycle cleanup |
| Application backend | **Rust** (`apps/cemp-desktop/src-tauri`) | Process supervision, Streamable HTTP verification, agent config adapters, settings & secret storage |
| Frontend UI | **React + TypeScript + Vite + Tailwind CSS v4 + Lucide** | Dashboard, Tool Catalog, Integrations, Logs, Settings |
| MCP server | **`cemp-mcp`** (`apps/cemp-mcp`) | Existing stdio transport + desktop-managed local Streamable HTTP transport (`rmcp 0.3`) |
| Process containment | **`cemp-adapter-api`** (`ProcessContainmentGuard`) | Windows Job Objects (`KILL_ON_JOB_CLOSE`) and Unix `setpgid` process-group cleanup |

The React frontend never executes shell commands, spawns OS processes, or writes arbitrary filesystem paths. All privileged operations cross a strongly typed Tauri `invoke` command and event boundary.

---

## 2. Repository Structure

```text
apps/cemp-desktop/
├── package.json
├── vite.config.ts
├── scripts/
│   ├── generate-icons.mjs      # Programmatic PNG/ICO/ICNS icon generation
│   └── stage-runtime.mjs       # Stages release cemp-mcp binary + CEMP workers for bundling
├── src/
│   ├── components/             # Sidebar, StatusBadge, SchemaViewer, ConfirmDialog
│   ├── pages/                  # DashboardPage, ToolCatalogPage, IntegrationsPage, LogsPage, SettingsPage
│   ├── services/tauriApi.ts    # Typed Tauri IPC command & event wrapper
│   ├── styles/tokens.css       # Centralized design tokens (light & dark themes)
│   ├── types/cemp.ts
│   └── test/                   # Vitest + React Testing Library suite
└── src-tauri/
    ├── Cargo.toml              # Standalone Cargo workspace isolating desktop deps
    ├── tauri.conf.json         # Windows (NSIS/MSI), macOS (DMG), Linux (AppImage/DEB)
    ├── capabilities/default.json
    ├── icons/
    ├── staged/                 # Bundled runtime resources populated during packaging
    ├── src/
    │   ├── agents/             # Antigravity, Claude Desktop, Cursor, VS Code adapters
    │   ├── commands.rs         # Tauri commands
    │   ├── integrations.rs     # Host integration & catalog bridge
    │   ├── mcp_client.rs       # Streamable HTTP MCP handshake & tools/list verifier
    │   ├── state.rs            # Settings validation, secret redaction, rotating logs
    │   └── supervisor.rs       # Server lifecycle state machine & process supervisor
    └── tests/
```

---

## 3. MCP Transports: STDIO vs. Desktop-Managed Streamable HTTP

### A. STDIO Mode (Preserved)
`cemp-mcp` continues to default to `--transport stdio` for CLI usage and direct client-spawned integrations (such as existing Antigravity stdio entries or Claude Desktop). Diagnostic logs go exclusively to `stderr` so `stdout` carries only valid MCP JSON-RPC frames.

### B. Desktop-Managed Streamable HTTP Mode
When supervised by CEMP Desktop, `cemp-mcp` launches with:

```text
cemp-mcp --workspace <DIR> --profiles <CSV> --transport http --host 127.0.0.1 --port <PORT> --exit-on-stdin-eof --ready-file <PATH>
```

Security controls enforced on every request (`apps/cemp-mcp/src/http_transport.rs`):
1. **Loopback-only binding:** Refuses non-loopback bind addresses (e.g., `0.0.0.0`) unless explicitly overridden via `--allow-non-loopback` (never used by CEMP Desktop).
2. **DNS rebinding defense:** Validates the HTTP `Host` header strictly against `127.0.0.1`, `localhost`, and `[::1]` on the bound port (`403 Forbidden` otherwise).
3. **Origin validation:** When an `Origin` header is present, permits only local loopback / Tauri WebView origins (`403 Forbidden` otherwise).
4. **Per-installation Bearer authentication:** Requires `Authorization: Bearer <token>` on `/health` and `/mcp`, checked in constant time. The 256-bit hex token is passed via `CEMP_MCP_HTTP_TOKEN` (never via CLI arguments and never written to logs).

---

## 4. Process Supervision Lifecycle

`ServerSupervisor` (`apps/cemp-desktop/src-tauri/src/supervisor.rs`) implements the deterministic state machine:

`STOPPED -> STARTING -> RUNNING -> STOPPING -> STOPPED` (and `FAILED` on spawn failure, timeout, verification error, or unexpected exit).

- **Truthful `RUNNING` state:** `RUNNING` is reported only after the child writes its readiness file, `/health` returns `200 OK`, and a real Streamable HTTP MCP `initialize` -> `notifications/initialized` -> `tools/list` -> session `DELETE` verification succeeds.
- **Orphan prevention:** Combines `--exit-on-stdin-eof`, `kill_on_drop(true)`, `ProcessContainmentGuard` (Windows Job Object / Unix `setpgid`), and `RunEvent::Exit` cleanup.

---

## 5. Tool Catalog & Integration Discovery

- **Tool Catalog:** When the server is `RUNNING`, displays the live schemas and active profile state from the verified MCP `tools/list` response (`LIVE MCP tools/list`). When stopped, generates the canonical snapshot from `cemp_mcp::desktop_introspection::build_catalog_snapshot` (`OFFLINE CANONICAL REGISTRY`) — zero hardcoded frontend tool lists.
- **Integrations:** Reuses `cemp_mcp::tools::handle_system_info`, worker locators, and `cemp-python-runtime` probing, separating CEMP support, OS compatibility, local application installation, worker binary presence, runtime availability, and active connection status.

---

## 6. One-Click AI Agent Integration & Configuration Safety

### Supported Clients & Verified Schemas
1. **Google Antigravity (Primary):**
   - Global: `~/.gemini/config/mcp_config.json`
   - Workspace: `<workspace>/.agents/mcp_config.json`
   - Schema (`mcpServers.<name>`): `{ "serverUrl": "http://127.0.0.1:<port>/mcp", "headers": { "Authorization": "Bearer <token>" } }`
2. **Claude Desktop:** Global `claude_desktop_config.json` using `stdio` (`command` pointing to the bundled `cemp-mcp` binary).
3. **Cursor:** Global (`~/.cursor/mcp.json`) and Workspace (`<workspace>/.cursor/mcp.json`) using `url` + `headers`.
4. **Visual Studio Code:** User `mcp.json` and Workspace `.vscode/mcp.json` using `"servers"` with `"type": "http"`, `"url"`, `"headers"`.

### Safety Guarantees
- Requires explicit user authorization before touching any agent configuration file.
- Creates a timestamped backup + metadata file inside the desktop `agent-backups/` directory before every connect or disconnect operation.
- Preserves all unrelated MCP server entries (such as existing project-specific servers).
- Detects existing CEMP entries to prevent duplicates, offering Update/Repair or Cancel.
- Writes atomically via sibling temp file + `sync_all` + rename, followed by JSON parse validation.
- Distinguishes `CONFIGURATION_INSTALLED`, `RESTART_REQUIRED`, `CONNECTED` (active live MCP session), and `CONNECTION_FAILED`.
- **Disconnect** removes only the CEMP entry and retains a recovery backup.

---

## 7. Security Model

- Restrictive Tauri capabilities (`capabilities/default.json`): only `core:default`, `dialog:allow-open`, and `opener:allow-open-path` on the config directory.
- No shell execution from React; all spawned processes use explicit argument vectors in Rust.
- Secret redaction (`redact_secrets`) scrubs bearer tokens and API keys before in-memory buffering or rotating disk logging (`logs/cemp-desktop.log`, 5 MiB rotation, 3 archives).
- Per-installation secret file uses `0600` permissions on Unix and resides in the user-private OS config directory.

---

## 8. Runtime & Worker Packaging

During `tauri build` (`beforeBuildCommand: node scripts/stage-runtime.mjs && npm run build`), CEMP Desktop stages into `src-tauri/staged/`:
- `bin/cemp-mcp[.exe]` (compiled `--release` binary)
- `workers/python-runtime/` (CEMP-owned Python engineering worker scripts)
- `workers/rfem-python/` (CEMP-owned RFEM 6 Python worker scripts)
- `workers/autocad-worker/` and `workers/sap2000-worker/` (when built on Windows)

**Proprietary external software is never bundled:** Autodesk AutoCAD, Dlubal RFEM 6, CSI SAP2000, Microsoft Excel, and Oracle Primavera P6 must be installed and licensed separately by the user on supported OSes. Python-backed workers require a compatible Python 3.10+ interpreter (or RFEM 6's embedded Python with `dlubal.api`); .NET workers require the .NET 10 runtime when not published self-contained.

---

## 9. Development & Build Commands

### Prerequisites
- **All platforms:** Rust toolchain (`1.80+`), Node.js (`20+`), npm (`10+`).
- **Windows:** MSVC Build Tools, WebView2 Runtime (built into Windows 11 / Edge), NSIS (`makensis`) and/or WiX Toolset for installers.
- **macOS:** Xcode Command Line Tools (`xcode-select --install`).
- **Linux (Debian/Ubuntu):** `libwebkit2gtk-4.1-dev`, `build-essential`, `curl`, `wget`, `file`, `libxdo-dev`, `libssl-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`.

### Run Locally in Development
```bash
# 1. Build cemp-mcp binary once (or release)
cargo build -p cemp-mcp --bin cemp-mcp

# 2. Install frontend dependencies
cd apps/cemp-desktop
npm install

# 3. Launch CEMP Desktop in dev mode
npx tauri dev
```

### Run Tests
```bash
# Root workspace + HTTP/stdio transport tests
cargo test -p cemp-mcp --test http_transport_test --test stdio_handshake_test

# CEMP Desktop Rust supervisor & agent integration tests
cargo test --manifest-path apps/cemp-desktop/src-tauri/Cargo.toml

# Frontend build & Vitest suite
cd apps/cemp-desktop && npm run build && npm test
```

### Build Distributable Installers (Per-Platform Native Builds)
- **Windows (NSIS `.exe` / MSI `.msi`):**
  ```powershell
  cd apps/cemp-desktop
  npx tauri build
  ```
  Artifacts appear under `apps/cemp-desktop/src-tauri/target/release/bundle/nsis/` and `msi/`.
- **macOS (DMG for Apple Silicon / Intel):**
  ```bash
  cd apps/cemp-desktop
  npx tauri build --target aarch64-apple-darwin
  npx tauri build --target x86_64-apple-darwin
  ```
  *Note:* Public macOS distribution requires Apple Developer ID signing (`APPLE_SIGNING_IDENTITY`) and notarization (`xcrun notarytool`) prior to GitHub Release publication.
- **Linux (AppImage & DEB):**
  ```bash
  cd apps/cemp-desktop
  npx tauri build --bundles appimage,deb
  ```

---

## 10. Known Limitations & Future Roadmap (Post DESKTOP-0)

- **Windows-only CAD/FEM apps:** Live AutoCAD, RFEM 6, and SAP2000 bridges require Windows and licensed vendor applications; macOS and Linux users retain full access to headless DXF, Excel OOXML, Primavera CPM/XER/PMXML, Python workers, and structural verification tools.
- **Portable Python / self-contained .NET runtimes:** CEMP scripts and compiled binaries are staged in `staged/`, while system Python / .NET 10 runtime installation or self-contained publishing per OS target remains documented for release automation.
- **Unsigned prototype builds:** DESKTOP-0 does not include Authenticode / Apple notarization certificates or an auto-updater (`tauri-plugin-updater`).
- **Future milestones:** Safe interactive tool runner, signed GitHub Release CI workflows across Windows/macOS/Linux runners, and multi-workspace profiles.
