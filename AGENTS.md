# AGENTS.md — CEMP

## 1. Project Principles

**CEMP (Civil Engineering MCP Platform)** is a Rust-first, extensible civil and structural engineering automation platform.

Its goal is to connect engineering data, geometry, CAD applications, spreadsheets, and structural analysis software through deterministic, typed, and auditable workflows.

Core principles:

- Engineering correctness over implementation speed.
- Data integrity over convenience.
- Deterministic behavior over implicit operations.
- Typed engineering models over unvalidated values.
- Traceability and recoverability over optimistic success.
- Small verified implementations over speculative infrastructure.

## 2. Source of Truth

Use the following order when making implementation decisions:

1. Current user instructions.
2. `AGENTS.md` — permanent project rules.
3. `ROADMAP.md` — milestone scope, order, and status.
4. Relevant ADRs — accepted architectural decisions.
5. Milestone acceptance records.
6. Actual source code and tests.

Before starting a task:

- Inspect Git status and current HEAD.
- Read the relevant ROADMAP section and ADRs.
- Inspect existing implementations and tests.
- Identify reusable APIs and dependencies.
- Check the Graphify knowledge graph when available.

Never trust documentation alone. Verify important claims against source code and executable tests.

Update ROADMAP, ADRs, and acceptance records when implementation or architectural decisions require it.

Never mark a milestone complete without evidence.

## 3. Architecture and Code Boundaries

CEMP is Rust-first, not Rust-only.

- **Rust:** engineering domain logic, units, geometry, project data, validation, manifests, and MCP interfaces.
- **C#:** native Windows application integration when required, especially AutoCAD .NET.
- **Python:** isolated application integration or automation where technically justified.

Keep domain logic independent from external application APIs.

Existing responsibility boundaries include:

- `cemp-units`: typed engineering quantities and dimensions.
- `cemp-project`: project identity, revisions, manifests, and artifact integrity.
- `cemp-geometry`: format-independent geometry.
- `cemp-dxf`: DXF parsing and serialization.
- `cemp-excel`: spreadsheet inspection and reporting.
- `cemp-adapter-api`: shared adapter contracts.
- `cemp-mcp`: MCP tools and handlers.

Inspect the actual workspace before assuming these APIs or capabilities exist.

Rules:

- Keep MCP handlers thin.
- Reuse existing typed models.
- Keep application-specific code behind adapter or worker boundaries.
- Avoid duplicate domain logic, unit systems, and manifest systems.
- Avoid unnecessary dependencies, empty modules, and premature abstractions.
- Preserve public interfaces unless a documented change is necessary.

## 4. Engineering and Data Safety

Engineering data must be dimensionally correct, traceable, and validated.

- Reuse existing typed unit and quantity abstractions.
- Never mix incompatible dimensions.
- Reject NaN, infinity, invalid values, and unsupported inputs where appropriate.
- Make coordinate systems and unit interpretations explicit.
- Never silently flatten unsupported geometry or discard data.
- Use documented tolerances for geometric and numerical comparisons.
- Preserve project ID, revision, element identity, source information, and provenance where applicable.
- Reject stale or mismatched source data.

For file and artifact operations:

- Preserve original user data.
- Use workspace-contained paths and existing path-safety APIs.
- Use temporary files, verification, and recovery mechanisms for consequential updates.
- Verify generated artifacts before registering them in manifests.
- Do not claim global atomicity unless it is actually guaranteed.

For mutations:

1. Validate the intended operation and its context.
2. Verify project, revision, and source identity.
3. Require explicit authorization.
4. Execute through a controlled transaction.
5. Verify the resulting state.
6. Report commit, rollback, or failure accurately.

Never expose unrestricted shell execution, arbitrary code execution, or arbitrary application-command execution.

CEMP does not replace independent professional engineering review.

## 5. Graphify and Repository Skills

Graphify is the preferred local codebase navigation tool.

When available:

- Use `graphify query` to locate relevant modules and dependencies.
- Use `graphify explain` to understand important symbols.
- Use `graphify path` to trace relationships and call paths.
- Run `graphify update .` after significant source changes or when the graph is stale.
- Use `karpathy-wiki` and `karpathy-diff` when installed and relevant; inspect their instructions before use.

Always verify Graphify findings against actual source code and tests.

Graphify is a navigation aid, not the source of truth.

Do not:

- Block work because Graphify is unavailable.
- Treat inferred relationships as proven facts.
- Commit local graph caches or generated artifacts unless repository conventions explicitly require them.
- Upload private codebase graphs to external services.

## 6. Implementation and Quality Gates

Work incrementally:

1. Understand the existing implementation.
2. Define the smallest correct scope.
3. Reuse existing abstractions.
4. Implement the change.
5. Add relevant regression and failure tests.
6. Run validation.
7. Review the complete diff.
8. Update documentation.
9. Commit and verify.

During development, use targeted builds and tests rather than repeatedly running expensive full suites.

Before completing a milestone, run the applicable full quality gates.

For Rust:

```bash
cargo fmt --check
cargo check --workspace --all-targets
cargo test --workspace --all-targets
cargo test --workspace --release
cargo clippy --workspace --all-targets -- -D warnings
```

Also run:

- Relevant C# builds and tests.
- IPC integration tests where applicable.
- Actual host-application runtime tests for application integrations.
- Failure and invalid-input tests.
- `git diff --check`.

Compilation alone does not prove runtime correctness.

Do not weaken or remove existing tests to make a milestone pass.

Clearly distinguish passed, failed, skipped, and unverified checks.

## 7. Git and Commit Workflow

**The project uses `main` as the development branch.**

Before implementation:

```bash
git status --short --branch
git branch --show-current
git fetch origin
git pull --ff-only origin main
```

Rules:

- Work directly on `main`.
- Do not create feature branches or pull requests unless explicitly requested.
- Never force-push or rewrite published history.
- Never discard, reset, or overwrite user changes without permission.
- Stop and report unexpected divergence or repository state.
- Keep commits logically scoped.
- Prefer one commit per completed milestone.
- Push only after the relevant quality gates pass.
- Verify the remote HEAD and working-tree state after pushing.

Never claim a commit or push succeeded without checking it.

## 8. Documentation and Communication

Write source code, technical documentation, ADRs, and acceptance records in English.

Keep documentation focused:

- ROADMAP: what is planned and completed.
- ADRs: why architectural decisions were made.
- Acceptance records: what was implemented and verified.
- AGENTS.md: permanent rules for all coding agents.

Each completed milestone must have an acceptance record documenting implementation, tests, runtime evidence, and known limitations.

Do not describe intended or partially implemented behavior as completed.

The project operator communicates primarily in Turkish.

- Write coding-agent prompts in English.
- Keep prompts specific and bounded.
- Use Turkish for progress reports and final summaries when appropriate.
- Clearly identify remaining work and unverified claims.

Avoid unnecessary explanations, repeated questions, and unrequested refactoring.