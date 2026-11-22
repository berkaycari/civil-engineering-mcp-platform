# CEMP CSI SAP2000 Integration — Deep Research, Capability Audit & Implementation Roadmap

**Document Status:** Architectural Research & Implementation Roadmap (`PLANNED` — No Implementation Applied)  
**Target Deliverable:** `docs/architecture/sap2000-integration-roadmap.md`  
**Research Date:** 2026-11-22  
**Repository Baseline:** `berkaycari/civil-engineering-mcp-platform` (`main` @ `0b3992f32be22c9a198fd2c49903f7b860368cf3`)  
**Primary Engineering Consumer:** DASK Yıldırım Tower Competition Workflow (`Orgu_Avlu_R05` / `cemp-dask`)

---

## 1. Executive Summary

CSI SAP2000 **v26.2.0** (Build `26.2.0.3006`, 64-bit Windows) is installed on this workstation at `D:\SAP2000.exe` with OAPI `2.006` (`D:\SAP2000v1.dll` / `D:\CSiAPIv1.dll` FileVersion `2.6.0.0`, `.NET Standard 2.0`) and registered COM ProgIDs `CSI.SAP2000.API.SapObject` and `SAP2000v1.Helper`. A read-only environment probe confirmed `Helper.GetOAPIVersionNumber() == 2.006` without launching or mutating SAP2000.

By contrast, an audit of CEMP's existing SAP2000 code (`apps/cemp-mcp/src/{workers,workflows}/sap2000.rs`, `workers/sap2000-dotnet/`, `crates/cemp-structural/src/sap2000_extensions.rs`) establishes that **zero live OAPI operations are implemented**:
- None of the `.csproj` files under `workers/sap2000-dotnet/` reference `SAP2000v1.dll`, `CSiAPIv1.dll`, or COM interop assemblies.
- `StaComSap2000Session` executes only a `Type.GetTypeFromProgID("CSI.SAP2000.API.SapObject")` probe (`COM_PROBE_ONLY`) and unconditionally throws `SAP2000_LIVE_AUTOMATION_UNIMPLEMENTED` for model inspection, analysis execution, and result extraction.
- All passing SAP2000 tests exercise `MockSap2000Session` (`--allow-mock-host`, `is_mock_data: true`, `MOCK_ONLY`).
- `detect_sap2000_windows` in `apps/cemp-mcp/src/tools.rs:880-930` reports a **false negative** (`sap2000_installed: false`) because it checks only `Program Files[\ (x86)]\Computers and Structures\SAP2000*\SAP2000.exe`, missing `D:\SAP2000.exe`.

At the same time, DASK Yıldırım Tower's RFEM 6 live solver path is currently blocked by Dlubal Free Plan monthly gRPC quota exhaustion (`535/500`, `UNAUTHENTICATED`, `RFEM6_DURUM.json`). A trustworthy, verified SAP2000 adapter is therefore critical both as a **primary solver option for DASK dynamic time-history predictions** (`KYH1`/`KYH2`/`KYH3`: peak roof relative displacement and peak roof absolute acceleration) and as an **independent cross-solver audit engine** alongside RFEM 6.

### Core Architectural Decisions Recommended
1. **External `.NET 10` Out-of-Process Worker with Dedicated Persistent STA Dispatcher:** Retain `workers/sap2000-dotnet/` over `cemp.worker.ipc` v1.1 + `cemp.artifact_transport.v1`, upgraded from single-shot throwaway probes to a **single persistent STA thread message pump** enforcing `SingleFlight`, explicit `SessionOwnership` (`AttachedUserOwned` vs `CempLaunchedOwned`), and COM RCW release affinity.
2. **Strongly-Typed OAPI via Runtime `AssemblyLoadContext` Resolution of Installed `SAP2000v1.dll`:** Target `.NET Standard 2.0` (`SAP2000v1.dll 2.6.0.0`) resolved dynamically from the local SAP2000 installation path at runtime (or build-isolated contract shims), avoiding any redistribution of proprietary CSI binaries in Git while eliminating late-bound `dynamic` ByRef fragility.
3. **Reject Arbitrary Execution Models (`Skills_SAP` Anti-Pattern):** Explicitly prohibit arbitrary Python `exec()` (`run_sap_script`) and arbitrary dotted-path `getattr()` (`execute_sap_function`). Every SAP2000 capability in CEMP must be statically allowlisted, schema-bound, permission-scoped, and HMAC-approval-gated for mutations/solver runs.
4. **Engineering Trust & Provenance First:** Populate vendor-neutral `StructuralResultBundle`, `StructuralDynamicResultBundle`, `AnalysisProvenanceRecord` (`cemp.analysis.provenance.v2`), and `cemp_structural_verify` (`CHK-01`–`CHK-16`). Never promote mock outputs or unverified solver return codes to `EngineeringChecked` (Level 7).

---

## 2. Research Date and Repository Baseline

| Attribute | Verified Value | Source / Verification Method |
|---|---|---|
| **Research Date** | `2026-11-22` (`2026-11-22T01:00+03:00`) | Local environment timestamp |
| **Repository** | `berkaycari/civil-engineering-mcp-platform` | Local Git repository |
| **Branch / Tracking** | `main` (`## main...origin/main`) | `git status --short --branch` |
| **Actual `HEAD` Commit** | `0b3992f32be22c9a198fd2c49903f7b860368cf3` (`0b3992f`) | `git rev-parse HEAD` — `feat(cad-x7,cad-x8): implement civil/structural 2D workflows (#85-#90), full catalog search and regression gates` |
| **Working Tree State** | Clean (`0` modified/untracked files at audit start) | `git status --short --branch` |
| **Graphify Knowledge Graph** | Present (`graphify-out/graph.json = True`) | `Test-Path graphify-out/graph.json` |
| **MCP Catalog Tool Count** | `78` top-level `cemp_*` tools in `apps/cemp-mcp/src/catalog.rs` | Count of `tool_name: "cemp_` in `catalog.rs` |
| **DASK Workspace State** | Inspected read-only at `C:\Users\Berkay\Desktop\dask yarışma`; untouched | Read-only filesystem/JSON/PDF inspection |

### Contradictions Between Historical Docs and Current Codebase / Environment
1. **SAP2000 Installation Status (`H6` & `CEMP_HARDENING_ROADMAP.md` vs Host):**
   - `docs/milestones/H6-primavera-pdf-sap2000-acceptance.md` (dated `2026-11-18`) and `CEMP_HARDENING_ROADMAP.md` state `Live CSI SAP2000 remains BLOCKED (SAP2000 not installed)`. That record was true on `2026-11-18` and is **now superseded** by the installation of SAP2000 v26.2.0.3006 on `D:\`.
   - Even now, `apps/cemp-mcp/src/tools.rs:880-930` (`detect_sap2000_windows`) looks only in `<Drive>:\Program Files\Computers and Structures\SAP2000*\SAP2000.exe`, so `cemp_system_info` falsely reports `sap2000_installed: false` while `StaComSap2000Session.ProbeHealth` reports `sap2000_installed: true` via COM ProgID lookup.
2. **Catalog Tool Count Drift:**
   - `H6` acceptance (`2026-11-18`) reports `54` MCP tools; `apps/cemp-mcp/src/catalog.rs:3` comment states `61` tools across `8` profiles; `H8` acceptance (`2026-11-20`) reports `67` tools / `355` operations; actual `0b3992f` `catalog.rs` defines **`78` top-level tools** (expanded by `CAD-X0`–`CAD-X8`).
3. **Installed `CHM` vs `v26` Release Notes on Remote API:**
   - The installed `D:\CSI_OAPI_Documentation.chm` still includes `Remote_API.htm` referencing `CSiAPIService.exe` and `CreateObjectHost`/`GetObjectHost`, whereas official SAP2000 v26.0.0+ release notes explicitly state **Remote API was disabled starting v26.0.0**.

---

## 3. Current SAP2000 Installation Inventory

All discoveries below were obtained through **read-only** filesystem, PE header, registry, assembly reflection, and `Helper.GetOAPIVersionNumber()` inspection on `2026-11-22`. Zero `SAP2000.exe` processes were running before or after inspection (`before=0, after=0`).

### 3.1 Core Executable, Runtime & Installed Directory Layout
- **Install Root:** `D:\` (flat CSI installation directly in root `D:\` rather than `C:\Program Files\Computers and Structures\SAP2000 26\`)
- **Uninstall Registry (`HKLM\...\Uninstall\*`):**
  - `DisplayName`: `SAP2000 26`
  - `DisplayVersion`: `26.2.0`
  - `InstallLocation`: `D:\`
  - `Publisher`: `Computers and Structures, Inc.`
- **Executable Metadata (`D:\SAP2000.exe`):**
  - Size: `263,168` bytes (`LastWriteTime`: `2025-02-02 21:35:48`)
  - `FileVersion`: `26.2.0.3006` | `ProductVersion`: `26.2.0`
  - PE Architecture: `0x8664` (**AMD64 / 64-bit x64**)
  - Core Engine DLL: `D:\SAP2000.dll` (`96,893,448` bytes, `FileVersion: 26.2.0.3006`)
  - Application Host Runtime (`D:\SAP2000.runtimeconfig.json`): `.NET 8.0` (`Microsoft.NETCore.App 8.0.0`, `Microsoft.WindowsDesktop.App 8.0.0`, `EnableUnsafeBinaryFormatterSerialization: true`)
- **Relevant Subdirectories Discovered under `D:\`:**
  - `D:\NativeAPI\{x64, x86}\` — .NET 8 COM hosts (`*.comhost.dll`), TLBs, native shims, `dscom.exe`
  - `D:\Manuals\` — `ReleaseNotes.pdf` (v26.2.0, `03-Feb-2025`), `CSI Analysis Reference Manual.pdf`, `Lateral Loads Manual.pdf`, `Design\`, `Verification\`
  - `D:\Verification\` — `Analysis Examples\Example 1-001.sdb` through `Example 7-003.sdb`, `Design Examples\`
  - `D:\Spectra\` — sample `.ars.txt` response spectra (`M6B1`..`M7B3`)
  - `D:\Time History Functions\` — ground motion records (`ELCENTRO`, `ALTADENA-*`, `LUCERNE-*`, etc.)
  - `D:\CSiLicensing\`, `D:\Property Libraries\`, `D:\Sap2000\`

### 3.2 Installed CSI API Assemblies & Interop Artifacts

| Artifact Path | Size (B) | FileVersion | Assembly / Runtime Target | Arch | Purpose |
|---|---:|---|---|---|---|
| `D:\SAP2000v1.dll` | `490,504` | `2.6.0.0` | `SAP2000v1, Version=1.0.0.0, PublicKeyToken=453d728ef24c6f5e` / `.NETStandard,Version=v2.0` | `MSIL` | Primary managed SAP2000 OAPI library (`215` exported types) |
| `D:\CSiAPIv1.dll` | `1,180,168` | `2.6.0.0` | `CSiAPIv1, Version=1.0.0.0, PublicKeyToken=8a93c9e72eabf762` | `MSIL` | Cross-product CSI API library (SAP2000 / ETABS / CSiBridge) |
| `D:\NativeAPI\x64\SAP2000v1.dll` | `477,184` | `2.6.0.0` | `net8.0` (`SAP2000v1.runtimeconfig.json`) | `Amd64` | Native COM host target assembly (x64) |
| `D:\NativeAPI\x64\SAP2000v1.comhost.dll` | `184,320` | `8,0,224,6711` | .NET 8 COM Host | `x64` | Registered `InProcServer32` for `SAP2000v1.Helper` |
| `D:\NativeAPI\x64\SAP2000v1.tlb` | `435,320` | — | COM Type Library | `x64` | Type library for VBA / `comtypes` / native COM |
| `D:\NativeAPI\x64\CSiAPIv1.dll` | `1,166,336` | `2.6.0.0` | `net8.0` (`CSiAPIv1.runtimeconfig.json`) | `Amd64` | Cross-product COM host target assembly (x64) |
| `D:\NativeAPI\x64\CSiAPIv1.comhost.dll` | `184,320` | `8,0,224,6711` | .NET 8 COM Host | `x64` | Cross-product COM host shim (x64) |
| `D:\NativeAPI\x64\CSiAPIv1.tlb` | `840,112` | — | COM Type Library | `x64` | Cross-product type library (x64) |
| `D:\NativeAPI\x64\dscom.exe` | `841,384` | `1.10.1.0` | — | `x64` | TypeLib generator/registration tool |
| `D:\NativeAPI\x86\*` | — | `2.6.0.0` / `8,0,224,6711` | `net8.0` | `x86` | 32-bit WOW64 counterparts (`SAP2000v1.comhost.dll`, `dscom32.exe`) |

### 3.3 Installed API Documentation & Registered COM Metadata
- **Primary OAPI Reference:** `D:\CSI_OAPI_Documentation.chm` (`3,409,629` bytes; `2,156` extracted files; **note underscore naming** vs space-separated `CSi OAPI Documentation.chm` referenced in older CSI KB articles).
- **Registered COM ProgIDs (`HKEY_CLASSES_ROOT`):**
  - `CSI.SAP2000.API.SapObject` -> CLSID `{B6B21850-FB75-41DE-85EC-BC9DBEC69BD3}` -> `LocalServer32 = D:\SAP2000.exe` (and `LocalServer32\26.2.0.0 = D:\SAP2000.exe`).
  - `SAP2000v1.Helper` -> CLSID `{1B00660D-7299-4CAB-9262-7F1B752BA2BA}` -> `InProcServer32 = D:\NativeAPI\x64\SAP2000v1.comhost.dll` (`ThreadingModel = Both`) and `WOW6432Node` -> `D:\NativeAPI\x86\SAP2000v1.comhost.dll`.
  - `sap2000_sdb_file\Shell\Open\command` -> `D:\SAP2000.exe "%1"`.
  - `RegisterSAP2000.exe` / `UnregisterSAP2000.exe` present in `D:\` (not executed).
- **Read-Only OAPI Version Call (`GetOAPIVersionNumber()`):**
  - Via managed `D:\SAP2000v1.dll` (`Activator.CreateInstance(SAP2000v1.Helper)`): **`2.006`**
  - Via COM `New-Object -ComObject "SAP2000v1.Helper"` (followed by `FinalReleaseComObject`): **`2.006`**
- **Installed .NET SDK & Runtimes (`dotnet --info`):**
  - SDK: `.NET 10.0.403` (`win-x64`)
  - Runtimes: `Microsoft.NETCore.App` (`6.0.16`, `8.0.4`, `8.0.15`, `8.0.21`, `10.0.9`, `10.0.14`) and `Microsoft.WindowsDesktop.App` (`8.0.4`, `8.0.15`, `10.0.9`, `10.0.14`) — compatible with both `.NET 10` CEMP worker and `.NET 8` SAP2000 COM host.
- **License & Entitlement Status:** **`UNKNOWN` / `UNVERIFIED`**. No running `SAP2000.exe` instance existed; license files were intentionally not probed for secrets. Exact license tier (`Basic` / `Plus` / `Advanced` / `Ultimate`) and nonlinear/time-history entitlements must be checked safely via `cSapModel.GetProgramInfo(ref ProgramName, ref ProgramVersion, ref ProgramLevel)` in `SAP-1`.

### 3.4 Nine-Level Environment Verification Ladder

| Level | Verification Milestone | Current Status | Evidence / Constraint |
|---:|---|---|---|
| **1** | Executable detected | **`VERIFIED`** | `D:\SAP2000.exe` (`26.2.0.3006`, x64 PE `0x8664`) |
| **2** | COM ProgID registered | **`VERIFIED`** | `CSI.SAP2000.API.SapObject` & `SAP2000v1.Helper` in `HKCR` |
| **3** | API assembly available | **`VERIFIED`** | `D:\SAP2000v1.dll` (`2.6.0.0`, `.NETStandard 2.0`), `D:\CSiAPIv1.dll`, `D:\NativeAPI\x64\` |
| **4** | CSI Helper can be instantiated | **`VERIFIED`** | Both managed `SAP2000v1.Helper` and COM `SAP2000v1.Helper` returned `GetOAPIVersionNumber() == 2.006` |
| **5** | SAP2000 application can be attached / started | **`UNVERIFIED`** | Not tested in this read-only audit; `0` SAP2000 processes running |
| **6** | Model metadata can be read | **`UNVERIFIED`** | `StaComSap2000Session.InspectModel` throws `SAP2000_LIVE_AUTOMATION_UNIMPLEMENTED` |
| **7** | Real model operations can be performed | **`UNVERIFIED`** | No OAPI geometry/property/load calls exist in CEMP |
| **8** | Analysis can be executed | **`UNVERIFIED`** | `RunAnalysis` / `GetCaseStatus` unimplemented; license tier unknown |
| **9** | Results extracted & independently verified | **`UNVERIFIED`** | Only deterministic mock outputs exist (`is_mock_data: true`) |

---

## 4. Existing CEMP SAP2000 Implementation Audit

An exhaustive source audit across Rust crates, MCP catalog/workflows, and `.NET 10` C# projects reveals that CEMP's H6.4 implementation (`ba8d1b2`) built a clean **IPC/contract skeleton** (`cemp.worker.ipc` v1.1 + `cemp.artifact_transport.v1`) and **offline mock host**, but contains **zero actual CSI OAPI invocation code**.

### 4.1 Audited Component Findings

| File / Component | Audited Implementation & Exact Findings | Key Gap / Risk |
|---|---|---|
| `workers/sap2000-dotnet/Cemp.Sap2000.sln` & `.csproj` files | Targets `net10.0`, `TreatWarningsAsErrors=true`, `Nullable=enable`. **Zero `<Reference>` or `<COMReference>` entries** to `SAP2000v1.dll`, `CSiAPIv1.dll`, or any `.tlb`. | Worker binary has no compile-time or runtime binding to CSI OAPI interfaces. |
| `workers/sap2000-dotnet/src/Cemp.Sap2000.Core/Sap2000Session.cs` | `StaComSap2000Session.ProbeHealth()` spawns a one-off 5-second `ApartmentState.STA` thread calling `Type.GetTypeFromProgID("CSI.SAP2000.API.SapObject")`. `InspectModel`, `RunAnalysis`, `ExtractResults` immediately throw `Sap2000BlockedException("SAP2000_LIVE_AUTOMATION_UNIMPLEMENTED", ...)`. `MockSap2000Session` returns hardcoded 12-joint/18-frame data (`is_mock_data = true`). | **No persistent STA thread**, **no `Helper` instantiation**, **no COM object lifecycle/release**, and `ProbeHealth` checks only `CSI.SAP2000.API.SapObject` (not `SAP2000v1.Helper`, exe path, bitness, or `GetOAPIVersionNumber()`). |
| `workers/sap2000-dotnet/src/Cemp.Sap2000.Core/Sap2000WorkerEngine.cs` | Implements `cemp.worker.ipc` v1.1 (`host_handshake`, `operation_request`, `cancellation_request`, `shutdown_request`) and `ArtifactTransport` offloading. Loop executes `DispatchCapability()` **synchronously on the stdin-reading thread**. | Because `RunLoop` blocks inside `ReadLine()` -> `DispatchCapability()`, a `cancellation_request` **cannot be read while SAP2000 is running**; when eventually read, it hardcodes `state="cancelled", external_side_effects_possible=false` (untruthful during solver runs). No `operation_status_query` handler exists. `requires_installed_application` in `worker_hello` is hardcoded `false`. |
| `workers/sap2000-dotnet/src/Cemp.Sap2000.Contracts/Sap2000Contracts.cs` | Uses strict `JsonSerializerOptions` (`SnakeCaseLower`, `JsonUnmappedMemberHandling.Disallow`, `JsonNumberHandling.Strict`). Defines narrow DTOs: `Sap2000JointDisplacementDto` (`U1,U2,U3` only — omits `R1..R3`, `Obj/Elm`, `StepType/StepNum`) and `Sap2000FrameForceDto` (`P,V2,M3` only — omits `V3,T,M2`, `ObjSta/ElmSta`). | Cannot represent rotations, support reactions, shear-3, torsion, minor-axis bending, shell forces, modal periods/participation, or time-history steps; does not map to `StructuralResultBundle` / `StructuralDynamicResultBundle`. |
| `workers/sap2000-dotnet/src/Cemp.Sap2000.Core/ArtifactTransport.cs` | Implements strict relative path containment, symlink/reparse rejection, atomic temp-file + `File.Move`, and SHA-256 verification for `host_input_to_worker` and `worker_output_to_host`. | **Strong reusable security foundation** — already matches CEMP's H2/M6.8 artifact transport requirements. |
| `crates/cemp-structural/src/sap2000_extensions.rs` | Defines `Sap2000UnitPreset` (8 variants: `NMeterC=10`, `KnMeterC=6`, `NMmC=9`, `KnMmC=5`, `KgfMeterC=8`, `TonMeterC=12`, `KipFtF=4`, `KipInF=3`) with `to_si_factors()`, plus `Sap2000ModelMetadata` (`model_file_name` basename-only validation). | Maps only **8 of 16** CSI `eUnits` codes (missing `lb_in_F=1`, `lb_ft_F=2`, `kgf_mm_C=7`, `Ton_mm_C=11`, `kN_cm_C=13`, `kgf_cm_C=14`, `N_cm_C=15`, `Ton_cm_C=16`). Basename-only `model_file_name` blocks relative workspace paths like `models/tower.sdb` if reused as file locator. |
| `apps/cemp-mcp/src/workers/sap2000.rs` | Registers `cemp-sap2000-worker`, 4 capabilities, `SingleFlight`, bounded restart (`max_restarts=2`), `PlatformConstraint(Windows, X86_64)`, clean minimal env allowlist (`inherit_parent_env=false`). | `CAP_SAP2000_ANALYSIS_RUN` declares `requires_approval: false` and `PermissionScope::MutationPreview` while allowing `dry_run` flag to control behavior inside payload. |
| `apps/cemp-mcp/src/workflows/sap2000.rs` | Implements 4 workflow handlers using `acquire_scoped_runtime` + `finish_ephemeral` + **hardcoded `timeout_ms: 15_000`** and `approved: false`. | `finish_ephemeral` shuts down / resets worker between calls instead of sustaining a long-lived STA session if desired; `15s` timeout is far too short for large FEM/time-history analysis; lacks RFEM-style `ApprovalToken` + `ApprovalLedger` + `AnalysisOperationLedger` + provenance binding. |
| `apps/cemp-mcp/src/tools.rs:880-930` | `detect_sap2000_windows` searches `C:\Program Files\Computers and Structures\SAP2000*\SAP2000.exe` (and `CEMP_SAP2000_EXE` env override). | **Active Bug:** Does not check `D:\SAP2000.exe` or Windows Registry (`HKCR\CLSID\{B6B21850-FB75-41DE-85EC-BC9DBEC69BD3}\LocalServer32` or Uninstall keys), producing false `sap2000_installed: false` in `cemp_system_info`. |
| `apps/cemp-mcp/src/catalog.rs:3242-3329` | Registers 4 tools under `McpProfile::Sap2000` (`max_verification_level: ContractVerified`). | Missing `analysis_run`, `analysis_reconcile`, `results_preview`, `analysis_provenance`, `model_preview`, `model_apply`, `dynamic_results_extract`. |
| `apps/cemp-mcp/tests/sap2000_contract_test.rs` & `workers/sap2000-dotnet/tests/Cemp.Sap2000.Tests/Program.cs` | Tests conditional `if health["sap2000_installed"] == false { ... }` and full roundtrip with `allow_mock_host: true`. | Notice: once `sap2000_installed == true` on this host, `if health["sap2000_installed"] == false` inside `sap2000_contract_test.rs:33` silently skips the `BLOCKED` branch, proving **zero live-host failure/success assertions exist**. |

---

## 5. Current Capability/Verification Matrix

| # | Capability / Engineering Area | Current Status | Exact Supporting Files, Symbols & Tests |
|---:|---|---|---|
| 1 | SAP2000 health & environment discovery | **`COM_PROBE_ONLY`** (worker) / **`BROKEN_FALSE_NEGATIVE`** (`cemp_system_info`) | `StaComSap2000Session.ProbeHealth` (`Sap2000Session.cs:51-64`); `detect_sap2000_windows` (`tools.rs:880-930`); `sap2000_contract_test.rs:21-56` |
| 2 | COM attachment to running SAP2000 instance | **`PLANNED`** (Not Implemented) | `Sap2000Session.cs` has zero `cHelper.GetObject` / `GetActiveObject` calls |
| 3 | Application startup & session ownership tracking | **`PLANNED`** (Not Implemented) | `Sap2000Session.cs` has zero `CreateObject*` / `ApplicationStart` / `SessionOwnership` code |
| 4 | Model inspection (metadata, units, counts) | **`MOCK_ONLY`** / **`COM_PROBE_ONLY`** | `StaComSap2000Session.InspectModel` throws `SAP2000_LIVE_AUTOMATION_UNIMPLEMENTED`; `MockSap2000Session.InspectModel` (`Sap2000Session.cs:158-176`) |
| 5 | Model geometry & property extraction | **`PLANNED`** | No `PointObj` / `FrameObj` / `AreaObj` / `PropMaterial` / `ExtendedStructuralModel` mapper exists |
| 6 | Load pattern / case / combination inspection | **`MOCK_ONLY`** | Mock string lists `["DEAD", "LIVE", "EQX"]` (`Sap2000Session.cs:170-172`); no `cLoadPatterns` / `cLoadCases` / `cRespCombo` calls |
| 7 | Analysis preview | **`CONTRACT_ONLY`** / **`MOCK_ONLY`** | `handle_sap2000_analysis_preview_with_slot` (`workflows/sap2000.rs:203-221`) -> `MockSap2000Session.RunAnalysis` (`dry_run=true`) |
| 8 | Real analysis execution | **`PLANNED`** | `StaComSap2000Session.RunAnalysis` unconditionally throws `SAP2000_LIVE_AUTOMATION_UNIMPLEMENTED` (`Sap2000Session.cs:75-81`) |
| 9 | Analysis lifecycle & status reconciliation | **`CONTRACT_ONLY`** (host-side enum only; unimplemented in SAP2000 workflow/worker) | `CAP_SAP2000_ANALYSIS_RUN` declares `ReconciliationRequiredBeforeRetry` (`workers/sap2000.rs:59`), but no `reconcile` MCP tool, `operation_status_query` handler, or `GetCaseStatus` call exists |
| 10 | Result selection & extraction | **`MOCK_ONLY`** | `StaComSap2000Session.ExtractResults` throws unimplemented; `MockSap2000Session.ExtractResults` returns 2 mock joints + 2 mock frames (`Sap2000Session.cs:194-216`) |
| 11 | SI normalization | **`IMPLEMENTED_BUT_NOT_LIVE_VERIFIED`** (partial 8/16 `eUnits`) | `Sap2000UnitPreset::to_si_factors` (`sap2000_extensions.rs:64-75`) tested offline; `Sap2000UnitPresetMapper` (`Sap2000Session.cs:25-39`); never connected to live `SetPresentUnits` / `GetDatabaseUnits` |
| 12 | Provenance & manifest registration | **`PLANNED`** for SAP2000 (shared v2 schema exists in `cemp-project`) | `AnalysisProvenanceRecord` (`manifest.rs:90`) supports `solver_name`/`solver_extensions`, but `workflows/sap2000.rs` & `verification.rs` (`cemp_rfem_analysis_provenance`) are not wired to SAP2000 |
| 13 | Engineering verification (`cemp_structural_verify`) | **`PLANNED`** for SAP2000 (shared checks `CHK-01`–`CHK-16` exist) | `crates/cemp-structural/src/verification.rs` supports vendor-neutral models/bundles/provenance, but no SAP2000 pipeline feeds `StructuralResultBundle` / `StructuralDynamicResultBundle` yet |

---

## 6. SAP2000 OAPI Architecture and API Version Research

Every API signature and enum value below was verified directly by reflecting `D:\SAP2000v1.dll` (`2.6.0.0`, `OAPI 2.006`) and inspecting `D:\CSI_OAPI_Documentation.chm` and `D:\Manuals\ReleaseNotes.pdf`, supplemented by CSI official KB documentation.

### 6.1 CSI OAPI Object Hierarchy & Connection Contracts

- **Root Entry (`cHelper` via `SAP2000v1.Helper` / `CSiAPIv1.Helper`)** *(Verified in `D:\SAP2000v1.dll` & CSI KB)*:
  - `double GetOAPIVersionNumber()` — returns `2.006` without launching SAP2000.
  - `cOAPI GetObject(string TypeName)` — attaches to active running instance (e.g., `"CSI.SAP2000.API.SapObject"` via Running Object Table).
  - `cOAPI GetObjectProcess(string TypeName, int PID)` — attaches to a specific process ID (essential for **explicit session ownership** when multiple SAP2000 windows exist!).
  - `cOAPI CreateObject(string FullPath)` — launches a new instance from explicit `.exe` path (`"D:\\SAP2000.exe"`).
  - `cOAPI CreateObjectProgID(string TypeName)` — launches via registered ProgID.
  - *(Note: `CreateObjectHost*` / `GetObjectHost*` still exist on the `.NET` interface for signature compatibility, but **Remote API is disabled in v26.0.0+** per official CSI v26 release notes.)*
- **Application Root (`cOAPI`):**
  - `int ApplicationStart(eUnits Units = eUnits.kip_in_F, bool Visible = true, string FileName = "")`
  - `int ApplicationExit(bool FileSave)`
  - `cSapModel SapModel { get; }`
  - `int Hide()`, `int Unhide()`, `bool Visible()`, `int SetAsActiveObject()`, `int UnsetAsActiveObject()`
- **Model Root (`cSapModel`):**
  - Metadata & Units: `GetVersion(ref string Version, ref double MyVersion)`, `GetProgramInfo(ref string ProgramName, ref string ProgramVersion, ref string ProgramLevel)`, `GetModelFilename(bool IncludePath)`, `GetModelFilepath()`, `GetModelIsLocked()`, `SetModelIsLocked(bool)`, `GetDatabaseUnits()`, `GetPresentUnits()`, `SetPresentUnits(eUnits)`, `GetPresentCoordSystem()`, `GetMergeTol(ref double)`.
  - Sub-interfaces (`52` verified properties on `cSapModel`): `File`, `PropMaterial`, `PropFrame`, `PropArea`, `PointObj`, `FrameObj`, `AreaObj`, `ConstraintDef`, `CoordSys`, `LoadPatterns`, `LoadCases`, `RespCombo`, `SourceMass`, `Func`, `Analyze`, `Results` (with `.Setup`), `DatabaseTables`, `SelectObj`, `GroupDef`, `Options`, `View`, etc.

### 6.2 Version Evolution: `SAP2000v1.dll` vs `CSiAPIv1.dll`, .NET 8/10 & Remote API

| Topic | Verified Finding | Source Classification |
|---|---|---|
| **`SAP2000v1.dll` vs `CSiAPIv1.dll`** | Starting v21+, CSI froze the DLL name to `SAP2000v1.dll` (and cross-product `CSiAPIv1.dll`) instead of `SAP2000v20.dll`, using `GetOAPIVersionNumber()` (`2.006`) for runtime capability checks. Both `D:\SAP2000v1.dll` and `D:\CSiAPIv1.dll` have FileVersion `2.6.0.0` (`OAPI 2.006`). | Official CSI Docs + Local DLL Reflection |
| **.NET Framework vs .NET 8/10** | Pre-v26 SAP2000 API assemblies targeted `.NET Framework 4.7.1` and used .NET Remoting (breaking directly on .NET 6+, documented in local CHM `Creating_an_API_client_in_DotNet_6.htm`). **SAP2000 v26.0.0+ re-targeted `SAP2000v1.dll` and `CSiAPIv1.dll` to `.NET Standard 2.0`** and hosts COM via `.NET 8.0` `*.comhost.dll` (`D:\NativeAPI\x64\SAP2000v1.comhost.dll`). Official CSI v26 notes confirm support for `.NET Framework 4.6.1–4.8.1` and `.NET Core 2 – .NET 8` (and verified loadable on `.NET 10.0.403` SDK via `.NET Standard 2.0` compatibility). | Official CSI v26 Release Notes + Local DLL & `runtimeconfig.json` Inspection |
| **Remote API Disabled (v26)** | Official SAP2000 v26.0.0 release notes state **Remote API was disabled starting v26.0.0** (even though `D:\CSI_OAPI_Documentation.chm\Remote_API.htm` was not purged). Local out-of-process COM via `SAP2000v1.Helper` works locally without Remote API. | Official CSI Release Notes vs Local CHM |
| **COM STA & ByRef Conventions** | Every COM call must run on an **STA thread**. Virtually all OAPI mutators/extractors return `Int32` (`0` = success, nonzero = error/no-data) and emit results via `ByRef` parameters (typically `ref int NumberResults` + `ref T[]` arrays). Output arrays may be passed unallocated (`null` / empty in .NET; CSI v26.0.0 fixed unallocated array bugs in `GetSpring*`). | Local CHM + `SAP2000v1.dll` Reflection + Official CSI Release Notes |
| **Complete `eUnits` Enum (`1..16`)** | `1=lb_in_F`, `2=lb_ft_F`, `3=kip_in_F`, `4=kip_ft_F`, `5=kN_mm_C`, `6=kN_m_C`, `7=kgf_mm_C`, `8=kgf_m_C`, `9=N_mm_C`, `10=N_m_C`, `11=Ton_mm_C`, `12=Ton_m_C`, `13=kN_cm_C`, `14=kgf_cm_C`, `15=N_cm_C`, `16=Ton_cm_C`. | `SAP2000v1.dll` Reflection + CHM `GetDatabaseUnits.htm` |
| **Plugin vs External Client** | CSI supports `.NET` plugins implementing `cPluginContract` (`Tools -> Add/Show Plug Ins`, in-process inside `SAP2000.exe`). **Rejected for CEMP primary architecture** because an MCP platform needs headless/supervised external process control, timeout boundaries, and crash isolation. | Official CSI Plugin Wiki + Engineering Assessment |
| **Database Tables API vs Typed `Results.*`** | `cDatabaseTables.GetTableForDisplayArray` / `CSVString` / `CSVFile` + `GetAllTables` provide bulk schema-discoverable access to model definition and result tables using `SetLoadCasesSelectedForDisplay` / `SetLoadCombinationsSelectedForDisplay` (distinct from `Results.Setup`!). Ideal for bulk verification cross-checks and reading tables lacking dedicated OAPI methods, while typed `Results.*` calls (`JointDispl`, `JointReact`, `FrameForce`, `AreaForceShell`, `Modal*`) remain faster and strongly typed for primary extraction. | `SAP2000v1.dll` Reflection + Local CHM |

---

## 7. Skills_SAP Reference Repository Analysis

Audited `https://github.com/fcocarrascob/Skills_SAP` (`271` total files in tree) directly from source files (`README.md`, `mcp_server/{server,sap_bridge,sap_executor,function_registry}.py`, `scripts/registry.json`, `scripts/database_tables/backend_database_tables.py`, `scripts/post_proceso/backend_modal_analysis.py`).

### 7.1 Repository Claims vs Verified Reality

| Metric | `README.md` Claim | Verified Source Reality (`2026-11-22`) | Audit Finding |
|---|---:|---:|---|
| API functions in `scripts/registry.json` | `212` | **`352`** (`verified: true` on all `352`, `verified: false` on `0`) | **Auto-inflation:** `sap_executor.py:356-361` regex-scans any successful script (`\b((?:SapModel|SapObject)(?:\.\w+)+)\s*\(`) and auto-inserts every matched dotted call into `registry.json` with empty `category`, empty `description`, empty `signature`, and `verification_type: "auto"`. `152` of `352` entries have `category == ""`. |
| Wrapper scripts in `scripts/wrappers/` | `127` | **`128`** files (`140` entries in `registry.json` cite a `wrapper_script`) | Useful parameter/ByRef usage examples, but not uniformly audited or bound to a specific SAP2000 version (`sap_version` is absent on all `352` entries). |
| API markdown files (`API/`) | `25` | **`25`** `.md` files | Derived from CHM categories; secondary to `D:\CSI_OAPI_Documentation.chm`. |
| MCP tools (`mcp_server/server.py`) | `12` | **`12`** `@mcp.tool()` definitions | Exposes `execute_sap_function` and `run_sap_script` (both unsafe for CEMP). |

### 7.2 Reusable Engineering Catalog (Cross-Checked Against `D:\SAP2000v1.dll` & Local CHM)

Every function below was cross-checked against our installed **`D:\SAP2000v1.dll` (`2.6.0.0`)** and **`D:\CSI_OAPI_Documentation.chm`**. Note: in Python `comtypes`, ByRef output parameters are returned in a tuple `(out_1, ..., out_n, ret_code)` where `ret_code` (`int`) is **last**; in C# `SAP2000v1.dll`, the method returns `Int32` (`0` = success) and emits outputs via `ref` parameters.

| API Function Path | Verified .NET Signature (`SAP2000v1.dll` `2.6.0.0`) | Return / ByRef Semantics & Gotchas | DASK / CEMP Relevance |
|---|---|---|---|
| `SapModel.GetPresentUnits` / `SetPresentUnits` | `eUnits GetPresentUnits()` / `Int32 SetPresentUnits(eUnits)` | Must lock before reading/writing; `GetDatabaseUnits()` reveals internal storage units. | **Critical** — prevents unit mismatch across all reads/writes |
| `SapModel.PointObj.GetNameList` & `GetCoordCartesian` | `Int32 GetNameList(ref int, ref string[])` / `Int32 GetCoordCartesian(string, ref double, ref double, ref double, string CSys="Global")` | Coordinates returned in **present units** and specified `CSys`. | **High** — `ExtendedStructuralModel.nodes` & DASK roof/story tags |
| `SapModel.FrameObj.GetNameList`, `GetPoints`, `GetSection`, `GetReleases`, `GetLocalAxes` | `GetPoints(string, ref string Point1, ref string Point2)`; `GetReleases(string, ref bool[] ii, ref bool[] jj, ref double[] StartValue, ref double[] EndValue)` | `ii`/`jj` are 6-element boolean arrays `[U1,U2,U3,R1,R2,R3]`; `StartValue`/`EndValue` carry partial-fixity spring stiffnesses `[F/L]` / `[FL/rad]`. | **High** — DASK `6×6 mm` rods & `520` semi-rigid joints |
| `SapModel.AreaObj.GetNameList`, `GetPoints`, `GetProperty`, `GetLocalAxes` | `GetPoints(string, ref int NumberPoints, ref string[] Points)`; `GetProperty(string, ref string PropName)` | Captures polygon vertices and local-1/2 fiber orientation angle for orthotropic balsa sheets. | **High** — DASK `3 mm` shear walls, gussets, floor plates |
| `SapModel.PropMaterial.SetMPOrthotropic` / `GetMPOrthotropic` | `Int32 SetMPOrthotropic(string Name, ref double[] e, ref double[] u, ref double[] a, ref double[] g, double Temp=0)` | 3-element arrays: `e=[E1,E2,E3]`, `u=[U12,U13,U23]`, `a=[A1,A2,A3]`, `g=[G12,G13,G23]`. | **Critical** — DASK orthotropic balsa properties |
| `SapModel.Analyze.RunAnalysis` & `GetCaseStatus` & `SetRunCaseFlag` | `Int32 RunAnalysis()` / `Int32 GetCaseStatus(ref int, ref string[], ref int[])` / `Int32 SetRunCaseFlag(string, bool, bool All=false)` | **Precondition:** model must have a saved file path (`File.Save` first). `Status` enum: `1=Not run, 2=Could not start, 3=Not finished, 4=Finished`. | **Critical** — analysis execution & reconciliation |
| `SapModel.Results.Setup.*` | `DeselectAllCasesAndCombosForOutput()`, `SetCaseSelectedForOutput(string, bool)`, `SetComboSelectedForOutput(string, bool)`, `SetOptionDirectHist(int)`, `SetOptionModalHist(int)`, `SetOptionMultiValuedCombo(int)` | **Stateful side-effect:** failure to reset selections mixes unrelated cases into `Results.*` calls! History options: `1=Envelopes`, `2=Step-by-Step`, `3=Last Step`. | **Critical** — deterministic result isolation |
| `SapModel.Results.JointDispl` & `JointAccAbs` | `JointDispl(string, eItemTypeElm, ref int, ref string[] Obj, ref string[] Elm, ref string[] LoadCase, ref string[] StepType, ref double[] StepNum, ref double[] U1..U3, R1..R3)` (same output shape for `JointAccAbs`) | Returns **both** object and meshed element names; `StepType` + `StepNum` (time in `[s]` for TH, mode `#` for Modal, `"Max"`/`"Min"` for envelopes). | **Critical** — DASK primary KPIs (max roof displacement + max roof absolute acceleration) |
| `SapModel.Results.JointReact` & `BaseReact` | `JointReact(...)` (`F1,F2,F3,M1,M2,M3`); `BaseReact(ref int, ..., ref double[] Fx..Mz, ref double gx, ref double gy, ref double gz)` | `JointReact` returns **reactions acting ON the structure** (must verify sign convention against applied loads). `BaseReact` sums reactions about `(gx, gy, gz)`. | **Critical** — equilibrium check (`CHK-10`) |
| `SapModel.Results.FrameForce` & `AreaForceShell` | `FrameForce(..., ref double[] ObjSta, ..., ref double[] ElmSta, ..., P, V2, V3, T, M2, M3)`; `AreaForceShell(..., F11, F22, F12, FMax, FMin, FAngle, FVM, M11, M22, M12, MMax, MMin, MAngle, V13, V23, VMax, VAngle)` | Frame forces are in **local 1-2-3 axes** at station `ObjSta`/`ElmSta`. Shell forces are per unit width `[F/L]` and `[FL/L]`. | **High** — internal force checks & cross-solver comparison |
| `SapModel.Results.ModalParticipatingMassRatios` & `ModeShape` | `ModalParticipatingMassRatios(..., Period[], Ux, Uy, Uz, SumUx, SumUy, SumUz, Rx, Ry, Rz, SumRx, SumRy, SumRz)` | `Period` in `[s]`; `Ux..SumRz` are dimensionless ratios (`0..1`). `ModalParticipationFactors` adds `ModalMass`, `ModalStiff`. | **Critical** — DASK `>= 90%` cumulative modal mass gate |
| `SapModel.DatabaseTables.GetAllTables` & `GetTableForDisplayArray` | `GetAllTables(ref int, ref string[] Key, ref string[] Name, ref int[] ImportType, ref bool[] IsEmpty)`; `GetTableForDisplayArray(string Key, ref string[] FieldKeyList, string GroupName, ref int TableVer, ref string[] FieldsIncluded, ref int NumRecords, ref string[] TableData)` | `TableData` is a **flattened 1D string array** of length `FieldsIncluded.Length * NumRecords` (row-major). Uses `SetLoadCasesSelectedForDisplay` (not `Results.Setup`!). | **High** — bulk schema inspection & cross-check vs `Results.*` |

### 7.3 Security & Architecture Disqualification (`Skills_SAP` Anti-Patterns)
CEMP **must NOT** adopt the following patterns from `Skills_SAP`:
1. **Arbitrary Code Execution (`sap_executor.py:136-372`, `run_sap_script`):** Accepts arbitrary Python code via `exec()`, relies on fragile Python builtin/module blacklists (`ALLOWED_MODULES`/`BLOCKED_MODULES`), and grants full unrestricted `SapModel`/`SapObject` COM references. Forbidden by `AGENTS.md` §4.
2. **Arbitrary COM Method Dispatch (`sap_executor.py:35-134`, `execute_sap_function`):** Walks any dotted `getattr()` path from `SapModel` or `SapObject` (including `File.Save`, `Analyze.RunAnalysis`, `ApplicationExit`), bypassing preview/approval/audit controls.
3. **Unsafe COM Timeout Threading (`sap_executor.py:272-323`):** Runs scripts inside a disposable daemon thread (`comtypes.CoInitialize()`) using shared `bridge.sap_model` created on a *different* thread — violating COM STA marshaling — and explicitly logs on `120s` timeout: *"Background thread is still running and may corrupt the model."*
4. **Destructive Disconnect (`sap_bridge.py:110-129`):** `disconnect_sap2000` unconditionally invokes `self._sap_object.ApplicationExit(save_model)` even if `connect_sap2000` attached to an existing user GUI session!

---

## 8. Other Useful CSI API References

| Reference Source | Type | Key Value & Applicability to CEMP | Caveats |
|---|---|---|---|
| **Official CSI Developer Network** (`csiamerica.com/developer`) | Official CSI Docs | Top-level entry point for CSI APIs & licensing context | High-level overview only |
| **CSI KB — OAPI, FAQ, API References, Plugins** (`web.wiki.csiamerica.com/wiki/spaces/kb/pages/{2005484, 2000456, 1999562, 2012754}`) | Official CSI Docs | Documents `SAP2000v1.dll` / `CSiAPIv1.dll` transition (v21+), `GetOAPIVersionNumber()`, STA COM rules, and `.NET` plugin registration (`Tools -> Add/Show Plug Ins`) | Older KB snippets still mention `SAP2000v15.dll` or `SAP2000.exe` COM references |
| **SAP2000 v26 Release Notes** (`ReleaseNotesSAP2000v2601plus2600.pdf` & local `D:\Manuals\ReleaseNotes.pdf` v26.2.0) | Official CSI Release Note | Confirms `.NET Standard 2.0` + `.NET 8` support, **Remote API disabled in v26.0.0+**, `GetSpring*` unallocated-array fix, v26.2.0 `SectionDesigner`/table updates | Authoritative over stale CHM `Remote_API.htm` |
| **Installed `D:\CSI_OAPI_Documentation.chm`** | Local Official CSI Help | Primary authoritative contract for all parameter types, ByRef ordering, units, coordinate systems, and enum integer values for v26.2.0 | `Remote_API.htm` page is stale for v26; verify runtime against `SAP2000v1.dll` |
| **`jantozor/CSiAPIExamples`** (`github.com/jantozor/CSiAPIExamples`, `235` files) | Community / CSI-Derived Examples | `C#/CSiC#Example Net 8/Form1.cs` & `.csproj` demonstrate modern `.NET 8` targeting `CSiAPIv1.dll` with `CSiAPIv1.Helper`, `CreateObject`, `CreateObjectProgID`, `GetObject`, and `ApplicationStart` | Community mirror — hardcodes `C:\Program Files\...`; lacks `SingleFlight`, ownership guard, or error/COM release hardening |
| **Local `D:\Verification\Analysis Examples\Example *.sdb` & `D:\Manuals\CSI Analysis Reference Manual.pdf`** | Official CSI Verification Suite | Ready-made benchmark `.sdb` files for harmless `SAP-1` read-only inspection and `SAP-5` verification cross-checks (copying to scratch tempdirs — never mutating originals) | Must always copy to isolated scratch workspace before opening |

---

## 9. RFEM 6 vs SAP2000 Architecture Comparison

RFEM 6 (`apps/cemp-mcp/src/{workers,workflows}/rfem.rs`, `workers/rfem-python/`, `docs/adr/ADR-005-rfem-6-integration-strategy.md`) is CEMP's proven pilot adapter. SAP2000 must reuse CEMP's **host contracts, approval security, domain types, and verification engine** without forcing COM into Python gRPC patterns.

| Concern | RFEM 6 (Implemented Pilot) | SAP2000 v26.2.0 (Target Design) | CEMP Shared Layer | Recommended Approach |
|---|---|---|---|---|
| **Application connection** | Connects to local gRPC WebService (`127.0.0.1:9000`) requiring running `RFEM6.exe` + API Key | Local Windows COM (`SAP2000v1.Helper`: `GetObjectProcess`/`GetObject` to attach, `CreateObject("D:\\SAP2000.exe")` to launch) | `workers/runtime.rs` `WorkerRegistry` + `PersistentWorkerSlot` | Attach to existing instance or launch isolated hidden/visible CEMP-owned instance with explicit `SessionOwnership` tracking |
| **API protocol** | HTTP/2 gRPC (`dlubal.api` protobufs, v`2.16.6.370`) | In-proc `.NET 8` COM host (`SAP2000v1.comhost.dll`) -> out-of-proc `LocalServer32` COM (`D:\SAP2000.exe`) | `cemp.worker.ipc` v1.1 (JSON Lines over stdio) | Keep vendor protocol strictly inside worker boundary; expose uniform `cemp.worker.ipc` v1.1 to Rust host |
| **Runtime** | Bundled Python `3.12.2` (`-I -u`) (`workers/rfem-python/`) | `.NET 10` C# Worker (`workers/sap2000-dotnet/`) loading `.NET Standard 2.0` `SAP2000v1.dll` | `RegisteredWorkerSpec` (`WorkerRuntime::Python` vs `DotNet`) | **Keep `.NET 10` C# worker** (native COM/STA/ByRef support, eliminates Python `comtypes` cache drift) |
| **Session ownership** | Connects to gRPC port; enforces `target_model_name` + `expected_model_id` GUID before solve; never auto-closes RFEM | Must distinguish `AttachedUserOwned` vs `CempLaunchedOwned` using `GetObjectProcess` PID + `GetModelFilename(true)` | `OperationContext` + worker session state machine | Never call `ApplicationExit()` on `AttachedUserOwned`; never silently mutate active unsaved user model |
| **Model inspection** | `inspect_model` reads `dlubal.api` proto tables into `ExtendedStructuralModel` | Read via `PointObj`, `FrameObj`, `AreaObj`, `PropMaterial`, `PropFrame`, `PropArea`, `LoadPatterns`, `LoadCases`, `RespCombo`, `SourceMass`, `DatabaseTables` | `ExtendedStructuralModel` + `StructuralModelSummary` | Map SAP2000 objects deterministically into `ExtendedStructuralModel` + store SAP2000-only metadata in `Sap2000ModelMetadata` |
| **Entity mapping** | RFEM uses positive integer IDs (`u32`) directly matching `cemp-structural` | SAP2000 uses **arbitrary string names** (`"1"`, `"B-201"`, `"WALL_X1"`) for joints, frames, areas, cases, combos | `DaskEntityIdMap` & deterministic bidirectional `IdMap` | Maintain explicit deterministic `Sap2000Name <-> u32` bidirectional ID map inside `solver_extensions` / `DaskEntityIdMap`; never drop string IDs |
| **Materials and sections** | Explicit RFEM database names + `Material` / `OrthotropicMaterial` + `CrossSection` + `Thickness` | `PropMaterial` (`SetMaterial`, `SetMPIsotropic`, `SetMPOrthotropic`, `SetWeightAndMass`), `PropFrame`, `PropArea.SetShell_1` | `StructuralMaterial`, `StructuralOrthotropicMaterial`, `StructuralCrossSection`, `StructuralSurfaceThickness` | Require explicit material directional symmetry & orthotropic local-axis alignment; fail closed on unmapped section shapes |
| **Loads and combinations** | `LoadCase` (contains loads directly), `LoadCombination`, `StaticAnalysisSettings` | **3-tier model:** `LoadPatterns` (hold force assignments + self-weight multiplier) -> `LoadCases` (analysis setup referencing patterns) -> `RespCombo` | `StructuralLoadCase`, `StructuralLoadCombination`, `LoadToMassConversion` | Explicitly map SAP2000's `Pattern -> Case -> Combo` hierarchy into `StructuralLoadCase` / `StructuralLoadCombination` and record mapping in provenance |
| **Analysis lifecycle** | `calculate_all` / `calculate_specific` + `has_results` + `AnalysisOperationLedger` | `Analyze.SetRunCaseFlag` + `File.Save` precondition + `Analyze.RunAnalysis()` + `Analyze.GetCaseStatus()` (`1..4`) | `SolverLifecycleStateMachine` + `AnalysisOperationLedger` | Require saved model path, validate case status (`4 = Finished`) for every requested case, and block retries until reconciled |
| **Modal analysis** | Add-on (`ModalAnalysisSettings`); extracts frequencies, periods, mass ratios, mode shapes | Built-in (`cCaseModalEigen` / Ritz); `Results.ModalParticipatingMassRatios`, `ModalParticipationFactors`, `ModeShape` | `StructuralModalAnalysisSettings`, `StructuralModalResultSet` | Verify `SumUx/SumUy` cumulative mass participation ratio (`>= 0.90` for DASK) and orthonormal mode check |
| **Time-history analysis** | Add-on (`Accelerogram`, `TimeHistoryAnalysisSettings`); Newmark-Beta / modal TH | `Func.FuncTH` + `LoadCases.ModHistLinear` / `DirHistLinear` (Newmark / Hilber-Hughes-Taylor) + `Results.Setup.SetOptionDirectHist(2)` (`Step-by-Step`) | `AccelerationTimeHistory`, `StructuralTimeHistoryCase`, `StructuralTimeHistoryResultSet` | Extract both `JointDispl` (relative) and `JointAccAbs` (absolute acceleration) step-by-step series; verify `dt` & duration |
| **Result extraction** | `get_results` Pandas DataFrames (SI units from RFEM gRPC) converted to `StructuralResultBundle` / `StructuralDynamicResultBundle` | `Results.Setup` case/combo selection + typed `Results.*` arrays (`JointDispl`, `JointReact`, `FrameForce`, `AreaForceShell`) + `DatabaseTables` cross-check | `StructuralResultBundle`, `StructuralDynamicResultBundle`, `EngineeringTable` | Lock `SetPresentUnits` to explicit preset (or `N_m_C`/`kN_m_C`), convert all outputs to strict SI (`m`, `rad`, `N`, `N·m`, `s`, `m/s²`) |
| **Large-result transport** | File-ref offloading >512 KiB via `cemp.artifact_transport.v1` | Identical file-ref offloading already built in `ArtifactTransport.cs` (`offloadThreshold = maxFrameBytes / 2 = 512 KiB`) | `cemp.artifact_transport.v1` (`ArtifactStagingConfig`) | Reuse `ArtifactTransport.cs` untouched for multi-MB time-history step series & full-model JSON |
| **Unit normalization** | RFEM API operates in SI base units internally | SAP2000 stores in `GetDatabaseUnits()` and returns in `GetPresentUnits()` (`eUnits` `1..16`) | `cemp-units` (`LengthMeter`, `ForceN`, `MomentNm`, `AccelerationMps2`, etc.) | Explicitly capture `DatabaseUnits` + lock `PresentUnits` before every extraction; apply exact factor conversion to SI; store raw unit metadata |
| **Provenance** | `cemp.analysis.provenance.v2` (`AnalysisProvenanceRecord`) + `record_sha256` + `manifest.json` | Identical `AnalysisProvenanceRecord` v2 with `solver_name="CSI SAP2000"` and `solver_extensions["sap2000"]` | `crates/cemp-project/src/manifest.rs`, `crates/cemp-structural/src/verification.rs` | Reuse v2 schema; generalize `cemp_rfem_analysis_provenance` (or add `cemp_sap2000_analysis_provenance` backed by shared Rust helper) |
| **Engineering verification** | `cemp_structural_verify` (`CHK-01`–`CHK-16`), `SupportReactionConvention::ActionOnSupport` | Identical `cemp_structural_verify` (`CHK-01`–`CHK-16`) with **`SupportReactionConvention::ReactionOnStructure`** | `crates/cemp-structural/src/verification.rs` | Reuse `cemp_structural_verify`; enforce explicit reaction sign convention per solver |
| **Retry / reconciliation** | `cemp_rfem_analysis_reconcile` + `AnalysisOperationLedger` + `ReconciliationRequiredBeforeRetry` | Dedicated `cemp_sap2000_analysis_reconcile` querying `GetCaseStatus` + `GetModelIsLocked` + file hashes | `workers/runtime.rs` `OperationReconciliationReport`, `AnalysisOperationLedger` | Never auto-retry `NonIdempotentAnalysis`; enforce host-side reconciliation state before clearing lock |
| **Live verification** | `rfem_worker_test.rs` + `verify_*` live scripts + `compatibility.py` policy | Offline mock (`ContractVerified`), isolated COM/read-only tests, isolated scratch `.sdb` solve tests, benchmark comparisons | `VerificationLevel` (`Documented` -> `EngineeringChecked`) | Never conflate mock (`ContractVerified`) with live (`WorkflowVerified`) or verified (`EngineeringChecked`) |

### Key RFEM 6 Lessons That Must Shape SAP2000 Design
1. **No External Cloud Quota Lockout, But Local License & Timeout Controls Matter:** RFEM's Dlubal Free Plan paused at `535/500` requests (`RFEM6_DURUM.json`). Local SAP2000 OAPI has zero cloud request metering, making batch extraction and iterative benchmark/DASK runs practical—provided we verify local license entitlements (`GetProgramInfo`) and bound COM execution timeouts cleanly.
2. **Reuse `compatibility.py` Fail-Closed Policy Pattern:** RFEM centralizes verified host/API/Python versions in `workers/rfem-python/compatibility.py`. SAP2000 should mirror this in `Sap2000CompatibilityPolicy.cs` (`26.2.0.3006`, `OAPI 2.006`, `.NET 10` worker + `.NET 8` comhost, `x64`).
3. **Reuse Closed-Loop Readback & HMAC Approval Gates:** Never allow model mutation or solver run without a bound `plan_hash` preview token, `approved: true`, single-use nonce consumption (`ApprovalLedger`), and post-apply readback comparison.

---

## 10. Shared CEMP Structural Domain and Reuse Strategy

1. **Direct Reuse Without Modification (Vendor-Neutral Core):**
   - `crates/cemp-units`: `LengthMeter`, `ForceN`, `MomentNm`, `StressPa`, `DensityKgM3`, `AccelerationMps2`, `FrequencyHz`, `TimeS`, `EngineeringTable`.
   - `crates/cemp-structural`: `StructuralModel`, `ExtendedStructuralModel`, `StructuralResultBundle`, `StructuralDynamicResultBundle`, `SolverLifecycleStateMachine`, `verify_structural_engineering`, `verify_extended_structural_engineering`, `verify_dynamic_structural_engineering` (`CHK-01`–`CHK-16`).
   - `crates/cemp-project`: `ArtifactManifest`, `ArtifactType::ModelSdb`, `ArtifactType::AnalysisResultJson`, `AnalysisProvenanceRecord` (`cemp.analysis.provenance.v2`), `ApprovalLedger` / `hmac_sha256`.
   - `crates/cemp-adapter-api`: `cemp.worker.ipc` v1.1, `ArtifactTransportSession`, `VerificationLevel`, `PermissionScope`, `IdempotencyClassification`, `RetryClassification`.
   - `crates/cemp-dask`: `DaskModel`, `DaskEntityIdMap`, `convert_dask_to_extended_model`, `DaskCrossArtifactProvenanceBundle`.
2. **Extend Cleanly (No Duplication):**
   - `crates/cemp-structural/src/sap2000_extensions.rs`: Expand `Sap2000UnitPreset` to all `16` `eUnits` values; add typed SAP2000 solver/analysis-case descriptors (`Sap2000LoadCaseType`, `Sap2000NameMappingEntry`) cleanly separated from `ExtendedStructuralModel`.
   - `apps/cemp-mcp/src/workflows/verification.rs`: Extract the generic `AnalysisProvenanceWorkflow` logic out of RFEM-specific naming (`cemp_rfem_analysis_provenance`) so both RFEM and SAP2000 share exact record creation, hashing, attachment, and stale detection without duplicating code.
3. **Keep Strictly SAP2000-Specific (Inside `workers/sap2000-dotnet/` & `workflows/sap2000.rs`):**
   - STA COM thread pump, `SAP2000v1.Helper` attachment/launch, `SessionOwnership`, `SAP2000v1` OAPI marshaling, `Sap2000UnitPreset` locking, `Results.Setup` isolation, string-name <-> `u32` ID translation, and `GetCaseStatus` reconciliation.

---

## 11. DASK Engineering Requirements

Based on **read-only inspection** of `C:\Users\Berkay\Desktop\dask yarışma\referanslar\2026-DDBTY-Teknik-Sartname.pdf`, `C:\Users\Berkay\Desktop\dask yarışma\RFEM6\R05\Orgu_Avlu_R05_ExtendedModel.json`, `RFEM6_DURUM.json`, `crates/cemp-dask/`, `apps/cemp-mcp/src/workflows/dask.rs`, and `docs/dask-readiness-runbook.md`:

### 11.1 Competition Rules & Prediction Targets (`2026-DDBTY-Teknik-Sartname.pdf`)
- **Physical Maket Materials & Constraints:** `6 mm × 6 mm` balsa frame sticks (`300` rod stock), `3 mm` balsa sheets (`40` sheet stock) for shear walls (`30–70 mm` widths), floor plates, and gussets; `500 × 500 × 12 mm` baseplate (`~2,300 g`); `2 × 100 × 100 × 8 mm` roof plates (`~260 g`); net balsa frame mass limit `<= 1,000 g`; lumped steel floor mass blocks (`18 cm` vertical spacing starting at base of 2nd normal story).
- **Seismic Hazard Levels & Operational Deadlines:**
  - **KYH1** (72-year return period): released on **Day 1 of competition final**; teams must run dynamic analysis and submit predicted **maximum roof relative displacement** and **maximum roof absolute acceleration** by **17:00 the same day**. *(Requires fast, reliable, deterministic SAP2000 turnaround!)*
  - **KYH2** (475-year return period): published online ahead of final; pre-submission predictions required before competition deadline.
  - **KYH3** (2,475-year return period): collapse verification excitation on shake table.
- **Scoring Impact (Performance Tahmin Puanı — PTP):** Accurate prediction of peak roof relative displacement and peak roof absolute acceleration yields up to **15% reduction in Annual Earthquake Cost (NYDM)**.

### 11.2 Verified Scale & Characteristics of Current Model (`Orgu_Avlu_R05_ExtendedModel.json`)

| Entity / Setting | `R05` Verified Count / Definition | Critical Engineering Detail |
|---|---|---|
| **Nodes (`nodes`)** | `2,758` | 3D coordinates in meters (`Z-up`, gravity `[0, 0, -1]`) |
| **1D Frame Members (`members`)** | `1,067` | All `6 × 6 mm` balsa (`A = 3.6e-5 m²`, `Iy = Iz = 1.08e-10 m⁴`, `J = 1.8252e-10 m⁴`) |
| **2D Surfaces (`surfaces`)** | `116` (`16` walls + `56` gussets + `44` floor plates) | `3.0 mm` thickness (`surface_thicknesses`: floor assumed vs wall measured) |
| **Orthotropic Material** | `1` (`balsa_orthotropic_unmeasured`) | `E1 = 3.2 GPa`, `E2 = 160 MPa`, `E3 = 90 MPa`, `G12 = 180 MPa`, `G13 = 160 MPa`, `G23 = 45 MPa`, `nu12 = 0.30`, `nu13 = 0.28`, `nu23 = 0.24`, `rho = 150 kg/m³`, `fiber_axis_convention: local_x` |
| **Supports & Connections** | `52` base nodal supports; `520` `semi_rigid_joints` | Base columns/walls glued to baseplate (`>= 25 mm` margins); semi-rigid beam-column / splice stiffnesses |
| **Mass & Damping** | `288` `nodal_masses` (`0.195167 kg` distributed) + `1.0 * G_SELF -> Mass XYZ`; `zeta = 2.00%` constant modal damping | Strict mass conservation check (`residual ~ 3.05e-16 kg` in `RFEM6_DURUM.json`) |
| **Modal Settings** | `MODAL-DASK-EIGEN` (`12` modes, `diagonal_lumped`, `lanczos`, target `>= 90%` cumulative mass ratio) | Required to validate fundamental periods `T1, T2, T3` and orthogonal mass participation |
| **Time-History Cases** | `TH-KYH1` (`global_x`) & `TH-KYH2` (`global_y`), `Newmark-Beta (gamma=0.5, beta=0.25)`, `dt = 0.005 s`, `1.0 s` (`101` placeholder samples) | Currently marked `KYH1_UNMEASURED_PLACEHOLDER` / `KYH2_UNMEASURED_PLACEHOLDER`; `661` critical properties are `Unmeasured` (`Estimated`/`Unknown`) |

```mermaid
flowchart LR
    DASK["DASK R05 JSON + Lab Calibration + Real KYH Records"] --> CD["cemp-dask Converter"]
    CD --> ESM["ExtendedStructuralModel + DaskEntityIdMap"]
    ESM -->|"Option A (Blocked by Quota)"| RFEM["RFEM 6.16 gRPC Worker"]
    ESM -->|"Option B (Primary Target)"| SAP["SAP2000 v26.2.0 .NET 10 STA Worker"]
    SAP -->|"Raw Results + Provenance"| NORM["SI Normalized Static & Dynamic Bundles"]
    RFEM -->|"Cross-Solver Reference"| NORM
    NORM --> VER["cemp_structural_verify (CHK-01..16)"]
    VER -->|"Level 7 Gate + Engineer Signoff"| PUB["DaskCrossArtifactProvenanceBundle (KYH1/KYH2 Predictions)"]
```

---

## 12. Required Model Inspection Capabilities

Every entity below maps verified `SAP2000v1.dll` (`2.6.0.0`) OAPI interfaces into `ExtendedStructuralModel` / `Sap2000ModelMetadata`. Unmapped or unsupported definitions must emit explicit `UnsupportedEntityNotice` records rather than being silently flattened.

| Structural Domain Entity | Verified CSI OAPI Methods (`SAP2000v1.dll` `2.6.0.0`) | `ExtendedStructuralModel` / CEMP Target | Critical Mapping & Fail-Closed Rules |
|---|---|---|---|
| **Model Metadata & Units** | `cSapModel.GetModelFilename(true)`, `GetModelFilepath()`, `GetVersion()`, `GetProgramInfo()`, `GetDatabaseUnits()`, `GetPresentUnits()`, `GetPresentCoordSystem()`, `GetModelIsLocked()` | `StructuralModelMetadata` + `Sap2000ModelMetadata` | Lock `SetPresentUnits` explicitly (or normalize from `GetPresentUnits()`); reject unknown coordinate systems without explicit transform |
| **Joints / Nodes** | `PointObj.GetNameList()`, `PointObj.GetCoordCartesian(name, ref x, ref y, ref z, "Global")` | `StructuralNode` + `Sap2000NameMap` | Preserve original SAP2000 string name (`"J-101"` <-> deterministic `u32` ID) |
| **Frame Members & Connectivity** | `FrameObj.GetNameList()`, `FrameObj.GetPoints(name, ref p1, ref p2)` (plus `CableObj` / `LinkObj` count check!) | `StructuralLine`, `StructuralMember` | Detect any `CableObj` / `LinkObj` / curved frame; emit `UnsupportedEntityNotice` if present without mapper |
| **Area / Shell Objects & Mesh** | `AreaObj.GetNameList()`, `AreaObj.GetPoints(name, ref n, ref pts[])`, `AreaObj.GetProperty(name, ref prop)`, `AreaObj.GetLocalAxes(name, ref ang, ref adv)` | `StructuralSurface`, `StructuralSurfaceLocalAxes` | Check auto-mesh settings (`DatabaseTables` `"Area Auto Mesh Assignments"` if used) — **never silently omit mesh parameters** |
| **Materials (Isotropic & Orthotropic)** | `PropMaterial.GetNameList()`, `GetTypeOAPI()`, `GetMPIsotropic()`, `GetMPOrthotropic()`, `GetWeightAndMass()` | `StructuralMaterial`, `StructuralOrthotropicMaterial` | Verify `E1,E2,E3,G12,G13,G23,nu12,nu13,nu23` positive stability; preserve `fiber_axis_convention` |
| **Frame & Shell Sections** | `PropFrame.GetNameList()`, `GetTypeOAPI()`, `GetSectProps(name, ref Area, ref As2, ref As3, ref Torsion, ref I22, ref I33, ref S22, ref S33, ref Z22, ref Z33, ref R22, ref R33)`; `PropArea.GetNameList()`, `GetShell_1(...)` | `StructuralCrossSection`, `StructuralSurfaceThickness` | **Axis mapping trap:** SAP2000 `I33`/`As2` vs CEMP `Iy`/`Iz` depends on local 2-3 convention; document & unit-test axis mapping explicitly! |
| **Supports, Springs, Releases, Local Axes** | `PointObj.GetRestraint()`, `GetSpring()`, `GetSpringCoupled()`; `FrameObj.GetReleases()`, `GetLocalAxes()` / `GetLocalAxesAdvanced()` | `StructuralNodalSupport`, `StructuralMemberHinge`, `StructuralSemiRigidJoint`, `rotation_angle_rad` | Preserve partial fixity spring values `[F/L]` / `[FL/rad]` (`StartValue`, `EndValue`); reject unmapped coupled springs cleanly |
| **Constraints & Diaphragms** | `ConstraintDef.GetNameList()`, `ConstraintDef.GetConstraintType()`, `PointObj.GetConstraint()` | `UnsupportedEntityNotice` or explicit rigid diaphragm mapping | Rigid/semi-rigid diaphragms critically affect DASK modal distribution; must be surfaced explicitly |
| **Mass Source & Nodal Masses** | `SourceMass.GetNameList()`, `SourceMass.GetMassSource_1(...)`, `PointObj.GetMass(name, ref m[])` | `LoadToMassConversion`, `StructuralNodalMass` | Check whether self-mass, load patterns, and lumped nodal masses match (`CHK-15` mass conservation) |
| **Load Patterns, Assignments, Cases, Combos** | `LoadPatterns.GetNameList()`, `GetLoadType()`, `GetSelfWTMultiplier()`; `PointObj.GetLoadForce()`, `FrameObj.GetLoadDistributed()`; `LoadCases.GetNameList()`, `GetTypeOAPI()`; `RespCombo.GetNameList()`, `GetTypeOAPI()`, `GetCaseList_1()` | `StructuralLoadCase`, `StructuralLoadCombination`, `StructuralNodalForce`, `StructuralMemberUniformLoad`, `Sap2000LoadPatternRef`, `Sap2000LoadComboRef` | Extract exact combination scale factors (`ScaleFactor`) and types (`Linear Add`, `Envelope`, `Abs Add`, `SRSS`, `Range Add`) |

---

## 13. Required Analysis Types

Prioritized strictly by DASK competition requirements, API reliability, and independent verification feasibility:

| Priority | Analysis Type | Relevant CSI OAPI Interfaces (`SAP2000v1.dll`) | DASK Relevance | Feasibility & First-Release Disposition |
|---:|---|---|---|---|
| **P0** | **1. Linear Static Analysis** | `cCaseStaticLinear`, `cAnalyze.SetRunCaseFlag`, `RunAnalysis` | Gravity (`G_SELF_WEIGHT`) & preliminary lateral checks | **Include in Core (`SAP-3`/`SAP-5`)** — baseline equilibrium verification (`CHK-10`) |
| **P0** | **2. Modal / Eigenvalue Analysis** | `cCaseModalEigen` (`SetNumberModes`, `SetParameters`), `cCaseModalRitz` | Fundamental periods `T1..T12` & `>= 90%` mass participation | **Include in Core (`SAP-3`/`SAP-6`)** — mandatory prerequisite for DASK dynamics |
| **P0** | **3. Linear Time-History (Modal & Direct Integration)** | `cCaseModalHistoryLinear`, `cCaseDirectHistoryLinear`, `cFuncTH` | **Essential:** predicts DASK peak roof displacement & peak absolute acceleration (`KYH1`, `KYH2`) | **Include in DASK Dynamic Milestone (`SAP-6`)** — highest competition ROI |
| **P0** | **4. Load Combinations & Envelopes** | `cRespCombo` (`Linear Add`, `Envelope`, `SRSS`), `Results.Setup.SetComboSelectedForOutput` | Gravity + seismic combinations (`CO1_GRAVITY_SLS`, `CO2_SEISMIC_GRAVITY`) | **Include in Core (`SAP-2`/`SAP-4`)** |
| **P1** | **5. Response-Spectrum Analysis** | `cCaseResponseSpectrum`, `cFuncRS` | DASK Spec EK C horizontal elastic design spectra cross-check | **Include in `SAP-6`/`SAP-8`** (fast secondary seismic sanity check) |
| **P1** | **6. Sensitivity / Parameter Studies** | Orchestrated in Rust/`M8` `cemp.scientific.parameter_sensitivity_sweep.v1` + isolated scratch `.sdb` runs | Balsa stiffness bounds `[611.81 g .. 1140.65 g]` & semi-rigid joint sensitivity | **Orchestrate in CEMP (`SAP-6`/`SAP-8`)**, not via SAP2000 internal scripts |
| **P2** | **7. Nonlinear Static (Pushover / P-Delta)** | `cCaseStaticNonlinear` | Capacity curve / geometric P-Delta sensitivity | **Defer to `SAP-8`** — verify local SAP2000 license entitlement first |
| **P2** | **8. Nonlinear Time-History** | `cCaseDirectHistoryNonlinear`, `cCaseModalHistoryNonlinear` | Exploratory `KYH3` (2,475-yr collapse) behavior | **Defer to `SAP-8`** — depends on verified nonlinear license + balsa failure constitutive data |
| **Deferred** | **9. Staged Construction** | `cCaseStaticNonlinearStaged` | Not required by DASK (maket assembled prior to shake-table test; assembly scheduled in M7 CPM) | **Out of Scope** unless explicitly needed post-competition |

---

## 14. Required Result Types and Normalization

### 14.1 Result Extraction Mapping

| Result Quantity | Primary CSI OAPI Method (`cAnalysisResults`) | Bulk Cross-Check Table (`DatabaseTables`) | Target CEMP SI Schema |
|---|---|---|---|
| **Joint Displacements & Rotations** | `JointDispl` (`U1, U2, U3, R1, R2, R3`) | `"Joint Displacements"` | `StructuralNodalDisplacement` (`m`, `rad`) & `TimeHistoryStepPoint` |
| **Joint Absolute & Relative Accelerations** | `JointAccAbs`, `JointAcc` (`U1..U3, R1..R3`) | `"Joint Accelerations - Absolute"` / `"Joint Accelerations - Relative"` | `TimeHistoryPeakResponse.max_abs_acceleration_*` & `TimeHistoryStepPoint.acceleration_*` (`m/s²`) |
| **Support Reactions** | `JointReact` (`F1..F3, M1..M3`), `BaseReact` (`Fx..Mz, gx, gy, gz`) | `"Joint Reactions"`, `"Base Reactions"` | `StructuralSupportReaction` (`N`, `N·m`) |
| **Frame Internal Forces** | `FrameForce` (`ObjSta, ElmSta, P, V2, V3, T, M2, M3`) | `"Element Forces - Frames"` | `StructuralMemberInternalForce` (`m`, `N`, `N·m`) |
| **Shell / Area Forces & Stresses** | `AreaForceShell` (`F11, F22, F12, M11, M22, M12, V13, V23`), `AreaStressShell` | `"Element Forces - Area Shells"` | `StructuralSurfaceInternalForce` (`N/m`, `N·m/m`) |
| **Modal Periods, Frequencies & Participation** | `ModalPeriod`, `ModalParticipatingMassRatios`, `ModalParticipationFactors` | `"Modal Participating Mass Ratios"`, `"Modal Periods And Frequencies"` | `StructuralModalModeResult` (`Hz`, `s`, `rad/s`, ratios `0..1`) |
| **Mode Shapes** | `ModeShape` (`U1..U3, R1..R3`) | `"Joint Displacements"` (for `MODAL`) | `StructuralModalModeShapeNode` |
| **Story / Level Drift** | Derived deterministically in Rust from `JointDispl` grouped by level `Z` / `DaskEntityIdMap` | Optional cross-check with `"Joint Drifts"` | `EngineeringTable` (`story_drifts`) |
| **Time-History Series & Envelopes** | `JointDispl` / `JointAccAbs` with `SetOptionDirectHist(2)` (`Step-by-Step`) vs `(1)` (`Envelopes`) | `"Joint Displacements"` | `TimeHistoryStepSeries` & `TimeHistoryPeakResponse` |

### 14.2 Critical Engineering Normalization Rules (Must Never Be Violated)
1. **Object vs Element Distinction (`eItemTypeElm`):** Passing `ObjectElm (0)` returns results for all underlying meshed sub-elements (`Elm` + `ElmSta` / `ObjSta`) belonging to an object name, whereas `Element (1)` queries a single analysis mesh element. For frames divided at intermediate joints/stations, preserve **`Obj`, `ObjSta`, `Elm`, `ElmSta`** cleanly without dropping interior peaks or duplicating `station_index` keys.
2. **Global vs Local Axes & Force Sign Conventions:**
   - `JointDispl`, `JointReact`, `JointAcc`, `JointAccAbs` report along joint local axes `1, 2, 3` (which coincide with Global `X, Y, Z` **only when joint local axes have zero rotation** — worker must verify or transform `PointObj.GetLocalAxes`!).
   - `FrameForce` and `AreaForceShell` report in **element local `1-2-3` coordinates** (`P` axial along local `1`; `V2, M3` major-plane shear/moment; `V3, M2` minor-plane; `T` torsion). SAP2000's `P > 0` tension / `M3` positive curvature signs and `FrameObj` default local-2/3 orientation (vertical vs horizontal member rules!) must be explicitly verified against `ExtendedStructuralModel.rotation_angle_rad` before RFEM comparison.
   - **Support Reaction Sign Convention (`CHK-10`):** SAP2000 `JointReact` returns forces exerted by the supports **ON the structure** (`SupportReactionConvention::ReactionOnStructure`, $\sum R + \sum F = 0$), which is the **opposite sign convention** of RFEM 6 (`ActionOnSupport`, $\sum R = \sum F$). Setting the wrong convention invalidates equilibrium checks!
3. **Stateful `Results.Setup` Hygiene:** Before **every** extraction, worker must execute:
   - `DeselectAllCasesAndCombosForOutput()`
   - Select **only** the requested cases/combos (`SetCaseSelectedForOutput` / `SetComboSelectedForOutput`)
   - Explicitly set step mode: `SetOptionDirectHist(2)` / `SetOptionModalHist(2)` for step-by-step time series (`StepNum` = time `t` in seconds, `StepType` = `"StepByStep"`), `(1)` for envelopes (`"Max"`/`"Min"`), and `SetOptionMultiValuedCombo(2)` for step-by-step vs `(1)` for envelope combos.
4. **Unit Lock & Raw Metadata Capture:** Capture `dbUnits = SapModel.GetDatabaseUnits()` and `presentUnits = SapModel.GetPresentUnits()`, lock `SapModel.SetPresentUnits(preset)` if explicitly requested, apply deterministic `cemp-units` SI scale factors (all 16 `eUnits` presets supported), record `RawResultUnitMetadata` verbatim, and **reject any NaN, `Infinity`, mismatched array length (`Obj.Length != NumberResults`), or missing case row** (fail closed).

---

## 15. Engineering Verification and Trust Model

CEMP strictly separates solver execution from engineering validity across the 7-tier `VerificationLevel` hierarchy (`crates/cemp-adapter-api` & `crates/cemp-structural/src/verification.rs`):
- `ApiSuccess` / `ContractVerified`: Worker IPC or mock contract succeeded (**must never enter engineering deliverables**).
- `WorkflowVerified` (Level 6): Real SAP2000 solver ran cleanly on a non-mock `.sdb`, `GetCaseStatus == 4`, results extracted cleanly and hashed (`SolverExecutionEvidence.is_fake_solver == false`).
- `EngineeringChecked` (Level 7): **Promoted ONLY when** all mandatory `CHK-01` through `CHK-16` checks pass (zero `Fail` or `Blocked`), all critical material/connection/seismic-record inputs have `InputProvenanceStatus::Measured` (`CHK-11`), no unmodeled critical elements block Level 7 (`CHK-12`–`CHK-15`), `AnalysisProvenanceRecord` `cemp.analysis.provenance.v2` validates against disk manifest (`CHK-16`), and `HumanEngineeringReview.approved == true` is recorded for the exact `(model_sha256, result_bundle_sha256)`.

### 15.1 Deterministic Analytical Benchmark Suite (`SAP-5`)

| # | Benchmark Structure | Inputs & Boundary Conditions | Loading | Primary OAPI Calls | Analytical Reference Target | Acceptance Tolerance & Justification | Fail Condition / Retained Evidence |
|---:|---|---|---|---|---|---|---|
| **B1** | **Simply Supported Beam** | `L = 6.0 m`, Steel `E = 210 GPa`, `nu = 0.3`, `IPE300` (`Iy = 8.356e-5 m⁴`, `A = 5.381e-3 m²`), pinned `(Ux,Uy,Uz)` at `x=0`, roller `(Uy,Uz)` at `x=6 m` | Uniform `w = -10.0 kN/m` (`Global Z`, `DEAD` w/ `selfwt=0`) | `FrameObj.AddByCoord`, `SetLoadDistributed`, `JointReact`, `JointDispl`, `FrameForce` | `R_z1 = R_z2 = 30.0 kN`, `M_max = wL²/8 = 45.0 kNm`, `delta_mid = 5wL⁴/(384EI)` (+ shear deflection check) | Force/moment `<= 0.1%` (`force_rel_tol = 1e-3`), displacement `<= 0.5%` (or `<= 0.1%` with Euler-Bernoulli / consistent `As2`) | Reaction sum != `60.0 kN`, wrong moment sign, missing station peak; retain `.sdb`, raw JSON, bundle, verify report |
| **B2** | **Cantilever Beam** | `L = 4.0 m`, fixed `(Ux..Rz)` at `x=0`, free at `x=4 m`, `E = 210 GPa`, `I = 1.0e-4 m⁴` | Tip point force `Fz = -20.0 kN` at `x=4 m` | `PointObj.SetRestraint`, `SetLoadForce`, `JointReact`, `JointDispl`, `FrameForce` | `R_z = +20.0 kN`, `M_y(0) = 80.0 kNm`, `delta_tip = PL³/(3EI)`, `theta_tip = PL²/(2EI)` | Force `<= 1e-3` rel / `1 N` abs; displacement `<= 1e-5 m` / `0.2%` | Equilibrium residual > tol or rotation sign inversion |
| **B3** | **2D Portal Frame** (`PORTAL-M63` parity) | Matches `create_benchmark_portal_frame()` in `workflows/rfem.rs:789` (same geometry, steel `E`, sections, fixed/pinned bases) | Gravity + horizontal lateral load case | `FrameObj`, `JointReact`, `JointDispl`, `FrameForce` | Closed-form portal equilibrium + **RFEM 6 live/baseline comparison** | `<= 0.5%` force/moment & `<= 1.0%` tip drift vs RFEM 6 (matching shear area `As2/As3` toggle) | Axial/shear sign mismatch or base-shear imbalance |
| **B4** | **Simply Supported Square Plate (Shell)** | `4.0 × 4.0 m`, `t = 0.20 m`, isotropic `E = 30 GPa`, `nu = 0.2`, subdivided `8×8` / `16×16` thin Kirchhoff shell, simply supported edges (`Uz = 0`) | Uniform pressure `q = -10.0 kN/m²` | `PropArea.SetShell_1` (ShellThin), `AreaObj.AddByCoord`, `SetLoadUniform`, `AreaForceShell`, `JointDispl` | Navier series center deflection `w_max = 0.00406 * q*a⁴ / D`, corner/edge reaction integral `= 160.0 kN` | Mesh-converged `w_max` within `<= 2.0%` of Navier thin-plate solution; vertical equilibrium `<= 0.5%` | Thick vs thin Mindlin shear mismatch, local normal-axis reversal |
| **B5** | **Modal Benchmark (Cantilever / 2-DOF Shear Frame)** | Uniform cantilever or lumped 2-story shear frame (`m1, m2`, rigid beams, column `k1, k2`) | `MODAL` eigen case (`SetCase`, `SetNumberModes`, `SourceMass`) | `ModalPeriod`, `ModalParticipatingMassRatios`, `ModeShape` | Exact 2-DOF eigenvalues $\omega_{1,2}$, $f_i = \omega_i / 2\pi$, cumulative mass sum `= 1.000` | Frequency `<= 0.5%`; cumulative `SumUx` `>= 0.999` (for all DOF modes) | Missing mass (`MassSource` wrong), inconsistent `f = 1/T` |
| **B6** | **SDOF Dynamic Time-History Benchmark** | SDOF oscillator (`m`, `k`, `zeta = 0.02`, `f_n = 2.0 Hz`) | Harmonic sine or half-sine pulse `F(t)` / base accelerogram (`FuncTH`, `DirHistLinear`, Newmark-Beta `dt = 0.002 s`) | `Func.FuncTH.SetUser`, `DirHistLinear`, `JointDispl`, `JointAccAbs` | Exact Duhamel / analytical damped harmonic steady-state + transient envelope & `a_abs = a_rel + a_ground` | Peak displacement & peak absolute acceleration within `<= 1.5%` of closed-form Newmark/Duhamel reference | Relative vs absolute acceleration confusion (`JointAcc` vs `JointAccAbs`) or wrong `g` scale factor (`9.80665`) |

### 15.2 RFEM 6 vs SAP2000 Cross-Solver Comparison Protocol
Cross-solver comparisons **never expect bitwise floating-point equality**. Every RFEM-SAP200 comparison must enforce:
1. Identical SI coordinates, member end releases/semi-rigid springs, and shear-deformation settings (`Timoshenko` vs `Euler-Bernoulli`, `As2/As3`).
2. Equivalent 2D plate formulation (`Mindlin-Reissner` thick shell vs `Kirchhoff` thin shell) and comparable mesh density (for DASK balsa panels).
3. Unified `local_1/2/3` axis rotation alignment (especially orthotropic fiber axis `fiber_axis_convention` on `balsa`).
4. Equivalent `MassMatrixType` (lumped vs consistent) and identical damping model (`zeta = 0.02` constant modal vs Rayleigh).
5. Acceptance thresholds: global base shear equilibrium `<= 0.1%`, fundamental frequencies `T1..T3 <= 2.0%`, peak roof displacement/absolute acceleration `<= 3.0%–5.0%` (recording discrepancies explicitly rather than hiding them).

---

## 16. Immutable Analysis Provenance

SAP2000 will populate the **exact existing vendor-neutral schema `cemp.analysis.provenance.v2`** (`crates/cemp-project/src/manifest.rs:79-125` & `crates/cemp-structural/src/verification.rs:339-583`) without modifying core schema fields for SAP200.

```mermaid
flowchart TD
    SDB["1. Original .sdb File (SHA-256 + Size)"] --> NORM["2. Normalized ExtendedStructuralModel (canonical_sha256)"]
    NORM --> CFG["3. Bound Analysis Plan + HMAC Approval Token (plan_hash)"]
    CFG --> SOLVE["4. SAP2000 v26.2.0.3006 Execution (OAPI 2.006, CaseStatus=4)"]
    SOLVE --> RAW["5. Raw Worker Output Artifacts (SHA-256 via ArtifactTransport)"]
    RAW --> BUNDLE["6. SI Result Bundles: Static + Dynamic (canonical_sha256)"]
    BUNDLE --> PROV["7. AnalysisProvenanceRecord v2 (record_sha256) + manifest.json"]
    PROV --> VER["8. cemp_structural_verify (CHK-01..16 + HumanReview)"]
    VER --> DASK["9. DaskCrossArtifactProvenanceBundle"]
```

### Mapping SAP2000 Fields into `AnalysisProvenanceRecord` (`v2`)

| `AnalysisProvenanceRecord` Field | SAP2000 Population Rule | Missing / Failure Handling |
|---|---|---|
| `schema_version` | `"cemp.analysis.provenance.v2"` | Hard constant |
| `solver_name` | `"CSI SAP2000"` | Hard constant |
| `solver_version` | `GetVersion()` + `GetProgramInfo()` (e.g. `"26.2.0.3006"`) | `"UNKNOWN"` -> **Blocks Level 7** (`CHK-16`) |
| `api_version` | `"OAPI 2.006 / SAP2000v1 2.6.0.0"` | `"UNKNOWN"` -> **Blocks Level 7** |
| `model_name` / `model_guid` | Workspace relative `.sdb` path / deterministic UUID or `.sdb` SHA-256 identifier | `"UNKNOWN"` -> **Blocks Level 7** |
| `model_revision` / `model_sha256` | Project revision + SHA-256 of normalized `ExtendedStructuralModel` (and `.sdb` hash in extensions) | Stale revision/hash -> **Fails `CHK-16`** |
| `analysis_id`, `executed_at`, `solver_status` | UUIDv4 run ID, UTC RFC-3339 timestamp, `"CaseStatus:4_Finished"` | Incomplete cases -> **Fails `CHK-10`/`CHK-16`** |
| `load_case_ids` / `load_combination_ids` / `loading_factors` | Mapped `u32` IDs via `Sap2000NameMap` + extracted `RespCombo.GetCaseList_1` factors | Missing factor -> **Fails `CHK-07`/`CHK-16`** |
| `result_units` | `{"length":"m","angle":"rad","force":"N","moment":"N*m","acceleration":"m/s^2","time":"s"}` | Non-SI -> **Fails `CHK-09`** |
| `result_bundle_sha256` | Canonical SHA-256 of static `StructuralResultBundle` / dynamic bundle | Tampered -> **Fails `CHK-16`** |
| `solver_extensions["sap2000"]` | `{ "source_sdb_sha256", "database_eunits_code", "locked_present_eunits_code", "program_level", "worker_version", "session_ownership", "case_statuses": {...}, "raw_result_artifacts": [...], "is_mock_data": false }` | `is_mock_data: true` -> **Hard-blocks `CHK-10`/`CHK-16`** |

---

## 17. SAP2000 MCP Tool and Capability Design

Consistent with CEMP's `H7` consolidated profile architecture (`apps/cemp-mcp/src/catalog.rs`, `McpProfile::Sap2000`), SAP2000 will expose **10 focused top-level MCP tools** (preserving the 4 existing H6.4 tool names for backward compatibility and reaching parity with RFEM 6's workflow safety), plus the shared vendor-neutral `cemp_structural_verify`.

| MCP Tool Name | Sub-Operations (`catalog.rs` ops) | IPC Capability ID | Risk Class | Permission Scope | Idempotency & Retry | Approval / Preview | Max Verification Level |
|---|---|---|---|---|---|---|---|
| `cemp_sap2000_health` *(existing)* | `live_com_probe`, `session_status`, `compatibility_check`, `mock_contract` | `cemp.sap2000.health.v1` | `ReadOnly` | `ReadOnly` | `IdempotentReadOnly` / `SafeReadOnlyRetry` | None | `ContractVerified` (or `WorkflowVerified` for live attach probe) |
| `cemp_sap2000_model_inspect` *(existing, extended)* | `metadata_and_units`, `geometry_and_topology`, `materials_and_sections`, `loads_and_masses`, `export_extended_model` | `cemp.sap2000.model.inspect.v1` | `ReadOnly` | `ReadOnly` | `IdempotentReadOnly` / `SafeReadOnlyRetry` | None | `WorkflowVerified` (live) |
| `cemp_sap2000_model_preview` *(new)* | `validate_extended_model`, `diff_target_sdb`, `issue_hmac_token` | `cemp.sap2000.model.preview.v1` | `PreviewCompute` | `MutationPreview` | `IdempotentReadOnly` / `SafeReadOnlyRetry` | Issues HMAC `Sap2000ModelApprovalToken` | `WorkflowVerified` |
| `cemp_sap2000_model_apply` *(new)* | `create_scratch_sdb`, `populate_extended_model`, `readback_verify` | `cemp.sap2000.model.apply.v1` | `MutatingApply` | `MutationApply` | `NonIdempotentMutation` / `NeverRetryAutomatically` | Requires `approved: true` + single-use nonce + backup | `WorkflowVerified` |
| `cemp_sap2000_analysis_preview` *(existing, hardened)* | `validate_cases`, `check_model_saved_and_locked`, `issue_analysis_token` | `cemp.sap2000.analysis.preview.v1` | `PreviewCompute` | `MutationPreview` | `IdempotentReadOnly` / `SafeReadOnlyRetry` | Issues HMAC `Sap2000AnalysisApprovalToken` | `WorkflowVerified` |
| `cemp_sap2000_analysis_run` *(new; splits live run from preview)* | `set_run_flags`, `execute_solver`, `capture_case_statuses` | `cemp.sap2000.analysis.run.v1` | `MutatingApply` | `MutationApply` | `NonIdempotentAnalysis` / `ReconciliationRequiredBeforeRetry` | Requires `approved: true` + HMAC token + nonce + scratch/authorized `.sdb` | `WorkflowVerified` |
| `cemp_sap2000_analysis_reconcile` *(new)* | `query_case_status`, `verify_sdb_lock_and_hash`, `clear_uncertain_ledger` | `cemp.sap2000.analysis.reconcile.v1` | `ReadOnly` | `ReadOnly` | `IdempotentReadOnly` / `SafeReadOnlyRetry` | None (read-only audit) | `WorkflowVerified` |
| `cemp_sap2000_results_preview` *(new)* | `check_case_results_available`, `inventory_outputs`, `issue_results_token` | `cemp.sap2000.results.preview.v1` | `ReadOnly` | `ReadOnly` | `IdempotentReadOnly` / `SafeReadOnlyRetry` | Optional / aligns with RFEM | `WorkflowVerified` |
| `cemp_sap2000_results_extract` *(existing, extended)* | `static_bundle_si`, `modal_results_si`, `time_history_bundle_si`, `database_tables_crosscheck` | `cemp.sap2000.results.extract.v1` | `ReadOnly` | `ReadOnly` | `IdempotentReadOnly` / `SafeReadOnlyRetry` (with `SingleFlight`) | Outputs via `ArtifactTransport` when >512 KiB | `WorkflowVerified` |
| `cemp_sap2000_analysis_provenance` *(new or shared `cemp_structural_provenance`)* | `create`, `verify`, `attach_to_manifest`, `detect_stale` | Host-side (Rust `cemp-project`) | `ReadOnly` / `MutatingApply` (`attach`) | `ReadOnly` / `MutationApply` | Deterministic SHA-256 seal | `attach_to_manifest` updates `manifest.json` atomically | `WorkflowVerified` |
| `cemp_structural_verify` *(shared)* | `verify_static`, `verify_extended`, `verify_dynamic`, `check_freshness` | Host-side (Rust `cemp-structural`) | `ReadOnly` | `ReadOnly` | `IdempotentReadOnly` | Enforces `HumanEngineeringReview` for Level 7 | `EngineeringChecked` |

*Backward-Compatibility Note:* Existing `cemp_sap2000_analysis_preview` keeps its tool name for dry-run previews; `dry_run: false` execution is **removed/rejected** from `cemp_sap2000_analysis_preview` and routed exclusively to `cemp_sap2000_analysis_run` behind explicit HMAC token + `approved: true`.

---

## 18. Worker and COM Session Architecture

### 18.1 Integration Technology Evaluation Matrix

| Option | Compatibility w/ `v26.2.0.3006` | STA & ByRef Safety | Maintainability & Packaging | Verdict |
|---|---|---|---|---|
| **1. `.NET 10` Worker + Late-Bound COM (`dynamic`)** | Works via IDispatch | Poor — ByRef `ref T[]` array resizing & enum boxing break intermittently on late-bound `dynamic` | No CSI DLL needed at compile time, but fragile runtime errors | **Rejected** as primary |
| **2. `.NET 10` Worker + Strongly-Typed `SAP2000v1.dll` (`AssemblyLoadContext`)** | **Native fit:** `SAP2000v1.dll 2.6.0.0` targets `.NETStandard 2.0`, tested loadable on `.NET 10.0.403` | **Optimal:** exact compile-time method signatures, `ref` array marshaling, exact enum values (`eUnits`, `eLoadCaseType`, `eItemTypeElm`) | Clean CI build via `SAP2000v1` contract/shim assembly or `<Reference HintPath>` conditional; zero proprietary binaries committed to Git | **RECOMMENDED** |
| **3. `.NET 10` Worker + `CSiAPIv1.dll`** | Supported (`2.6.0.0`) | Identical to Option 2, plus future ETABS reuse | Slightly larger surface (`1.18 MB`), useful in `SAP-8` if ETABS is added | **Optional evolution** in `SAP-8` |
| **4. CSI In-Process `.NET` Plugin (`cPluginContract`)** | Runs inside `SAP2000.exe` UI thread | Runs on SAP2000 main UI thread | **Fails CEMP isolation:** cannot survive SAP2000 crash, no stdio MCP supervision, requires manual `Tools -> Add/Show Plug Ins` | **Rejected** |
| **5. Python `comtypes` Worker (`Skills_SAP` model)** | Works on Windows | Requires manual `CoInitialize`, `gen` cache generation, fragile tuple unpacking | Duplicates `.NET` worker already built in H6.4 (`workers/sap2000-dotnet`) | **Rejected** |
| **6. Hybrid (External `.NET 10` Worker + Optional Python Scientific Post-Processing)** | Optimal | Combines `.NET 10` STA COM safety with CEMP's M8 Python scientific workers (`cemp.scientific.*`) | Zero overlap; clean boundary via `ExtendedStructuralModel` / `StructuralDynamicResultBundle` | **RECOMMENDED Ecosystem** |

```mermaid
flowchart LR
    HOST["CEMP Rust MCP Host<br/>(apps/cemp-mcp + WorkerRuntime)"] <-->|"stdio JSON Lines<br/>(cemp.worker.ipc v1.1)"| IPC["Async IPC Reader/Writer Thread<br/>(Cemp.Sap2000.Worker)"]
    HOST <-.->|"SHA-256 Files >512 KiB<br/>(cemp.artifact_transport.v1)"| ART["ArtifactTransport.cs"]
    IPC -->|"Bounded SingleFlight Queue<br/>+ CancellationToken"| STA["Dedicated Persistent STA Thread<br/>(Single-Thread Message Pump)"]
    STA -->|"Dynamic ALC Load<br/>(SAP2000v1.dll 2.6.0.0)"| COM["SAP2000v1.Helper / cOAPI / cSapModel"]
    COM <-->|"Out-of-Proc COM (LocalServer32)"| SAP["D:\\SAP2000.exe (v26.2.0.3006 x64)"]
```

### 18.2 Mandatory COM Execution & Lifecycle Rules
1. **Dedicated Persistent STA Thread (`StaDispatcher`):** Create exactly **one** long-lived `Thread` configured with `ApartmentState.STA` and a blocking single-consumer queue (`BlockingCollection<StaWorkItem>`). **All** COM instantiation (`SAP2000v1.Helper`), `cOAPI`/`cSapModel` calls, and `Marshal.FinalReleaseComObject` cleanup execute **exclusively on that thread** — never passing RCWs across threads.
2. **Async IPC Decoupling:** The stdin/stdout JSON Lines loop runs separately from the `StaDispatcher` so `health_query`, `operation_status_query`, and `cancellation_request` can be read **while SAP2000 is busy**, returning truthful `state: "running"` / `external_side_effects_possible: true` when `Analyze.RunAnalysis()` is mid-flight inside COM.
3. **Strict Session Ownership (`SessionOwnership` Enum):**
   - `None`: No COM handle held.
   - `AttachedUserOwned { Pid, AttachedModelPath }`: Attached via `GetObject` / `GetObjectProcess`. **CEMP MUST NEVER call `ApplicationExit()`, close, overwrite, or mutate the user's open model.** Only explicit read-only operations are permitted on `AttachedUserOwned`, unless the user explicitly invokes a preview/apply targeting a different saved scratch `.sdb`.
   - `CempLaunchedOwned { Pid, ScratchSdbPath }`: Launched via `CreateObject("D:\\SAP2000.exe")` with `Hide()` / isolated scratch copy. CEMP owns its lifecycle and cleanly calls `ApplicationExit(false)` + RCW release on shutdown or failure cleanup.
4. **Truthful Cancellation & Uncertain-Operation Ledger:** Because `cAnalyze.RunAnalysis()` is a synchronous blocking COM call with no official OAPI abort function, a host timeout or `cancellation_request` cannot interrupt the solver mid-step. The worker must mark the operation `Uncertain` (`ReconciliationRequired`), keep `SingleFlight` locked, and require `cemp_sap2000_analysis_reconcile` (`GetCaseStatus` + `.sdb` hash check) before allowing another run or retry.

---

## 19. Security and Reliability Risk Register

| Risk / Failure Mode | Consequence | Detection Mechanism | Prevention | Recovery | Blocks `WorkflowVerified`? | Blocks `EngineeringChecked`? |
|---|---|---|---|---|---|---|
| **1. Accidental mutation of active user model** | Irreversible loss/corruption of user's open `.sdb` | Check `SessionOwnership` + `GetModelFilename(true)` != scratch path | Reject mutating/solve calls on `AttachedUserOwned`; always copy to isolated scratch dir | Never call `ApplicationExit(true)` or `Save` on user path | **Yes** | **Yes** |
| **2. Incorrect attach vs launch ownership** | Closing user's GUI or orphaned headless `SAP2000.exe` | Record PID via `GetObjectProcess` / process diff on launch | Explicit `SessionOwnership` state machine; never call `ApplicationExit` unless `CempLaunchedOwned` | Detach RCWs cleanly (`FinalReleaseComObject`) | **Yes** | **No** (unless state polluted) |
| **3. COM STA apartment / cross-thread violation** | `InvalidCastException` / RPC `0x8001010E` / deadlock | Assert `Thread.CurrentThread == _staThread` before every COM call | Single `StaDispatcher` owns all RCWs from creation to `FinalReleaseComObject` | Recycle worker process cleanly | **Yes** | **Yes** |
| **4. Stale / disconnected COM references (`RPC_E_SERVERFAULT` / `0x800706BA`)** | Crashes or hangs after user closes SAP2000 GUI | Catch `COMException` (`0x800706BA`, `0x80010108`), verify PID alive | Pre-call PID check + safe RCW release & session reset to `None` | Report `ERR_SAP2000_PROCESS_DISCONNECTED`; require reconcile if op was mutating | **Yes** | **Yes** |
| **5. SAP2000 process crash mid-analysis** | Orphaned lock, partial `.sdb` / `.$2k` temp files | Exit code / RPC disconnect + missing `CaseStatus=4` | Run on isolated scratch copy; preserve `.sdb` backup before solve | Kill leaked child PID (if `CempLaunchedOwned`), inspect via `reconcile` | **Yes** | **Yes** |
| **6. Worker process crash** | Host loses in-flight operation status | `WorkerRuntime` stdout EOF / exit status | Host `AnalysisOperationLedger` marks operation `Uncertain` | Host enters `ReconciliationRequired`; re-spawn clean worker | **Yes** | **Yes** |
| **7. Timeout during long analysis** | Host cancels before SAP2000 finishes; background solve still mutates scratch `.sdb` | `timeout_ms` deadline exceeded while `StaDispatcher` busy | Increase analysis timeout budget (configurable e.g. `300s–1800s` vs current `15s`); truthful `Uncertain` state | Invoke `cemp_sap2000_analysis_reconcile` (`GetCaseStatus`) | **Yes** | **Yes** |
| **8. Timeout during large result extraction** | Truncated arrays or incomplete result bundle | Deadline hit or incomplete `output_artifacts` | Pre-filter via `Results.Setup` + `cemp_sap2000_results_preview`; batch by case | Re-extract read-only cleanly (idempotent) | **Yes** | **Yes** |
| **9. Duplicate analysis run after uncertain failure** | Double mutation, conflicting results, wasted solver time | `AnalysisOperationLedger` + `IdempotencyClassification::NonIdempotentAnalysis` | `ReconciliationRequiredBeforeRetry` blocks retry in `WorkerRuntime` | Must run `cemp_sap2000_analysis_reconcile` first | **Yes** | **Yes** |
| **10. Partial model mutation (`SAP-7`)** | Corrupted geometry/assignments if call #N fails | Pre-apply backup `.sdb` + readback diff mismatch | Operate only on fresh scratch copy; atomic rename on final write; mandatory readback check | Restore pre-apply `.sdb` backup; fail closed | **Yes** | **Yes** |
| **11. Incomplete API output arrays** | Silent row truncation in `U1..U3` / `P..M3` | Assert `NumberResults >= 0` and all returned arrays have `Length == NumberResults` | Explicit helper `ValidateOapiArrayLengths(num, params...)` on every call | Abort extraction (`ERR_SAP2000_INCOMPLETE_OUTPUT`) | **Yes** | **Yes** |
| **12. Nonzero API return codes** | Silent use of unpopulated default zeros (`0.0`) | Strict wrapper check `if (ret != 0) throw ...` on every single OAPI call | Zero unchecked OAPI calls allowed (static code rule + wrapper pattern) | Fail operation immediately with exact method & `ret` code | **Yes** | **Yes** |
| **13. Incorrect ByRef / axis mapping** | Wrong member forces (`V2` vs `V3`, `I22` vs `I33`) | Verified against `D:\CSI_OAPI_Documentation.chm` + analytical benchmarks (`B1`–`B6`) | Strongly-typed `SAP2000v1.dll` calls (no positional `Skills_SAP` tuples) + unit tests | Fix mapping & re-run benchmark suite | **Yes** | **Yes** |
| **14. Wrong units / `eUnits` preset mismatch** | `1000×` (kN vs N) or `25.4×` (in vs m) silent error | Compare `GetDatabaseUnits()` & `GetPresentUnits()` against requested `Sap2000UnitPreset` | Support all `16` `eUnits` codes; lock `SetPresentUnits` + store `RawResultUnitMetadata` | Reject extraction if `GetPresentUnits()` disagrees (`CHK-09`) | **Yes** | **Yes** |
| **15. Incorrect sign convention (support reactions / moments)** | Equilibrium check $\sum R + \sum F = 0$ fails by $2\times$ | `CHK-10` equilibrium check (`SupportReactionConvention::ReactionOnStructure`) | Explicit documented sign convention per solver + benchmark `B1`/`B2` verification | Fail `CHK-10`; block Level 7 | **No** (if real solve ran) | **Yes** |
| **16. Global vs local coordinate confusion** | Rotated joint displacements/reactions or orthotropic balsa axes misread | Check `PointObj.GetLocalAxes` & `AreaObj.GetLocalAxes` | Transform or explicitly reject non-zero joint local axis rotations | Reject or apply explicit rotation matrix with provenance | **Yes** | **Yes** |
| **17. Missing load cases or wrong `Results.Setup` selection** | Results empty or contaminated by unselected cases | Cross-check `GetCaseStatus` & requested case list vs returned `LoadCase[]` set | Always call `DeselectAllCasesAndCombosForOutput()` before selection | Re-select and re-extract; fail if requested case missing | **Yes** | **Yes** |
| **18. Results not generated for selected case** | `ret != 0` or `NumberResults == 0` or `GetCaseStatus != 4` | Check `GetCaseStatus` (`4 = Finished`) before extraction | Fail closed if any required case is `1=Not run`, `2=Could not start`, or `3=Not finished` | Run or reconcile missing cases | **Yes** | **Yes** |
| **19. Stale results after model modification** | Extracted results belong to previous model geometry | Compare `.sdb` SHA-256 + `GetModelIsLocked()` + `AnalysisProvenanceRecord.model_sha256` | Require `GetModelIsLocked() == true` after solve and verify `.sdb` hash match | Invalidate stale results (`DetectStale`); re-solve | **No** (old run was valid) | **Yes** |
| **20. Inconsistent model revision vs result revision** | Verification passes on mismatched artifacts | `CHK-16` & `VerificationFreshnessReport` compare `project_revision` + `manifest_sha256` | Bind `project_id` + `revision` + `model_sha256` into provenance & manifest | Re-run pipeline from current revision | **No** | **Yes** |
| **21. Incomplete dynamic time-history series** | Peak roof displacement/acceleration misses true peak | Verify `StepNum` monotonicity, count `== floor(duration/dt)+1`, `SetOptionDirectHist(2)` | Explicitly set step-by-step mode and check expected sample count | Fail extraction (`ERR_SAP2000_INCOMPLETE_TIMESERIES`) | **Yes** | **Yes** |
| **22. Oversized IPC results** | Exceeds `DEFAULT_MAX_IPC_FRAME_BYTES` (`1 MiB`) | Check serialized byte count > `offloadThreshold` (`512 KiB`) | Reuse `ArtifactTransport.cs` (`cemp.artifact_transport.v1`) with explicit `OutputArtifactSlotDto` | Require host-provided output slot for all extractions | **Yes** | **Yes** |
| **23. Corrupt or tampered artifact references** | Silent data corruption or path traversal | `ArtifactTransport.cs` enforces relative path containment, zero reparse points, exact length + SHA-256 | Never trust unhashed file paths; verify SHA-256 on both host & worker | Reject tampered artifact (`ERR_ARTIFACT_TRANSPORT_INVALID`) | **Yes** | **Yes** |
| **24. SAP2000 version / OAPI incompatibility** | Missing method (`MissingMethodException`) or shifted enum | Check `GetOAPIVersionNumber() >= 2.006` + `GetVersion()` against `Sap2000CompatibilityPolicy` | Explicit startup handshake gate (`SAP2000 26.2.*` verified; fail closed on unsupported) | Upgrade policy or fail closed | **Yes** | **Yes** |
| **25. Unsupported API / model features (cables, nonlinear links, coupled springs)** | Silent flattening misrepresents structural stiffness | Inspect counts of `LinkObj`, `CableObj`, `TendonObj`, `SolidObj`, nonlinear hinges/materials | Emit explicit `UnsupportedEntityNotice(blocking_for_level7: true)` | Gate Level 7 (`CHK-12`); implement explicit mapper | **No** (if noted) | **Yes** |
| **26. License / entitlement limitations** | Nonlinear or dynamic case returns `Could not start (2)` | Read `cSapModel.GetProgramInfo` (`ProgramLevel`) at startup + check `GetCaseStatus` | Gate nonlinear/advanced features by verified `ProgramLevel` | Fail closed with actionable license diagnostic; no fallback fabrication | **Yes** | **Yes** |

---

## 20. Compatibility and Testing Strategy

### 20.1 Target Environment Compatibility Policy
Define `Sap2000CompatibilityPolicy` inside `Cemp.Sap2000.Core` (mirroring RFEM's `workers/rfem-python/compatibility.py`):
- **Verified Product Version:** `SAP2000 26.2.0.3006` (supported prefix `26.2.*`, warning/unverified outside `26.*`)
- **Verified OAPI Version:** `2.006` (`SAP2000v1.dll 2.6.0.0`, `.NETStandard 2.0`)
- **Host Architecture & OS:** Windows `x86_64` (`AMD64`), `.NET 10.0` worker runtime + `.NET 8.0` SAP2000 COM host (`SAP2000v1.comhost.dll`)
- **Remote API:** Explicitly marked **`DISABLED_IN_V26`** (local COM only)

### 20.2 Fourteen-Tier Testing Pyramid (Strict Truthfulness Boundaries)

| Tier | Test Category | Can Run in CI w/o SAP2000? | Must Never Masquerade As |
|---:|---|---|---|
| **1** | Pure Rust unit tests (`cemp-structural`, `cemp-dask`, `cemp-project`) | Yes | Live COM or solver verification |
| **2** | `.NET` worker unit tests (`Sap2000CompatibilityPolicy`, `UnitPresetMapper`, `ArrayValidator`, `StaDispatcher`) | Yes | Live SAP2000 execution |
| **3** | IPC contract tests (`cemp.worker.ipc` v1.1, strict JSON disallowing unmapped fields, `ArtifactTransport` tamper tests) | Yes | Live host integration |
| **4** | Mock SAP2000 tests (`--allow-mock-host`, `is_mock_data: true`) | Yes | Live model, solver, or `EngineeringChecked` |
| **5** | COM registration & assembly discovery tests (Windows host probe: `HKCR` ProgID, `D:\SAP2000.exe`, `GetOAPIVersionNumber()`) | Local Windows only | Live application attach or solve |
| **6** | Live connection & ownership tests (`GetObjectProcess` attach vs `CempLaunchedOwned` launch & safe exit) | Local Windows w/ SAP2000 | Model inspection or solver pass |
| **7** | Live read-only inspection tests (on copied `D:\Verification\Analysis Examples\Example 1-001.sdb`) | Local Windows w/ SAP2000 | Analysis execution |
| **8** | Isolated scratch-model mutation & readback tests (`SAP-7`) | Local Windows w/ SAP2000 | User-model safety skip |
| **9** | Real solver execution tests (`Analyze.RunAnalysis` + `GetCaseStatus == 4` + reconciliation) | Local Windows w/ SAP2000 | Engineering correctness |
| **10** | Results extraction & SI normalization tests (all `16` `eUnits` presets, `Results.Setup` reset, >512 KiB artifact offload) | Local Windows w/ SAP2000 | Analytical accuracy |
| **11** | Analytical benchmark tests (`B1`–`B6`: beam, cantilever, portal, plate, modal, SDOF TH) | Local Windows w/ SAP2000 | Independent human review |
| **12** | RFEM 6 vs SAP2000 cross-solver comparison (`PORTAL-M63`, modal/TH when RFEM quota active) | Local Windows w/ both | Bitwise equality |
| **13** | DASK E2E tests (isolated clone of `Orgu_Avlu_R05` -> SAP2000 -> `cemp_structural_verify` -> provenance bundle) | Local Windows w/ SAP2000 | Competition signoff w/o measured lab inputs |
| **14** | Failure-injection & recovery tests (mid-solve worker kill, timeout -> `Uncertain` -> `reconcile`, stale hash detection, user GUI close) | Local/Mixed | Normal happy-path smoke |

---

## 21. Detailed SAP-0 through SAP-8 Implementation Roadmap

All milestones start in status **`PLANNED`** and follow `AGENTS.md` §6–§7 (`main`-only development, full quality gates, and mandatory acceptance records).

### Milestone SAP-0 — Existing Integration Hardening & Environment Alignment
| Field | Specification |
|---|---|
| **Objective** | Close audit gaps discovered in `SAP-0` research without altering live COM logic yet: fix `detect_sap2000_windows` false negative, complete `16`-value `eUnits`, align contracts & author `ADR-007`. |
| **Scope** | **In:** Registry + multi-drive `SAP2000.exe` discovery in `tools.rs`, full `1..16` `Sap2000UnitPreset`, `ADR-007-sap2000-integration-strategy.md`, fix `sap2000_contract_test.rs` silent skip when SAP2000 is installed. **Out:** Live COM attach/launch or solver execution. |
| **Dependencies** | Current baseline (`0b3992f`), this roadmap document. |
| **Repository impact** | `apps/cemp-mcp/src/tools.rs`, `crates/cemp-structural/src/sap2000_extensions.rs`, `workers/sap2000-dotnet/src/Cemp.Sap2000.Core/Sap2000Session.cs`, `apps/cemp-mcp/tests/sap2000_contract_test.rs`, `docs/adr/ADR-007-sap2000-integration-strategy.md`. |
| **API functions** | None invoked live (local path & registry inspection only, plus `Helper.GetOAPIVersionNumber()` design in ADR). |
| **MCP capabilities** | Updates `cemp_system_info` diagnostics and `cemp_sap2000_health` metadata schema. |
| **Engineering logic** | Complete `16` `eUnits` SI scale factors (`lb_in_F=1`..`Ton_cm_C=16`) validated symmetrically in Rust & C#. |
| **Security** | Read-only registry query (`HKCR`/`HKLM`); zero registry writes; zero unscoped `PATH` lookups. |
| **Tests** | Rust unit tests (`16` `eUnits` roundtrips, mocked env detector tests for `D:\SAP2000.exe`), `.NET` unit tests, explicit `sap2000_contract_test.rs` assertions for both `sap2000_installed == true` and `false`. |
| **Live acceptance** | `cemp_system_info` accurately reports `D:\SAP2000.exe (26.2.0.3006)` without launching SAP2000; all workspace debug/release/clippy/.NET gates pass. |
| **DASK relevance** | Eliminates false negative tool discovery in DASK `cemp-mcp` sessions. |
| **Risks** | Breaking existing `sap2000_contract_test.rs` CI assumptions on Linux/uninstalled hosts (mitigate with explicit mode assertions). |
| **Exit criteria** | Zero false negatives in `cemp_system_info`; 16/16 `eUnits` mapped; `ADR-007` accepted. |
| **Status** | `IMPLEMENTED_AND_VERIFIED` — see [ADR-007](../adr/ADR-007-sap2000-integration-strategy.md) & [SAP-0 Acceptance Record](../milestones/SAP-0-acceptance-record.md) |

### Milestone SAP-1 — Live OAPI Connectivity, Persistent STA Session & Ownership Proof
| Field | Specification |
|---|---|
| **Objective** | Prove safe, deterministic live COM connectivity with `D:\SAP2000.exe` (`26.2.0.3006`) over a dedicated persistent STA dispatcher using dynamically loaded `SAP2000v1.dll` (`2.6.0.0`). |
| **Scope** | **In:** `StaDispatcher` single-thread pump, async IPC reader/writer decoupling, `Sap2000CompatibilityPolicy`, `SessionOwnership` (`AttachedUserOwned` vs `CempLaunchedOwned`), `GetOAPIVersionNumber()`, `GetProgramInfo`, `GetVersion`, `GetModelFilename`, harmless read-only inspection of a copied `D:\Verification\Analysis Examples\Example 1-001.sdb`. **Out:** Model mutation, solver execution, result extraction. |
| **Dependencies** | `SAP-0`, installed `SAP2000 26.2.0.3006` + `SAP2000v1.dll 2.6.0.0`. |
| **Repository impact** | `workers/sap2000-dotnet/src/Cemp.Sap2000.Core/{StaDispatcher.cs, Sap2000AssemblyLoader.cs, Sap2000CompatibilityPolicy.cs, Sap2000Session.cs, Sap2000WorkerEngine.cs}`, `Sap2000Contracts.cs`, `apps/cemp-mcp/src/workflows/sap2000.rs`. |
| **API functions** | `Helper.GetOAPIVersionNumber`, `GetObject`, `GetObjectProcess`, `CreateObject`, `cOAPI.ApplicationStart`, `ApplicationExit` (only `CempLaunchedOwned`), `cSapModel.GetVersion`, `GetProgramInfo`, `GetModelFilename`, `GetDatabaseUnits`, `GetPresentUnits`. |
| **MCP capabilities** | `cemp_sap2000_health` (extended with live `oapi_version`, `sap2000_version`, `program_level`, `session_ownership`, `compatibility_status`). |
| **Engineering logic** | Validate `OAPI == 2.006` & `ProgramLevel` license tier explicitly; no implicit defaults. |
| **Security** | Strict `SessionOwnership` guard; zero `ApplicationExit()` on attached user sessions; read-only verification on scratch copy only; truthful `operation_status_query` & `cancellation_ack`. |
| **Tests** | `.NET` unit tests (`StaDispatcher` thread affinity, ownership state transitions), IPC concurrency/cancellation tests, live Windows attach/launch/exit cycle test (`sap2000_live_smoke`). |
| **Live acceptance** | Live acceptance record capturing `GetOAPIVersionNumber() == 2.006`, `GetProgramInfo` `ProgramLevel`, zero leaked `SAP2000.exe` processes after `CempLaunchedOwned` shutdown, and zero disturbance to attached instances. |
| **DASK relevance** | Establishes verified `ProgramLevel` (confirming nonlinear/time-history entitlements) and safe session foundation. |
| **Risks** | COM load/ALC mismatch between `.NET 10` worker and `.NETStandard 2.0` `SAP2000v1.dll`; splash/dialog hang on startup (`ApplicationStart` timeout handling). |
| **Exit criteria** | Live `cemp_sap2000_health` passes Levels 1–5; `ProgramLevel` documented; zero leaked processes/RCWs. |
| **Status** | `IMPLEMENTED_AND_VERIFIED` — see [SAP-1 Acceptance Record](../milestones/SAP-1-acceptance-record.md) |

### Milestone SAP-2 — Read-Only Model Inspection & `ExtendedStructuralModel` Mapping
| Field | Specification |
|---|---|
| **Objective** | Extract complete structural geometry, materials (isotropic & orthotropic), sections, boundary conditions, releases, mass sources, load patterns, load cases, and load combinations into typed CEMP `ExtendedStructuralModel` + `Sap2000ModelMetadata` + `Sap2000NameMap`. |
| **Scope** | **In:** Full read-only OAPI + `DatabaseTables` cross-check inspection, string-name <-> `u32` mapping, unit normalization to SI, explicit `UnsupportedEntityNotice` reporting for unmapped elements. **Out:** Solver run, model mutation. |
| **Dependencies** | `SAP-1`. |
| **Repository impact** | `workers/sap2000-dotnet/src/Cemp.Sap2000.Core/Sap2000ModelInspector.cs`, `Sap2000Contracts.cs`, `crates/cemp-structural/src/sap2000_extensions.rs`, `apps/cemp-mcp/src/workflows/sap2000.rs`, `catalog.rs`. |
| **API functions** | `PointObj.{GetNameList,GetCoordCartesian,GetRestraint,GetSpring,GetLocalAxes,GetMass}`, `FrameObj.{GetNameList,GetPoints,GetSection,GetReleases,GetLocalAxes}`, `AreaObj.{GetNameList,GetPoints,GetProperty,GetLocalAxes}`, `PropMaterial.{GetNameList,GetTypeOAPI,GetMPIsotropic,GetMPOrthotropic,GetWeightAndMass}`, `PropFrame.GetSectProps`, `PropArea.GetShell_1`, `LoadPatterns.*`, `LoadCases.{GetNameList,GetTypeOAPI}`, `RespCombo.{GetNameList,GetTypeOAPI,GetCaseList_1}`, `SourceMass.GetMassSource_1`. |
| **MCP capabilities** | Upgrade `cemp_sap2000_model_inspect` (file-ref offloading for large models via `ArtifactTransport`). |
| **Engineering logic** | Lock/record `DatabaseUnits` & `PresentUnits`, map `I33`/`I22`/`As2`/`As3` to CEMP `Iy`/`Iz`/`Ay`/`Az`, preserve orthotropic local-axis angle, validate `ExtendedStructuralModel::validate()` in Rust. |
| **Security** | Strictly `ReadOnly`; opens target `.sdb` read-only or on isolated copy when not attached; validates SHA-256 of `.sdb` before & after inspection. |
| **Tests** | Offline mapper unit tests (mock OAPI fixtures), live inspection of copied CSI `Example *.sdb` verification models, round-trip validation through `ExtendedStructuralModel::validate()`. |
| **Live acceptance** | Live `cemp_sap2000_model_inspect` converts at least `Example 1-001.sdb` (frame) and a shell `.sdb` model into valid SI `ExtendedStructuralModel` JSON without silent drops. |
| **DASK relevance** | Allows CEMP to inspect any existing DASK `.sdb` model (e.g., team-authored models) and verify mass/stiffness/load-case parity. |
| **Risks** | Non-prismatic sections, `Section Designer` custom sections, coupled point springs, or auto-meshed areas without explicit mesh metadata. |
| **Exit criteria** | `ExtendedStructuralModel::validate()` passes on live inspected frame & shell `.sdb` files; all unmapped entities surfaced as `UnsupportedEntityNotice`. |
| **Status** | `IMPLEMENTED_AND_VERIFIED` — see [SAP-2 Acceptance Record](../milestones/SAP-2-acceptance-record.md) |

### Milestone SAP-3 — Analysis Lifecycle, Previews & Reconciliation
| Field | Specification |
|---|---|
| **Objective** | Implement controlled, non-idempotent SAP2000 solver execution with HMAC preview tokens, pre-run lock/save verification, `GetCaseStatus` verification, and interrupted-operation reconciliation. |
| **Scope** | **In:** `cemp_sap2000_analysis_preview` hardening, `cemp_sap2000_analysis_run`, `cemp_sap2000_analysis_reconcile`, `AnalysisOperationLedger`, `SolverLifecycleStateMachine` integration. **Out:** Result extraction (`SAP-4`). |
| **Dependencies** | `SAP-2`, shared HMAC/nonce `ApprovalLedger` pattern from RFEM (`workers/rfem.rs`). |
| **Repository impact** | `apps/cemp-mcp/src/{workers,workflows}/sap2000.rs`, `apps/cemp-mcp/src/catalog.rs`, `workers/sap2000-dotnet/src/Cemp.Sap2000.Core/{Sap2000AnalysisRunner.cs, Sap2000WorkerEngine.cs}`, `Sap2000Contracts.cs`. |
| **API functions** | `File.Save` (scratch `.sdb`), `Analyze.{SetRunCaseFlag, GetRunCaseFlag, RunAnalysis, GetCaseStatus, GetSolverOption_3}`, `GetModelIsLocked`, `SetModelIsLocked`. |
| **MCP capabilities** | `cemp_sap2000_analysis_preview`, `cemp_sap2000_analysis_run`, `cemp_sap2000_analysis_reconcile`. |
| **Engineering logic** | Verify every target case exists, verify model saved to authorized scratch `.sdb`, assert `GetCaseStatus` == `4 (Finished)` for every executed case, compute `.sdb` SHA-256 pre- and post-solve. |
| **Security** | Remove `dry_run: false` bypass from `cemp_sap2000_analysis_preview`; require `approved: true` + single-use `Sap2000AnalysisApprovalToken` + nonce consumption; enforce `ReconciliationRequiredBeforeRetry` and block retries until `reconcile` runs. |
| **Tests** | Rust HMAC token & replay tests, `.NET` timeout/uncertain-state tests, failure-injection test (kill worker / simulate timeout mid-run -> verify `reconcile` blocks duplicate execution and inspects `GetCaseStatus`), live scratch `.sdb` solve test. |
| **Live acceptance** | Live scratch solve completes with `GetCaseStatus == 4` and `GetModelIsLocked() == true`; simulated timeout triggers `ReconciliationRequired`, cleared only by `cemp_sap2000_analysis_reconcile`. |
| **DASK relevance** | Guarantees deterministic, non-duplicated Day-1 `KYH1` solver runs and clean recovery if Windows/COM stalls. |
| **Risks** | Large solver runs exceeding default IPC timeouts (`timeout_ms` must be configurable up to `1_800_000 ms` with periodic `OperationProgressPayload` heartbeats from IPC thread). |
| **Exit criteria** | Zero duplicate retries possible on uncertain runs; full `SolverExecutionEvidence` emitted from live solve. |
| **Status** | `IMPLEMENTED_AND_VERIFIED` — see [SAP-3 Acceptance Record](../milestones/SAP-3-acceptance-record.md) |

### Milestone SAP-4 — Result Extraction, SI Normalization & Immutable Provenance
| Field | Specification |
|---|---|
| **Objective** | Extract typed static & modal results into canonical SI `StructuralResultBundle` and `StructuralDynamicResultBundle` (with `EngineeringTable` projections), offloaded via `ArtifactTransport` and sealed into `AnalysisProvenanceRecord` v2. |
| **Scope** | **In:** `JointDispl`, `JointReact`, `BaseReact`, `FrameForce`, `AreaForceShell`, `ModalPeriod`, `ModalParticipatingMassRatios`, `ModeShape`, `DatabaseTables` cross-check, `cemp_sap2000_results_preview`, `cemp_sap2000_results_extract`, `cemp_sap2000_analysis_provenance`. **Out:** Time-history (`SAP-6`), analytical/RFEM benchmark gating (`SAP-5`). |
| **Dependencies** | `SAP-3`, shared `cemp-structural` bundles & `cemp-project` `AnalysisProvenanceRecord` v2. |
| **Repository impact** | `workers/sap2000-dotnet/src/Cemp.Sap2000.Core/{Sap2000ResultsExtractor.cs, Sap2000DatabaseTablesReader.cs}`, `apps/cemp-mcp/src/workflows/{sap2000.rs, verification.rs}`, `crates/cemp-structural/src/results.rs`. |
| **API functions** | `Results.Setup.{DeselectAllCasesAndCombosForOutput, SetCaseSelectedForOutput, SetComboSelectedForOutput, SetOptionMultiValuedCombo, SetOptionModeShape}`, `Results.{JointDispl, JointReact, BaseReact, FrameForce, AreaForceShell, ModalPeriod, ModalParticipatingMassRatios, ModalParticipationFactors, ModeShape}`, `DatabaseTables.GetTableForDisplayArray`. |
| **MCP capabilities** | `cemp_sap2000_results_preview`, `cemp_sap2000_results_extract`, `cemp_sap2000_analysis_provenance`. |
| **Engineering logic** | Strict `Results.Setup` reset per extraction, all `16` `eUnits` SI conversions, `RawResultUnitMetadata` capture, array length assertions, NaN/Inf rejection, `SupportReactionConvention::ReactionOnStructure` tag, manifest SHA-256 registration. |
| **Security** | Refuse extraction if `GetModelIsLocked() == false` or if `.sdb` SHA-256 drifted since solve (`stale_result` rejection); artifact transport integrity checks for >512 KiB payloads. |
| **Tests** | Unit tests for unit scaling, array mismatch fail-closed, stale `.sdb` rejection, >512 KiB artifact offload, live extraction on solved verification `.sdb`, API vs `DatabaseTables` numeric consistency test. |
| **Live acceptance** | Live solved model yields valid `StructuralResultBundle` + sealed `AnalysisProvenanceRecord` (`v2`) registered in `manifest.json` passing `cemp_manifest_verify`. |
| **DASK relevance** | Produces auditable SI `EngineeringTable`s and provenance bundles ready for DASK verification and post-processing. |
| **Risks** | Joint local-axis rotations causing `JointDispl`/`JointReact` axis misalignment if not verified via `PointObj.GetLocalAxes`. |
| **Exit criteria** | Zero `NaN`/missing rows; typed results match `DatabaseTables` within `1e-9`; `record_sha256` verifies cleanly. |
| **Status** | `IMPLEMENTED_AND_VERIFIED` — see [SAP-4 Acceptance Record](../milestones/SAP-4-acceptance-record.md) |

### Milestone SAP-5 — Engineering Verification & RFEM Cross-Solver Benchmarking
| Field | Specification |
|---|---|
| **Objective** | Validate SAP2000 results against closed-form analytical benchmarks (`B1`–`B6`) and RFEM 6 (`PORTAL-M63`), wire `cemp_structural_verify` (`CHK-01`–`CHK-16`), and enforce strict `EngineeringChecked` gating. |
| **Scope** | **In:** Benchmark suite (`B1`–`B5` static/modal + `B6` SDOF once TH helper lands or in `SAP-6`), `cemp_structural_verify` wiring with `ReactionOnStructure`, RFEM 6 vs SAP2000 cross-solver test harness (running against stored RFEM reference or live RFEM when quota permits). |
| **Dependencies** | `SAP-4`, `cemp_structural_verify`. |
| **Repository impact** | `crates/cemp-structural/tests/sap2000_benchmarks_test.rs`, `apps/cemp-mcp/tests/sap2000_live_benchmarks_test.rs`, `docs/milestones/SAP-5-acceptance-record.md`. |
| **API functions** | Static + modal extraction APIs exercised on deterministic benchmark `.sdb` models. |
| **MCP capabilities** | `cemp_structural_verify` (`CHK-01`–`CHK-16`, `HumanEngineeringReview` gate). |
| **Engineering logic** | Equilibrium ($\sum R + \sum F = 0$), beam/cantilever bending/deflection, Navier thin-plate deflection, modal frequency & mass participation sum checks, solver equivalence tolerances. |
| **Security** | Enforce `is_fake_solver == false` and real `.sdb`/result hashes in `CHK-10` & `CHK-16`; prove mock data can **never** pass Level 7. |
| **Tests** | Offline check regression tests + live Windows benchmark runner `B1`–`B5` + negative equilibrium-tamper tests (`CHK-10` fail check). |
| **Live acceptance** | All `B1`–`B5` analytical benchmarks pass within Section 15.1 tolerances; `PORTAL-M63` passes cross-solver comparison against RFEM 6; `EngineeringChecked` stays blocked until `HumanEngineeringReview.approved == true`. |
| **DASK relevance** | Proves SAP2000's balsa frame + orthotropic shell + modal solver math matches independent theory and RFEM 6 before touching competition predictions. |
| **Risks** | RFEM vs SAP2000 differences in Timoshenko shear correction (`As2/As3`) or thin vs thick shell formulation causing apparent discrepancy if not harmonized. |
| **Exit criteria** | Zero unexplained benchmark deviations; signed `SAP-5` live acceptance record. |
| **Status** | `IMPLEMENTED_AND_VERIFIED` — see [SAP-5 Acceptance Record](../milestones/SAP-5-acceptance-record.md) |

### Milestone SAP-6 — DASK Dynamic Analysis Readiness (`KYH1`/`KYH2` Time-History & KPI Pipeline)
| Field | Specification |
|---|---|
| **Objective** | Enable end-to-end DASK `ExtendedStructuralModel` (`Orgu_Avlu_R05` and real calibrated models) execution in SAP2000 for modal + linear time-history (`KYH1`, `KYH2`), extracting peak roof relative displacement and peak roof absolute acceleration with `DaskEntityIdMap` traceability. |
| **Scope** | **In:** `FuncTH` (time-history accelerogram in `g` vs `m/s²` explicit unit tag), `ModHistLinear` & `DirHistLinear` (Newmark-Beta `gamma=0.5, beta=0.25`, `zeta=0.02`), `JointDispl` + `JointAccAbs` step-by-step extraction, `DaskEntityIdMap` bidirectional correlation, benchmark `B6` (SDOF TH), isolated `Orgu_Avlu_R05` E2E test. **Out:** Nonlinear time-history (`SAP-8`). |
| **Dependencies** | `SAP-5`, `SAP-7` (or scratch-model builder subset needed to materialize `ExtendedStructuralModel` into `.sdb` — **note dependency link below**). |
| **Repository impact** | `workers/sap2000-dotnet/src/Cemp.Sap2000.Core/{Sap2000DynamicExtractor.cs, Sap2000DynamicBuilder.cs}`, `crates/cemp-dask/src/{provenance_chain.rs, extended_mapping.rs}`, `apps/cemp-mcp/src/workflows/{dask.rs, sap2000.rs}`, `apps/cemp-mcp/tests/dask_sap2000_e2e_test.rs`. |
| **API functions** | `Func.FuncTH.{SetUser, SetFromFile}`, `LoadCases.{ModHistLinear, DirHistLinear}`, `Results.Setup.{SetOptionDirectHist(2), SetOptionModalHist(2)}`, `Results.{JointDispl, JointAccAbs, BaseReact}`. |
| **MCP capabilities** | `cemp_sap2000_results_extract` (`time_history_bundle_si` + step series via `ArtifactTransport`), `cemp_dask_cross_artifact_verify`. |
| **Engineering logic** | Verify `dt`, duration, `9.80665` `g -> m/s²` scale factor, `JointAccAbs` vs `JointAcc` distinction, `>= 90%` modal mass participation, roof node mapping via `DaskEntityIdMap`, and fail-closed blocking of `EngineeringChecked` when placeholder accelerograms (`KYH*_UNMEASURED_PLACEHOLDER`) or unmeasured balsa properties exist. |
| **Security** | Isolated temporary clone of `Orgu_Avlu_R05` only; original `C:\Users\Berkay\Desktop\dask yarışma` files SHA-256 verified unchanged. |
| **Tests** | Analytical benchmark `B6` (SDOF TH), DASK mass-conservation & time-series completeness unit tests, isolated `Orgu_Avlu_R05` live SAP2000 E2E test (modal + `TH-KYH1` + `TH-KYH2` + provenance bundle). |
| **Live acceptance** | Live SAP2000 solves isolated `Orgu_Avlu_R05`, extracts `12` modes + step-by-step `JointDispl` & `JointAccAbs` roof peaks, passes `WorkflowVerified`, and honestly leaves `EngineeringChecked` **blocked** on unmeasured lab properties/placeholders. |
| **DASK relevance** | **Direct competition delivery milestone** — unlocks reliable Day-1 `KYH1` (by 17:00) and `KYH2` predictions independent of RFEM API quota. |
| **Risks** | Large time-history result arrays (`2,758` nodes × `400+` steps) exceeding COM/memory limits if extracted for *all* nodes instead of roof/target-group nodes (`eItemTypeElm.GroupElm`) -> **mitigate by supporting group-filtered extraction (`DASK_ROOF_MONITOR`, `DASK_BASE_SUPPORT`) alongside full-model mode**. |
| **Exit criteria** | `B6` passes within `<= 1.5%`; isolated `R05` live solve & extraction pass; non-mutation of DASK workspace verified by SHA-256. |
| **Status** | `IMPLEMENTED_AND_VERIFIED` — see [SAP-6 Acceptance Record](../milestones/SAP-6-acceptance-record.md) |

### Milestone SAP-7 — Controlled Model Creation & Bounded Mutation (`ExtendedStructuralModel -> .sdb`)
| Field | Specification |
|---|---|
| **Objective** | Enable deterministic creation and bounded updating of isolated `.sdb` models from CEMP `ExtendedStructuralModel` using `preview -> HMAC approval -> apply -> closed-loop readback verification`. |
| **Scope** | **In:** `cemp_sap2000_model_preview`, `cemp_sap2000_model_apply`, `Sap2000ModelBuilder` (materials, orthotropic balsa, sections, shell thicknesses, joints, frames, areas, restraints, semi-rigid releases/springs, masses, load patterns/cases/combos, damping, modal & TH settings), pre-apply backup & post-apply readback comparison against `SAP-2` inspector. |
| **Dependencies** | `SAP-2`, HMAC/nonce `ApprovalLedger` pattern. *(Note: Basic frame/shell/modal/TH creation routines from `SAP-7` can be staged early as an internal builder utility for `SAP-5`/`SAP-6` scratch benchmarks while gating full MCP `cemp_sap2000_model_apply` completion at `SAP-7`.)* |
| **Repository impact** | `workers/sap2000-dotnet/src/Cemp.Sap2000.Core/Sap2000ModelMutator.cs`, `apps/cemp-mcp/src/{workers,workflows}/sap2000.rs`, `apps/cemp-mcp/src/catalog.rs`. |
| **API functions** | `InitializeNewModel`, `File.{NewBlank, Save}`, `PropMaterial.{SetMaterial, SetMPIsotropic, SetMPOrthotropic, SetWeightAndMass}`, `PropFrame.SetRectangle` / `SetGeneral`, `PropArea.SetShell_1`, `PointObj.{AddCartesian, SetRestraint, SetSpring, SetMass}`, `FrameObj.{AddByPoint, SetSection, SetReleases, SetLocalAxes}`, `AreaObj.{AddByPoint, SetLocalAxes}`, `LoadPatterns.Add`, `LoadCases.*`, `RespCombo.{Add, SetCaseList_1}`, `SourceMass.SetMassSource_1`. |
| **MCP capabilities** | `cemp_sap2000_model_preview`, `cemp_sap2000_model_apply`. |
| **Engineering logic** | Deterministic node deduplication/merge tolerance check (`GetMergeTol`), explicit `SetPresentUnits` before geometry creation, closed-loop readback diff (`plan_hash` vs `readback_hash` within `1e-6 m` tolerance). |
| **Security** | `PermissionScope::MutationApply`, `requires_approval: true`, single-use HMAC nonce consumption, scratch-path containment (refuses overwriting non-scratch `.sdb` unless explicit backup taken), automatic rollback/restore on discrepancy. |
| **Tests** | Preview/tamper/nonce-replay unit tests, offline builder validation tests, live isolated scratch creation + readback match test (`PORTAL-M63` & `Orgu_Avlu_R05` geometry round-trip). |
| **Live acceptance** | Live `model_preview` -> `model_apply` builds `PORTAL-M63` and `Orgu_Avlu_R05` `.sdb` from `ExtendedStructuralModel` with `VERIFIED_MATCH` readback report. |
| **DASK relevance** | Automates `.sdb` generation directly from `Orgu_Avlu_R05_ExtendedModel.json` (eliminating manual modeling drift vs RFEM 6). |
| **Risks** | SAP2000 auto-merging close points if `SetMergeTol` exceeds balsa gusset/splice spacing (`6 mm` offsets vs default tolerance — must explicitly set `SetMergeTol` to `1e-4 m` / `0.1 mm`!). |
| **Exit criteria** | Readback verification passes `VERIFIED_MATCH`; `SetMergeTol` safety enforced; replay/tamper attacks rejected. |
| **Status** | `IMPLEMENTED_AND_VERIFIED` — see [SAP-7 Acceptance Record](../milestones/SAP-7-acceptance-record.md) |

### Milestone SAP-8 — Advanced Capabilities, Large-Model Scaling & Production Hardening
| Field | Specification |
|---|---|
| **Objective** | Productionize SAP2000 for full competition & engineering workloads: Response Spectrum (`EK C`), optional Nonlinear/P-Delta (if licensed), large-model batching & memory bounds, packaging, compatibility testing, and failure-recovery certification. |
| **Scope** | **In:** `cCaseResponseSpectrum` + `cFuncRS`, nonlinear/P-Delta gated by `ProgramLevel`, group-scoped result streaming (`eItemTypeElm.GroupElm`), worker memory/lifetime management, `scripts/install-cemp-bin.ps1` staging integration, long-duration stress + failure-injection suite, final DASK acceptance audit. |
| **Dependencies** | `SAP-6`, `SAP-7`. |
| **Repository impact** | `workers/sap2000-dotnet/**`, `apps/cemp-mcp/src/**`, `docs/architecture/sap2000-compatibility-matrix.md`, `docs/milestones/SAP-8-acceptance-record.md`, `CEMP_HARDENING_ROADMAP.md` / `ROADMAP.md`. |
| **API functions** | `Func.FuncRS.SetUser`, `LoadCases.ResponseSpectrum.*`, `GroupDef.{SetGroup, SetGroupAssign}`, `Results.*` with `GroupElm`, optional `cCaseStaticNonlinear` / `cCaseDirectHistoryNonlinear` (only if `ProgramLevel` permits). |
| **MCP capabilities** | Full `10`-tool `McpProfile::Sap2000` suite enabled in `McpProfile::Dask` / default profiles; `catalog.rs` & `SYSTEM_AUDIT` synchronized. |
| **Engineering logic** | Modal/CQC vs Newmark-Beta TH comparisons, sensitivity study integration with M8 Python `cemp.scientific.parameter_sensitivity_sweep.v1`, multi-MB artifact cleanup policies. |
| **Security** | Failure-injection resilience (crash recovery, stale lock clearing, zero orphaned processes), AV/signing compatibility notes for `bin/cemp-mcp.exe` & `Cemp.Sap2000.Worker.exe`. |
| **Tests** | All 14 tiers green (`cargo fmt/check/test/test --release/clippy`, `.NET 10` tests, live SAP2000 regression & failure-injection suite, DASK E2E). |
| **Live acceptance** | Full DASK E2E workflow (`Orgu_Avlu_R05` / calibrated competition candidate) completed end-to-end across `SAP2000` + `cemp_structural_verify` + `cemp_dask_cross_artifact_verify` with signed acceptance record. |
| **DASK relevance** | Delivers competition-ready reliability under Day-1 `KYH1` time pressure. |
| **Risks** | Large multi-hundred-MB `.sdb` analysis temp folders filling workspace if scratch dirs are not bounded/cleaned properly; COM stability across multi-hour runs. |
| **Exit criteria** | Zero P0/P1 open risks; all 14 test tiers passing; complete acceptance records for `SAP-0`–`SAP-8`. |
| **Status** | `IMPLEMENTED_AND_VERIFIED` — see [SAP-8 Acceptance Record](../milestones/SAP-8-acceptance-record.md) |

---

## 22. Milestone Dependency Graph

> **Note on `SAP-6` vs `SAP-7` Sequencing:** Read/solve/extract/verify (`SAP-1`–`SAP-5`) can inspect and benchmark existing `.sdb` files immediately, while building `Orgu_Avlu_R05` `.sdb` from `ExtendedStructuralModel` requires the `.sdb` writer core from `SAP-7` (or a bounded `SAP-7a` scratch builder for benchmarks/DASK before full MCP `model_apply` exposure).

```mermaid
flowchart TD
    SAP0["SAP-0: Audit Closure, 16 eUnits, Detection Fix, ADR-007"] --> SAP1["SAP-1: Live OAPI Proof, Persistent STA, SessionOwnership"]
    SAP1 --> SAP2["SAP-2: Read-Only Model Inspection -> ExtendedStructuralModel"]
    SAP2 --> SAP3["SAP-3: Analysis Lifecycle, Preview/Run HMAC, Reconcile"]
    SAP2 --> SAP7["SAP-7: Controlled Model Creation & Readback Verify"]
    SAP3 --> SAP4["SAP-4: SI Result Extraction, ArtifactTransport & Provenance v2"]
    SAP4 --> SAP5["SAP-5: Analytical Benchmarks B1-B5, RFEM Cross-Check & CHK-01..16"]
    SAP7 -->|"Provides .sdb Builder"| SAP5
    SAP5 --> SAP6["SAP-6: DASK Dynamic TH (KYH1/KYH2), B6 SDOF & R05 E2E"]
    SAP7 --> SAP6
    SAP6 --> SAP8["SAP-8: Response Spectrum, Scaling, Packaging & Final Hardening"]
```

---

## 23. Proposed Repository File/Crate Changes (Future Milestones — None Modified Now)

| Crate / Directory | Target File(s) | Planned Purpose (Target Milestone) |
|---|---|---|
| `crates/cemp-structural` | `src/sap2000_extensions.rs`, `tests/sap2000_benchmarks_test.rs` | Complete 16 `eUnits` presets, typed `Sap2000NameMap` / analysis descriptors (`SAP-0`, `SAP-2`); offline benchmark checks (`SAP-5`) |
| `crates/cemp-project` | `src/manifest.rs` | Reuse existing `AnalysisProvenanceRecord` v2 & `ArtifactType::ModelSdb`; optional SAP2000 ledger helpers if needed (`SAP-4`) |
| `crates/cemp-dask` | `src/provenance_chain.rs`, `src/extended_mapping.rs` | Wire SAP2000 dynamic result bundle verification alongside RFEM (`SAP-6`) |
| `apps/cemp-mcp` | `src/tools.rs`, `src/workers/sap2000.rs`, `src/workflows/{sap2000.rs, verification.rs}`, `src/catalog.rs`, `tests/sap2000_*` | Fix `detect_sap2000_windows` (`SAP-0`); add HMAC tokens, `ApprovalLedger`, `AnalysisOperationLedger`, `10` tools in `McpProfile::Sap2000` (`SAP-1`–`SAP-8`) |
| `workers/sap2000-dotnet` | `src/Cemp.Sap2000.Contracts/Sap2000Contracts.cs`; `src/Cemp.Sap2000.Core/{StaDispatcher.cs, Sap2000AssemblyLoader.cs, Sap2000CompatibilityPolicy.cs, Sap2000ModelInspector.cs, Sap2000ModelMutator.cs, Sap2000AnalysisRunner.cs, Sap2000ResultsExtractor.cs, Sap2000Dynamic*.cs}` | Persistent STA pump, dynamic `SAP2000v1.dll` loading, compatibility policy, full read/write/solve/extract/reconcile logic (`SAP-1`–`SAP-8`) |
| `docs/` | `docs/adr/ADR-007-sap2000-integration-strategy.md`, `docs/architecture/sap2000-compatibility-matrix.md`, `docs/milestones/SAP-{0..8}-acceptance-record.md` | Architecture decision, compatibility policy, and milestone acceptance evidence |

---

## 24. Acceptance Criteria and Evidence Requirements

No milestone may be marked complete without executing **all** applicable gates **after the final edit** and archiving live evidence artifacts:

1. **Workspace Code Quality Gates (Mandatory Every Milestone):**
   ```bash
   cargo fmt --check
   cargo check --workspace --all-targets
   cargo test --workspace --all-targets
   cargo test --workspace --release
   cargo clippy --workspace --all-targets -- -D warnings
   dotnet build workers/sap2000-dotnet/Cemp.Sap2000.sln -c Release
   dotnet run --project workers/sap2000-dotnet/tests/Cemp.Sap2000.Tests/Cemp.Sap2000.Tests.csproj -c Release
   git diff --check
   ```
2. **Per-Level Live Evidence Artifacts:**
   - **Levels 1–5 (`SAP-1`):** Captured `cemp_sap2000_health` JSON showing `SAP2000.exe` path, `26.2.0.3006`, `OAPI 2.006`, `ProgramLevel`, and zero leaked processes.
   - **Level 6 `WorkflowVerified` (`SAP-2`–`SAP-4`):** Non-mock (`is_mock_data: false`) raw extraction JSON + SI `StructuralResultBundle` / `StructuralDynamicResultBundle` + `AnalysisProvenanceRecord` (`v2`) + verified `manifest.json` (`cemp_manifest_verify` clean).
   - **Level 7 `EngineeringChecked` (`SAP-5`–`SAP-6`):** Benchmark tolerance report (`B1`–`B6`) + `cemp_structural_verify` report with `0` failed/blocked checks (`CHK-01`–`CHK-16`) + real measured material/accelerogram provenance + signed `HumanEngineeringReview`.
3. **Hard Truthfulness Invariants:**
   - Tests skipped because SAP2000 or an add-on license is unavailable must be reported explicitly as `SKIPPED` / `BLOCKED`, never `PASSED`.
   - Mock tests (`--allow-mock-host`) must always assert `is_mock_data == true` and `verification_level == "ContractVerified"`.

---

## 25. Known Limitations and Unverified Boundaries

The following facts remain **`UNKNOWN` or `UNVERIFIED`** as of `2026-11-22` because this research task intentionally avoided launching SAP2000 or mutating models:

1. **SAP2000 License Tier & Analysis Entitlements (`ProgramLevel`):** **`UNKNOWN`**. Whether the installed license at `D:\` is `Basic`, `Plus`, `Advanced`, or `Ultimate` (affecting nonlinear static/time-history and staged construction availability) is unverified until `SAP-1` executes `GetProgramInfo`.
2. **Live COM Attach, Startup & Shutdown Latency:** **`UNVERIFIED`**. Exact startup time of `D:\SAP2000.exe` under `CreateObject` / `ApplicationStart`, splash screen behavior under `Hide()`, and `GetObjectProcess` behavior on Windows 10/11 are unverified.
3. **Runtime `.NET 10` AssemblyLoadContext Interop w/ `D:\SAP2000v1.dll`:** **`UNVERIFIED` inside `Cemp.Sap2000.Worker.exe`**. While PowerShell loaded `D:\SAP2000v1.dll` (`2.006`) successfully on `.NET 10.0.14`, out-of-process COM marshaling of complex `ByRef` arrays (`FrameForce`, `AreaForceShell`, `DatabaseTables`) from `.NET 10` -> `.NET 8 comhost` -> `SAP2000.exe` requires live validation in `SAP-1`–`SAP-4`.
4. **DASK `Orgu_Avlu_R05` Solver Runtime & Mesh Parity:** **`UNVERIFIED`**. Exact SAP2000 solve duration for `2,758` nodes + `1,067` frames + `116` orthotropic surfaces + `12` modes + `2` Newmark-Beta TH cases, and numerical sensitivity to shell auto-meshing vs RFEM 6, are unverified until `SAP-5`/`SAP-6`.
5. **DASK Real Physical Inputs (`661` Properties + `KYH1`/`KYH2` Accelerograms):** **`UNVERIFIED` / BLOCKED FOR LEVEL 7**. `Orgu_Avlu_R05_ExtendedModel.json` currently uses `balsa_orthotropic_unmeasured` and `KYH*_UNMEASURED_PLACEHOLDER` accelerograms (`RFEM6_DURUM.json`). Until lab measurements and real competition records are supplied, no solver (RFEM or SAP2000) can legitimately promote DASK results to `EngineeringChecked`.
6. **Windows-Only Execution Host:** CSI SAP2000 OAPI/COM is strictly Windows `x64`. Non-Windows CI runners can execute only Rust unit tests, `.NET` worker IPC tests, and `--allow-mock-host` contract tests.

---

## 26. Recommended Immediate Next Milestone

1. **Execute `SAP-0` immediately** (small, low-risk, offline-safe preparation):
   - Fix `detect_sap2000_windows` in `apps/cemp-mcp/src/tools.rs` to discover `D:\SAP2000.exe` via Windows Registry (`LocalServer32` / `Uninstall`) and multi-drive probes.
   - Complete all `16` CSI `eUnits` presets in `crates/cemp-structural/src/sap2000_extensions.rs` and `Sap2000UnitPresetMapper`.
   - Tighten `sap2000_contract_test.rs` so live-installed hosts do not silently skip assertions, and ratify `docs/adr/ADR-007-sap2000-integration-strategy.md`.
2. **Proceed immediately to `SAP-1` (Live OAPI Connectivity Proof):**
   - Implement the dedicated persistent `StaDispatcher`, dynamic `SAP2000v1.dll` loader, `Sap2000CompatibilityPolicy`, and `SessionOwnership` (`AttachedUserOwned` vs `CempLaunchedOwned`).
   - Run the first live read-only check against a copied CSI `Example 1-001.sdb` to verify `OAPI 2.006`, discover the exact `ProgramLevel` license tier, and retire Unknown #1 and #3 on Day 1.

---

## 27. References and Source Links

### 27.1 Official CSI Documentation & Release Notes
- **CSI Developer Network** *(Official CSI Documentation)*: https://www.csiamerica.com/developer
- **CSI Knowledge Base — OAPI** *(Official CSI Documentation)*: https://web.wiki.csiamerica.com/wiki/spaces/kb/pages/2005484/OAPI
- **CSI Knowledge Base — OAPI FAQ** *(Official CSI Documentation)*: https://web.wiki.csiamerica.com/wiki/spaces/kb/pages/2000456/OAPI+FAQ
- **CSI Knowledge Base — Setting API References for Client Application** *(Official CSI Documentation)*: https://web.wiki.csiamerica.com/wiki/spaces/kb/pages/1999562/Setting+API+references+for+client+application
- **CSI Knowledge Base — Plugins** *(Official CSI Documentation)*: https://web.wiki.csiamerica.com/wiki/spaces/kb/pages/2012754/Plugins
- **SAP2000 v26.0.0 / v26.0.1 Release Notes** *(Official CSI Release Note — `.NET Standard 2.0`, `.NET 8`, Remote API disabled)*: https://www.csiamerica.com/software/SAP2000/26/ReleaseNotesSAP2000v2601plus2600.pdf

### 27.2 Local Installed CSI SAP2000 Artifacts (`2026-11-22` Workstation Verification)
- Executable & Core: `D:\SAP2000.exe` (`26.2.0.3006`, x64), `D:\SAP2000.dll`, `D:\SAP2000.runtimeconfig.json` (`.NET 8.0`)
- Managed & Native OAPI Assemblies: `D:\SAP2000v1.dll` (`2.6.0.0`, `.NETStandard 2.0`), `D:\CSiAPIv1.dll` (`2.6.0.0`), `D:\NativeAPI\x64\{SAP2000v1.comhost.dll, SAP2000v1.dll, SAP2000v1.tlb, CSiAPIv1.comhost.dll, CSiAPIv1.dll, CSiAPIv1.tlb, dscom.exe}`
- Official Local Documentation & Verification Models: `D:\CSI_OAPI_Documentation.chm` (`2,156` files), `D:\Manuals\ReleaseNotes.pdf` (`SAP2000 v26.2.0`, `03-Feb-2025`), `D:\Manuals\CSI Analysis Reference Manual.pdf`, `D:\Verification\Analysis Examples\Example *.sdb`

### 27.3 External Community Reference Repositories
- **`fcocarrascob/Skills_SAP`** *(Community Example / Reference Only — arbitrary execution rejected)*: https://github.com/fcocarrascob/Skills_SAP (audited `README.md`, `mcp_server/{server,sap_bridge,sap_executor,function_registry}.py`, `scripts/registry.json`, `scripts/database_tables/backend_database_tables.py`, `scripts/post_proceso/backend_modal_analysis.py`)
- **`jantozor/CSiAPIExamples`** *(Community Example — `.NET 8` `CSiAPIv1.Helper` pattern)*: https://github.com/jantozor/CSiAPIExamples (`C#/CSiC#Example Net 8/Form1.cs`, `CSiC#Example Net 8.csproj`)

### 27.4 CEMP Repository Source Files, ADRs & DASK Artifacts Audited
- **SAP2000 Adapter & Worker:** `apps/cemp-mcp/src/workers/sap2000.rs`, `apps/cemp-mcp/src/workflows/sap2000.rs`, `apps/cemp-mcp/tests/sap2000_contract_test.rs`, `crates/cemp-structural/src/sap2000_extensions.rs`, `workers/sap2000-dotnet/**`
- **Host, Catalog & Discovery:** `apps/cemp-mcp/src/{lib.rs, catalog.rs, tools.rs}`, `apps/cemp-mcp/src/workers/runtime.rs`
- **RFEM 6 Reference Adapter & Docs:** `apps/cemp-mcp/src/{workers,workflows}/rfem.rs`, `workers/rfem-python/{cemp_rfem_worker.py, client.py, compatibility.py, protocol.py}`, `docs/adr/ADR-005-rfem-6-integration-strategy.md`, `docs/architecture/{rfem-6-integration.md, rfem-6-capability-matrix.md, rfem-6-compatibility-matrix.md}`
- **Shared Domain, Provenance & Verification:** `crates/cemp-structural/src/{lib.rs, results.rs, dynamic_results.rs, verification.rs, solver.rs, dynamic.rs, surfaces_and_connections.rs}`, `crates/cemp-project/src/manifest.rs`, `apps/cemp-mcp/src/workflows/verification.rs`
- **Roadmaps & Acceptance Records:** `AGENTS.md`, `ROADMAP.md`, `CEMP_HARDENING_ROADMAP.md`, `docs/milestones/{H6-primavera-pdf-sap2000-acceptance.md, H8-dask-e2e-orchestration-acceptance.md}`, `docs/dask-readiness-runbook.md`
- **DASK Crate & Read-Only Competition Artifacts:** `crates/cemp-dask/src/**`, `apps/cemp-mcp/src/workflows/dask.rs`, `C:\Users\Berkay\Desktop\dask yarışma\referanslar\2026-DDBTY-Teknik-Sartname.pdf`, `C:\Users\Berkay\Desktop\dask yarışma\RFEM6\R05\{Orgu_Avlu_R05_ExtendedModel.json, RFEM6_DURUM.json}`
