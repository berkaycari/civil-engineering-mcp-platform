# CEMP Primavera P6 Hardening Roadmap

- **Audit date** December 3, 2026
- **Source baseline** `main` at `c36dc8f`, with unrelated local Desktop changes present during the audit.
- **Scope** Primavera P6 file exchange, scheduling, project controls, feature coverage, Desktop and MCP readiness, and an explicitly scoped P6 EPPM adapter. All implementation phases below are proposed.

## 1. Current assessment

CEMP already has a useful offline scheduling integration. Rust can read and audit a P6 XER, map it to a typed schedule, run deterministic CPM and cost calculations, and produce XER and native P6 XML (PMXML). The schedule can also participate in the M11 DXF, structural analysis, Excel, and Primavera artifact chain. The first priority is closing M7.8 with a real P6 Professional import, schedule run, and re-export, followed by a safe workflow for revising an existing XER without rebuilding unrelated data.

**Feature coverage verdict.** CEMP covers a subset of P6 Professional. Current tools cannot run the P6 host scheduler, level resources, manage enterprise project structures, operate the baseline lifecycle, close a financial period, or manage the native risk/issue/reporting workflows. Section 3 identifies current coverage and the target for each feature. The target is a complete, verifiable MCP workflow for each declared capability on its supported P6 surface. [Oracle P6 Professional feature inventory][p6-user-guide] · [Oracle EPPM REST inventory][eppm-inventory]

| Capability | What exists in CEMP | What still needs hardening |
| --- | --- | --- |
| XER inspection | Bounded parser, strict and diagnostic modes, SHA-256, table and key checks, explicit project selection, mapping and raw provenance. UTF-8, CP1252 and CP1254 are supported, with an explicit legacy fallback mode. | Project inventory before selection, stronger encoding guidance, explicit loss and preservation reports, and robust treatment of external links and unknown tables during export or update. |
| XER generation | Synthetic or reference-template-backed generation, selected P6 version profiles from R15.2 to R25.12, ID preservation and collision handling, deterministic output, internal readback, and typed certification. | Per-profile evidence in the target P6 host, verification of template provenance, and a preservation update flow for the original XER. The exporter currently leaves the native checksum unverified. |
| PMXML | Native Oracle `APIBusinessObjects` export, internal XML and foreign-key checks, and offline cross-format tests. | A standalone PMXML import/audit path and actual Oracle XSD execution. Desktop schema discovery alone provides no schema or host verification evidence. |
| Canonical scheduling | Typed project, WBS, activities, attributes, calendars, resources and assignments. Deterministic CPM with FS/SS/FF/SF, lag calendars, constraints, float, and bounded critical-path enumeration. | Versioned P6 scheduler settings, real-host parity by scheduling mode, and an explicit support boundary for resource-dependent scheduling and leveling. |
| P6-specific data | Mappings for cost accounts, selected activity codes, UDFs, linked baseline references, resources, and assignments. XER provenance can retain source information beyond the canonical model. | Field-level fidelity across import and export, particularly for baseline contents, progress and settings, global versus project scope, expenses, resource rates and curves, and financial-period data. Preserved source data and reconstructed entities need distinct test evidence. |
| Review and comparison | Typed what-if changes, canonical schedule comparison, extraction provenance, and M7.4 human review. The PDF worker extracts candidate data with page and table evidence from supported digital PDFs. | Baseline lifecycle and stable cross-revision identity, actionable schedule health and variance, and governed periodic progress updates. Scanned PDF OCR is a separate capability. |
| Project artifacts and M11 | Workspace path checks, overwrite option, atomic file publication and rollback attempts, optional required manifest registration with project/revision checks, and M11 cross-artifact provenance and verification. | A common transaction boundary for export, preserve-update and M11, stale-source protection across the whole operation, and a persisted recovery record that distinguishes publication from host acceptance. |
| Desktop and live P6 | Desktop detects P6 Professional installation and shows availability of CEMP's built-in engine. The host registry in this audit reports P6 Professional `25.12.0.54843`. | Live P6 database connection, host import, re-export and schedule acceptance are unverified in the repository. Installation, offline readiness, schema validation, and live verification need separate evidence. |

### Current MCP surface

There are seven top-level `cemp_schedule_*` handlers in the current source. The M11 preview, apply and verify tools are additional cross-application entry points.

| Tool | Current responsibility |
| --- | --- |
| `cemp_schedule_build` | Validate and calculate canonical schedule CPM and supported cost outputs. |
| `cemp_schedule_validate` | Check domain integrity, calculation eligibility, review status and P6 export compatibility. |
| `cemp_schedule_xer_audit` | Read XER, audit, map the selected project, and optionally run a separate CEMP CPM calculation. |
| `cemp_schedule_primavera_export` | Generate XER or PMXML, verify the local artifact, and register it when a manifest is present or registration is required. |
| `cemp_schedule_what_if` | Apply bounded scenario changes to a copy and compare calculation results. |
| `cemp_schedule_compare` | Compare canonical schedule models with optional CPM deltas. |
| `cemp_schedule_pdf_extract` | Extract evidence-backed schedule candidates from supported digital PDFs. |

### Findings that affect the order of work

| Priority | Finding | Consequence |
| --- | --- | --- |
| P0 | The local artifact can round-trip through CEMP without passing through Primavera itself. M7.8, H6 and M11 acceptance records all retain the external host boundary. | Publish supported combinations by product, build, database mode, format and import action only after a witnessed host round-trip. File-version enum coverage is weaker evidence. |
| P0 | In `pmxml_export.rs`, a caller-supplied nonempty `VerifiedXsdSource.xsd_sha256` can satisfy the strict XSD availability check while the report hard-codes `xsd_schema_validated: false`. Desktop can show `FULL` on XSD presence. | Drive validation and readiness from a validator run on the exact XML and resolved XSD bundle. Keep metadata input compatible if needed and remove its ability to satisfy the strict evidence gate. |
| P0 | XER strict native-compatibility export requires a verified native checksum, while the generator sets `NotGeneratedUnverified`. A matching template hash verifies the selected bytes. | Record native checksum state independently from SHA-256, template origin and observed host acceptance. Establish actual host requirements before changing the public certification contract. |
| P0 | The export handler still resolves an output path and can publish a preview artifact. Destination snapshot, publication and manifest registration are separate steps in that handler. | A new read-only change preview needs its own contract. Exercise concurrency, interruption, revision change and rollback before using the same workflow for customer schedule updates. |
| P1 | XER audit can select a project and report cross-project issues. The normal export path reconstructs supported tables from the canonical model and template. | Add preservation-oriented edits. Use regression fixtures that detect extra activities, changed IDs, and edits to unrelated projects or enterprise dictionaries. |
| P1 | XER mapping retains data date, actual dates and remaining duration, but currently selects `ForwardFromStart` for the canonical project. The XER audit reports CEMP recalculation separately from source P6 fields. | Extend the current engine with verified subsets. Treat the P6 scheduler log and P6 re-export as host evidence. |

## 2. Delivery sequence

| Phase | Priority | Dependency | Release outcome |
| --- | --- | --- | --- |
| P6-H0 | P0 | Source audit | Truthful capability labels, trusted validation contract, reproducible test corpus |
| P6-H1 | P0 | P6-H0 | Verified P6 Professional import, scheduling, and re-export for explicit target combinations |
| P6-H2 | P0 | P6-H0, H1 fixtures | Fidelity-aware XER read and real PMXML read/schema validation |
| P6-H3 | P0 | P6-H1 and H2 | Safe XER changes with preview, explicit approval, recovery and readback |
| P6-H4 | P1 | P6-H1 and H2 | Proven scheduling modes and explainable differences against P6 |
| P6-H5 | P1 | P6-H2–H4 | Baselines, progress, schedule health, and variance reports |
| P6-H6 | P1 | P6-H3 and H5 | Primavera, Excel and M11 project-controls workflow |
| P6-H7 | P1 | Begins at H0, release after H6 | Desktop and MCP operational readiness and performance gates |
| P6-H8 | P2 | H1 and H3 plus customer demand and access | Optional scoped P6 EPPM connected integration |
| P6-H9 | P1 | H2 and H3 | Project setup, reusable catalogs, activity authoring and controlled batch updates |
| P6-H10 | P1 | H4 and H5, with H9 resource metadata | Resource capacity, time-phased controls, Earned Value and financial periods |
| P6-H11 | P2 | H5, H9 and H10, with H8 for connected operations | Multi-project controls, governance, reporting and supported enterprise workflows |
| P6-H12 | P0 release gate | Evidence for the capabilities declared in the release | Capability inventory with end-to-end acceptance per operation and per target |

Keep H0–H3 first. H9 authoring and H4 calculation parity can progress in parallel after the relevant dependencies pass. H8 can proceed independently of H9–H11 on an available EPPM deployment. Each product release declares the subset it has verified.

### P6-H0 — Establish trustworthy capability and evidence

1. Inventory format × P6 build × database mode × operation × entity/field. Use evidence levels for internal validation, XSD validation, P6 import, and P6 re-export equivalence. Record each verified combination and link the evidence. Update the Desktop messaging and MCP discovery metadata using the same capability contract.
2. Use existing schedule and adapter crates. Keep vendor fields under the typed Primavera extension and project identity, revision, hashes and recovery in `cemp-project`. Preserve existing tool schemas and published status enums through additive fields or a versioned migration.
3. Build an approved fixture catalog from sanitized or generated schedules. Include CP1254 `İ/ı/Ş/ş/Ğ/ğ/Ç/ç/Ö/ö/Ü/ü`, CP1252, UTF-8/BOM, five- and six-day work weeks, calendar exceptions, scheduled actuals, global/project codes, UDFs, linked projects, unknown columns/tables, and multiple baselines. Record origin, SHA-256, product/build, visibility, and permission to store or redistribute. Run a strict fixture gate for host acceptance so absent files fail or explicitly skip with a reason and coverage count.
4. Add regressions for fake XSD hash metadata, a file named like an XSD without successful validation, missing host evidence, and a checksum-unverified XER. Require explicit labeling for existing preview writes. Reserve automatic host certification for recorded host evidence and avoid issuing it from tool inputs.

**Acceptance.** A metadata-only XSD claim cannot satisfy the strict schema requirement. A Desktop status can identify the installed P6 and available offline capabilities independently. Test results identify generated fixtures and genuine P6 exports separately.

### P6-H1 — Close the live P6 Professional round-trip gap

1. Start with the installed P6 Professional 25.12 build and record its actual database mode. Use a dedicated test database or disposable project copies with unique project IDs, a controlled import template, and a clean export made by that host. Include a small Turkish test project and a progressed resource/cost-loaded case.
2. Establish an unchanged P6 → P6 baseline for XER and PMXML to learn vendor normalization. Then run P6 export → CEMP audit/transform/export → P6 import as a new project → inspect before scheduling → run P6 Schedule with saved options → re-export → compare independently. Keep before-schedule fidelity and after-schedule parity as separate results.
3. Test `Update Existing Project` only against isolated copies. Capture exact import action, matching scope, and per-object import settings. Oracle P6 Professional v25 exposes distinct create, update, replace and add-into modes and a deletion setting for selected data types. Use an allowlist for import settings and test that unrelated activities and shared dictionaries are preserved. [Oracle P6 Professional v25 XER import guide][p6-xer]
4. Compare activity/WBS IDs and parentage, relationships and lag, data date and calendars, constraints, planned/actual/remaining dates and durations, resource assignments, costs, codes, UDFs and baseline evidence by format. Report added, removed and changed fields with source and target values. Match by scoped stable identity and store old/new P6 IDs when the host legitimately remaps them.
5. Store reviewable evidence per case, including product/build, database mode, artifact hashes, import and schedule logs, expected and observed deltas, status, and reviewer. Test the local supported build first. Add other builds only with access and a real compatibility need. Resolve the checksum policy from observed behavior and documented support, with checksum state reported separately.

**Acceptance.** The supported build and database mode have independently reproducible XER and PMXML create/import/re-export evidence for declared subsets. Update is a separate matrix row. Required fields have zero unexplained losses, additions or renames. Unknown results remain unverified. The M7.8 acceptance record can be updated only for the completed combinations.

### P6-H2 — Improve read fidelity and add PMXML ingestion

1. Add a cheap inventory response for project identities, XER encoding, format/version header, calendars, baseline links, external relationship counts and unsupported objects. Keep explicit selection when project identity is ambiguous. Report detected encoding, operator override and ambiguity. Test that a user-selected CP1254 workflow preserves Turkish labels across a real P6 round-trip.
2. Document a versioned field mapping matrix using `exact`, `normalized`, `preserved raw`, `unsupported` and `omitted with approval`. Extend XER support in order of impact: project settings and calendar inheritance, progress and primary/secondary constraints, linked projects, scope for activity codes/UDFs, baseline assignments, then expenses, rate/curve and period data. Preserve unsupported data for file updates and identify hard blockers for reconstruction.
3. Implement bounded read-only PMXML inventory, parsing, validation, mapping and audit into the same `ScheduleModel`. Prefer stable CEMP types and preserve Oracle object identities, source namespace/version, and field locations. Add read-only parity checks for shared XER/PMXML fields. Bound XML depth, element count, string lengths and total bytes. If zipped PMXML is supported later, separately cap expanded size and restrict entries.
4. Resolve the authoritative version-matched XSD from an authorized Oracle deployment or installation. Oracle documents the `p6apibo.xsd` route for a P6 Integration API Remote Mode deployment. Load any approved schema dependencies locally, validate the exact output bytes with external entity and network resolution disabled, and store XML hash, XSD bundle hash, validator version and errors. Keep schema checks and observed P6 import as separate evidence. [Oracle P6 XML schema documentation][p6-xsd]
5. Prefer PMXML as the baseline fidelity test lane for P6 Professional 25.12. Its export UI explicitly selects baselines. Keep XER baseline references, actual baseline contents, and host-imported baselines in separate compatibility entries. Oracle's documentation differs by interface and version, so a newer P6 EPPM XER capability cannot establish P6 Professional Desktop support. [Oracle P6 Professional v25 XML export][p6-xml] · [Oracle P6 EPPM v26 XER import][eppm-xer]

**Acceptance.** PMXML audit is callable through MCP and reports a selected project, typed diagnostics, fidelity and schema evidence. A fixture that is well formed but XSD-invalid fails the strict schema gate. Representative XER/PMXML re-exports preserve all declared shared fields or produce an explicit blocking difference.

### P6-H3 — Add preservation-first edits and transactional publishing

1. Introduce preview, apply and verify operations for an existing XER. Start with bounded edits such as activity duration, activity name, planned fields permitted by the workflow, and explicit relationship changes. Project identity and existing activity mapping precede each edit. Represent create, patch and delete as separate operations and reject ambiguous matches, dangling references, and implicit deletes.
2. Patch the original XER at table/row/field level. Preserve untouched rows, columns, table order, encoding, line endings, unrelated projects and shared dictionaries. Track mandatory format-level output changes explicitly. Retain rebuild/export for a new canonical schedule. A fixture based on a weekly P6 handoff should catch duplicate activity IDs, two accidental extra rows, cross-project edits, and changes to unrelated calendars or lookup tables.
3. Produce a read-only preview with before/after values, impacted entities and probable scheduling impact. Bind the approval to the canonical patch hash, original XER hash, project and revision, destination, policy and token expiry. Reuse CEMP approval and locking patterns, with separate source document review and authorization to publish a file or change a target. Keep existing export consumers compatible.
4. Recheck hashes and revisions inside the critical section. Publish to a new destination by default. Stage the artifact, verify independent readback and expected changes, then register hash and provenance with the manifest. Journal publication states and support idempotent retry or reconcile after interruption. Define recovery separately for a new artifact, an approved overwrite, and a change later applied in P6.
5. Share the verified publishing path with M11. Store stable scheduling error codes, affected field IDs, expected/actual values and recovery evidence for failed operations. Leave human P6 GUI import as the live boundary for the file-based lane.

**Acceptance.** A two-activity edit changes only its intended fields and separately declared format metadata. Duplicate IDs, stale previews, wrong project, unapproved overwrite, partial commit and racing writers are covered by integration tests. The original input hash and unaffected project records survive the update. An approved update imported into an isolated P6 copy reproduces the expected changes.

### P6-H4 — Verify CPM settings and calculation parity

1. Store the data date, source dates and float, P6 schedule settings, engine version and CEMP recomputation independently. Make effective calendar and lag basis visible on each mismatch. Begin with an unprogressed, non-leveled project using validated calendar and constraint types.
2. Add differential P6 fixtures for FS/SS/FF/SF, positive and negative lag, project/calendar/successor/predecessor lag policies and the 24-hour option, split shifts, night shifts, holidays, time zones/DST, constraints, milestones, ties, open ends and external-link settings. Assert stable deterministic output with shuffled input and use independent hand-calculated checks for small networks.
3. Add progressed cases for data date, actual dates, remaining durations, and out-of-sequence progress. Implement Retained Logic first, then add Progress Override and Actual Dates once there are discriminating P6 fixtures. Reconcile longest/driving path, total and free float, and milestone-targeted multiple float paths using the matching P6 settings. [Oracle P6 schedule options][p6-settings] · [Oracle P6 multiple float paths][p6-float]
4. Document the boundary for resource-dependent activities, Level of Effort, WBS Summary, leveling, and other enterprise features. Preserve and display unsupported settings and report their impact on the computation claim. Add parity coverage incrementally instead of substituting a generic local policy.

**Acceptance.** Every verified mode matches expected relationships and critical classifications exactly. Define date and float tolerances from host export resolution and explain them per fixture. Reports include the first differing field, P6 settings, calendars, and driving relationships. Unsupported modes receive a diagnostic.

### P6-H5 — Build the recurring project-controls workflow

1. Register immutable baseline/current/forecast snapshots under the same project. Support named baseline assignment and evidence, stable activity identity across revisions, approved ID remaps, ambiguous matches, and explicit added/removed/split cases. Preserve the baseline hash and assignment used by every variance report.
2. Preview periodic updates from typed JSON or validated Excel records. Show actual/remaining values, percent-complete type, data-date move, forecast and milestone impact, then apply through H3. Flag regressions, duplicate rows, conflicting source data, impossible sequences and actuals inconsistent with the chosen reporting policy. Retain source evidence and approved exceptions.
3. Extend audit with configurable checks for missing or dangling logic, lags, hard/soft constraints, negative or high float, out-of-sequence progress, baseline gaps, overdue milestones, and material variance. Each finding includes rule/version, scope, units, numerator/denominator, threshold, affected IDs, exclusions and supporting values. Use P6 Check Schedule and GAO as references for check design. [Oracle P6 Check Schedule][p6-check] · [GAO Schedule Assessment Guide][gao]
4. Expose compact structured variance for milestone dates, planned versus actual/remaining duration, baseline finish slip, total float and critical-path changes, and resource or cost changes. Include separate rows for unmatched items and approved overrides.

**Acceptance.** A baseline and two successive progress updates run through preview, approval, application and verification. Baseline SHA-256 remains stable. Variance and schedule-health checks match expected outputs on hand-built and P6-originated cases, including documented filtering and reassignments.

### P6-H6 — Connect Excel, cost and M11

1. Reuse M11's project graph and entity maps for WBS/activity ↔ BOQ/Excel lines ↔ measured CAD quantities ↔ relevant structural or fabrication artifacts. Carry units, calendars, currency, source hashes and revisions. Reject stale linked quantities and unexplained many-to-many allocation.
2. Build typed Excel outputs for work package, planned/actual/remaining quantities, resources, cost accounts, weekly/monthly cash flow and S-curves. Reconcile cost totals and rounding per currency with the canonical result. Keep unknown distinct from zero, preserve unit and rate effective dates, and explicitly identify unsupported P6 time-phased detail.
3. Add revision-impact preview showing changed quantities, cost and schedule consequences. Reuse existing human review for extraction-derived data. Verify schedule, cash flow, workbook bindings, registered artifact hashes and separate host evidence through the M11 workflow.

**Acceptance.** An anonymized engineering or construction case produces a traceable schedule and Excel report through two revisions. WBS/cost-account totals reconcile within a documented currency precision. A stale source revision is blocked, and a reviewer can trace a changed activity to its original quantity and forecast effect.

### P6-H7 — Desktop, MCP and release readiness

1. In Desktop, show P6 Professional installation/build, offline file capabilities, last trusted XSD result, and live verification for the selected configuration. Add a short workflow for opening a file, selecting project and encoding, viewing audit, previewing a change, and exporting an evidence bundle. Use explicit names for local file exchange and any connected adapter.
2. Keep discoverability under the `schedule` profile, with Turkish and English search terms for XER audit, duplicate activity, baseline variance, schedule health, update and reporting. Expose stable structured errors and artifact references through stdio and Streamable HTTP. Add cancellation and reporting at safe boundaries for long operations.
3. Record performance with release builds at 100, 1,000, 5,000 and 10,000 activities and with enterprise-sized dictionaries and long relationship chains. Measure wall time and peak working set for ingest, audit, CPM, export and MCP response. Current file benchmarks cover up to 5,000 activities and the core has 10,000-activity tests. Set CI budgets from repeated baseline runs on a named reference machine, and add response paging or hash-verified artifact references for large results.
4. Add release gates for malformed and oversized inputs, bounded resource use, wrong/stale identity, publication recovery, MCP protocol compatibility, and actual host evidence for claims promoted by the release. Keep CI fixtures redistributable. Run authorized host tests in a controlled Windows environment and record fixture skips and compatibility matrix results.

**Acceptance.** Desktop reports only evidence supported for the current environment, both transports exercise the scheduling tools, and large results remain usable without returning giant inline models. A release candidate has repeatable test and host certification evidence for each public claim.

### P6-H8 — Optional connected P6 EPPM adapter

1. Start only when a real EPPM deployment, supported API version, access, and user workflow justify it. P6 Professional standalone file exchange, P6 EPPM REST and Oracle Primavera Cloud are different targets. Confirm database and deployment requirements with current Oracle documentation before choosing an SDK or adapter. [Oracle standalone database FAQ][p6-standalone] · [Oracle EPPM REST overview][eppm-rest] · [Oracle Primavera Cloud file services][opc-rest]
2. Start read-only in a separate adapter using typed project, WBS, activity, relationship and calendar reads with least-privilege credentials, pagination, explicit project scope and immutable snapshots. Credentials stay outside artifacts and MCP responses. Capture server version and capabilities; use safe timeouts and retries.
3. Add scoped writes only after the read adapter passes tenant isolation and mapping checks. Reuse preview and approval, source version/fingerprint checks, operation-shaped request allowlists and independent readback. Use the documented EPPM scheduling, leveling and summarization jobs where authorized. Persist job IDs, bound polling, and reconcile uncertain outcomes before retrying. Verify execution separately for each job and deployed version. [Oracle Activity API][eppm-activity] · [Oracle Relationship API][eppm-relation] · [Oracle Schedule Project job][eppm-job] · [Oracle Leveling Project job][eppm-level] · [Oracle Summarize Project job][eppm-summarize]
4. Use supported Oracle interfaces and isolated test projects. Keep direct database writes, UI click scripting as a connector, arbitrary API method passthrough, and enterprise-wide batch mutation outside this delivery scope.

**Acceptance.** Tests against the target deployment exercise authentication, permissions, stale changes, paging, partial writes, job lifecycle and independent readback. File workflows operate with the adapter disabled. Phase status may remain deferred if the connected workflow has no validated demand or supported deployment.

### P6-H9 — Complete project authoring and controlled change operations

1. Add typed queries for project, WBS, activity, calendar, relationship, resource, assignment and dictionary objects. Support paging, stable IDs, explicit filters and source field provenance. Provide typed bulk operations for creating projects from sanitized templates, copying a WBS subtree or activity group, revising supported fields, assigning calendars, adding relationships and applying explicit deletions. Show the resulting ID mappings and impact of every proposed change. Keep enterprise object creation and sharing tied to the selected target's permissions.
2. Add project and resource codes alongside existing activity codes, preserving hierarchy, allowed values and object scope. Extend UDF mappings where each target proves support and retain typed values. Add reusable weighted activity steps, step templates, notebook topics and activity notes with order, source and scope. Show potential progress changes before changing a step, percent-complete basis or progress rule. [Oracle P6 Professional authoring inventory][p6-user-guide]
3. Extend H4 with distinct activity type, duration type, and percent-complete behavior. P6 has task- and resource-dependent tasks, milestones, Level of Effort and WBS Summary. Test Fixed Units, Fixed Units/Time, Fixed Duration & Units, and Fixed Duration & Units/Time, together with duration, physical and units-based progress where supported. Test field edits in host order, including resource calendars, one primary and one secondary constraint, suspend and resume, and completed or partially progressed work. Record unsupported modes explicitly in artifact metadata. [Oracle activity types][p6-activity-types] · [Oracle duration types][p6-duration-types]
4. Build a typed Global Change workflow with deterministic conditions, assignment expressions, selected projects, allowlisted writable fields, row-count and impact limits, and a reviewable report. Use H3 to bind the approved patch to the source and replay it. Add Reflection-style branching and selected three-way merge using base, source and proposed versions. Surface concurrent edits as conflicts and retain the merge provenance. Where a host-native Reflection action is available through an authorized interface, verify host readback before claiming native support. [Oracle P6 Professional Global Change topics][p6-user-guide] · [Oracle Reflection workflow][p6-reflections]
5. Add a P6-compatible XLSX lane alongside M11's reporting workbook. Inspect a P6-originated workbook, check subject areas and required headers, bind stable IDs, surface nonupdateable fields, and preview row-level adds/changes/deletes before import. Round-trip the authorized subject areas through P6 using an isolated project. Reuse H3 semantics for source identity, collision handling and recovery. [Oracle P6 Professional XLSX import][p6-xlsx-import] · [Oracle P6 Professional XLSX export][p6-xlsx-export]

**Acceptance.** From a template, an agent can create a project artifact with WBS, activities, milestones, typed calendars, four relationship types, activity steps and codes. Selective bulk change and Reflection-style merge are reversible at the artifact level and retain conflict evidence. Native P6 verification covers each promised edit and XLSX subject area. Case tests cover scoped codes, duplicated IDs and prohibited global edits.

### P6-H10 — Complete resource, schedule and cost controls

1. Add resource hierarchies, roles and role substitution, rate types and effective-dated price/availability bands, capacity calendars, assignment units/time, rate overrides, and resource or role curves. Retain each effective date and rate source; require a documented policy for any costing assumption. Verify mixed currency precision, materials and labor units, overtime where supported, and partial data. Distinguish current calculated cost from imported posted actuals. [Oracle P6 Professional resource topics][p6-user-guide] · [Oracle EPPM resource assignments][eppm-assignments] · [Oracle EPPM resource curves][eppm-curves]
2. Add resource usage by period and cross-project capacity. Compute overloads against actual eligible capacity calendars. Separate constrained planning scenarios from host-level scheduling and read back host leveled dates, settings, priorities and logs. Test competing assignments, in-progress activities, permitted delay, unchanged completed work and impacted milestones. A heuristic local leveling mode requires its own method label and repeatability evidence. [Oracle P6 Professional v25 resource leveling][p6-level]
3. Implement activity expenses with accrual rules, dates, cost accounts and planned/actual/remaining amounts. Model assignment curves, manual future buckets and imported period values as distinct sources to prevent double allocation. Govern schedule-only versus stored accounting data and use exact-decimal totals. Expose period granularity, currency and origin in every spread or cost report. [Oracle P6 Professional expense and future-bucket topics][p6-user-guide] · [Oracle EPPM expense endpoints][eppm-expense]
4. Model financial-period calendars and immutable close/reopen evidence. Bind period snapshots to project, active baseline, schedule data date and approved posting batch. Compare imported P6 stored values, current-period actuals and lifetime totals. Any authorized live period operation needs explicit permissions, host support and verified repeat/recovery behavior. [Oracle Store Period Performance][p6-period] · [Oracle EPPM financial periods][eppm-period]
5. Add Earned Value policies for project/WBS/baseline selection and method. Calculate PV, EV, AC, BAC, CV, SV, CPI, SPI, ETC and EAC only for supported policies. Include denominator handling, zero versus unknown, weighted milestones or steps, and forecast formula provenance. Expose comparable outputs at WBS and project levels and test period trends independently from the existing S-curve engine. [Oracle WBS Earned Value settings][p6-ev] · [Oracle baseline assignment][p6-baselines]

**Acceptance.** A cost- and resource-loaded project with two rate bands, a shared role, a curve, a manual period bucket, an expense and a supported P6 leveling run reproduces the verified host outputs for declared operations. Store or import two financial periods without duplicating actuals. Changes to one baseline or rate resolve to an explainable variance and leave approved history intact.

### P6-H11 — Add portfolio, governance and reporting workflows

1. Build multi-project read models for project inventories, EPS hierarchies, scoped OBS responsibility and cross-project relationships, shared calendars and resource demand, with optional project grouping, thresholds and portfolio rollups. Add explicit EPS placement and ownership workflows only on targets supporting them. Prevent matching equal activity IDs across different projects. Show closed or inaccessible linked projects with their external reference and explicit coverage. [Oracle P6 Professional EPS and multi-project topics][p6-user-guide] · [Oracle P6 EPPM access model][eppm-access]
2. Add a typed issue and threshold register with responsible party, triggered rule, history, disposition and source revision. Add supported risk register entries, links to activities, response status and probability/impact where available. Use the correct deployment's risk objects. Validate threshold calculations against P6 and preserve access boundaries. Add document and work-product references, with revision and permissions respected and no automatic dereference of untrusted paths. [Oracle P6 Professional issues, thresholds, risks and documents][p6-user-guide]
3. Add headless schedule exports and queries for timescaled Gantt, grouped activity tables, critical/driving path, logic diagrams, resource histograms, usage spreads, period costs, baseline variance and milestone dashboards. Reports carry data date, baseline, filters, date axis policy and currency. Support preservation or import of native layouts only where a supported format/interface is verified. Offer CEMP-native visual outputs and identify them by format. [Oracle P6 Visualizer][p6-visualizer] · [Oracle EPPM dashboards][eppm-dashboards] · [Oracle EPPM spreads][eppm-spread]
4. For authorized EPPM deployments, add scoped summarize/publish status, available portfolio metrics and Team Member/timesheet reads. Add pending progress ingestion and human-approved reconciliation before any approved posting or status update. Evaluate each required timesheet action against the deployed API, license and roles. Query the minimum data required. Retain operator-led native actions where the connector cannot verify apply. Keep access administration as a governance dependency with read-only visibility where necessary. [Oracle EPPM REST operation inventory][eppm-inventory] · [Oracle EPPM timesheets][eppm-timesheets]

**Acceptance.** A two-project fixture with an external link, repeated visible activity codes, shared resources and separate ownership yields correct project and portfolio outputs. A report can be reproduced from its saved selection. Threshold crossings and returned permissions are explainable. Connected actions and host-only actions have individually evidenced coverage.

### P6-H12 — Accept the complete MCP workflow by capability

1. Materialize a machine-readable capability matrix from Section 3. Give each operation fields for deployment, build, database mode, file format, action, supported objects and fields, entitlement, risk, limitations, and evidence hash. Discover availability at runtime using the same matrix in Desktop and MCP. Support read, plan, artifact write, host apply, and independent verify only where each has evidence. Preserve existing tool schemas and profiles.
2. Group the public tool surface around project and activity queries, change plans, write/verify, schedule and resource results, progress and baselines, cost and reporting. Extend existing tools for compatible operations and add families only where the contract changes materially. Use minimal selectors and bounded result pages across stdio and Streamable HTTP. Check structured errors, stale plans, retry and cancel behavior for long or mutating workflows.
3. Run user-journey acceptance on the declared target. Create a project → build WBS and schedule → assign resources and costs → schedule and level → establish baseline → apply two progress periods → compare and report → re-export and independently reconcile. Also test import/patch of a preexisting external schedule, copy and conflicts, delegated access on EPPM, malformed inputs and interruption/recovery.
4. Keep evidence per operation. A file reader may prove an offline read; the exact native action needs host execution and independent host readback. Record an explicit workflow for host-only capabilities so agents can pass the verified input and resume from the resulting evidence. Update M7.8 and the release claims only for successful cells.

**Acceptance.** Every release claim maps to an end-to-end tested operation on the declared target or to an explicit operator handoff with verifiable input/output. Unknown, unavailable, and unsupported capabilities are discoverable with a stable reason. The two main journeys demonstrate project creation and ongoing control, including a native re-export, on the applicable release target.

## 3. P6 feature coverage and gaps

The installed target is P6 Professional 25.12. Oracle's Professional v26 guide is used as a feature inventory alongside the v25 import/export guide. Availability must be reproduced on the exact supported build and database mode. The EPPM REST inventory informs connected operations only. `Partial` below means some typed data or a CEMP-native approximation exists. `Gap` means no corresponding end-user MCP operation was found for the cited workflow. The route describes intended implementation and still requires fixture or host evidence. [Oracle P6 Professional feature inventory][p6-user-guide] · [Oracle P6 Professional v25 import and export][p6-import-guide] · [Oracle EPPM REST inventory][eppm-inventory]

| Execution target | Expected boundary for the release |
| --- | --- |
| P6 Professional file exchange | CEMP reads, creates, patches and verifies supported artifacts. The operator executes native import, scheduling, leveling, and re-export when there is no supported connector. CEMP resumes verification from the returned files and logs. |
| P6 EPPM connected deployment | The adapter exposes authorized operations supported by the specific API release, including native jobs where verified. Test roles, project scope and job completion on the actual deployment. |
| Oracle Primavera Cloud | A separate connector and validation project if requested. Identify the product and file format in handoffs and reuse only capability evidence produced on that product. |

| P6 function | CEMP today | Missing target and acceptance route |
| --- | --- | --- |
| EPS hierarchy and project inventory | **Partial.** XER project selection and CEMP project identity exist. An XER OBS row is used for export compatibility. | Inventory and browse EPS/OBS, inspect ownership and effective access. Verify project placement and hierarchy on a supported connected target. File exchange identifies missing context. H2/H8/H11. |
| Project creation, copy, templates and reuse | **Partial.** A canonical schedule can be created and exported, and XER export accepts a reference template. | Create consistent project settings/IDs; copy WBS and activity groups with explicit external-link, assignment and baseline policy; use an authorized host create/copy when available. H3/H8/H9. |
| WBS hierarchy, responsible managers and work-package attributes | **Partial.** Typed WBS and parentage; no general P6 WBS design or governed subtree operation. | Query, create, move or copy a subtree, validate parentage and access, preserve WBS metadata and CEMP links. H3/H9/H11. |
| Activities, activity IDs, milestones and bulk editing | **Partial.** Canonical models, XER/audit/export, bounded what-if. | Query by identity, authorize field-specific add/edit/delete, preserve unaffected rows, prevent duplicate IDs, and verify target. H3/H9. |
| Activity and duration types | **Partial.** Activity types are mapped; host behavior for resource-driven, LOE and WBS summary cases is unverified. | Type-specific date/units/units-time rules, scheduler parity and fixture coverage by combination. H4/H9/H10. |
| Calendars, shifts and time-period preferences | **Partial.** Canonical calendars, exceptions and deterministic calendar math. | Round-trip global/project/resource scope, base-calendar inheritance, resource shifts and differing hours/day display rules. Compare true work duration and calendar ownership. H2/H4/H9. |
| Four relationship types, lag and cross-project links | **Partial.** FS/SS/FF/SF, lag and relationship auditing exist; selected-project file workflow. | Safe authoring at both ends, calendar basis, driving links, closed-peer diagnostics and linked cross-project network evidence. H3/H4/H11. |
| Constraints, expected finish, deadlines and suspend/resume | **Partial.** Canonical constraints and selected mapped progress fields; incomplete evidence for native field interactions. | Verify primary/secondary constraints, expected finish, suspend/resume and schedule effects per build and option. H2/H4/H9. |
| Schedule job, settings, open ends, longest path and multiple float paths | **Partial.** Local CPM, float and bounded critical paths. XER emits fixed `SCHEDOPTIONS` values. | Preserve/import options, expose parity limits and execute the native scheduler where supported. Check multiple float path calculations against selected ending milestone and config. H1/H4/H8. |
| Data date, Apply Actuals and Update Progress | **Partial.** Imported actual/remaining fields, status and canonical percentages. | Add typed update batches and allowed status transitions. Verify Data Date, out-of-sequence rules, updates from approved input, and native/derived readback. H4/H5/H8. |
| Activity steps, weights, templates and notebooks | **Gap.** No dedicated typed workflow was found for these objects. | Read/write supported records, preserve order and weights, distinguish step-derived progress and verify notes and step template lifecycle. H2/H9. |
| Project, resource and activity codes and UDFs | **Partial.** Typed activity codes and selected UDF subject areas. | Add project and resource code management, secure or shared scopes when available, expanded typed UDFs, and scope-aware matching. H2/H9. |
| Global Change | **Gap.** Bounded what-if changes exist for a canonical model. | Typed rule plan, affected fields and activity set, approval, atomic artifact publication or authorized host execution, and independent verify. H3/H9. |
| Reflections | **Gap.** What-if produces a scenario from model inputs. | Fork with source identity and a selected three-way merge; verify conflicts and native Reflection behavior separately. H5/H9. |
| Baseline create/copy/update/assign/restore | **Partial.** One linked-baseline summary and optional activity snapshot, plus generic model comparison. | Full snapshot contents, project/primary/secondary/tertiary assignments subject to host support and user scope, immutable history, copy/update/restore and explicit delete. Verify assignments and each baseline used for earned value or comparisons. H2/H5/H8. |
| Schedule comparison and health checks | **Partial.** Model and optional CPM/cost delta, XER integrity audit. | Baseline-semantics parity; report settings, milestone slippage, logic/constraint warnings, out-of-sequence, threshold criteria and field-level differences. H4/H5. |
| Resource hierarchy, roles and assignments | **Partial.** Typed resources and planned/actual/remaining assignment values. | Add roles, role assignments and substitution, availability and calendars, multiple rate types and enterprise scope. H8/H9/H10. |
| Effective-dated rates and availability | **Partial.** XER `RSRCRATE` mapping retains first valid rate and capacity values per resource. | Preserve rate bands, rate type and dates, select effective rate with evidence, and prove costing across a rate change. H10. |
| Resource allocation and leveling | **Gap.** Resource costing and cash flow exist; no native leveling operation or verified equivalent. | Demand/capacity histogram, scenario preview, native leveling run and readback on supported host, and distinguish local algorithms. H4/H8/H10/H11. |
| Assignment curves, future buckets and spreads | **Partial.** CEMP projects cash flow by period with its local policy. | P6 curves, manually planned future periods, actual/forecast spreads, units/time and source attribution. Verify aggregate and period-level reconciliation. H8/H10. |
| Expenses, budgets and funding | **Partial.** CEMP models costs, cost accounts, budgets, and FX. | Distinct expense records and accrual; native budget/change/funding data where supported; reconcile by currency and cost account, including cost-only lines. H9/H10/H11. |
| Financial periods and past actuals | **Gap.** Reporting buckets exist without a native period-close or past-period data workflow. | Define/import financial periods, store or read back approved period performance, reconcile actual this period vs cumulative actuals, and audit corrections. H8/H10. |
| Earned Value and WBS performance criteria | **Gap.** Cost, variance and S-curves exist without P6 Earned Value method coverage. | Bind project and WBS method to the effective baseline, produce named metrics with method evidence, compare to P6 per scope. H5/H10. |
| Issues, thresholds, risks and responses | **Gap.** Audit issues are diagnostic findings. | Native/project-controls issue register, responsible parties, alert thresholds and risk/response evidence per product. H8/H11. |
| Documents, work products and references | **Partial.** CEMP manifests and M11 artifact links exist. | Map P6 document/work-product metadata and assignments to WBS/activities with role-scoped references. H8/H11. |
| Native Gantt, Visualizer, reports, layouts and filters | **Gap.** Excel and machine-readable reports cover selected CEMP outcomes. | Reproducible headless views for agent workflows; support native layouts and report artifacts where licensed and verified. H7/H11. |
| XLSX exchange and other vendor exchange | **Partial.** Generic Excel and M11 workbook output; P6 XER audit/export, PMXML export. | Verify P6-native XLSX subject areas and PMXML ingest. Inventory Microsoft Project exchange including MPX and UN/CEFACT XML against the v25 guide. Defer these additional formats pending a concrete exchange requirement and independent fidelity checks. H1/H2/H6/H9. [Oracle v25 format overview][p6-exchange-formats] |
| Native import options, templates and result logs | **Partial.** CEMP template-backed XER generation and internal diagnostics. | Persist create/update/add-into/replace mode, target EPS/project, object matching policy and import log for each test. Record deletion/replacement as explicit higher-impact operations and verify untouched projects. H1/H3/H12. |
| Enterprise portfolios, resource pools, summarization and dashboards | **Gap.** M11 joins data under a single project identity. | Scoped multi-project read/report workflows, as-of provenance, shared-resource and cross-project controls, and approved supported EPPM jobs. H8/H11. |
| Team Member and timesheets | **Gap.** PDF evidence and proposed manual progress intake. | Pilot read and review in authorized EPPM, preserve approval ownership and time data, add posting only for documented and verified operations. H8/H11. |
| Permissions, permissions-aware discovery and audit | **Partial.** CEMP workspace and approval scopes. | Map EPPM permissions to server/project/effective activity scope, distinguish unavailable host-only functions and audit actions; test denied, revoked and expired access. Platform user/role administration stays operator-owned. H7/H8/H11/H12. |
| Administrative defaults, user settings and shared dictionaries | **Partial.** Selected currency and unit data plus calendar and catalog metadata. | Read effective duration display/conversion, currency and units, defaults and shared catalog ownership where exposed. Report when native handling depends on administrative preferences or security settings. Keep system-wide preference changes operator-owned. H2/H4/H8/H11. |

### Implementation notes from current source

- `xer_export.rs::write_schedoptions_table` emits fixed settings including retained logic and predecessor calendar for lag. `xer_mapping.rs` maps the source project to `ForwardFromStart`. Add a round-trip fixture with a different lag calendar and progress policy, and a computation eligibility check that uses the incoming settings.
- `xer_mapping.rs::build_resource_rate_lookup` uses first-entry rate/capacity values. Extend the representation before enabling cost forecasting for projects with more than one effective rate. Add a regression that shuffles rate rows and has at least two effective dates.
- `p6_extensions.rs` defines typed activity code and UDF mappings and one `PrimaveraBaselineSummary`. `export_canonical.rs` has an optional single baseline. Treat referenced, embedded, assigned and compared baselines as separate states and capture baseline details before claiming native baseline lifecycle.
- `cemp-schedule::ActivityType` and `ScheduleMode` include named categories that exceed the cases with native P6 parity evidence. Model presence means the input can express a value. Claim scheduling behavior only after a differential fixture passes.

## 4. Release decisions and verification

| Decision | Evidence required |
| --- | --- |
| Promote file exchange for P6 Professional | H0–H2 and a compatibility matrix row backed by host import and re-export for the stated build, database mode, format, action and field subset. |
| Promote existing-project updates | H3 transaction, preservation and recovery evidence plus an isolated host update fixture. |
| Claim scheduling parity | H4 differential evidence for each named scheduling mode and settings profile. |
| Promote recurring project-controls workflow | H5–H7 baseline, progress, Excel/M11 lineage, Desktop and MCP acceptance. |
| Promote connected integration | H8 deployment-specific read/write and asynchronous job evidence, with separate acceptance. |
| Promote end-to-end native authoring | H9 project build, typed bulk change, controlled merge, XLSX and native readback as declared. |
| Promote resource-loaded project controls | H10 rate, scope, units, curve, leveling, period and Earned Value acceptance per supported capability. |
| Promote enterprise and complete MCP workflows | H11–H12 per-target operation inventory, runtime discovery, permissions, operations evidence and support boundaries. |

Future implementation milestones should use targeted tests during development and the repository's applicable Rust formatting, workspace check, debug and release test, Clippy and diff gates before closure. Preserve existing stdio/HTTP compatibility and run real P6 tests when a milestone affects host behavior. Record the state in `ROADMAP.md`, ADR-006 or its successor, and a dedicated acceptance record when evidence changes.

| Audit check | Observed result |
| --- | --- |
| Local P6 Professional installation | Windows registry and executable metadata both report `25.12.0.54843`. |
| `cargo test --locked --offline -p cemp-schedule -p cemp-primavera` | Passed, 74 tests including the compile-fail doctest. A focused repeat confirmed three genuine local P6 exports were read successfully. |
| `cargo test --locked --offline -p cemp-mcp --test scheduling_mcp_tests --test primavera_mcp_e2e_stdio_test --test m11_cross_app_workflow_test` | Passed, 15 tests across scheduling, MCP stdio and M11. |
| P6 database import, scheduling and re-export | Unverified in this audit. |
| Official XSD validation | Unverified in this audit. |
| Remote Git freshness | Unverified. Git fetch was blocked by read-only `.git/FETCH_HEAD`, and a read-only remote probe failed. The audit is based on the local checkout. |

## 5. Repository evidence

- [M7 and M11 platform roadmap](ROADMAP.md), [ADR-006 scheduling strategy](docs/adr/ADR-006-primavera-p6-and-schedule-domain-strategy.md), [M7.8 verification record](docs/milestones/primavera-p6-interoperability-final-acceptance-m7.8.md), [H6 verification record](docs/milestones/primavera-pdf-sap2000-acceptance-h6.md), and [M11 verification record](docs/milestones/cross-application-engineering-workflow-acceptance-m11.md).
- [XER parser](crates/cemp-primavera/src/xer_parser.rs), [XER mapping](crates/cemp-primavera/src/xer_mapping.rs), [XER export](crates/cemp-primavera/src/xer_export.rs), [PMXML export and validation](crates/cemp-primavera/src/pmxml_export.rs), [P6 extensions](crates/cemp-primavera/src/p6_extensions.rs), and [CPM engine](crates/cemp-schedule/src/cpm.rs).
- [MCP Primavera handler](apps/cemp-mcp/src/workflows/scheduling/primavera.rs), [schedule comparison and what-if](apps/cemp-mcp/src/workflows/scheduling/scenario_and_compare.rs), [Desktop integration inventory](apps/cemp-mcp/src/desktop_introspection.rs), [M11 implementation](apps/cemp-mcp/src/workflows/m11.rs), and [MCP stdio test](apps/cemp-mcp/tests/primavera_mcp_e2e_stdio_test.rs).

[p6-xer]: https://docs.oracle.com/cd/G18296_01/English/admin/p6_pro_importing_exporting/import_projects_in_xer_format.htm
[p6-xml]: https://docs.oracle.com/cd/G18296_01/English/admin/p6_pro_importing_exporting/export_a_project_to_an_xml_file.htm
[eppm-xer]: https://docs.oracle.com/en/industries/construction-engineering/primavera-p6-project/26/p6-import-export/importingprojectsusingprimaveraxerformat-101760a.html
[p6-xsd]: https://docs.oracle.com/cd/F88968_01/English/Integration/p6_and_p6_pro_api_programming/55397.htm
[p6-settings]: https://docs.oracle.com/en/industries/construction-engineering/primavera-p6-project/26/p6-help/99348.html
[p6-float]: https://docs.oracle.com/cd/G48902_01/English/User_Guides/p6_pro_user/calculate_multiple_float_paths.htm
[p6-check]: https://docs.oracle.com/cd/G48902_01/English/User_Guides/p6_pro_user/101251.htm
[gao]: https://www.gao.gov/products/gao-16-89g
[p6-standalone]: https://docs.oracle.com/cd/F25600_01/English/Installing/p6_pro_install_config_standalone/89396.htm
[eppm-rest]: https://docs.oracle.com/en/industries/construction-engineering/primavera-p6-project/26/rest-api/index.html
[opc-rest]: https://docs.oracle.com/en/industries/construction-engineering/primavera-cloud/rest-api/api-p6-import-export.html
[eppm-activity]: https://docs.oracle.com/en/industries/construction-engineering/primavera-p6-project/26/rest-api/api-activity.html
[eppm-relation]: https://docs.oracle.com/en/industries/construction-engineering/primavera-p6-project/26/rest-api/api-relationship.html
[eppm-job]: https://docs.oracle.com/en/industries/construction-engineering/primavera-p6-project/26/rest-api/op-job-schedule-post.html
[p6-user-guide]: https://docs.oracle.com/cd/G48902_01/English/User_Guides/p6_pro_user/toc.htm
[p6-import-guide]: https://docs.oracle.com/cd/G18296_01/English/admin/p6_pro_importing_exporting/toc.htm
[p6-activity-types]: https://docs.oracle.com/cd/G48902_01/English/User_Guides/p6_pro_user/activity_types.htm
[p6-duration-types]: https://docs.oracle.com/cd/G48902_01/English/User_Guides/p6_pro_user/define_activity_duration_types.htm
[p6-reflections]: https://docs.oracle.com/en/industries/construction-engineering/primavera-p6-professional/26/pro-user/creatingandusingreflections-20676a.html
[p6-xlsx-import]: https://docs.oracle.com/cd/G18296_01/English/admin/p6_pro_importing_exporting/import_project_in_xls_format.htm
[p6-xlsx-export]: https://docs.oracle.com/cd/G18296_01/English/admin/p6_pro_importing_exporting/export_project_data_to_an_xls_file.htm
[p6-level]: https://docs.oracle.com/cd/G18296_01/English/User_Guides/p6_pro_user/level_resources.htm
[p6-period]: https://docs.oracle.com/cd/G48902_01/English/User_Guides/p6_pro_user/store_period_performance.htm
[p6-ev]: https://docs.oracle.com/cd/G48902_01/English/User_Guides/p6_pro_user/define_earned_value_settings_for_a_specific_work_breakdown_structure_element.htm
[p6-baselines]: https://docs.oracle.com/cd/G48902_01/English/User_Guides/p6_pro_user/assign_baselines_to_projects.htm
[p6-visualizer]: https://docs.oracle.com/cd/G48902_01/English/User_Guides/p6_pro_user/66417.htm
[eppm-inventory]: https://docs.oracle.com/en/industries/construction-engineering/primavera-p6-project/26/rest-api/rest-endpoints.html
[eppm-assignments]: https://docs.oracle.com/en/industries/construction-engineering/primavera-p6-project/26/rest-api/api-resourceassignment.html
[eppm-curves]: https://docs.oracle.com/en/industries/construction-engineering/primavera-p6-project/26/rest-api/api-resourcecurve.html
[eppm-expense]: https://docs.oracle.com/en/industries/construction-engineering/primavera-p6-project/26/rest-api/api-activityexpense.html
[eppm-period]: https://docs.oracle.com/en/industries/construction-engineering/primavera-p6-project/26/rest-api/api-financialperiod.html
[eppm-access]: https://docs.oracle.com/cd/G48897_01/English/Admin/p6_eppm_application_admin/6597.htm
[eppm-dashboards]: https://docs.oracle.com/cd/G48897_01/p6help/en/6665.htm
[eppm-spread]: https://docs.oracle.com/en/industries/construction-engineering/primavera-p6-project/26/rest-api/api-spread.html
[eppm-timesheets]: https://docs.oracle.com/en/industries/construction-engineering/primavera-p6-project/26/rest-api/api-timesheet.html
[p6-exchange-formats]: https://docs.oracle.com/cd/G18296_01/English/admin/p6_pro_importing_exporting/importing_and_exporting_projects.htm
[eppm-level]: https://docs.oracle.com/en/industries/construction-engineering/primavera-p6-project/26/rest-api/op-job-level-post.html
[eppm-summarize]: https://docs.oracle.com/en/industries/construction-engineering/primavera-p6-project/26/rest-api/op-job-summarizeproject-post.html
