# M5.5.1 Acceptance Record — Final Acceptance Verification

**Milestone:** M5.5.1 — Final Acceptance Verification  
**Status:** Accepted  
**Date:** 2026-11-09  
**Starting Commit:** `adb98f4`  
**Architecture Reference:** [ADR-003](../adr/ADR-003-autocad-integration-foundation.md), [ADR-004](../adr/ADR-004-autocad-native-worker.md), [AutoCAD Compatibility Matrix](../architecture/autocad-compatibility-matrix.md)

---

## 1. Scope & Purpose

Milestone M5.5.1 closes the final evidence gaps in the CEMP AutoCAD native integration track without adding new features or refactoring existing architectures:
1. **Desktop AutoCAD Runtime (Verification A):** Verified plugin discovery, loading, and inspection inside the actual GUI desktop AutoCAD application (`acad.exe`), complementing earlier headless `accoreconsole.exe` evidence.
2. **Real Uninstall & Recovery (Verification B):** Executed and verified a real filesystem uninstallation (`Uninstall-CempAutoCad.ps1`), confirming total removal of CEMP artifacts, preservation of unrelated third-party plugins and user drawings, idempotent behavior, and subsequent clean reinstallation.
3. **AutoCAD 2025–2027 Compatibility Matrix (Verification C):** Established an evidence-based compatibility matrix addressing .NET 8 vs .NET 10 transition realities, assembly version binding (`25.x` vs `26.0`), and narrowed the bundle autoloader declaration to prevent runtime crashes on older AutoCAD releases.

---

## 2. Desktop AutoCAD Test Environment

- **Operating System:** Windows 11 x64 (`Windows NT 10.0.26200`)
- **AutoCAD Host:** AutoCAD 2027 R26.0 (`D:\Autocad\AutoCAD 2027\acad.exe`, FileVersion `26.0.60.0.0`, ProductVersion `26.0.0.0`)
- **Core Engine:** `D:\Autocad\AutoCAD 2027\accoreconsole.exe` (`26.0.60.0.0`)
- **Hosted .NET Runtime:** `.NET 10.0.14` (`net10.0-windows` / `Microsoft.WindowsDesktop.App`)
- **Installed Bundle Path:** `%APPDATA%\Autodesk\ApplicationPlugins\CEMP.AutoCad.bundle`
- **Discovery Directory:** `%LOCALAPPDATA%\cemp\autocad\instances\`

---

## 3. Verification A — Actual Desktop AutoCAD Runtime Evidence

### 3.1 Process Startup & Autoloader Discovery
Desktop AutoCAD (`acad.exe`) was launched with `/nologo`.
- **Process ID:** `36164` (and earlier run `18592`)
- **Window Title:** `Autodesk AutoCAD 2027 - [Drawing1.dwg]`
- **Discovery Latency:** 7000 ms from process launch to published instance record.

### 3.2 In-Process Plugin Initialization & Instance Record
The Autodesk AppAutoloader discovered `CEMP.AutoCad.bundle`, loaded `Cemp.AutoCad.Plugin.dll`, and executed `AutoCadPluginApplication.Initialize()`:
```json
{
  "schema_version": "1.0",
  "instance_id": "acad-36164-be0e4916082f",
  "pid": 36164,
  "process_start_time_utc_filetime": 134387102809153729,
  "process_start_time_utc": "2026-11-09T15:04:40.9153729Z",
  "executable_path": "D:\\Autocad\\AutoCAD 2027\\acad.exe",
  "product_name": "AutoCAD 2027",
  "product_series": "R26.0",
  "product_version": "26.0.0.0",
  "hosted_runtime": ".NET 10.0.14",
  "plugin_version": "0.1.0",
  "bridge_protocol_version": "cemp.autocad.bridge.v1",
  "pipe_name": "cemp-acad-90f677700d334d37bbca657593754a69",
  "handshake_nonce_hex": "1457d74ae74a79805e18e56e40494b203b6a16a9313c7cb1d5ad66eb2e5c8c7f"
}
```

### 3.3 Status Workflow Query (`get_autocad_status_workflow`)
The Rust MCP workflow invoked `cemp-autocad` worker:
- **Discovered Instances:** 1 active instance (`acad-36164-be0e4916082f`)
- **Preflight Checks:** 5/5 passed (`HOST_OS_ARCH`, `DOTNET_RUNTIME`, `AUTOCAD_HOST`, `WORKER_BINARY`, `DISCOVERY_DIRECTORY`)
- **Reported Product:** `AutoCAD 2027 (R26.0)`

### 3.4 Live Desktop Read-Only Inspection (`inspect_drawing_workflow`)
Inspection executed against `Drawing1.dwg` active in the desktop GUI:
- **Product:** `AutoCAD 26.0.0.0`
- **Document ID:** `doc-484a1499-5205-f549-aefb-bb81a6757863`
- **Document Name:** `Drawing1.dwg`
- **Is Active / Read-Only:** `is_active: true`, `is_read_only: false`
- **Drawing Units:** `insunits_code: 4` (`Millimeters`), `scale_to_meters: 0.001`
- **Coordinate System:** `WCS`
- **DBMOD / Edit Counter:** `0 / 0`
- **Drawing State Digest:** `7f4f0c239b1d6e800adfab984016f0e82b458e467c5f31eea141031d5dda8257`
- **Layers:** Layer `0` (Continuous, color 7)

### 3.5 Process Termination & Stale Record Cleanup
Upon AutoCAD termination, the next status query detected `PROCESS_NOT_RUNNING: Process PID 36164 is not running`, automatically deleted `instance-36164-...json` from disk, and reported `0 active instances, 1 cleaned/skipped`.

---

## 4. Verification B — Real Uninstall & Recovery Evidence

### 4.1 Pre-Uninstall Verification
- **Target Path:** `C:\Users\Berkay\AppData\Roaming\Autodesk\ApplicationPlugins\CEMP.AutoCad.bundle`
- **ProductCode Verified:** `{7C39D64D-1D9E-464B-AD7E-2D04A95B1027}`
- **Unrelated Plugins Present:** `Autodesk Save to Web and Mobile.bundle` in the same directory.
- **Manifest Files:** 4 files (SHA-256 hashes recorded).

### 4.2 Real Uninstall Execution
Command:
```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File workers/autocad-dotnet/scripts/Uninstall-CempAutoCad.ps1
```
Output:
```text
==> CEMP AutoCAD Integration Uninstaller
    Scope:  AutoDetect
    DryRun: False
--> Inspecting bundle at: C:\Users\Berkay\AppData\Roaming\Autodesk\ApplicationPlugins\CEMP.AutoCad.bundle
--> Removing CEMP bundle at: C:\Users\Berkay\AppData\Roaming\Autodesk\ApplicationPlugins\CEMP.AutoCad.bundle...
    Removed successfully.
==> Uninstallation completed cleanly.
```

### 4.3 Post-Uninstall Verification
1. `Test-Path "C:\Users\Berkay\AppData\Roaming\Autodesk\ApplicationPlugins\CEMP.AutoCad.bundle"` returned `False`.
2. `Autodesk Save to Web and Mobile.bundle` remained completely untouched with all internal files and `PackageContents.xml`.
3. `Test-CempAutoCadInstallation.ps1` reported:
   - `Installed: False`
   - `AssembliesValid: False`
   - `ManifestValid: False`
   - `Discoverable: False`
4. Idempotency test: Re-running `Uninstall-CempAutoCad.ps1` returned exit code 0 (`Nothing to uninstall`).

### 4.4 Reinstallation Verification
Command:
```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File workers/autocad-dotnet/scripts/Install-CempAutoCad.ps1 -Force
```
Result:
- Manifest checksums verified: 100% matched SHA-256 hashes.
- Installed cleanly to `%APPDATA%\Autodesk\ApplicationPlugins\CEMP.AutoCad.bundle`.
- `Test-CempAutoCadInstallation.ps1` confirmed:
  - `Installed: True`
  - `AssembliesValid: True`
  - `ManifestValid: True`
  - `Discoverable: True`

---

## 5. Verification C — AutoCAD 2025–2027 Compatibility Matrix

| AutoCAD release | Update level | .NET runtime | Required CEMP assembly | Package discovery | Runtime tested | Status |
|---|---|---|---|---|---|---|
| **AutoCAD 2024 and earlier** | All | CLR v4 (`net48`) | `net48` (unsupported) | Out of series; ignored | No | **Unsupported** |
| **AutoCAD 2025** | Base to 2025.1.3 | `.NET 8.0` (`net8.0`) | `net8.0-windows` (`Acdbmgd 25.0.x`) | Ignored (`SeriesMin="R26.0"`) | No | **Unsupported** |
| **AutoCAD 2025** | Update 2025.1.4+ | `.NET 10.0` (`net10.0`) | `net10.0-windows` (`Acdbmgd 25.0.x`) | Ignored (`SeriesMin="R26.0"`) | No | **Not tested** |
| **AutoCAD 2026** | Base to 2026.1.1 | `.NET 8.0` (`net8.0`) | `net8.0-windows` (`Acdbmgd 25.1.x`) | Ignored (`SeriesMin="R26.0"`) | No | **Unsupported** |
| **AutoCAD 2026** | Update 2026.1.2+ | `.NET 10.0` (`net10.0`) | `net10.0-windows` (`Acdbmgd 25.1.x`) | Ignored (`SeriesMin="R26.0"`) | No | **Not tested** |
| **AutoCAD 2027** | Base (`26.0.60.0.0`) | `.NET 10.0.14` (`net10.0`) | `net10.0-windows` (`Acdbmgd 26.0.0.0`) | Discovered via Autoloader bundle | **Yes** (`acad.exe` & `accoreconsole.exe`) | **Verified** |
| **AutoCAD LT / Verticals** | All | Product-specific | Refused by version/product guard | Refused | No | **Unsupported** |

### 5.1 Technical Findings & Autoloader Narrowing
1. **.NET 8 vs .NET 10 Transition:** Microsoft ended support for .NET 8 / .NET 9 on November 10, 2026. Autodesk updated AutoCAD 2025 (2025.1.4+) and 2026 (2026.1.2+) to run on .NET 10, while AutoCAD 2027 runs .NET 10 natively.
2. **Assembly Binding Unification:** Although updated AutoCAD 2025/2026 run .NET 10, their internal API assemblies have `AssemblyVersion=25.0.0.0` and `25.1.0.0`. .NET Core does not perform cross-major assembly binding redirection. The CEMP assembly references `Acdbmgd, Version=26.0.0.0` (AutoCAD 2027). Loading it into AutoCAD 2025/2026 throws `FileNotFoundException`.
3. **Guardrail Enacted:** To prevent startup crashes on AutoCAD 2025/2026 machines, `PackageContents.xml` was narrowed to `SeriesMin="R26.0" SeriesMax="R26.0"`. Expanding support to 2025/2026 will require future multi-targeting.

---

## 6. Automated Test & Quality Gate Evidence

1. **C# Worker & Bridge Tests (`Cemp.AutoCad.Tests.exe`):** All 18/18 test suites passed.
2. **Rust Workspace Tests:** `cargo test --workspace --all-targets` (all unit, integration, and doc tests passed).
3. **Rust Release Tests:** `cargo test --workspace --release` (passed).
4. **Clippy Static Analysis:** `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings).
5. **Formatting & Diff:** `cargo fmt --check` and `git diff --check` passed cleanly.
6. **GitHub Actions Matrix:** CI Run `42634499759` verified 100% green across `windows-latest`, `ubuntu-latest`, and `macos-latest`.

---

## 7. Final Acceptance Decision

**ACCEPTED.**  
All three verification objectives (Desktop AutoCAD runtime, real uninstallation, and compatibility matrix) have been completely satisfied with direct empirical evidence.
