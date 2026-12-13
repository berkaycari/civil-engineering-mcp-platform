# Civil Engineering MCP Platform Desktop

**CEMP Desktop** (`apps/cemp-desktop`) is the compact native desktop launcher and AI-agent bridge for the **Civil Engineering MCP Platform (CEMP)**. Built on **Tauri 2, Rust, React, TypeScript, and Tailwind CSS v4**, it lets engineers start/stop the local `cemp-mcp` server, verify available tools and integrations, connect AI agents such as **Google Antigravity**, and receive optional signed updates without needing Rust, Cargo, Node.js, or manual JSON edits.

---

## 1. Desktop Interface

CEMP Desktop uses a compact window (`400×760` default, `380×640` minimum, `520` max width). The native title bar and the installer use the name **Civil Engineering MCP Platform** and the square app icon. The in-app top bar uses the transparent CEMP logo beside the version and tool count.

- **Home (`HomeScreen`)** scrolls application logos and names in a horizontal loop. A check marks a detected application, runtime, built-in engine, or the configured Blender MCP launcher. Hover over a card to pause the loop and see its installation, connection, and capability details. With reduced motion enabled, drag or swipe the row horizontally to browse the cards. File tools for Excel and Primavera P6 remain available without the desktop applications. Drag the live feed horizontally to read the first 240 characters of each message and hover for the full text.
- **Bottom navigation** switches between **Home**, **Tools**, **Agents**, and **Settings**.
- **Tools (`ToolsScreen`):** Searchable list of registered MCP tools (`LIVE` when server is running, `OFFLINE REGISTRY` when stopped) with inline expand for description, required parameters, and `Copy name`.
- **Agents (`AgentsScreen`):** `Global | Workspace` toggle and one-click `Connect` / `Disconnect` (gated by explicit authorization sheet) for Google Antigravity, Claude Desktop, Cursor, and Visual Studio Code.
- **Settings (`SettingsScreen`):** Workspace selector, profile toggles, Light/Dark theme, `Restart server`, manual `Check for updates`, and links to open log/config folders.

---

## 2. Updates (Startup-Only Optional Prompt, Offline-Safe)

- **Startup check:** On launch, `updater::check` queries `https://github.com/berkaycari/civil-engineering-mcp-platform/releases/latest/download/latest.json`. The automatic check runs again on the next launch. Settings also provides a manual check.
- **Private releases:** The current client requests this endpoint without GitHub credentials. When the release feed returns HTTP 401/403/404 (`auth_required` / `feed_inaccessible`), CEMP reports that the update feed is inaccessible rather than claiming the app is up to date. Installers from a private release can be distributed manually by the project owner (verified via `SHA256SUMS.txt` and Authenticode signature), or automatic updates can use an owner-approved accessible release feed.
- **Optional prompt:** When the feed returns a newer version, `Update available` offers **Later** or **Update now**. A startup check reads release metadata. Only **Update now** downloads and installs the update. **Later** keeps the current version and the prompt can appear again at the next launch.
- **Unavailable feed:** Other update check failures, including network and DNS errors, report `offline`. The desktop and local MCP server continue to work.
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
3. Push the release commit to `main`. Run **Desktop Release** on that commit from GitHub Actions, or push the matching `cemp-vX.Y.Z` tag to start the workflow.
4. Verify the bundles, signatures, and `latest.json` in the draft, then publish it. When publishing creates the tag, the tag-triggered workflow sees the published release and skips packaging. Check feed access from the intended clients.

For standard Windows x64 installation, download the asset ending in `x64-setup.exe`. GitHub automatically includes the tag's source ZIP and tarball; installers are listed separately.

The Windows NSIS setup executable uses the square CEMP logo with a **SETUP** badge (`icons/setup.ico`). The wizard uses the standard CEMP logo on the welcome and finish panels and in the header of intermediate pages. The installed application and NSIS uninstaller use the standard square CEMP icon. The uninstall wizard uses the CEMP header artwork. Windows lists **BCT** as the publisher in Apps & Features.

---

## 4. MCP Server, Stable Port & Security

- **Stable port `43120`:** Default `DesktopSettings` uses `auto_port: false, http_port: 43120` (with automatic migration via `settings_version: 1`) so Antigravity, Cursor, and VS Code `serverUrl` endpoints remain valid across desktop restarts and updates.
- **Streamable HTTP (`cemp-mcp`):** Desktop binds to `127.0.0.1`, validates `Host` (DNS rebinding protection) and `Origin` headers, and enforces constant-time `Authorization: Bearer <token>` on `/health` and `/mcp`.
- **Tool Calls on Home** shows HTTP calls since the managed server started and local STDIO calls since Desktop opened. Restarting the HTTP server resets the HTTP counter. The STDIO counter continues while Desktop is open, including when its HTTP server is stopped. Details shows the tool names and counts for the selected transport.
- **Local STDIO clients:** Use a telemetry-capable `cemp-mcp` binary under the Desktop user's account. The server and Desktop share `stdio-tool-counts.json` in the Desktop configuration directory (`%APPDATA%\CEMP Desktop` on Windows). If the processes see different configuration directories, both can set `CEMP_STDIO_STATS_DIR` to the same existing absolute directory that the user can write to. Only tool names and counts are stored or displayed. Tool calls continue if telemetry storage is unavailable.
- **Codex Work on Windows:** The managed terminal probe to the installed Desktop endpoint at `127.0.0.1:43120` was **BLOCKED at TCP**. The `cemp_local` STDIO connector successfully called `cemp_system_info`. A raw TCP control server reproduced a separate framing problem in the managed environment. A fixed-length MCP response reached the client with a chunked header and its original unframed body. MCP POST and DELETE responses now let Hyper apply the negotiated HTTP framing. The HTTP/1.1 wire tests verify chunk decoding, session initialization, tool calls, and session closure.
- **Client sessions:** The HTTP `/health` response and the **Agents** screen show connected MCP client sessions. Use **Reload** in **Agents** to refresh a client.
- **Codex and Tool Calls:** Select the engineering project in **Settings** and use the managed HTTP entry configured under **Agents → OpenAI Codex**. Start a new Codex session after a configuration change. An independently launched `cemp_local` stdio entry has its own workspace and call count. If you rename that workspace, update the launch argument in Codex as well.
- **Process containment & agent safety:** `ServerSupervisor` uses argument vectors only, `ProcessContainmentGuard`, and `--exit-on-stdin-eof`; agent config updates create timestamped backups and write atomically while preserving unrelated entries.

---

## 5. Blender Lab MCP Preview

CEMP can inspect the open Blender session through the official Blender Lab MCP server. The agent calls `cemp_blender_scene_inspect` on its existing CEMP connection with `{"view":"summary"}` for counts and the render engine or `{"view":"objects"}` for collections and objects. The preview covers scene inspection. Scene editing, file transfer, and render export remain pending.

The Windows x64 CEMP installer includes the Blender Lab MCP server, its private Python runtime, and the **Blender Lab MCP add-on ZIP**. CEMP starts the server on demand.

1. In CEMP Desktop, go to **Settings → Show Blender add-on** to locate the bundled ZIP.
2. In **Blender 5.1 or later**, use **Edit → Preferences → Get Extensions → Install from Disk** and select that ZIP. Enable the add-on and start its local listener with the default host and port. Blender Lab requires **Allow Online Access** in Blender's System preferences to start the listener.
3. Enable the **Blender** profile in CEMP Desktop. Start or restart the CEMP server, open a scene in Blender, and ask your connected agent to inspect it.

Windows x64 release builds stage the pinned [Blender Lab source](https://projects.blender.org/lab/blender_mcp/src/commit/dbbf836ad4b1025f14a2b3b504c43903f39e0b04) and its license alongside the runtime. The build machine uses Python with pip. Set `CEMP_BUILD_PYTHON` if that interpreter is at a custom path.

### Blender scene inspection smoke test

1. Follow the add-on setup above, then check **Help → About Blender** and record the exact version.
2. Select a scratch CEMP workspace outside the CEMP source or installation directory. In a new default Blender scene, rename **Cube** to `CEMP_Test_Cube` and note the active render engine.
3. Connect your agent to CEMP and ask it to call `cemp_blender_scene_inspect` twice with `{"view":"summary"}` and `{"view":"objects"}`.
4. Confirm that the summary reports the active render engine and data-block counts and that the object result contains `CEMP_Test_Cube`, `Camera`, and `Light` in the collection. Record the Blender version and the two tool results.

---

## 6. Development, Testing & Packaging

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
