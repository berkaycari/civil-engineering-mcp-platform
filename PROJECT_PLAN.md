# CEMP — Civil Engineering MCP Platform

**Project name:** Civil Engineering MCP Platform  
**Short name:** CEMP  
**Repository / folder:** `civil-engineering-mcp-platform`  
**MCP executable:** `cemp-mcp`  
**Rust crate prefix:** `cemp-`  
**.NET namespace prefix:** `Cemp.*`  
**Plan revision:** 2026-11-02

---

## 1. Vision

CEMP is a Rust-first, cross-platform MCP platform for civil and structural engineering workflows. It gives AI agents bounded, typed, auditable engineering operations instead of relying on slow and fragile GUI/computer-use automation.

The platform should connect engineering applications through adapters while keeping engineering data, deterministic calculations, validation, permissions, and workflow orchestration in a shared CEMP core.

Initial integration domains:

1. AutoCAD / DXF — drawing inspection, creation, modification, measurement, and validation.
2. Excel — engineering schedules, quantity takeoffs, input/output tables, and reports.
3. SAP2000 — structural model creation and inspection, load assignment, analysis execution, and result extraction.

Potential later integrations include ETABS, SAFE, Revit / IFC, Word / PDF, Primavera, QGIS, and other civil-engineering applications. These are not commitments for the first release.

## 2. Fixed reference policy

References are selected for specific domains. They are sources of requirements and observable behavior, not architectural authorities.

### AutoCAD reference — sole selected source

- **U-C4N / Autocad-MCP:** https://github.com/U-C4N/Autocad-MCP
- This is the only selected AutoCAD MCP reference.
- Use it to study typed tool contracts, tool discovery, lean profiles/tool packs, headless DXF workflows, live AutoCAD integration, drawing understanding, geometry/topology checks, takeoffs, preflight, planning, critique/refinement, requirement verification, revision-aware preview/apply, artifact manifests, and delivery verification.
- It is Python-based. CEMP is Rust-first. Extract requirements, behavior, contracts, and test ideas; do not mechanically port the repository or let its structure dictate CEMP's architecture.

### SAP2000 reference

- **fcocarrascob / Skills_SAP:** https://github.com/fcocarrascob/Skills_SAP
- Use this as the primary SAP2000 workflow and API-knowledge reference.
- Study its `sap2000-api` skill, API markdown, ByRef examples, wrapper scripts, function registry, model-generation examples, MCP tool contracts, connection lifecycle, result extraction, and tests.
- It is a Python 3.10+ / `comtypes` / MCP implementation for Windows SAP2000. Reuse it as a standalone prototype or compatibility reference where useful, but do not make an unmodified Python MCP server or arbitrary Python script execution the permanent CEMP SAP2000 architecture.
- The README claims 212 verified API functions, 127 wrappers, 12 MCP tools, and 25 API documentation files. Treat these as upstream maintainer-reported repository snapshots, not independent certification, CEMP targets, or proof that every function is correct for every SAP2000 version.
- Its MIT license permits reuse subject to preserving the copyright and license notice in copies or substantial portions. Prefer an independent CEMP implementation based on documented behavior. If code or substantial documentation is copied/adapted, include the required MIT notice and record provenance.

### Official SAP2000 API constraints

- CSI describes OAPI as the integration interface for external applications and notes that the general OAPI itself is not covered by ordinary CSI technical support; developers may need the CSI Developer Network for integration support. CEMP must therefore own adapter compatibility, testing, and diagnostics.
- CSI documents API support for languages including C#, VB.NET, C++, Python, and MATLAB. CSI's enhancement history states that SAP2000 API support for .NET 8 was added in 26.0.0.
- At the 2026-11-02 research snapshot, CSI's public enhancements page lists SAP2000 27.1.0, released 2026-03-19, as its newest listed release. Verify this again when implementing against an installed SAP2000 version.
- The SAP2000 application and its local OAPI integration are Windows-specific. The CEMP core and generic MCP contract remain cross-platform; the SAP2000 adapter is a Windows capability.

### Source discipline

- Check current upstream documentation and the installed application version before relying on a feature or method signature.
- Pin any source snapshot used for implementation (commit SHA, tag, or recorded retrieval date).
- Do not copy performance numbers, tool counts, verification counts, or compatibility claims into CEMP marketing or acceptance criteria without independently reproducing them.

## 3. Product principles

1. **MCP-first, not GUI-first:** AI agents call bounded engineering operations through MCP. GUI automation is a last resort, not the platform foundation.
2. **Rust-first core:** shared project model, geometry, quantities, validation, calculations, permissions, workflows, and artifact manifests belong in Rust whenever practical.
3. **Adapters at the edges:** Windows COM/.NET, Python compatibility workers, and application-specific SDKs remain isolated behind versioned contracts.
4. **Cross-platform by capability:** CEMP core runs on Windows, macOS, and Linux. A particular integration advertises its platform and prerequisites rather than pretending every tool works everywhere.
5. **One shared engineering project model:** CAD, SAP2000, Excel, and reporting adapters exchange normalized entities and stable identifiers. No application-specific file is silently treated as the only source of truth.
6. **Units are explicit:** every physical quantity has a known dimension and unit context. No unlabelled numeric values across adapter boundaries.
7. **Deterministic engineering logic:** geometry, calculations, quantity takeoffs, conversions, checks, and validation are deterministic and testable. LLMs orchestrate; they do not silently replace engineering solvers or professional judgment.
8. **Preview before mutation:** show a plan/diff, expected side effects, and affected artifacts before applying important changes.
9. **Revision-aware operations:** operations carry source model/project revisions. Reject or re-preview an apply if the source changed after preview.
10. **Verification is evidence-based:** save, reopen/read back, compare expected values, and emit an artifact manifest. A successful API return is not by itself proof of engineering correctness.
11. **Human approval for consequential actions:** destructive changes, running analyses on user models, overwriting files, design-code checks, or issuing deliverables require explicit policy/approval appropriate to the risk.
12. **No automatic professional certification:** CEMP can automate, calculate, validate, and provide evidence. It must not claim that an AI-generated design is safe, code-compliant, stamped, or professionally approved without the appropriate independent engineering review.
13. **Least privilege:** restrict filesystem access, workspace scope, process execution, network access, and secrets. No arbitrary shell or arbitrary script execution in the default tool surface.
14. **Incremental delivery:** implement thin end-to-end slices with tests rather than generating a large empty workspace.

## 4. Product scope and first workflows

### Initial scope

| Domain | Initial capability | Platform / integration notes |
|---|---|---|
| Project core | Create/load project, typed model, revisions, units, validation, artifact manifest | Cross-platform Rust |
| AutoCAD / DXF | Inspect, create, modify, measure, validate DXF drawings; preview/apply; export verification | Headless DXF first; live native AutoCAD adapter is Windows-only |
| Excel | Read/write XLSX, typed tables, quantity schedules, formula and value inspection | Rust XLSX implementation; optional Windows live Excel bridge later |
| SAP2000 | Connect, inspect model, create a minimal analytical model, assign supports/loads, run analysis, extract results, save and verify | Windows-only; prefer CSI .NET 8 worker after compatibility spike; Python `Skills_SAP` reference/compatibility path |
| MCP | Tool discovery, profiles, approval gates, typed errors, audit | Rust server; stdio first, other transports only when justified |

### First cross-application vertical slice

Deliver a small but complete scenario:

1. Create or load a CEMP engineering project.
2. Validate a typed structural model and its unit system.
3. Generate or update a simple DXF drawing headlessly.
4. Create a quantity schedule in XLSX from the same project model.
5. Reopen both artifacts and verify expected geometry, entities, quantities, and metadata.
6. Produce an evidence manifest with paths, revisions, hashes, tool versions, warnings, and verification results.
7. Expose the workflow through a small MCP tool set with preview/apply semantics.

SAP2000 is a separate later milestone and should not delay the first DXF/XLSX slice.

### Initial exclusions

- A full GUI product or replacement for AutoCAD / SAP2000 / Excel.
- A general-purpose remote desktop or computer-use engine.
- An all-purpose arbitrary Python/shell execution service.
- A full structural analysis solver implemented in CEMP.
- Automatic structural design approval or code certification.
- Full ETABS, SAFE, Revit, Primavera, QGIS, or other integrations in the first release.
- Unbounded default MCP exposure of hundreds of low-level functions.

## 5. High-level architecture

```text
AI Agent / MCP Client
        |
        v
CEMP MCP Server (Rust: cemp-mcp)
  - Tool discovery and lean profiles
  - Typed schemas, validation, permissions
  - Preview / approval / apply
  - Audit trail and artifact manifests
        |
        v
CEMP Application Services (Rust)
  - Project model and revision graph
  - Geometry and engineering types
  - Deterministic calculations
  - Quantities and validation
  - Workflow orchestration
        |
        v
Versioned Adapter Contract / Worker Supervisor
  |                  |                    |
  v                  v                    v
AutoCAD/DXF       Excel XLSX       SAP2000 Windows Worker
Rust/native       Rust/native       C# / .NET 8 + CSI OAPI
Headless first    File based        (preferred after spike)
  |                  |                    |
  v                  v                    v
DXF artifacts     XLSX artifacts   SAP2000 local application
```

Optional/compatibility paths:

- `Skills_SAP` may be launched as a separate, opt-in MCP server during evaluation or used as a Python compatibility reference. Do not merge its MCP server into CEMP by copying the whole repository.
- If the installed SAP2000 release or CSI API references cannot be used from the planned .NET 8 worker, evaluate a narrowly scoped Python 3.10+ / `comtypes` worker based on the `Skills_SAP` patterns. Keep it behind the same versioned adapter contract.
- Never expose both the CEMP adapter and the external reference server as competing write authorities over the same SAP2000 model without explicit session coordination.

## 5A. Multi-language worker architecture

CEMP is **not** a Rust-only platform. Rust is the authoritative core, but the platform formally supports multiple worker runtimes as first-class participants.

```text
AI Agents / MCP Clients
          |
          v
     CEMP MCP Server
          |
          v
      Rust Core
          |
          v
  Versioned Worker Contract
          |
     +----+----+
     |    |    |
     v    v    v
   Rust Python C#
  Worker Worker Worker
```

### Language roles

| Language | Role | Rationale |
|---|---|---|
| **Rust** | Core platform (authoritative) | Determinism, safety, performance, cross-platform |
| **Python** | First-class worker runtime | Scientific ecosystems, engineering algorithms, prototype velocity |
| **C# / .NET** | Windows integration workers | SAP2000 CSI OAPI, AutoCAD .NET API, Windows-native COM |
| **TypeScript** | Future application layer | Web panel, project UI, visualization |

### Rust core responsibilities

- Shared project model, revision tracking, artifact manifests.
- Engineering units, physical dimensions, dimension-safe quantity types.
- Geometry, coordinate systems, deterministic calculations.
- Validation, error normalization, permission policy.
- MCP server, tool discovery, lean profiles.
- Worker supervision: launch, IPC, lifecycle, timeout/cancellation.
- Versioned adapter contract definitions (JSON schema).

### Python — first-class worker runtime

Python is a **formal first-class citizen**, not a fallback or emergency option.

Use Python workers for:

- Scientific computing with NumPy, SciPy, pandas, and Shapely.
- Parametric engineering modeling and algorithm prototyping.
- Engineering libraries with a Python-first API surface.
- SAP2000 `comtypes` compatibility (when the installed API version requires it).

**Security rule:** Python being first-class does **not** mean AI agents may execute arbitrary Python code. The MCP tool surface exposes only allowlisted, typed, bounded operations. No `exec`, `eval`, shell invocation, or general-purpose code execution through MCP. Any developer-only scripting mode must be isolated at the OS process boundary with explicit opt-in, filesystem/network restrictions, and full call logging.

### C# / .NET — Windows integration workers

Use C# workers for:

- SAP2000 CSI OAPI (preferred after compatibility spike confirms .NET 8 support).
- AutoCAD .NET API for live COM automation.
- Other Windows-native COM or application-SDK integrations.

Worker rules: run on the Windows machine with the installed application; communicate with the Rust MCP server through a versioned IPC protocol (stdio first; named pipes only when justified).

### TypeScript — future application layer

Planned for: web project management panel, result visualization, and user-facing reporting. Not required in M1–M4 milestones.

### Worker contract requirements

Every worker (regardless of language) must implement the CEMP adapter contract:

| Field | Requirement |
|---|---|
| `contract_version` | Semver string of the adapter contract schema |
| `worker_name` / `worker_version` | Worker identity and build version |
| `platform` / `runtime` | OS and language runtime (e.g. `windows/dotnet8`, `any/python3.11`) |
| `capability_discovery` | Self-reported list of supported typed operations |
| `typed_input` / `typed_output` | JSON schemas; no opaque blobs |
| `engineering_units` | Explicit units on every physical quantity |
| `operation_id` / `correlation_id` | Stable identifier for tracing and idempotency |
| `permission_scope` | `read`, `write`, `destructive`, `analysis`, `export` |
| `revision_preconditions` | Source revision required; reject if stale |
| `timeout` / `cancellation` | Declared timeout; unknown-outcome semantics on expiry |
| `uncertain_outcome` | Flag for operations whose side effects cannot be confirmed |
| `normalized_error_schema` | Structured error with code, message, details, advice |
| `evidence` / `verification_metadata` | Readback result, artifact hash, verification level |

Workers must **not** leak application-specific objects (COM pointers, Python objects, .NET references) into the Rust domain model. All cross-boundary communication is JSON over the versioned contract. Adding a new Python or C# worker in a future milestone must not require redesigning the Rust core.

The MCP server writes only inside the selected workspace. Set `CEMP_WORKSPACE` or pass `--workspace <directory>`; without either, CEMP uses the OS user's application-data location (`%LOCALAPPDATA%\CEMP\workspace` on Windows, `$XDG_DATA_HOME/cemp/workspace` or `~/.local/share/cemp/workspace` elsewhere). The server creates that directory and reports its canonical path to stderr at startup. It never treats the process working directory as an implicit project workspace.

## 6. Core architectural boundaries

### Rust core

The Rust core owns:

- Domain types and normalized project model.
- Geometry, coordinate systems, units, quantity calculations, and deterministic validation.
- Revision IDs, artifact dependencies, stale-state detection, preview diffs, and idempotency keys.
- Adapter capability discovery and request/response validation.
- Workflow orchestration, approval policies, audit records, and evidence manifests.
- MCP tool schemas, descriptions, profiles, and error normalization.

### Adapter contract

Every adapter operation must declare:

- Adapter name and version.
- Supported application versions and operating systems.
- Capability key and required permissions.
- Typed input/output schema and explicit units.
- Read-only / mutation / destructive / analysis classification.
- Expected side effects and impacted model entities/artifacts.
- Timeout, cancellation, and uncertain-outcome behavior.
- Idempotency support and revision preconditions.
- Normalized error codes plus original diagnostic details.
- Verification/readback operation and evidence returned.

Do not leak COM objects, Python objects, .NET objects, pointers, or application-specific enum integers into the public Rust domain model.

### Tool, skill, and agent distinction

- **Tools:** bounded executable operations with typed inputs and outputs.
- **Skills:** reusable instructions, engineering workflows, API knowledge, and verified patterns used by agents.
- **Agents:** planners/orchestrators that compose tools and skills with policy and human approval.
- **MCP:** transport and discovery surface for tools, resources, and prompts; it is not the engineering domain model itself.

Use dynamic tool discovery, domain packs, and lean profiles. Do not make every low-level application API function part of the default tool list.

## 7. AutoCAD / DXF integration

Reference: https://github.com/U-C4N/Autocad-MCP

Study and translate the following capabilities into CEMP-native contracts:

- Drawing lifecycle and file operations.
- Entity creation, edit, query, and geometry extraction.
- Curves, arcs, circles, polylines, blocks, layers, text, dimensions, and coordinate systems.
- Geometry and topology validation, duplicate/overlap/gap checks, and drawing understanding.
- Measurement, takeoff, and requirement checks.
- Preflight, plan, critique/refine, preview/diff, apply, and verification workflows.
- Revision-aware operations, artifact manifests, export verification, and delivery evidence.
- Tool discovery, capability packs, and lean profiles.

Implementation rules:

- Use a headless DXF engine by default for deterministic generation and inspection.
- Preserve native curve geometry and units; do not approximate curves without explicit tolerance metadata.
- Distinguish declared source data from inferred/AI-interpreted data.
- Keep live AutoCAD COM/.NET automation behind a Windows-only adapter.
- Preview changes and require the expected drawing revision before apply.
- Reopen exported files and verify them; do not report success solely because a write call returned.

## 8. SAP2000 integration

Primary domain reference: https://github.com/fcocarrascob/Skills_SAP

### 8.1 What to learn from Skills_SAP

Use it to extract and test the following ideas:

- Connection lifecycle: attach to an existing SAP2000 instance, launch when explicitly requested, inspect application/API version, get model path and units, disconnect safely.
- API knowledge system: searchable API docs, categories, examples, enums, parameter conventions, and per-function wrappers.
- Function registry: record signatures, parameter notes, ByRef output layouts, sample calls, version scope, verification evidence, and known errors.
- Modeling sequence: initialize, set units, define materials and sections, create geometry, assign restraints, define load patterns/cases/combinations, save, run analysis, read results, verify.
- Result extraction: joint displacements, reactions, frame forces, area/shell forces, database tables, and related metadata.
- Reusable model examples: simple beams, frames, shells/areas, domes, industrial structures, base plates, foundations, and other parametric examples.
- A skill-driven agent workflow: research API signatures first, plan phases, use verified wrappers, execute bounded operations, inspect return codes, verify values, and preserve reusable recipes.

### 8.2 Integration strategy

**CEMP core:** Rust, cross-platform.  
**SAP2000 execution:** Windows-only worker.  
**Preferred worker to evaluate first:** C# / .NET 8 using the installed CSI SAP2000 API references, because CSI added .NET 8 API support in SAP2000 26.0.0 and documents C# among supported API languages. This is a design preference, not an assumption that every installed release or assembly will work without testing.  
**Reference / compatibility worker:** Python 3.10+ with `comtypes`, informed by `Skills_SAP`, if a specific installed version or API path requires it.

Before selecting the final implementation:

1. Detect the installed SAP2000 version and API/OAPI version.
2. Inspect the actual API assemblies, COM registration, and example projects installed with that version.
3. Prove a minimal connect → inspect → create disposable model → save → read back → disconnect sequence.
4. Test method signatures, enum values, ByRef result layouts, error codes, and behavior against that real version.
5. Test COM apartment/threading behavior and ensure the application object is not called concurrently.
6. Compare .NET 8 and Python `comtypes` reliability, deployment complexity, diagnostics, and compatibility.
7. Record a tested version matrix. Unsupported versions must fail clearly rather than silently falling back.

### 8.3 Worker model

- Run SAP2000 operations through one serialized worker boundary per SAP2000 application session.
- Prefer a dedicated Windows worker process with a versioned local IPC contract (stdio first; named pipes may be evaluated when required).
- Keep all CSI COM/OAPI access on a controlled execution context; use a serialized queue and a tested COM apartment model. Do not pass live COM references between arbitrary request threads.
- Worker operations are typed commands, not arbitrary generated source code.
- A timeout does not imply cancellation. When an operation times out, mark its outcome as `unknown`, stop accepting conflicting mutations, inspect SAP2000 state, and reconcile before retrying.
- Never terminate the user's SAP2000 application as an implicit timeout cleanup. Application exit/save behavior must be an explicit authorized command.
- Make attach-to-existing and launch-new distinct operations. Never silently start another SAP2000 instance.

### 8.4 Security assessment of the reference implementation

The upstream repository is useful, but its `run_sap_script` mechanism must not be assumed to be a hardened security sandbox:

- It uses Python `exec` and retains most Python built-ins while overriding import/open behavior. Restricted imports alone are not a reliable process security boundary against hostile or untrusted code.
- Its timeout wait does not kill the worker thread; the source explicitly notes that a timed-out thread can continue running and may keep modifying the SAP2000 model.
- The generic `execute_sap_function` accepts a dot-path and argument list, exposing a broad low-level API surface.
- Its automatic function registry can mark API paths as verified after a script completes without a Python exception. That does not necessarily prove the API return code was checked, the output layout was correct, or the engineering result was validated. The manual registration tool also marks a registered function verified. CEMP must preserve evidence and distinguish verification levels.
- The reference runs COM automation and script execution through different execution contexts. CEMP must test apartment ownership and serialization rather than copy the threading pattern blindly.

CEMP default policy:

- Do not expose arbitrary Python execution or arbitrary SAP API dot-path invocation to normal agents.
- Prefer allowlisted typed operations and workflow recipes.
- If an unsafe developer-only scripting mode is ever added, isolate it at the operating-system process boundary, apply filesystem/network/process restrictions, log every call, require explicit opt-in, and make its risk visible. A Python import filter is not enough.

### 8.5 CEMP SAP2000 domain capabilities

Initial capability families (discoverable on demand):

- `sap.connection`: status, attach, launch, disconnect, version and capability detection.
- `sap.model.inspect`: model summary, unit system, object counts, materials, sections, load cases and combinations.
- `sap.model.lifecycle`: create a new model, open/save a model, read-back verification.
- `sap.model.properties`: materials, frame sections, area/shell properties.
- `sap.model.geometry`: joints, frame objects, area objects, constraints, groups.
- `sap.model.loads`: load patterns, assignments, cases, combinations, mass source.
- `sap.analysis`: validate prerequisites, configure/run analysis, capture analysis status.
- `sap.results`: joint displacement, support reactions, frame forces, shell/area forces, selected database tables.
- `sap.design`: later capability pack; code selection and design checks require clear code/version scope and human engineering review.
- `sap.audit`: API diagnostics, registry lookup, execution trace, and artifact evidence.

Start with read-only tools and a disposable test model. Add mutating operations only after their preview, permission, and readback contract is tested.

### 8.6 Function verification model

Do not represent verification as a single boolean. Use explicit levels such as:

1. `documented` — appears in official/upstream docs; no runtime test claimed.
2. `discovered` — method exists in the installed API runtime.
3. `called` — a call was made and its raw result was captured.
4. `api_success` — return code was interpreted and matched documented success semantics.
5. `contract_verified` — typed input/output and ByRef layouts passed a repeatable test for a specific SAP2000/API version.
6. `workflow_verified` — a representative end-to-end workflow passed with readback/evidence.
7. `engineering_checked` — independent calculation or qualified engineering review checked the relevant result. This must never be inferred from an API call alone.

Every verification record should include SAP2000 version, API version, operation signature, units, test fixture/model, timestamp, raw response shape, assertions, and evidence artifact references. Verification is version-scoped and can become stale after an application/API update.

### 8.7 First SAP2000 workflow

Use a disposable simply supported beam example:

1. Connect to a specified SAP2000 instance and record product/API version.
2. Create a new disposable model with an explicit unit system.
3. Define a material and a frame section with typed quantities.
4. Create beam geometry and supports.
5. Define a load pattern and apply a simple test load.
6. Save, run linear static analysis, and capture analysis status.
7. Extract support reactions, joint displacements, and frame force results.
8. Independently compute the expected basic beam response with a CEMP test/reference calculation where assumptions permit.
9. Compare with explicit tolerances and explain any model/solver differences.
10. Save the `.sdb` and evidence manifest; reopen/read back model info and key assignments.
11. Do not overwrite an existing user model or close the user's SAP2000 session without explicit approval.

This is an integration test and educational/engineering evidence workflow, not a professional design certification.

## 9. Excel integration

- Implement cross-platform XLSX read/write operations in Rust where the chosen libraries support the needed workbook features.
- Treat worksheets, tables, named ranges, formulas, styles, and units as structured data with an explicit fidelity policy.
- Preserve formulas as formulas. Writing a formula does not guarantee formula recalculation; report whether cached values are present or whether a real spreadsheet engine recalculated the workbook.
- Use a Windows live Excel adapter only for features that require Excel itself (recalculation, advanced chart/pivot behavior, or fidelity-sensitive operations).
- Generate quantity schedules from the shared CEMP project model, not by scraping values from unrelated application state.

## 10. Shared data model and revisions

The project model should evolve incrementally. Candidate initial entities:

- Project, ProjectRevision, Artifact, ArtifactManifest.
- UnitSystem, Length, Area, Volume, Force, Moment, Stress, Density, Temperature, Angle, and dimension-safe quantity types.
- CoordinateSystem, Point/Node, Curve, Line, Arc, Polyline, FrameElement, AreaElement, Section, Material.
- Restraint, Constraint, LoadPattern, LoadAssignment, LoadCase, LoadCombination, AnalysisRun, AnalysisResultReference.
- DrawingEntityRef, SpreadsheetTableRef, SapObjectRef, ExternalObjectMapping.

Rules:

- Keep stable CEMP IDs separate from application object names/IDs.
- Store the external application ID, application version, and last-synced revision in mappings.
- Represent inferred or AI-derived information with provenance and confidence; never silently upgrade an inference into surveyed/declared data.
- Track dependency edges: e.g. a model revision can stale a drawing, quantity schedule, or analysis result.
- Preserve original source artifacts and produce explicit derived artifacts.

## 11. Security, permissions, and audit

- Workspace-scoped filesystem access; reject path traversal and unexpected absolute paths.
- No arbitrary shell, process spawn, network, or script execution by default.
- Store secrets outside project files and logs.
- Declare tool risk and permission scope (`read`, `write`, `destructive`, `analysis`, `export`).
- Require preview/approval for overwrite, deletion, model replacement, application exit, and high-impact analysis operations.
- Apply idempotency keys to mutations where possible.
- Use per-session locks to prevent conflicting writes to the same external model.
- Record actor/agent, tool, request summary, project revision, adapter/application version, approvals, timestamps, result, warnings, and artifacts.
- Redact secrets and sensitive filesystem details from agent-visible errors.

## 12. Testing and quality strategy

### Rust core

- Unit tests for units, geometry, serialization, validation, revision graph, permissions, and idempotency.
- Property-based tests for geometry invariants and conversions.
- Golden fixtures for normalized project models, DXF outputs, XLSX schedules, and manifests.
- Deterministic tests with no external application installed.

### AutoCAD / DXF

- Fixture-based headless DXF tests.
- Geometry round-trip tests and tolerance checks.
- Verify exports by reopening with an independent reader where possible.
- Windows live AutoCAD tests are opt-in and version-scoped.

### SAP2000

- Mock/contract tests for worker IPC and typed command validation run on all platforms.
- Windows-only integration tests gated on an installed/licensed SAP2000 instance.
- Keep integration tests explicit; do not let normal CI silently depend on SAP2000.
- Test connect/disconnect, version detection, units, simple model creation, save/open, API return codes, ByRef output layouts, analysis completion, result extraction, and readback.
- Include timeout/recovery, disconnect, stale-session, concurrent-request, and process-crash cases.
- Maintain fixtures and tested API version matrix.
- Compare simple examples against independent calculations; never use a model's own output as its only correctness oracle.

### Excel

- Round-trip tests for supported workbook features.
- Formula/cached-value tests and explicit recalculation status.
- Validate that quantity totals reconcile to the source project model.

### End-to-end

- A small DXF + XLSX workflow and a separate SAP2000 beam workflow.
- Reopen each output and confirm expected values, revision IDs, and manifest evidence.
- Run formatting, linting, static analysis, and tests in CI.

## 13. Suggested Rust workspace

Target shape only; create crates when a real vertical slice needs them. Do not scaffold empty placeholder crates.

```text
civil-engineering-mcp-platform/
├── Cargo.toml
├── crates/
│   ├── cemp-core/
│   ├── cemp-project/
│   ├── cemp-units/
│   ├── cemp-geometry/
│   ├── cemp-cad/
│   ├── cemp-structural/
│   ├── cemp-quantities/
│   ├── cemp-validation/
│   ├── cemp-reporting/
│   ├── cemp-adapter-api/
│   └── cemp-mcp/
├── apps/
│   └── cemp-mcp/
├── adapters/
│   ├── autocad-dxf/
│   ├── autocad-dotnet/       # optional Windows live AutoCAD bridge
│   ├── excel-xlsx/
│   └── sap2000-dotnet/       # Windows-only .NET 8 CSI OAPI worker
├── workers/
│   └── sap2000-python-compat/ # optional; only if compatibility requires it
├── skills/
│   ├── autocad/
│   ├── sap2000/
│   └── excel/
├── workflows/
├── standards/
│   └── turkey/
├── fixtures/
├── tests/
└── docs/
```

## 14. Delivery milestones & execution status

### Milestone Status Overview

| Milestone | Scope | Status | Verification Evidence / Reference |
|---|---|---|---|
| **M0** | Reconnaissance & Architecture Decisions | **COMPLETED** | `CODEX_START_PROMPT.md`, initial baseline commits |
| **M1** | Rust Core & MCP Foundation | **COMPLETED** | `crates/cemp-units`, `crates/cemp-project`, `crates/cemp-adapter-api`, `apps/cemp-mcp` |
| **M1.1** | Type Safety, Containment & Overwrite Hardening | **COMPLETED** | Compile-time dimensional checks, canonical hashing, junction test seam |
| **M1.1.1** | Filesystem Test Seam, Rollback & Windows Junction CI | **COMPLETED** | PR #1, merge commit `a0a74e2`, cross-platform CI (3/3 passing) |
| **M1.2** | Architecture Audit, System Status & Engineering Baseline | **COMPLETED** | `docs/milestones/M1-acceptance-record.md`, `docs/architecture/system-audit.md`, `docs/adr/ADR-001-headless-dxf-geometry-engine.md` |
| **M2** | Headless CAD / DXF Vertical Slice | **IN PROGRESS** | M2.1 acceptance record; LWPOLYLINE, validation and preview/apply remain planned |
| **M3** | Excel Quantity Exchange | **PLANNED** | Scheduled after M2 |
| **M4** | SAP2000 Adapter | **PLANNED** | Scheduled after M3 (requires Windows spike) |
| **M5** | Reusable Engineering Workflows | **PLANNED** | Multi-tool composition |
| **M6** | Hardening & Release Packaging | **PLANNED** | Final security & packaging review |

---

### M0 — Repository reconnaissance and architecture decisions
*Status: COMPLETED*
- Inspected the repository, branch conventions, working tree, and Rust toolchain.
- Established the sole selected AutoCAD reference (`U-C4N/Autocad-MCP`) and SAP2000 reference (`fcocarrascob/Skills_SAP`).
- Defined core product principles, multi-language worker architecture, and baseline security boundaries.

### M1 — Rust core and MCP foundation
*Status: COMPLETED*
- Established minimal Rust workspace (`cemp-units`, `cemp-project`, `cemp-adapter-api`, `cemp-mcp`).
- Defined project identity, revision model, physical dimensions, adapter contracts, and artifact manifests.
- Implemented stdio JSON-RPC MCP server with `cemp_system_info`, `cemp_project_init`, and `cemp_manifest_verify`.

### M1.1 — Hardening (Type Safety & Containment)
*Status: COMPLETED*
- Compile-time dimensional safety (`PhantomData<U>`, `PhysicalDimension` trait, cross-dimensional conversion rejection).
- Explicit `UnitSystemPreset::parse` validation and project name validation (128 char limit, non-empty).
- Overwrite protection in `create_new_in_workspace` preventing file overwrites.
- Clear separation of cryptographic integrity (`ArtifactIntegrity`) from revision freshness (`ArtifactFreshness`).
- Deterministic canonical SHA-256 hashing excluding volatile timestamps.
- Workspace path containment and detection false-positive elimination.

### M1.1.1 — Hardening (Filesystem Abstraction & Windows Junctions)
*Status: COMPLETED*
- Introduced `ProjectFileSystem` test seam with deterministic in-memory rollback tests.
- Guaranteed manifest ownership preservation and project rollback during creation collisions.
- Ancestor resolution for not-yet-created artifact containment.
- Verified Windows directory junction containment test (`test_junction_escape_rejected`) in 3/3 cross-platform CI (macOS, Ubuntu, Windows).

### M1.2 — Architecture Audit & Engineering Baseline
*Status: COMPLETED*
- Executed comprehensive technical audit of the entire codebase, verifying 14 structural questions against code.
- Authored milestone acceptance record (`docs/milestones/M1-acceptance-record.md`).
- Documented multi-language worker architecture, boundary rules, and prohibition of unbounded Python `exec`.
- Established integration status matrix for AutoCAD, SAP2000, and Excel with strict distinction between installed, researched, planned, and implemented components.
- Compiled technical debt and risk inventory with professional engineering safety boundaries.
- Formulated M2 technical preparation and ADR draft (`docs/adr/ADR-001-headless-dxf-geometry-engine.md`).

### M2 — Headless CAD/DXF vertical slice
*Status: IN PROGRESS (M2.1 complete)*
- M2.1: Select and integrate pure-Rust `dxf` 0.6.2 per `ADR-001`.
- M2.1: Implement canonical-meter `cemp-geometry` primitives (`Point2`, `Vector2`, `LineSegment2`, `Circle2`, `Arc2`, `BoundingBox2`) with explicit unit binding.
- M2.1: Implement headless DXF LINE/CIRCLE/ARC import/export, unit conversion, layer/handle metadata, strict/permissive diagnostics, and planar geometry checks.
- M2.1: Verify an actual in-memory geometry model through DXF export, file readback, conversion and semantic comparison.
- M2.2: Add LWPOLYLINE and bulge handling.
- M2.3: Add drawing validation, preview/diff/apply and readback verification.
- Implement automated drawing validation (duplicate lines, overlapping segments, unclosed polylines).
- Implement preview/diff/apply and readback verification.

### M3 — Excel quantity exchange
*Status: PLANNED*
- Implement typed XLSX table read/write and quantity schedule generation.
- Document formula recalculation limitations and provide cached-value transparency.
- Validate totals against the shared project model.
- Add DXF + XLSX end-to-end evidence manifest.

### M4 — SAP2000 adapter
*Status: PLANNED*
- Complete the .NET 8 vs Python compatibility spike against the installed SAP2000 version on a Windows host.
- Implement a serialized Windows worker process with a versioned IPC protocol.
- Map a minimal typed structural model to SAP2000.
- Implement connect/status/version, model inspect, explicit units, basic geometry/properties/supports/loads, analysis, results, save/reopen verification.
- Add the version-scoped function evidence registry and tested beam workflow.
- Add approval gates for model mutations and application/session lifecycle.

### M5 — Reusable engineering workflows
*Status: PLANNED*
- Compose CAD, SAP2000, and Excel workflows.
- Add project templates, recipes, domain packs, and skills.
- Add stale-artifact detection and synchronized revision metadata.

### M6 — Hardening and release
*Status: PLANNED*
- Security review of adapter processes and filesystem boundaries.
- Reliability tests: timeouts, retries, idempotency, recovery, and application crashes.
- Cross-platform CI for the core and Windows integration tests for application adapters.
- Documentation, compatibility matrix, migration policy, and release packaging.

## 15. Definition of done

A feature is done only when:

- Its tool/adapter contract is typed, documented, and versioned.
- Units, side effects, permissions, and failure modes are explicit.
- It has deterministic tests and relevant integration/fixture tests.
- Preview/apply and revision preconditions are used where mutation is possible.
- Outputs are reopened/read back or otherwise independently verified.
- Logs and artifact manifests provide traceable evidence without leaking secrets.
- Failure, timeout, cancellation, and retry semantics are defined.
- Documentation and examples reflect actual tested behavior.
- No false engineering certification or unsupported compatibility claim is made.

## 16. Research links

- AutoCAD reference: https://github.com/U-C4N/Autocad-MCP
- SAP2000 workflow/API reference: https://github.com/fcocarrascob/Skills_SAP
- SAP2000 `sap2000-api` skill: https://github.com/fcocarrascob/Skills_SAP/blob/main/.claude/skills/sap2000-api/SKILL.md
- SAP2000 MCP server: https://github.com/fcocarrascob/Skills_SAP/tree/main/mcp_server
- CSI SAP2000 API features and supported languages: https://www.csiamerica.com/products/sap2000/features
- CSI SAP2000 enhancements / release history: https://www.csiamerica.com/products/sap2000/enhancements
- CSI OAPI knowledge-base note: https://web.wiki.csiamerica.com/wiki/spaces/kb/pages/2005484/OAPI
- MCP specification: https://modelcontextprotocol.io/specification
- Rust language: https://www.rust-lang.org/

---

**Status:** Architecture and reference plan. Implementation choices, API compatibility, and engineering workflows must be confirmed against the actual repository and installed application versions before coding.
