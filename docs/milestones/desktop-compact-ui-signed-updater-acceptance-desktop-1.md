# Milestone Acceptance Record: DESKTOP-1 — Compact UI & Optional Signed Updater

**Status:** Completed (Windows x64 signed bundle & offline smoke check verified; GitHub Release workflow & macOS/Linux builds unverified on this Windows host)
**Date:** 2026-11-22
**Branch:** `main`
**Documentation:** [CEMP Desktop Documentation](../desktop/README.md)

---

## 1. Delivered Scope

1. **Optional Startup Update Pipeline (`apps/cemp-desktop/src-tauri/src/updater.rs`):**
   - Integrated `tauri-plugin-updater` v2 with minisign public key embedded in `tauri.conf.json`.
   - Startup-only `check_for_update` command: returns `available` / `offline` safely without failing or blocking offline startup; logs `INFO updater "Update check skipped (offline): ..."` on failure.
   - `install_update` stops the supervised `cemp-mcp` process before `download_and_install` (preventing Windows binary file locks), emits `cemp://update-progress`, and restarts via `AppHandle::restart()`.
   - Prepared `.github/workflows/desktop-release.yml` for cross-platform draft release generation (`windows-latest`, `macos-latest` ARM64/x64, `ubuntu-22.04`).

2. **Stable Agent Endpoint Migration (`src-tauri/src/state.rs`):**
   - Added `settings_version: 1` defaulting `auto_port: false, http_port: 43120` and migrating legacy settings automatically so agent configurations stay valid across app restarts and updates.

3. **Compact "Drafting Instrument" UI Redesign (`apps/cemp-desktop/src`):**
   - Phone-sized window (`400×760`, `380×640` min, `520` max width).
   - Centralized placeholder palette tokens in `src/styles/tokens.css` (final brand logo & colors deferred).
   - `TopBar` (hamburger, `CEMP`, dimension-line tool count), `IntegrationStrip`, central 60-tick `ServerDial` (`START` / `STOP`), single status line, one-click Antigravity action, `Drawer` navigation, simplified `ToolsScreen`, `AgentsScreen`, `SettingsScreen`, bottom-sheet `ConfirmDialog`, and optional `UpdateDialog` (`Later` / `Update now`).

---

## 2. Verification Evidence

| Check | Result | Notes |
|---|---|---|
| `npm run build` (`tsc && vite build`, `apps/cemp-desktop`) | Passed | Built `dist/assets/index-*.js` cleanly |
| `npm test` (`vitest run`, `apps/cemp-desktop`) | Passed (7/7) | Dial toggle, update popup `Later`, offline suppression, `Update now`, Tools search, Agents connect/disconnect, Settings validation |
| `cargo fmt --manifest-path apps/cemp-desktop/src-tauri/Cargo.toml --check` | Passed | Clean formatting |
| `cargo clippy --manifest-path apps/cemp-desktop/src-tauri/Cargo.toml --target-dir target/desktop-clippy --all-targets -- -D warnings` | Passed | Zero warnings |
| `cargo test --manifest-path apps/cemp-desktop/src-tauri/Cargo.toml` | Passed | Unit tests 3/3 (`updater::tests::*`) + integration tests 7/7 (`legacy_settings_migrates_to_stable_port_43120`, real `cemp-mcp` lifecycle, Antigravity/Cursor/VS Code, exit detection, redaction) |
| Signed Windows build (`npx tauri build --bundles nsis`) | Passed | Produced `CEMP Desktop_0.1.0_x64-setup.exe` (22.10 MiB) and `CEMP Desktop_0.1.0_x64-setup.exe.sig` (444 B) |
| Offline smoke launch (`cemp-desktop.exe`) | Passed | Launched cleanly without blocking UI; logged `Update check skipped (offline)` in `%LOCALAPPDATA%\CEMP Desktop\logs\cemp-desktop.log` |
| `git diff --check` | Passed | Clean |

---

## 3. Known Limitations

- `.github/workflows/desktop-release.yml` is unverified until a tag `desktop-v*` or manual dispatch runs on GitHub Actions.
- Live end-to-end auto-update download/install/restart is unverified until the first signed GitHub Release is published.
- macOS (`aarch64` / `x64` DMG) and Linux (`x64` AppImage/DEB) builds were not executed on this Windows workstation.
- Final brand logo and color palette are deferred (neutral placeholder tokens in `src/styles/tokens.css`).
