# Civil Engineering MCP Platform Desktop

**CEMP Desktop** (`apps/cemp-desktop`) is the compact native desktop launcher and AI-agent bridge for the **Civil Engineering MCP Platform (CEMP)**. Built on **Tauri 2, Rust, React, TypeScript, and Tailwind CSS v4**, it lets engineers start/stop the local `cemp-mcp` server, verify available tools and integrations, connect AI agents such as **Google Antigravity**, and receive optional signed updates without needing Rust, Cargo, Node.js, or manual JSON edits.

---

## 1. Desktop Interface

CEMP Desktop uses a compact window (`400×760` default, `380×640` minimum, `520` max width). The native title bar and the installer use the name **Civil Engineering MCP Platform** and the square app icon. The in-app top bar uses the transparent CEMP logo beside the version and tool count.

- **Home (`HomeScreen`)** shows integration detection, server controls, uptime, active agents, and the live feed. Integration chips loop to the right and pause on hover or keyboard focus. A scan line animates for at least 2.4 seconds, then results appear in a shuffled order. A green check marks a detected desktop application and a red cross marks one that was not detected. The tooltip shows the integration details. File tools for Excel and Primavera P6 remain available without the desktop applications. Drag the live feed horizontally to read the first 240 characters of each message. Hover over a message to see the full text.
- **Bottom navigation** switches between **Home**, **Tools**, **Agents**, and **Settings**.
- **Tools (`ToolsScreen`):** Searchable list of registered MCP tools (`LIVE` when server is running, `OFFLINE REGISTRY` when stopped) with inline expand for description, required parameters, and `Copy name`.
- **Agents (`AgentsScreen`):** `Global | Workspace` toggle and one-click `Connect` / `Disconnect` (gated by explicit authorization sheet) for Google Antigravity, Claude Desktop, Cursor, and Visual Studio Code.
- **Settings (`SettingsScreen`):** Workspace selector, profile toggles, Light/Dark theme, `Restart server`, manual `Check for updates`, and links to open log/config folders.

---

## 2. Updates (Startup-Only Optional Prompt, Offline-Safe)

- **Startup check:** On launch, `updater::check` queries `https://github.com/berkaycari/civil-engineering-mcp-platform/releases/latest/download/latest.json`. The automatic check runs again on the next launch. Settings also provides a manual check.
- **Private releases:** The current client requests this endpoint without GitHub credentials. When the release feed returns HTTP 401/403/404 (`auth_required` / `feed_inaccessible`), CEMP reports that the update feed is inaccessible rather than claiming the app is up to date. Installers from a private release can be distributed manually by the project owner (verified via `SHA256SUMS.txt` and Authenticode signature), or automatic updates can use an owner-approved accessible release feed.
- **Optional prompt:** When the feed returns a newer version, `Update available` offers **Later** or **Update now**. A startup check reads release metadata. Only **Update now** downloads and installs the update. **Later** keeps the current version and the prompt can appear again at the next launch.
- **Unavailable feed:** Network, DNS, and HTTP errors are logged as `INFO updater "Update check unavailable: ..."`. The desktop and local MCP server continue to work.
- **Safe Windows upgrade:** Before `download_and_install` runs, `updater::install` stops the supervised `cemp-mcp` process (`supervisor.stop()`) to avoid Windows file locks on `staged/bin/cemp-mcp.exe`, verifies the minisign signature, emits download progress, and restarts the app.

---

## 3. Release Signing & Publishing

CEMP enforces **two separate signing gates** on Windows:
1. **Tauri updater signing (minisign):** Verified against the embedded public key in `apps/cemp-desktop/src-tauri/tauri.conf.json` (`plugins.updater.pubkey`).
2. **Windows Authenticode signing:** Uses `scripts/Package-CempDesktop.ps1` (`-SignThumbprint` / `-SignPfxPath` / `CEMP_CODESIGN_THUMBPRINT` + RFC-3161 timestamp) to sign staged first-party `.exe`/`.dll` payloads before bundling, sign the final NSIS/MSI installer, verify `Get-AuthenticodeSignature ... Status == Valid`, and emit `SHA256SUMS.txt`. Unsigned local builds are explicitly flagged as `BLOCKED_SIGNING_IDENTITY_MISSING` internal candidates. Microsoft Defender SmartScreen and third-party antivirus suites (such as Avast) evaluate publisher reputation independently and must never be bypassed via installer-side exclusions.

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
1. Keep the desktop version in sync across `tauri.conf.json`, `package.json`, `Cargo.toml`, and their lockfiles. Keep `0.1.0` for the first internal build if intended, or choose a higher version to upgrade a client already running `0.1.0`.
2. Verify CI and build a clean Windows package with the AutoCAD and SAP2000 workers. Smoke-test the installer and server startup. For automatic updates, verify a signed update from an older installation over the intended distribution channel.
3. Commit on `main` and push tag `cemp-vX.Y.Z`.
4. Wait for `.github/workflows/desktop-release.yml` to build the bundles, signatures, and `latest.json` into a draft. Verify the assets before publishing and check feed access from the intended clients.

For standard Windows x64 installation, download the asset ending in `x64-setup.exe`. GitHub automatically includes the tag's source ZIP and tarball; installers are listed separately.

The Windows NSIS setup executable uses the square CEMP logo with a **SETUP** badge (`icons/setup.ico`). The wizard uses the standard CEMP logo on the welcome and finish panels and in the header of intermediate pages. The installed application and NSIS uninstaller use the standard square CEMP icon. The uninstall wizard uses the CEMP header artwork. Windows lists **BC Technologies** as the publisher in Apps & Features.

---

## 4. MCP Server, Stable Port & Security

- **Stable port `43120`:** Default `DesktopSettings` uses `auto_port: false, http_port: 43120` (with automatic migration via `settings_version: 1`) so Antigravity, Cursor, and VS Code `serverUrl` endpoints remain valid across desktop restarts and updates.
- **Streamable HTTP (`cemp-mcp`):** Binds strictly to `127.0.0.1`, validates `Host` (DNS rebinding protection) and `Origin` headers, and enforces constant-time `Authorization: Bearer <token>` on `/health` and `/mcp`. STDIO mode (`--transport stdio`) remains untouched.
- **Process containment & agent safety:** `ServerSupervisor` uses argument vectors only, `ProcessContainmentGuard`, and `--exit-on-stdin-eof`; agent config updates create timestamped backups and write atomically while preserving unrelated entries.

---

## 5. Development, Testing & Packaging

The app and root README share the logo in `docs/logo/cemp-transparent-logo.svg`. From the repository root, run `node apps/cemp-desktop/scripts/generate-icons.mjs` after changing the square ICO in `docs/logo/` to refresh the Tauri bundle icons.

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

The Python integration verifies a supported Python 3.12 or 3.13 interpreter and the packaged Python worker files. Windows bundles stage those files in `staged/workers/python-runtime`. The shipped worker scripts use an existing Python installation.
