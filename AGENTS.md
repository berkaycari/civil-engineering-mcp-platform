# AGENTS.md — Civil Engineering MCP Platform

## 1. Project Identity

**Project:** Civil Engineering MCP Platform (CEMP)<br/>
**Repository:** `berkaycari/civil-engineering-mcp-platform`<br/>
**Primary Branch:** `main`<br/>
**Project Type:** General-purpose civil and structural engineering automation platform.

CEMP is a deterministic, auditable, and extensible engineering automation platform built around MCP (Model Context Protocol).

Its purpose is to connect engineering data, geometry, spreadsheets, CAD applications, and structural analysis software through a consistent typed domain model.

The long-term goal is to enable AI agents to perform controlled engineering workflows while preserving traceability, reproducibility, data integrity, and human approval.

CEMP is not merely a collection of MCP tools. It is a reusable engineering platform with strict boundaries between:

- Engineering domain logic.
- Geometry and file-format processing.
- Application adapters and workers.
- MCP interfaces.
- Project metadata, provenance, and artifact verification.

**Core principle: Engineering correctness and data integrity take priority over implementation speed or feature count.**

---

## 2. Mandatory Instruction Hierarchy

Before implementing any task, follow this order:

1. System and developer instructions.
2. Explicit instructions in the current user task.
3. This `AGENTS.md`.
4. `ROADMAP.md`.
5. Relevant Architecture Decision Records (ADRs).
6. Relevant architecture and milestone documentation.
7. Existing implementation and established code conventions.

The current user task may narrow or extend the scope of a milestone, but must not silently invalidate established safety requirements.

When instructions conflict, do not silently choose a destructive interpretation. Explain the conflict and preserve existing user data.

Do not assume that a roadmap status or an acceptance record proves that the implementation is correct. Verify the actual source code and tests.

---

## 3. Source of Truth and Repository Exploration

`ROADMAP.md` is the single source of truth for milestone status, implementation order, and planned scope.

Before every milestone:

1. Read the relevant section of `ROADMAP.md`.
2. Read the relevant ADRs and previous acceptance records.
3. Inspect the actual implementation rather than relying only on documentation.
4. Identify existing reusable APIs and tests.
5. Understand the dependency and crate boundaries.
6. Establish the smallest safe implementation plan.

Do not create alternative roadmaps or reintroduce obsolete project planning documents.

Important documentation locations:

- `ROADMAP.md` — milestone plan and current project status.
- `docs/adr/` — architectural decisions.
- `docs/milestones/` — implementation and acceptance evidence.
- `docs/architecture/` — system architecture and audits.

Update the relevant documentation when implementation scope, technical decisions, limitations, or milestone status changes.

Never mark a milestone `Completed` without implementation and verification evidence.

---

## 4. Architecture Principles

CEMP follows a Rust-first architecture with deterministic engineering logic.

Keep engineering domain logic independent from external application implementations.

### Existing core boundaries

| Crate / Application | Responsibility |
|---|---|
| `cemp-units` | Typed engineering quantities, dimensions, units, and engineering tables |
| `cemp-project` | Project identity, revisions, manifests, path safety, and artifact verification |
| `cemp-geometry` | Format-independent geometric entities, predicates, measurements, and validation |
| `cemp-dxf` | DXF import/export and DXF-specific workflows |
| `cemp-excel` | XLSX inspection, typed tables, quantity takeoff, and reporting |
| `cemp-adapter-api` | Shared application adapter contracts |
| `cemp-mcp` | MCP server, tool definitions, parameter schemas, and tool handlers |

Always inspect the actual workspace before assuming that a module, API, or capability exists.

### Core architecture rules

- Keep the domain model independent from AutoCAD, SAP2000, Excel, or other application APIs.
- Keep MCP handlers thin.
- Put reusable engineering logic in the appropriate domain crate.
- Avoid leaking third-party library types across public domain boundaries.
- Use typed request and response models.
- Prefer deterministic, explicit operations over implicit behavior.
- Keep platform-specific application integration behind adapter or worker boundaries.
- Avoid unnecessary abstractions, empty crates, and speculative infrastructure.

Rust is the primary deterministic core language. Python and C# may be used for isolated application workers when justified by integration requirements.

Do not force every component into Rust when a well-isolated platform-specific worker is more appropriate.

---

## 5. Engineering Correctness and Data Integrity

CEMP handles engineering data. Numerical correctness and traceability are mandatory.

### Units and dimensions

- Use the existing typed quantity and unit abstractions.
- Never mix mass and force.
- Never assume two numerically equal values have compatible dimensions.
- Check dimensional compatibility before arithmetic or reconciliation.
- Use checked arithmetic for new engineering calculations.
- Validate finite values and reject NaN and infinity where engineering values are expected.
- Make rounding explicit and treat it as presentation behavior unless otherwise specified.
- Do not introduce unchecked calculations into validated engineering workflows.

Do not bypass existing checked APIs merely because legacy arithmetic operators are available.

### Provenance and traceability

Engineering calculations and generated artifacts should preserve, when applicable:

- Project ID.
- Project revision.
- Element identity.
- Source entity or handle.
- Source coordinates.
- Unit and dimension information.
- Calculation input values.
- Validation diagnostics.
- Artifact SHA-256 and file size.

Reject stale, missing, invalid, or mismatched source data rather than silently accepting it.

### Reconciliation

- Verify physical dimensions before comparing quantities.
- Use explicit and documented absolute/relative tolerances where applicable.
- Do not use arbitrary floating-point equality for engineering reconciliation.
- Report missing independent totals and invalid values explicitly.
- Never silently discard unsupported inputs.

### Engineering responsibility

CEMP does not claim professional engineering certification or guarantee structural safety.

Engineering outputs requiring professional judgment must remain subject to independent engineering review.

---

## 6. Geometry and DXF Rules

`cemp-geometry` must remain independent of DXF-specific data structures.

`cemp-dxf` owns DXF parsing, conversion, diagnostics, and serialization.

### Supported geometry

Inspect the current implementation before extending supported geometry. Existing support includes bounded planar geometry such as:

- Points, vectors, line segments.
- Circles and arcs.
- Polylines.
- Directed bulge arcs.
- Geometric intersections and measurements.
- Geometry validation and diagnostics.

### Important restrictions

- Do not silently flatten non-planar or 3D geometry.
- Do not silently discard unsupported DXF entities.
- Do not assume OCS/UCS transformations are supported.
- Preserve open/closed polyline state and directed arc semantics.
- Use scale-aware geometric tolerances.
- Distinguish point intersections, overlaps, coincidence, and disjoint geometry.
- Report unsupported features explicitly.

### DXF implementation reference

The approved reference repository is:

`https://github.com/U-C4N/AutoCAD-MCP`

Do not substitute `Beimingi/AutoCAD-MCP` or another AutoCAD MCP repository as the project's reference.

M2.1 selected the MIT-licensed `dxf` crate, version `0.6.2`, encapsulated inside `cemp-dxf`.

Do not introduce another DXF library without evaluating the existing architecture and obtaining explicit approval for material licensing or architecture changes.

---

## 7. Excel and Spreadsheet Rules

Excel integration must use the existing `cemp-excel` and `cemp-units` architecture.

Current library boundary:

- `calamine` for XLSX inspection and reading.
- `rust_xlsxwriter` for workbook creation.
- Typed `EngineeringTable` mapping for engineering data.

### Critical restrictions

- Formula evaluation and recalculation are not supported unless explicitly implemented in a future milestone.
- Never claim cached formula values are freshly calculated.
- Do not expose arbitrary spreadsheet scripts or code execution.
- Do not silently destroy formulas, styles, macros, external links, charts, or unsupported workbook features.
- Reject unsafe updates rather than risking user data.
- Preserve typed cells, units, row IDs, source coordinates, and provenance.

### Workbook mutations

All consequential workbook modifications must follow:

1. Validate input and workspace path.
2. Create a read-only preview.
3. Bind approval to the intended operation and expected file/project state.
4. Require explicit approval.
5. Check project revision and current file hash.
6. Write to a safe exclusive temporary file.
7. Reopen and semantically verify the output.
8. Perform controlled replacement.
9. Update artifact manifest consistently.
10. Preserve backups and recovery artifacts until the transaction is safely committed.

Manifest and workbook state must remain consistent.

A cleanup warning after a successful commit must not incorrectly roll back an already committed transaction.

Failure to inspect, parse, preserve, or verify a workbook must not produce a successful update.

---

## 8. Project, Manifest, and Filesystem Safety

The project system is responsible for project identity, revision management, and artifact evidence.

Use existing APIs from `cemp-project` wherever possible.

### Workspace path safety

- Only allow workspace-contained relative paths for file operations.
- Reject absolute paths and traversal paths.
- Preserve existing symlink and Windows junction containment protections.
- Do not assume a string-level path check is sufficient.
- Revalidate paths near consequential filesystem operations.
- Do not claim race-free OS-level protection when only canonical path checks are implemented.

### Artifact integrity

Generated artifacts should be registered with:

- Correct artifact type.
- Relative workspace path.
- SHA-256 hash.
- File size.
- Source project revision.
- Freshness status.

Never register a file before it has been successfully written and verified.

Use the existing manifest verification system rather than creating a competing artifact registry.

### Transactions and recovery

Follow the hardened transaction patterns already implemented in M2.4.1/M2.4.2 and M3.4.1.

- Exclusive temporary files.
- Collision protection.
- Explicit replacement strategies.
- Backup and recovery handling.
- Checked restoration results.
- Deterministic failure-injection tests.
- Explicit transaction outcomes.

Never ignore a rollback or restoration error.

Never delete the only remaining copy of a user's original data.

Do not describe a multi-file filesystem workflow as globally atomic unless the implementation genuinely guarantees that property.

---

## 9. MCP Tool Design and Security

MCP tools are the controlled interface between AI agents and engineering capabilities.

### Tool design

- Use typed DTOs and JSON Schema-compatible parameters.
- Keep handlers small and predictable.
- Use structured JSON outputs and explicit diagnostics.
- Bound large responses and resource-intensive operations.
- Validate all inputs before performing mutations.
- Return clear errors and transaction states.
- Preserve backward compatibility unless the task explicitly requires an API change.

### Security restrictions

Never introduce:

- Arbitrary shell execution.
- Python `exec` or `eval`.
- Arbitrary code execution tools.
- Unrestricted spreadsheet scripts.
- Unbounded application API calls.
- Uncontrolled process spawning.
- Silent overwrites of user files.

All consequential mutations require explicit authorization, revision checks, and verification.

Do not expose capabilities that have not actually been implemented.

For example, detecting that AutoCAD or SAP2000 is installed does not mean CEMP has a working native integration.

---

## 10. AutoCAD and SAP2000 Integration Boundaries

### AutoCAD

The long-term integration direction is a native C#/.NET Windows worker behind the shared adapter contract.

Headless DXF operations remain the default for supported capabilities.

Use the approved reference:

`https://github.com/U-C4N/AutoCAD-MCP`

Do not couple the engineering domain model to AutoCAD-specific types.

### SAP2000

The approved research reference is:

`https://github.com/fcocarrascob/Skills_SAP`

The preferred initial integration direction is to evaluate a C#/.NET 8 worker using CSI OAPI. Python `comtypes` may be considered where installation or API compatibility makes it more appropriate.

Do not copy unsafe generic `run_sap_script` patterns that expose arbitrary Python execution.

Prioritize small, typed, verifiable engineering operations instead of attempting to mirror the complete external API.

### Licensing

Before introducing dependencies or copying implementation code:

- Inspect the license.
- Confirm compatibility with the repository's licensing policy.
- Preserve required copyright and license notices.
- Document material architectural or licensing decisions.

The repository has previously preferred MIT-compatible dependencies.

Do not introduce dependencies with materially different licensing implications without explicit approval.

---

## 11. Git Workflow — Mandatory

**This repository uses `main` only.**

The operator explicitly requires direct development on `main`.

### Never

- Create feature branches.
- Create pull requests.
- Merge branches.
- Force-push.
- Reset or discard user changes without permission.
- Stash user changes without permission.
- Rewrite published history.

### Before every milestone

Run:

```bash
git status --short --branch
git branch --show-current
git fetch origin
git pull --ff-only origin main
```

Confirm that:

- The active branch is `main`.
- The working tree is understood.
- Local history can fast-forward from `origin/main`.
- No unexpected user modifications will be overwritten.

If the working tree contains user changes, preserve them.

If local history diverges or the repository state is unexpected, stop and report the problem. Do not attempt destructive recovery.

### After implementation

1. Review the complete diff.
2. Run required tests and quality checks.
3. Update documentation.
4. Commit directly to `main`.
5. Push to `origin/main`.
6. Fetch the latest remote state.
7. Verify the local and remote commit SHA values match.
8. Verify the working tree is clean.

Useful final checks:

```bash
git status --short --branch
git rev-parse HEAD
git rev-parse origin/main
git diff --check
```

Never claim the push succeeded without verifying it.

---

## 12. Mandatory Quality Gates

### Practical Build and Validation Policy Across Phases

To preserve disk storage and prevent unnecessary compilation overhead during iterative development, follow a tiered validation policy:

1. **Inner Development Loop (Iterative Fixes & Coding):**
   - Run `cargo check --workspace --all-targets` for fast syntax and type feedback.
   - Run targeted tests for the specific crate or integration test being edited:
     ```bash
     cargo test -p <affected_crate>
     # or for a specific integration test:
     cargo test -p <affected_crate> --test <test_name>
     ```
   - **Do not run full release tests after every small implementation change.** Release profile compiles an entirely separate artifact graph and duplicates binaries and libraries, generating significant storage churn.

2. **Pre-Commit Verification:**
   - Run workspace debug tests and linter before staging commits:
     ```bash
     cargo fmt --check
     cargo clippy --workspace --all-targets -- -D warnings
     cargo test --workspace --all-targets
     ```

3. **Final Milestone Acceptance Gate:**
   - The full quality gate including release testing remains **strictly mandatory** before completing any milestone or pushing the final milestone commit.

### Full Quality Gate (Mandatory for Milestone Completion)

Unless a task explicitly justifies a narrower scope, run:

```bash
cargo fmt --check
cargo check --workspace --all-targets
cargo test --workspace --all-targets
cargo test --workspace --release
cargo clippy --workspace --all-targets -- -D warnings
git diff --check
```

For significant features, also include:

- Unit tests.
- Integration tests.
- Negative and invalid-input tests.
- Failure-injection tests for filesystem transactions.
- Regression tests for existing behavior.
- Cross-platform compatibility checks where applicable.

Do not rely only on successful compilation.

Do not remove, weaken, skip, or rewrite existing tests merely to make a milestone pass.

If a test must be platform-conditionally skipped, explain the limitation explicitly. Do not report a skipped test as a successful platform verification.

### CI reporting

Distinguish between:

- Local tests passed.
- GitHub Actions passed.
- GitHub Actions failed.
- GitHub Actions still running.
- CI status unavailable or not independently verified.

Never claim that all platforms passed without evidence.

---

## 13. Implementation Strategy

Prefer narrow, incremental, testable changes.

For each task:

1. Inspect existing implementation.
2. Identify the actual failure or missing capability.
3. Reuse existing typed models and APIs.
4. Define acceptance criteria.
5. Implement the smallest correct change.
6. Add regression tests.
7. Run quality gates.
8. Update documentation.
9. Review the final diff for unintended changes.
10. Commit, push, and verify.

### Avoid

- Unrequested refactoring.
- Premature generic frameworks.
- Unnecessary dependencies.
- Duplicate domain models.
- Duplicate unit systems.
- Duplicate manifest systems.
- Empty placeholder crates.
- Speculative future functionality.
- Large rewrites of already working milestones.

Do not expand the task into future milestones unless explicitly instructed.

When a feature cannot be implemented safely within the available architecture, explain the blocker and provide a bounded alternative instead of pretending it is complete.

---

## 14. Documentation and Acceptance Records

Repository source code and technical documentation should normally be written in English.

Use consistent naming and terminology across code, tests, ADRs, and acceptance records.

Every completed milestone should have an acceptance record under:

`docs/milestones/`

An acceptance record must distinguish:

- Implemented capabilities.
- Actual test coverage.
- Quality gate results.
- CI verification.
- Known limitations.
- Deferred functionality.
- Commit evidence.

Do not describe intended behavior as implemented behavior.

Do not claim preservation, atomicity, determinism, security, or engineering validation unless these properties are supported by implementation and tests.

Keep `ROADMAP.md` synchronized with actual repository status.

---

## 15. Communication and Task Prompts

The project operator normally communicates in Turkish.

Follow these communication preferences:

- When preparing implementation prompts for coding agents, write them entirely in English unless explicitly requested otherwise.
- Keep task prompts specific, structured, and bounded.
- State the target milestone, repository, and relevant files.
- Include architecture constraints and acceptance criteria.
- Include mandatory Git workflow and quality gates.
- Avoid redundant explanations and unnecessary verbosity.
- In progress reports and final summaries, Turkish is preferred when the operator communicates in Turkish.
- Clearly distinguish completed work from assumptions, limitations, and unverified claims.

Do not repeatedly ask for information already established in this file or the repository.

Do not claim to perform background work. Complete the requested work within the current execution.

---

## 16. Final Engineering Principles

Every implementation decision should respect these principles:

1. **Correctness over speed.**
2. **Data preservation over convenience.**
3. **Determinism over implicit behavior.**
4. **Typed engineering models over unvalidated values.**
5. **Traceability over opaque automation.**
6. **Explicit approval over uncontrolled mutation.**
7. **Recoverability over optimistic success.**
8. **Small verified implementations over large speculative rewrites.**
9. **Cross-platform design without pretending platform limitations do not exist.**
10. **Honest acceptance claims backed by source code and tests.**

CEMP should become a dependable engineering automation platform, not simply an AI wrapper around external engineering applications.

Every new capability must strengthen that objective.

## 17. Local Graphify Knowledge Graph

CEMP uses Graphify as an optional, local-only codebase knowledge graph.

### Purpose

Use Graphify to understand:

- Cross-crate dependencies.
- Function and module relationships.
- MCP tool handlers and their domain implementations.
- Data flow between project, geometry, DXF, Excel, and units.
- Existing reusable APIs before implementing new functionality.
- Architectural impact of proposed changes.

### Mandatory Usage

When the Graphify CLI and a valid local graph are available:

1. Prefer scoped `graphify query` calls before broad source-code searches.
2. Use `graphify explain` to inspect important symbols.
3. Use `graphify path` to trace relationships between components.
4. Read only the relevant source files identified by graph queries.
5. Verify important findings against the actual source code and tests.

Useful commands:

```bash
graphify query "How does this MCP tool connect to the domain layer?"
graphify explain "EngineeringTable"
graphify path "EngineeringTable" "cemp_excel_table_apply"
graphify update .
```

### Freshness and Correctness

- Never trust a stale or missing graph as authoritative.
- After `git pull` or meaningful source changes, refresh the graph with `graphify update .`.
- Do not assume that inferred edges are confirmed implementation facts.
- Distinguish `EXTRACTED` relationships from `INFERRED` relationships.
- Verify relevant source files before changing code.
- Use tests and implementation as the final source of truth.
- Do not use Graphify output as a replacement for reading security-critical transaction, filesystem, or engineering calculation code.

### Scope

- Focus the initial graph on source code using code-only extraction.
- Keep the graph local to the developer's machine.
- Do not upload graph outputs to external services.
- Do not add Graphify graph files, generated reports, or local skill copies to Git.
- Do not install automatic Git hooks without explicit approval.

Local Graphify output directory:

`graphify-out/`

### Fallback

If Graphify is unavailable, its graph is stale, or a query cannot answer the task, continue with normal repository exploration.

Never block implementation solely because Graphify is unavailable.

Graphify is an acceleration and navigation tool, not a replacement for engineering review or source-level verification.