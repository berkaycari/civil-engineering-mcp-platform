# Primavera P6 Integration & Deterministic CPM Scheduling Architecture (M7)

**Status:** Planned (`M7`)  
**Related ADR:** [ADR-006: Primavera P6 Integration & Canonical Schedule Domain Strategy](../adr/ADR-006-primavera-p6-and-schedule-domain-strategy.md)  
**Milestone Plan:** [M7 Primavera P6 Milestone Plan](../milestones/primavera-p6-milestone-plan-m7.md)<br>

---

## 1. Purpose & Core Principle

M7 equips CEMP with a vendor-neutral project scheduling, Critical Path Method (CPM), and budget/cash-flow subsystem supporting Primavera P6 interoperability (`XER` and `PMXML`).

**Core Authority Boundary:**

> **LLM understands and extracts structured inputs. CEMP validates and deterministically computes CPM, floats, calendars, and cash flow. Primavera P6 imports, displays, and manages the verified schedule.**

The LLM is **never** the authority for CPM dates, floats, critical paths, or financial totals.

---

## 2. Four-Layer Architecture & Workspace Placement

```mermaid
flowchart TD
    subgraph ClientLayer["AI Agent / Client"]
        LLM["LLM / Client (e.g., PDF Extraction + Provenance)"]
    end

    subgraph Layer1["Layer 1: Unified MCP Tool Layer (apps/cemp-mcp)"]
        Tools["cemp_schedule_* MCP Tools (build, validate, export, audit, what-if, compare)"]
    end

    subgraph Layer2["Layer 2: Canonical Schedule Domain Model (crates/cemp-schedule)"]
        Model["Project, WBS, Activity, Dependency, Calendar, Resource/Cost, CPMResult, Constraints"]
        Extensions["Vendor Extension Bags (P6 / future MS Project)"]
    end

    subgraph Layer3["Layer 3: Deterministic Engines (crates/cemp-schedule)"]
        Graph["DAG & Reference Validator"]
        Calendar["Calendar & Integer-Tick Time Engine"]
        CPM["Forward/Backward Pass & Float Engine"]
        Budget["Budget & Cash Flow / S-Curve Engine"]
    end

    subgraph Layer4["Layer 4: File Adapters & Project Manifest (crates/cemp-schedule + cemp-project)"]
        XER["XER Read/Write Adapter"]
        PMXML["PMXML Read/Write Adapter"]
        Manifest["cemp-project Manifest (SHA-256, Revision Binding)"]
    end

    LLM -->|"Structured Schedule + Provenance + Review Gate"| Tools
    Tools --> Model
    Model --> Extensions
    Model --> Graph
    Graph --> Calendar
    Calendar --> CPM
    CPM --> Budget
    Model --> XER
    Model --> PMXML
    XER --> Manifest
    PMXML --> Manifest
```

### Workspace Placement & Dependencies

- **`crates/cemp-schedule`** (new Rust crate in M7):
  - Owns the Canonical Schedule Domain Model, Calendar Engine, Deterministic CPM Engine, Budget/Cash-Flow Engine, and XER/PMXML adapters.
  - Reuses `cemp-units` (time/currency/quantity abstractions where applicable), `cemp-project` (project identity, revisions, workspace path containment, manifest registration), and `cemp-adapter-api` (verification levels & contract patterns).
  - Has **zero dependency** on `cemp-structural`, `cemp-dask`, PDF OCR libraries, or `M8` (Python Engineering Worker Runtime).
- **`crates/cemp-project`**:
  - Links schedule artifacts (`XER`, `PMXML`, canonical schedule JSON, audit reports) under the same `project_id` and `project_revision` in `ArtifactManifest` without mixing schedule domain types with structural FEM types.
- **`apps/cemp-mcp`**:
  - Exposes thin, typed MCP tool handlers routing to `cemp-schedule` and `cemp-project`.

---

## 3. Canonical Schedule Domain Model

Designed to be vendor-neutral (supporting Primavera P6 in M7 and future MS Project adapters without core schema pollution). Software-specific metadata resides in typed `adapter_extensions` maps.

| Entity | Core Fields |
|---|---|
| **Project** | `project_id`, `project_name`, `project_start_date`, `project_finish_date`, `data_date` / `status_date`, `default_calendar_id`, `base_currency`, `time_zone`, `scheduling_mode` |
| **WBS** | `wbs_id`, `wbs_code`, `wbs_name`, `parent_wbs_id` |
| **Activity** | `activity_id`, `activity_code`, `activity_name`, `wbs_id`, `activity_type`, `original_duration`, `remaining_duration`, `actual_duration`, `actual_start`, `actual_finish`, `planned_start`, `planned_finish`, `percent_complete`, `percent_complete_type`, `calendar_id`, `budgeted_cost`, `actual_cost`, `remaining_cost` |
| **Dependency** | `predecessor_activity_id`, `successor_activity_id`, `relationship_type` (`FS` \| `SS` \| `FF` \| `SF`), `lag_lead`, `lag_calendar_basis` |
| **Calendar** | `calendar_id`, `calendar_name`, `working_days`, `working_time_intervals`, `holidays`, `exceptions`, `calendar_type`, `time_zone` |
| **Resource / Cost** | `resource_id`, `resource_name`, `resource_type`, `unit`, `unit_cost`, `currency`, `activity_assignment`, `planned_units`, `actual_units`, `remaining_units`, `cost_account` |
| **CPM Result** | `es`, `ef`, `ls`, `lf`, `total_float`, `free_float`, `is_critical`, `critical_path_id`, `calculated_project_finish` |
| **Schedule Constraint** | `constraint_type`, `constraint_date`, `constraint_source` |

---

## 4. Deterministic CPM & Calendar Engine

### 4.1 Graph Validation (Fail-Closed)
- Activity ID uniqueness.
- Dangling dependency detection (missing predecessor or successor IDs).
- Circular dependency detection and explicit cycle reporting.
- Strict DAG verification.
- Multi-start and multi-finish activity handling.
- Disconnected (open-ended) activity reporting.

### 4.2 Forward Pass, Backward Pass & Float Analysis
- **Forward Pass:** Computes Early Start (`ES`) and Early Finish (`EF`) across `FS`, `SS`, `FF`, `SF` relationships, positive/negative lag, and activity/lag calendars.
- **Backward Pass:** Computes Late Start (`LS`) and Late Finish (`LF`) bounded by calculated or imposed project finish dates and schedule constraints.
- **Float Analysis:**
  - `Total Float = LS - ES` evaluated under working-calendar semantics (not naive calendar-day subtraction).
  - `Free Float` evaluated against the earliest start constraints imposed by **all** successor relationships (`FS`/`SS`/`FF`/`SF` with lags), not simple date subtraction.
  - Configurable critical path threshold (default `Total Float <= 0`).
  - Supports multiple critical paths, negative float detection, and extensibility to near-critical reporting.
  - Negative lag (lead) triggers explicit validation warnings/reporting.

### 4.3 Calendar & Time Precision
- Supports 5-day, 6-day, and 7-day workweeks, official holidays, special working-day exceptions, activity-specific calendars, project default calendars, and explicit working-time intervals.
- Distinguishes **working days** from **calendar days** and defines explicit `lag_calendar_basis` (predecessor calendar, successor calendar, project default, or 24-hour calendar).
- Uses an **integer internal time representation** (e.g., integer minutes/ticks) and explicit timezone handling to prevent floating-point drift and silent scheduling discrepancies. Designed to accommodate sub-day (hour/minute) durations cleanly.

---

## 5. Budget & Cash Flow Engine

- Decoupled from CPM solver internals while referencing the shared Canonical Schedule Model and computed `ES`/`EF`/`LS`/`LF` intervals.
- Supports:
  - Activity-level fixed budgets and resource-based costs (`unit_cost * quantity`).
  - Planned, actual, and remaining cost tracking plus total project budget.
  - Explicit currency and documented FX rate/source metadata (never silent currency mixing).
  - Daily, weekly, and monthly cost distributions, cumulative cost, and S-curve series.
  - Separate **Early Start** and **Late Start** cash-flow scenarios.
- **Distribution Extensibility:** Initial implementation uses linear distribution across activity working intervals, structured around a distribution strategy trait to support future front-loaded, back-loaded, and manual curves.
- **Missing Cost Semantics:** Missing/unknown cost is **never** silently coerced to `0.0`. Zero-budget activities must be explicitly declared; unknown budgets are flagged for human review.

---

## 6. PDF-to-Schedule Workflow & Human Review Gate

1. **Client / LLM Extraction:** Reads PDF text/tables, extracts activities, codes, durations, budgets, predecessors/successors, relationship types (`FS`/`SS`/`FF`/`SF`), lags, start date, WBS, and calendars. Every extracted item carries source provenance (`pdf_page`, `table_id`, `row_index`) and explicit ambiguity/missing flags.
2. **CEMP Validation & Calculation:** `cemp-schedule` validates schema, references, DAG integrity, calendars, and budgets, then computes deterministic CPM and cash-flow previews.
3. **Mandatory Human Review Gate:** Any ambiguity (unreadable duration, ambiguous dependency, missing activity code, unexplained budget, conflicting dates) is surfaced in the preview report. **Final Primavera export (`XER`/`PMXML`) is blocked until human review/approval is recorded.**
4. **Architectural Boundary:** `cemp-schedule` has zero dependency on PDF OCR/parsing engines; MCP tools accept structured, verifiable Schedule Models.

---

## 7. File Adapter Architecture (`XER` & `PMXML`)

### 7.1 XER Read & Write
- **Read Adapter:** Parses `PROJECT`, `PROJWBS`, `TASK`, `TASKPRED`, `TASKRSRC`, `CALENDAR`, `UDF`, and required reference tables into the Canonical Schedule Model; reports missing tables, broken foreign keys, encoding issues, and malformed records.
- **Write Adapter:** Evaluates starting from a clean, version-matched Primavera P6 base template rather than synthesizing arbitrary headers from scratch, while **explicitly validating** all required tables, primary/foreign keys, date formats, character encoding, delimiters, WBS hierarchy, `TASKPRED` links, calendar links, and resource/cost assignments.
  - *Caveat:* A base template alone does not guarantee 100% P6 version compatibility; live P6 import and export-readback verification is required before claiming live version support.

### 7.2 PMXML Read & Write
- Targets official Primavera PMXML schema compatibility with XSD validation, explicit encoding, WBS/Activity/Calendar/Relationship/Cost mappings, and round-trip verification.

### 7.3 Non-Destructive Export & Provenance
- Never overwrites original user files; every export creates a new versioned file.
- Tracks export revision, source model revision, and SHA-256 digest in `cemp-project` manifest.
- *Integrity Note:* SHA-256 proves file integrity and revision binding; it does **not** by itself certify engineering/schedule correctness.

---

## 8. Unified MCP Tool Set

| Proposed MCP Tool | Purpose |
|---|---|
| `build_and_calculate_schedule` (`cemp_schedule_build_and_calculate`) | Validates canonical input, checks cycles, runs deterministic CPM, computes budget & S-curve cash flow. |
| `validate_schedule_model` (`cemp_schedule_validate`) | Schema, reference, dependency, calendar, budget, and ambiguity validation report. |
| `export_primavera_file` (`cemp_schedule_export`) | Non-destructive XER/PMXML export with reference checks, SHA-256, and approval gate. |
| `read_and_audit_schedule` (`cemp_schedule_audit`) | Reads XER/PMXML, converts to canonical model, audits dangling logic, cycles, negative/high float, open ends. |
| `simulate_what_if_scenario` (`cemp_schedule_simulate_what_if`) | Dry-run copy simulation for duration/relationship/delay/budget changes and finish-date delta (original immutable). |
| `compare_schedules` (`cemp_schedule_compare`) | Baseline vs current comparison (dates, durations, budget variance, critical path/float shifts, added/removed activities, WBS diffs, ID-change ambiguity reporting). |

---

## 9. Security, Provenance & M8 Relationship

- **Security:** Workspace-contained paths only (no path traversal), bounded file sizes, fail-closed validation, non-destructive exports, and mandatory human approval before deliverable export.
- **Offline Testability:** All CPM, calendar, budget, XER/PMXML parsing, and MCP contract tests run deterministically offline without a Primavera P6 installation.
- **M8 Independence:** M7 does **not** depend on `M8` (Python Engineering Worker Runtime). If a future live P6 REST/SDK/COM adapter requires Python isolation, it can optionally leverage the M8 worker runtime without altering M7's Rust core.
