# Real-world workflow hardening | CEMP 0.5.2

Baseline 6bb0df2. Read-only review of final checks, MCP responses, drawing summaries and solver reconciliation. Archived observations are not new native runs. Use synthetic inputs and isolated copies only. Keep operator files and native companions intact. ADR 003/004/007 boundaries apply.

| HARD | Evidence and classification | Reproduction and acceptance gate | Initial status |
|---|---|---|---|
|01|Confirmed body read errors become empty requests or empty successful responses. Reported session loss has no trace proving this cause.|Inject oversized and interrupted streams. Preserve session, bounded errors, cancellation and resumable reads. Reconcile mutations before retry.|PARTIAL|
|02|Preview rejected missing signing material, deployment issue.|Compare fresh desktop and STDIO processes, verify key availability, expiry, binding and replay rejection. Require secure provisioning.|BLOCKED|
|03|External conversion succeeded. Native equivalence unconfirmed.|Round-trip isolated canonical, SDB and S2K models across locales and compare typed assignments, units and load definitions.|NOT REPRODUCED|
|04|Model-only copy reported NotRun, full directory reported Finished on all cases. Packaging gap.|Hash companions, reject traversal and stale or missing files, restore to new directory and reopen to verify every case.|NOT IMPLEMENTED|
|05|Frame graph excludes other paths. Material and dynamic inputs require engineering decisions.|Test disconnected, shell and link coupled structures with releases. Require supported active DOFs, applicable properties and evidence for every check.|HUMAN VALIDATION REQUIRED|
|06|Compact extraction insufficient for independent result audit.|Compare native case, mode, step, direction, units, provenance and extrema including generalized displacement and buckling. No independent spectral envelope subtraction.|BLOCKED|
|07|Both archived extraction calls returned errors. Cause unconfirmed.|Interrupt multi-case reads, resume stable pages with no duplicates and compare full output.|NOT REPRODUCED|
|08|CAD reflection wrapper obscures cause. Host closure unconfirmed.|Inject wrapped error then verify owned document open, save and reopen without affecting user sessions.|PARTIAL|
|09|Permissive drawing summary gives counts alone.|Group by layer, reason and type with representative handles. Preserve details and strict rejection. Check totals on large drawings.|PARTIAL|
|10|Reported missing openpyxl, interpreter-dependent.|Probe actual packaged interpreter and version, simulate missing module and verify user-authorized repair.|EXTERNAL DEPENDENCY|
|11|Excel COM rejected unknown approval_reference before execution, client invocation error.|Exercise published schema and reject extra fields. Rebuild and reopen eight-sheet workbook, check caches, errors and PDF.|PARTIAL|
|12|Length and area estimates omit placement. Method difference.|Separate estimates from certificates. Test kerf, grain, offcuts, part identity, stock bounds and non-overlap.|PARTIAL|
|13|Density, joint and allowance assumptions affect totals. Attribution unconfirmed.|Compare component ledger with source estimates and measured data. Keep waste, hardware and analytical mass distinct.|HUMAN VALIDATION REQUIRED|
|14|Schedule granularity differs. XER delivery cannot establish native parity.|Compare mapping, resources, calendars, lags, float and curing rules. Require native re-export evidence.|HUMAN VALIDATION REQUIRED|
|15|Temporary file ownership unconfirmed.|Track operation-owned paths across cancellation, crash and recovery. Require unrelated files and result companions unchanged.|NOT REPRODUCED|
|16|Final recalculated workbook differs from registered input.|Register final derivatives and verify dependency digests, units, model semantics and revision after edits.|PARTIAL|
|17|Installation flags do not prove authorization or readiness.|Check desktop and STDIO diagnostics with missing credentials and failed workers. Exclude secrets and payloads.|PARTIAL|
|18|Historical evidence spans different execution contexts.|Run regression, scale, fault and isolated native workflows. Record resource use, cleanup and blockers separately.|PARTIAL|

No release or push. A passing offline gate cannot certify native execution or physical feasibility.

## Verification and change record

| Phase | Status | Evidence, capability changes and residual risk |
|---|---|---|
| HARD-01 | PARTIAL | A body read error previously passed an empty request downstream or returned empty success. POST ingress now distinguishes 400 from 413 at 16 MiB. Failed response reads return 502 with retryable=false and reconcile_before_retry=true at interruption or over 32 MiB. Invalid streams have regression coverage. Previous STDIO disconnect cause remains NOT REPRODUCED. No automatic mutation retries or general recovery protocol added. |
| HARD-02 | PARTIAL | The HTTP supervisor resolves installation or environment credentials for its child. Standalone STDIO depends on its own environment. cemp_system_info now returns approval_signing_available per process. Signed SAP model preview checks configuration before conversion. The existing signer still checks the plan. Shared OS credential provisioning and cross-client replay tests remain open. |
| HARD-03 | PARTIAL | Live SAP-7 scratch test passed with four joints, three frames, zero maximum coordinate error and verified overwrite readback plus backup. Existing model builder reused. Full assignment parity for native S2K, locale variants, unsaved sessions and arbitrary production models remains unverified. |
| HARD-04 | PARTIAL | New offline Rust example exports explicitly selected same-stem siblings with solver version, byte lengths and SHA-256. Verification and restore reject invalid names, missing inventory members, digest changes and existing export targets. Restore uses a fresh directory. Archive integrity cannot establish that the operator included every companion or that results match the current solver. No automatic host launch or MCP package tool. |
| HARD-05 | PARTIAL | CHK-02 already considered links, shells and rigid groups. CHK-05 omitted links and rigid groups. Active positive or fixed translations now identify potential paths. Coupling-only support stays Blocked with affected IDs and coordinates. Inactive or zero stiffness alone fails. Timber lacking strength data requires review. CHK-01, 04 and 06 through 16 retain existing gates. No global stiffness rank proof, diaphragm or arbitrary release resolution. Independent review required. |
| HARD-06 | PARTIAL | Installed API signatures checked. Native BucklingFactor and GeneralizedDispl rows now include case, step, value and native unit context. Generalized rows retain definition and displacement type. No independent envelope subtraction. Compact rows are previews. Advanced torsion, irregular-story drift, amplification, shape and equilibrium comparisons still require independent verification. |
| HARD-07 | PARTIAL | Locked previews expose digest-bound individual case requests. Disk digest is checked before worker entry. Streaming digest replaces whole-file reads. Live two-batch smoke passed. Adaptive paging, persisted cursor, cancellation and automatic resume remain open. |
| HARD-08 | PARTIAL | The pipe returned an unhelpful reflection wrapper. Nested exception type and HRESULT now survive without raw messages. Named-pipe fault injection passed. No live owned-document DWG save/reopen proof. Host shutdown cause remains NOT REPRODUCED. |
| HARD-09 | PARTIAL | The reader serialized entire entity debug representations as types. Canonical DXF names now allow stable grouping by type, layer and reason. cemp_dxf_inspect retains individual warnings, and warning_groups includes counts and up to five distinct handles. Strict mode still fails. Warning counts do not measure semantic coverage. Severity classification and automated remediation remain open. |
| HARD-10 | EXTERNAL DEPENDENCY | Metadata alone incorrectly implied an importable backend. The worker now imports the loader before declaring readiness. Installed Python 3.12 lacked openpyxl. No global installation, packaged environment repair or dependency bundling. |
| HARD-11 | PARTIAL | Removed ambiguity in tool discovery, kept strict schema. Prevented source replacement, bounded formula samples and added OOXML cache auditing even without openpyxl. Native activation was denied. Turkish subprocess decoding previously lost the cause. New error reports stage, exception type and HRESULT only. Native rebuild, PDF and visual formatting remain BLOCKED. |
| HARD-12 | PARTIAL | Aggregate stock thresholds now explicitly indicate estimates. Optional placement provides deterministic first-fit cutting for homogeneous stock with inter-part kerf and rotation policy. Exact-fit, kerf, orientation, separation and oversized-rod tests passed. No automatic splicing, polygon nesting, measured offcut inventory, bevel allowance or optimality claim. |
| HARD-13 | PARTIAL | Density overrides could put nominal mass outside the reported interval. Bounds now include the override. Reject negative and invalid allowances. Report joint allowance, glue reserve, label allowance and density separately. Actual hardware, consumables, waste, test and analytical mass reconciliation remain HUMAN VALIDATION REQUIRED. |
| HARD-14 | PARTIAL | AwaitingOperatorHandoff returns exchange_parity=null and native_scheduling_verified=false. A supplied re-export can establish file comparison parity only. Existing scheduling tests passed. Granularity, crew and calendar equivalence still require explicit mapping. No live P6 import or scheduling claim. |
| HARD-15 | PARTIAL | Staging previously adopted existing operation directories and reaped any aged child. Exclusive creation, a portable ID check and a locked ownership marker now protect active and unrelated directories. Explicit cleanup, drop, concurrent isolation and zero-age reaping tested. Original CAD file origin NOT REPRODUCED. No broad deletion, startup sweeper or retention UI. |
| HARD-16 | PARTIAL | Reused streaming manifest hashing for workspace artifact digests. Existing containment and empty-file rejection remain. Manifest tampering and freshness tests passed. Hash equality alone does not prove semantic parity. No automatic final native package registration or comprehensive cross-application semantic ledger. |
| HARD-17 | PARTIAL | Desktop support summary includes process-local signing state. HTTP child and STDIO can differ. Existing per-source counts and redaction remain. Worker duration, archive and recovery dashboards remain open. |
| HARD-18 | PARTIAL | Targeted offline and isolated Windows runtime gates below. Release qualification and a full multi-host end-to-end run remain open. |

## MCP usage

- For cemp_sap2000_results_preview use a locked model and finished cases. Merge one case_read_plan.batches item at a time with the same model_file and unit_preset for cemp_sap2000_results_extract. Retain the SDB digest. Reconcile if the model changes. The plan excludes combinations. Read additional_case_results.unavailable and truncated before interpreting rows. A compact preview keeps at most 64 rows per new series. Request a unique raw_output_path to preserve the full series. Buckling factors are dimensionless. Displacements require the reported native unit code and displacement type.
- For cemp_excel_com_recalculate_export use input_file, a distinct output_xlsx_file or output_pdf_file, and approved=true. Optional arguments are overwrite_authorized, timeout_seconds and expected_project_revision. Never pass approval_reference. Read com_result.formula_cache_audit for saved worksheet, formula, missing cache and error counts. A cached value does not prove correctness.
- For cemp_dask_reconcile_mass_and_stock pass stock_sizes with rod_length_mm, sheet_length_mm, sheet_width_mm and allow_panel_rotation. Set options.kerf_mm explicitly. Rods require cut lengths and a single section. Four-corner panels require a common thickness and rectangle geometry. The first edge defines the length direction. The layout tracks each part, stock ID, position, orientation and size. Stock IDs refer to virtual stock. Validate stock grade, cutting angles, trim and fabrication constraints separately.
- For the offline package helper run the following from a disposable workspace with the Cargo manifest path adjusted if needed. Each input must be a regular sibling in the workspace. Explicitly list all required files. The manifest records an operator-declared version, not verified execution evidence. The helper caps uncompressed content at 4 GiB and 1,024 files and accepts a limited set of companion extensions. Keep an independent trusted digest of the archive.

```text
cargo run -p cemp-project --example sap2000_package -- export copy.zip VERSION sample.sdb sample.Y00 sample.LOG
cargo run -p cemp-project --example sap2000_package -- verify copy.zip
cargo run -p cemp-project --example sap2000_package -- restore copy.zip
```

Reopen only the restored copy, then call cemp_sap2000_analysis_reconcile with the expected target cases. No result package is promoted solely on archive verification.

## Windows runtime and performance

- Installed and workspace versions were 0.5.2. Installed system info detected the desktop hosts. Live SAP tests used the rebuilt debug MCP and .NET worker. No installed executable was replaced.
- An isolated copy of the complete archived native file set was opened through STDIO. Reconciliation reported locked and all target cases finished, with 21 status records. Preview offered 17 finished cases. Two summary reads with element forces and database-table cross-check disabled took 16.9 s and 20.7 s after 48.7 s reconciliation and 0.5 s preview. One returned six buckling factors. Both returned 64 generalized rows with truncation flagged and no unavailable categories. The temporary directory was removed after shutdown. These are partial reads, not full-model solver validation.
- Live Excel COM on synthetic eight-sheet input with 2,074 formulas failed during activation with 0x80070005. The worker now surfaces this instead of an empty error from a decoding exception. Offline cache fixture correctly identified one missing result and one formula error. AutoCAD bridge tests used simulated sessions. Primavera native import and re-export were not run.
- Windows debug DXF inspection compared cached pre-change and rebuilt libraries on the same read-only drawing. Three interleaved runs per build, elapsed milliseconds before 2827 / 1391 / 1779 and after 2297 / 2060 / 1814. Median 1779 to 2060 ms. Median sampled peak working set 96,505,856 to 96,624,640 bytes. Timing fluctuated under other workloads. No speedup claim. Both preserved 28,174 imported entities and 8,396 warning occurrences. The new summary has 1,211 groups, with 7,312 3DFACE and 1,084 TEXT warnings. No native solver before/after timing baseline was available.

## Validation and commit scope

- Targeted MCP suite passed 76 tests with five opt-in native tests ignored. SAP-7 was then run explicitly and passed. Four vendor example-based tests lacked their local sample files.
- Domain run passed 112 tests across DASK, DXF and project crates, excluding a manual exporter. A separate focused run passed 62 tests including 15 structural verification cases, the new stock scale test, staging isolation and package roundtrip. Runs overlap and should not be added.
- Desktop UI passed 19 tests. Supervisor suite passed 14 after the live server released the debug executable. Two earlier build attempts in that suite encountered Windows file locking.
- AutoCAD .NET passed 37 suites. SAP2000 .NET test executable passed. System Python passed 28 tests and skipped two requiring openpyxl. The repository worker virtual environment provided openpyxl 3.1.5. Its first run exposed Windows sharing violation 32 during XLSX publication when a paired row iterator retained an open ZIP entry. Explicit stream ownership now closes both readers before replacement. All 30 worker tests passed there, including early sample cutoff at 200 of 2,074 formulas. This is simulated COM output, not a live Excel success.
- Passed cargo fmt --all --check, cargo check --offline --workspace --all-targets, cargo clippy --offline --workspace --lib -- -D warnings and git diff --check. Full workspace debug and release test suites and all-target Clippy were not run. No milestone closure.
- Commit plan follows the HARD rows above. HARD-03 reuses the existing live verification gate. No standalone code change was needed for that test. No commits created in Work because Git metadata is read-only. No push, release, version change or external project modification.

## Follow-up verification

### HARD-01 and HARD-17 | Direct Codex HTTP

The managed HTTP entry and a separate cemp_local command can coexist. The observed HTTP credential matched Desktop. Work exposed only the standalone command. The two workspaces differed. A successful Gemini connection alone cannot confirm a Codex HTTP session.

| Stage | Installed Desktop from Work terminal | Isolated Windows server with installed Codex app-server |
| --- | --- | --- |
| TCP | BLOCKED on loopback port 43120 before HTTP | Passed on ephemeral loopback |
| Authentication | Untested here. Operator observed 401 without a token in regular PowerShell | 401 missing, 401 invalid, 200 valid |
| Session and list | Unavailable | Codex session attributed, 117 tools |
| Call and health counters | Unavailable | One cemp_system_info call, tool and total each increased by one |
| Desktop rendering | Live display unverified | No GUI attached. UI tests cover rendering separately |

Run from the repository root in a regular Windows PowerShell session with Python 3.11+ and Codex on PATH. Start Desktop with the same workspace as the standalone client and leave the server idle. The default probe uses a temporary Codex home and does not change user settings. Run only the desired mode, as each successful probe calls the tool once.

```powershell
.\workers\python-runtime\.venv\Scripts\python.exe .\scripts\verify_codex_http.py --prefer-http
```

Omit --prefer-http for diagnostics only. With --prefer-http the utility validates the standard managed HTTP configuration, verifies live counters and checks the workspace before backing up config.toml and setting enabled=false only on cemp_local. Keep the local backup private. Restart Codex after switching. Restore the previous enabled setting to re-enable STDIO. The optional --use-desktop-workspace accepts a different workspace explicitly. Use --isolated alone for development with a built debug MCP executable. A CLI probe cannot grant a separate Work runtime loopback permissions.

The rebuilt Desktop also offers an explicit HTTP preference after a healthy Codex session has been observed. The installed binaries and user settings were left untouched. Passed 5 Python regression tests including a byte-preserving backup and failed-probe check, Ruff, 14 supervisor/agent tests, 20 UI tests, TypeScript and both Rust formatting checks.

### Installed binary comparison

The operator's Windows terminal passed the three health checks. A Windows sharing violation during temporary Codex home cleanup masked the discovery result. The probe now retries cleanup, preserves the original result and polls discovery without retrying tool calls.

On separate ephemeral loopback ports the installed staged executable produced HTTP 200 followed by an incomplete chunked initialize body. Codex reported an SSE decoding error. The workspace debug executable returned a complete initialize body and passed the Codex call and counter checks. Eleven Python tests passed, including a real Windows file lock and a mocked Desktop launch. After fully exiting Desktop, run the probe with --start-desktop alone to request a process-local CEMP_DESKTOP_MCP_BIN override. Start the server in Desktop and verify separately. A normal launch still uses the packaged binary.

### Live Desktop verification with the workspace binary

The operator launched Desktop with CEMP_DESKTOP_MCP_BIN. Windows authentication checks passed and Codex listed 117 tools. The probe added one cemp_system_info call. Desktop showed one total and one for that tool. A separate call from the Work chat through the managed cemp HTTP connector succeeded. The same Desktop session then showed two total and two for cemp_system_info. No double counting was observed. The Work shell still could not connect to loopback port 43120. The chat connector was available independently. The standalone cemp_local configuration was preserved. Normal packaged startup still requires an updated binary.

### HARD-08 and HARD-11 | Native host checks

The CAD recovery plan now binds source, destination and document state. The plugin reopens staged output and compares units and entity count before publication. These checks do not prove geometric equivalence. Plugin build and 38/38 .NET suites passed. The isolated Core Console stopped at HKCU initialization with access denied (5). Native reopen remains unverified.

Run the following in an interactive Windows session with Excel installed. The test creates a temporary eight-sheet workbook, checks all 2,074 cached results, validates the PDF signature and compares original bytes. In Work, COM activation failed with 0x80070005 before recalculation.

```powershell
.\workers\python-runtime\.venv\Scripts\python.exe .\workers\python-runtime\verify_excel_com.py
```

**Readiness: PARTIAL.** Suitable for supervised validation of the tested paths. Do not infer construction readiness, native parity or release approval from this record.
