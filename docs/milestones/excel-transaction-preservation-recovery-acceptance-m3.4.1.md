# M3.4.1 Acceptance Record — Excel Transaction, Preservation & Recovery Hardening

**Date:** 2026-11-08<br/>
**Status:** Completed (including M3.4.1.1 and M3.4.1.2 reliability hardening)<br/>
**Milestone:** M3.4.1 / M3.4.1.1 / M3.4.1.2 of M3<br/>
**Target Branch:** `main`

## 1. Objectives & Delivered Capabilities

M3.4 introduced the initial four Excel MCP tools (`cemp_excel_inspect`, `cemp_excel_read_table`, `cemp_excel_table_preview`, and `cemp_excel_table_apply`). Independent code audits identified reliability and data integrity risks around workbook mutation, rollback handling, temporary file collisions, and preservation of unsupported OOXML features.

M3.4.1, M3.4.1.1, and M3.4.1.2 address and eliminate these risks while preserving full backward compatibility of the MCP tool contracts:

1. **Truly Fail-Closed Preservation Policy with Event-Driven XML Parsing (`quick-xml`)**:
   - Replaced substring heuristics with event-driven XML parsing (`quick-xml` 0.42) for syntax validation and feature inspection.
   - Enforces strict required presence of critical OOXML package parts (`[Content_Types].xml`, `_rels/.rels`, `xl/_rels/workbook.xml.rels`, `xl/workbook.xml`, `xl/styles.xml`).
   - Enforces a strict canonical CEMP OOXML package part whitelist (`[Content_Types].xml`, `_rels/.rels`, `xl/_rels/workbook.xml.rels`, `xl/workbook.xml`, `xl/styles.xml`, `xl/theme/theme1.xml`, `xl/sharedstrings.xml`, `docprops/app.xml`, `docprops/core.xml`, `xl/worksheets/sheet*.xml`). Any non-canonical part (e.g. `xl/drawings/`, `xl/charts/`, `xl/media/`, `customXml/`, etc.) triggers immediate fail-closed rejection.
   - Validates internal relationship targets in `_rels/.rels` and `xl/_rels/workbook.xml.rels` to ensure they resolve to existing package parts.
   - Rejects external relationship targets (`TargetMode="External"` or URI targets).
   - Rejects relationship entries missing required `Type` or `Target` attributes.
   - Cross-references sheets in `xl/workbook.xml` against `xl/_rels/workbook.xml.rels` and archive entries, rejecting unreferenced worksheet parts or invalid relationship IDs.
   - Detects formula cells even when prefixed with XML namespaces (e.g. `<x:f>`), whitespace-padded, or with varied attribute orders.
   - Detects custom cell styles and additional entries in `cellXfs`, custom named cell styles, and custom number formatting (`numFmts` / `numFmt`).
   - Detects worksheet cell style references (`s != "0"`).
   - Rejects worksheets containing merged cells (`<mergeCells>`), conditional formatting, hyperlinks, data validations, drawing relationships, or extension lists.
   - Rejects workbooks with hidden or very hidden worksheets, defined names, pivot tables, external references, custom fonts, custom fills, borders, or differential/table styles.
   - Detects and fails closed on malformed XML attributes and syntax errors.
   - Any XML syntax error, decompression error, or unmanaged worksheet strictly fails closed.
   - Rejected workbooks are left completely untouched; tests verify that original SHA-256 digests remain unchanged.

2. **Fail-Closed Backup Digest Verification & Safe Restoration**:
   - Computes the SHA-256 digest of the backup file immediately after moving the original target.
   - Fails closed if backup digest calculation fails or if the digest does not match the expected original SHA-256.
   - On verification failure, replacement is aborted, temporary files are removed, and the original target workbook is restored to its original path.
   - If restoration fails, the backup is preserved on disk and its exact recovery artifact path is reported in the transaction error. The last copy of user data is never deleted.

3. **Commit-Point Separation in Manifest & Workbook Transactions**:
   - Manifest replacement and backup cleanup are strictly decoupled via `ManifestUpdateResult` (`Committed`, `CommittedWithCleanupWarning`, `RolledBack`, `RecoveryRequired`).
   - Once the new `manifest.json` is successfully moved into place, the transaction is irrevocably committed.
   - A subsequent failure to delete the manifest backup file or the workbook backup file emits an advisory cleanup warning (`CommittedWithCleanupWarning`), preserving the backup on disk without rolling back the already-committed workbook or manifest.
   - Manifest and target workbook SHA-256 hashes are guaranteed to remain strictly synchronized.

4. **No-Clobber Backup File Allocation**:
   - Replaced flawed reservation patterns with `ExcelFileSystem::backup_file(&source, prefix)`.
   - Generates backup paths in the target directory using atomic sequence counters and UUID nonces (`.{stem}.{prefix}-{pid}-{seq}-{nonce}.{ext}`).
   - Explicitly verifies that destination paths do not pre-exist before moving, ensuring that existing files are never overwritten or clobbered.

5. **In-Process Concurrency Locking, TOCTOU Protection & Re-Containment**:
   - RAII `WorkbookLockGuard` serializes concurrent mutations against the same target file within the CEMP process.
   - Re-validates safe workspace path containment immediately prior to replacement.
   - TOCTOU guard re-computes target file digest immediately before replacement, aborting if the target file was modified concurrently after the preview token was issued.
   - Backup file existence and digest are verified before replacing the target workbook.

6. **Authoritative & Safe Preview Diff Semantics**:
   - `ExcelTablePreview` exposes explicit `diff_status` (`Calculated`, `NewFile`, `NewWorksheet`, `WorkbookUnavailable`, `WorksheetUnmanaged`, `InvalidTableMetadata`) and optional `diff_diagnostic`.
   - Prevents reporting misleading row diff counts (such as claiming all rows are new additions) when existing file inspection fails, the sheet is unmanaged, or metadata is invalid.
   - Calculates genuine row diffs against existing managed worksheet data:
     - `added_rows`: count of new row IDs not present in existing table.
     - `modified_rows`: count of existing row IDs whose cell values changed.
     - `unchanged_rows`: count of existing row IDs whose cell values are identical.
     - `deleted_rows`: count of existing row IDs not present in replacement table.
     - `added_or_modified_rows`: total count (`added_rows + modified_rows`).
   - Reports `operation` (`Create` or `Update`), `preservation_safe` (boolean), `preservation_issues` (detailed list), and `columns`.

## 2. Testing & Verification

1. **Preservation Tests (`crates/cemp-excel/tests/preservation_tests.rs`)**:
   - `preservation_accepts_clean_cemp_workbook`
   - `preservation_fails_closed_on_unknown_package_parts`
   - `preservation_fails_closed_on_xml_namespace_prefixed_formulas`
   - `preservation_fails_closed_on_corrupt_xml`
   - `preservation_fails_closed_on_missing_styles_xml`
   - `preservation_fails_closed_on_hidden_worksheets`
   - `preservation_fails_closed_on_missing_content_types`
   - `preservation_fails_closed_on_missing_root_rels`
   - `preservation_fails_closed_on_missing_workbook_rels`
   - `preservation_fails_closed_on_unresolvable_worksheet_target`
   - `preservation_fails_closed_on_relationship_missing_type_or_target`
   - `preservation_fails_closed_on_external_relationship_target`
   - `preservation_fails_closed_on_custom_cell_styles_in_cell_xfs`
   - `preservation_fails_closed_on_worksheet_cell_style_references`
   - `preservation_fails_closed_on_custom_number_formats`
   - `preservation_fails_closed_on_unreferenced_worksheet_part`
   - `preservation_fails_closed_on_malformed_xml_attributes`

2. **Transaction, Rollback, Preview & Failure Injection Tests (`apps/cemp-mcp/src/tools.rs`)**:
   - `preview_is_read_only_and_apply_requires_token_and_approval`
   - `apply_rejects_changed_target_after_preview`
   - `multi_sheet_cemp_managed_workbook_update_succeeds`
   - `fail_closed_rejects_unmanaged_sheet_and_preserves_target_sha`
   - `fail_closed_rejects_formulas_and_preserves_sha`
   - `target_workbook_concurrency_locking`
   - `failure_injection_temp_creation_error_leaves_target_untouched`
   - `failure_injection_readback_error_cleans_temp_and_preserves_target`
   - `failure_injection_replacement_failure_restores_original_target`
   - `failure_injection_replacement_and_restore_failure_reports_recovery_artifact`
   - `failure_injection_manifest_replace_failure_restores_original_target`
   - `manifest_replace_success_backup_cleanup_fail_stays_committed`
   - `workbook_backup_cleanup_fail_stays_committed`
   - `backup_path_collision_protection_no_clobber`
   - `failure_injection_backup_digest_calc_failure_restores_original`
   - `failure_injection_backup_digest_calc_failure_and_restore_failure_preserves_recovery_artifact`
   - `failure_injection_backup_digest_mismatch_restores_original`
   - `failure_injection_backup_digest_mismatch_and_restore_failure_preserves_recovery_artifact`
   - `preview_calculates_real_row_diff`
   - `preview_handles_unreadable_existing_workbook_safely`
   - `preview_handles_unmanaged_worksheet_safely`
   - `preview_handles_invalid_table_metadata_safely`
   - `preview_new_file_and_new_worksheet_status`
   - `toctou_pre_replacement_modification_aborts`

3. **Mandatory Quality Gates Passed**:
   - `cargo fmt --check`
   - `cargo check --workspace --all-targets`
   - `cargo test --workspace --all-targets` (debug profile)
   - `cargo test --workspace --release` (release profile)
   - `cargo clippy --workspace --all-targets -- -D warnings`
   - `git diff --check`
