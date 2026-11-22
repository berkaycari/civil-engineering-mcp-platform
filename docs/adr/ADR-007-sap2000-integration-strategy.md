# ADR-007: CSI SAP2000 Integration Strategy — `.NET 10` Dedicated STA COM Worker vs Alternative Approaches

**Date:** 2026-11-22
**Status:** ACCEPTED (`SAP-0` Architecture Decision)
**Authors:** CEMP Architecture Team
**Relevant Context:** [ADR-003](ADR-003-worker-runtime-and-ipc.md), [ADR-004](ADR-004-autocad-native-worker.md), [ADR-005](ADR-005-rfem-6-integration-strategy.md), [SAP2000 Integration Roadmap](../architecture/sap2000-integration-roadmap.md)

---

## 1. Context and Problem Statement

CEMP requires a deterministic, auditable structural analysis integration with **CSI SAP2000** (`26.2.0.3006`, 64-bit Windows, OAPI `2.006`, `SAP2000v1.dll 2.6.0.0` targeting `.NET Standard 2.0`) to serve both as a cross-solver verification partner to RFEM 6 and as a primary dynamic solver for the DASK Yıldırım Tower competition (`KYH1`/`KYH2`/`KYH3` modal and linear time-history analyses).

Unlike RFEM 6 (which exposes a local HTTP/2 gRPC server on port 9000), SAP2000 v26.2.0:
1. Disabled its legacy **Remote API** starting in `v26.0.0` (per official CSI v26 release notes).
2. Exposes local automation strictly over **Windows Out-of-Process COM** (`CSI.SAP2000.API.SapObject` -> `LocalServer32: D:\SAP2000.exe`) bootstrapped through `SAP2000v1.Helper` (`InProcServer32: D:\NativeAPI\x64\SAP2000v1.comhost.dll`, `.NET 8.0`).
3. Enforces Single-Threaded Apartment (**STA**) COM thread affinity, `Int32` (`0` = success) return codes, `ByRef` resized output arrays, stateful `Results.Setup` case/combo selection, and `16` distinct `eUnits` unit presets.

CEMP's H6.4 baseline (`workers/sap2000-dotnet/`) established a `.NET 10` IPC contract (`cemp.worker.ipc` v1.1 + `cemp.artifact_transport.v1`), but contained zero CSI OAPI bindings (`COM_PROBE_ONLY` + `MOCK_ONLY`).

---

## 2. Considered Alternatives

### Option A: Python `comtypes` Worker + Arbitrary Script Execution (`Skills_SAP` Pattern)
- **Disadvantages:**
  - Arbitrary `exec()` (`run_sap_script`) and arbitrary dotted-path `getattr()` (`execute_sap_function`) violate CEMP's strict bounded-capability security rules (`AGENTS.md` §4).
  - Cross-thread COM calls on disposable daemon threads risk model corruption on timeout.
  - Unconditional `ApplicationExit()` on disconnect risks closing an operator's active GUI model.
  - Duplicates CEMP's existing `.NET 10` AutoCAD/SAP2000 worker infrastructure.

### Option B: CSI In-Process `.NET` Plugin (`cPluginContract`)
- **Disadvantages:**
  - Executes inside `SAP2000.exe`'s UI thread rather than under CEMP's supervised process lifecycle.
  - Cannot survive `SAP2000.exe` crashes, enforce host-side `SingleFlight` / timeout reconciliation, or run cleanly in headless MCP `stdio` orchestration.

### Option C: `.NET 10` Out-of-Process Worker with Late-Bound `dynamic` COM
- **Disadvantages:**
  - Late-bound `IDispatch` (`dynamic`) is fragile for SAP2000's `ByRef` output arrays (`ref string[]`, `ref double[]`) and enum integer boxing (`eUnits`, `eItemTypeElm`, `eLoadCaseType`).

### Option D (RECOMMENDED): `.NET 10` Out-of-Process Worker with Dedicated Persistent STA Dispatcher & Runtime-Loaded `SAP2000v1.dll`
- Retains `workers/sap2000-dotnet/` (`cemp.worker.ipc` v1.1 + `ArtifactTransport.cs`) supervised by `apps/cemp-mcp` (`WorkerRuntime`, `SingleFlight`).
- Separates async stdin/stdout JSON Lines reading/writing from a **single persistent STA thread message pump** (`StaDispatcher`) that owns all COM RCWs from creation through `Marshal.FinalReleaseComObject`.
- Loads CSI's `.NET Standard 2.0` `SAP2000v1.dll` dynamically from the discovered local SAP2000 installation via `AssemblyLoadContext` (or isolated build shims) so proprietary CSI binaries are never committed to Git.
- Enforces explicit `SessionOwnership` (`AttachedUserOwned` vs `CempLaunchedOwned`), HMAC approval tokens + single-use nonces for mutations/solver runs, `GetCaseStatus` reconciliation before retry, and vendor-neutral `cemp-structural` / `cemp.analysis.provenance.v2` / `cemp_structural_verify` integration.

---

## 3. Decision

We accept **Option D**:
1. CEMP's SAP2000 adapter remains an **external `.NET 10` worker** under `workers/sap2000-dotnet/` communicating via `cemp.worker.ipc` v1.1 and `cemp.artifact_transport.v1`.
2. All live COM calls (`SAP-1` onward) must run exclusively on a **dedicated persistent STA thread** with explicit `SessionOwnership`, never terminating user-owned SAP2000 instances.
3. No arbitrary Python/C# script execution or arbitrary dotted COM path dispatch may ever be exposed.
4. All 16 CSI `eUnits` presets (`1..=16`) are typed in `crates/cemp-structural/src/sap2000_extensions.rs` and `Sap2000UnitPresetMapper`.
5. Host discovery (`detect_sap2000_windows`) checks environment overrides, Windows COM Registry (`LocalServer32`), flat drive roots (`D:\SAP2000.exe`), and standard CSI vendor subdirectories without treating empty vendor directories as installed.

---

## 4. Consequences

- **Positive:** Eliminates `dynamic` COM marshaling bugs, prevents cross-thread COM deadlocks, guarantees zero proprietary CSI DLLs in Git, preserves full parity with CEMP's RFEM 6 verification and provenance gates (`cemp_structural_verify`, `AnalysisProvenanceRecord` v2).
- **Trade-offs:** Live SAP2000 execution remains Windows `x86_64` only; CI on non-Windows hosts continues exercising Rust unit, IPC contract, and `--allow-mock-host` tests while live tests run locally against installed `SAP2000 26.2.0.3006`.
