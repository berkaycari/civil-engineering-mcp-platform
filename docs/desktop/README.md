# CEMP Desktop

**CEMP Desktop** (`apps/cemp-desktop`) is the compact native desktop launcher and AI-agent bridge for the **Civil Engineering MCP Platform (CEMP)**. Built on **Tauri 2, Rust, React, TypeScript, and Tailwind CSS v4**, it lets engineers start/stop the local `cemp-mcp` server, verify available tools and integrations, connect AI agents such as **Google Antigravity**, and receive optional signed updates without needing Rust, Cargo, Node.js, or manual JSON edits.

---

## 1. Compact UI & Design Language

CEMP Desktop uses a compact phone-sized window (`400×760` default, `380×640` minimum, `520` max width) styled as a flat **Drafting Instrument** (paper light & graphite dark surfaces, 1px hairline rules, monospace `tabular-nums`, neutral placeholder palette in `src/styles/tokens.css`):

- **Home (`HomeScreen`):** Top bar with left hamburger menu, centered `CEMP` wordmark, and dimension-line-framed live tool count; plain title-block integration strip (`AutoCAD`, `RFEM 6`, `SAP2000`, `Excel`, `Primavera`, `DXF`, `Python`, `DASK`); central 60-tick circular `ServerDial` (`START` / `STOP`); single status line; and one-click `Connect Antigravity` action.
- **Navigation Drawer (`Drawer`):** Slide-over menu with **Home**, **Tools**, **Agents**, and **Settings**.
- **Tools (`ToolsScreen`):** Searchable list of registered MCP tools (`LIVE` when server is running, `OFFLINE REGISTRY` when stopped) with inline expand for description, required parameters, and `Copy name`.
- **Agents (`AgentsScreen`):** `Global | Workspace` toggle and one-click `Connect` / `Disconnect` (gated by explicit authorization sheet) for Google Antigravity, Claude Desktop, Cursor, and Visual Studio Code.
- **Settings (`SettingsScreen`):** Workspace selector, profile toggles, Light/Dark theme, `Restart server`, manual `Check for updates`, and links to open log/config folders.

---

## 2. Updates (Startup-Only Optional Prompt, Offline-Safe)

- **Startup check only:** On launch, `updater::check` queries `https://github.com/berkaycari/civil-engineering-mcp-platform/releases/latest/download/latest.json`. Releases published while the app is open are ignored until the next launch.
- **Optional prompt:** When a newer version exists, a bottom sheet (`Update available`) lets the user choose **Later** (continue on current version; prompts again next launch) or **Update now**.
- **Offline-safe:** Any network, DNS, or HTTP error is caught in Rust, logged once as `INFO updater "Update check skipped (offline): ..."`, and never blocks or errors the UI.
- **Safe Windows upgrade:** Before `download_and_install` runs, `updater::install` stops the supervised `cemp-mcp` process (`supervisor.stop()`) to avoid Windows file locks on `staged/bin/cemp-mcp.exe`, verifies the minisign signature, emits download progress, and restarts the app.

---

## 3. Release Signing & Publishing

Updates are verified against an embedded **minisign** public key in `apps/cemp-desktop/src-tauri/tauri.conf.json` (`plugins.updater.pubkey`).

### Generate signing keys (one-time)
```powershell
cd apps/cemp-desktop
npx tauri signer generate --ci -w "$env:USERPROFILE\.tauri\cemp-desktop.key"
```
Keep the private `.key` file outside the repository and back it up safely — losing it prevents existing installations from accepting future updates.

### Configure GitHub Actions Secrets
Add these repository secrets before running `.github/workflows/desktop-release.yml`:
- `TAURI_SIGNING_PRIVATE_KEY`: full contents of `cemp-desktop.key`
- `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`: empty string (if generated with `--ci` / no password) or key password

### Cut a release
1. Bump `version` in `apps/cemp-desktop/src-tauri/tauri.conf.json`, `apps/cemp-desktop/package.json`, and `apps/cemp-desktop/src-tauri/Cargo.toml`.
2. Commit on `main` and push tag `desktop-vX.Y.Z`.
3. Wait for `.github/workflows/desktop-release.yml` to build Windows, macOS, and Linux bundles + `.sig` + `latest.json` into a draft GitHub Release, then publish the release so `releases/latest/download/latest.json` resolves.

---

## 4. MCP Server, Stable Port & Security

- **Stable port `43120`:** Default `DesktopSettings` uses `auto_port: false, http_port: 43120` (with automatic migration via `settings_version: 1`) so Antigravity, Cursor, and VS Code `serverUrl` endpoints remain valid across desktop restarts and updates.
- **Streamable HTTP (`cemp-mcp`):** Binds strictly to `127.0.0.1`, validates `Host` (DNS rebinding protection) and `Origin` headers, and enforces constant-time `Authorization: Bearer <token>` on `/health` and `/mcp`. STDIO mode (`--transport stdio`) remains untouched.
- **Process containment & agent safety:** `ServerSupervisor` uses argument vectors only, `ProcessContainmentGuard`, and `--exit-on-stdin-eof`; agent config updates create timestamped backups and write atomically while preserving unrelated entries.

---

## 5. Development, Testing & Packaging

```powershell
# Frontend build & Vitest suite
cd apps/cemp-desktop
npm install
npm run build
npm test

# Rust fmt, clippy & tests
cd ../..
cargo fmt --manifest-path apps/cemp-desktop/src-tauri/Cargo.toml --check
cargo clippy --manifest-path apps/cemp-desktop/src-tauri/Cargo.toml --target-dir target/desktop-clippy --all-targets -- -D warnings
cargo test --manifest-path apps/cemp-desktop/src-tauri/Cargo.toml

# Signed Windows NSIS build (produces .exe + .sig)
$env:TAURI_SIGNING_PRIVATE_KEY = Get-Content "$env:USERPROFILE\.tauri\cemp-desktop.key" -Raw
$env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = ""
cd apps/cemp-desktop
npx tauri build --bundles nsis
```

Proprietary external software (AutoCAD, RFEM 6, SAP2000, Microsoft Excel, Primavera P6) is never bundled and must be installed and licensed by the user on supported platforms.
