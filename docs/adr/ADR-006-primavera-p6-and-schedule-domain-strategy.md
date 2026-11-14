# ADR-006: Primavera P6 Integration & Canonical Schedule Domain Strategy

**Status:** Proposed (M7 Architecture Baseline)  
**Date:** 2026-11-14  
**Target:** M7 — Primavera P6 Integration & Deterministic CPM Scheduling  

---

## 1. Context

CEMP requires a deterministic, vendor-neutral project scheduling, Critical Path Method (CPM), and budget/cash-flow subsystem supporting Primavera P6 interoperability (XER and PMXML) and structured schedule extraction workflows (e.g., engineering exam/assignment PDFs, BOQ schedules, and project plans).

Prior to this revision, `M7` was assigned to CSI SAP2000 integration and `M8` to the Python Engineering Worker Runtime. Project priorities now require:

1. Completing M6.8 (RFEM 6.16 provenance and final acceptance) as Priority 1.
2. Delivering Primavera P6 & deterministic CPM scheduling as **M7** without blocking on Python worker infrastructure.
3. Retaining **M8 — Python Engineering Worker Runtime (Parametric Modeling & Scientific Stack)** with its original scope, independent of M7.
4. Deferring CSI SAP2000 (`M9`) and CSI ETABS (`M10`) to follow M8.

---

## 2. Decisions

### 2.1 Rust-First Scheduling Core (`crates/cemp-schedule`)

- **Decision:** Implement the Canonical Schedule Domain Model, Calendar Engine, Deterministic CPM Engine, Budget/Cash-Flow Engine, and XER/PMXML parsers/writers in a dedicated Rust core crate `crates/cemp-schedule` (reusing `cemp-units`, `cemp-project`, and `cemp-adapter-api` patterns).
- **Rationale:**
  - Keeps CPM math, calendar arithmetic, and file-format validation deterministic, cross-platform, fast, and offline-testable.
  - Eliminates any dependency on `M8` (Python Engineering Worker Runtime).
  - Isolates scheduling domain types from `cemp-structural` (finite element analysis) while allowing both domains to register artifacts under the same `cemp-project` `ArtifactManifest`, `project_id`, and `project_revision`.

### 2.2 Four-Layer Architecture

1. **Layer 1 — Unified MCP Tool Layer (`apps/cemp-mcp`):** Thin, typed MCP tool handlers (`cemp_schedule_*`) insulated from Primavera-specific formats so future adapters (e.g., MS Project) reuse the same tool surface.
2. **Layer 2 — Canonical Schedule Domain Model (`cemp-schedule`):** Software-independent entities (`Project`, `WBS`, `Activity`, `Dependency`, `Calendar`, `Resource`/`Cost`, `CPMResult`, `ScheduleConstraint`). Vendor-specific fields live in typed adapter extension maps rather than polluting core fields.
3. **Layer 3 — Deterministic CPM, Calendar & Cash-Flow Engines (`cemp-schedule`):** Pure Rust graph validation, forward/backward pass, float analysis, multi-calendar date/time arithmetic using deterministic integer tick/minute internal representation (no floating-point schedule drift), and budget/S-curve computation.
4. **Layer 4 — Primavera File Adapters (`cemp-schedule`):** Non-destructive XER and PMXML read/write adapters with strict structural, foreign-key, encoding, and schema validation.

### 2.3 Strict LLM Authority Boundary & Human Review Gate

- **Decision:** The LLM/client extracts and structures unstructured sources (such as PDFs) into the Canonical Schedule Model with source provenance (`page`, `table`, `row`) and explicit uncertainty flags. CEMP's Rust core owns all validation, CPM math, float calculation, and cash-flow generation.
- **PDF Parsing Boundary:** `cemp-schedule` must **not** depend on a PDF OCR engine. If native PDF ingestion is ever added later, it belongs in a separate ingestion adapter.
- **Human Review Gate:** Ambiguous, missing, or conflicting extracted values (e.g., unreadable duration, missing activity code, unknown budget, conflicting dates) must be surfaced for human preview and explicit approval before generating final Primavera export files. Unknown cost is never silently coerced to `0`.

### 2.4 File-Based Integration First (XER & PMXML); Live P6 Deferred

- **Decision:** M7 targets non-destructive, file-based XER and PMXML interoperability with SHA-256 hashing and revision binding. Direct P6 GUI automation or direct SQL database writes are **out of scope** for M7.
- **Future Extensibility:** If live Primavera P6 EPPM REST API, P6 SDK, or COM/desktop automation is pursued later, it will be added as a separate adapter (potentially leveraging the `M8` Python worker runtime or a dedicated `.NET`/REST adapter) behind the same `cemp-adapter-api` contract and explicit human approval gates.

### 2.5 Domain & Verification Separation

- **Decision:** Schedule verification (`validate_schedule_model`, `read_and_audit_schedule`) is strictly separate from structural engineering verification (`cemp_structural_verify`, `CHK-01`..`CHK-16`). Schedule models must not introduce dependencies on `cemp-structural` or `cemp-dask`.

---

## 3. Consequences

- **Positive:**
  - M7 can begin immediately after M6.8 without waiting for M8.
  - All CPM and cash-flow calculations are 100% deterministic, auditable, and cross-platform.
  - Existing RFEM (`M6`) and future SAP2000/ETABS (`M9`/`M10`) structural models remain cleanly decoupled from scheduling.
- **Constraints & Trade-offs:**
  - Template-based XER export improves compatibility but does not by itself guarantee 100% version compatibility across all P6 releases; real P6 import/export round-trip smoke tests are required for live compatibility claims.
  - Synthetic tests alone cannot be reported as live Primavera P6 acceptance.

---

## 4. Unresolved Technical Decisions (To Be Closed During M7.1–M7.6)

1. **Target P6 Version & Clean XER Base Template:** Exact Primavera P6 Professional / EPPM version(s) available for live import/export verification and clean template extraction.
2. **PMXML Schema Version:** Official Primavera PMXML XSD version(s) to target and embed for offline schema validation.
3. **Internal Duration Tick Resolution:** Exact integer representation (e.g., integer minutes `i64` vs fixed-point seconds) for calendar working-time intervals and sub-day durations.
4. **Currency & FX Provenance:** Whether multi-currency conversion uses explicit per-project FX tables with source/date metadata or single-currency enforcement per schedule export.
5. **Schedule Comparison Matching Policy:** Deterministic vs fuzzy matching heuristics and ambiguity reporting when `Activity ID` changes between baseline and current schedules in `compare_schedules`.
6. **Future Live P6 Adapter Path:** Evaluation of P6 EPPM REST API vs SDK/COM if live integration is requested post-M7.
