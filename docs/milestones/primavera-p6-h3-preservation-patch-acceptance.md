# P6-H3 Acceptance Record — Preservation-First XER Edits & Transactional Publishing

- **Milestone:** `P6-H3` — Preservation-First XER Edits & Transactional Publishing
- **Status:** **PASSED (Software, Preservation Patch, Signed Approval & Transactional Recovery Gates; Live P6 Host GUI Import Remains External Operator Boundary)**
- **Branch:** `main`
- **Crate / Module:** `crates/cemp-primavera/src/xer_patch.rs`, `crates/cemp-primavera/tests/p6_h3_preservation_patch_and_publish_tests.rs`

---

## 1. Implemented Capabilities

1. **Row/Field-Level XER Preservation Patcher (`xer_patch.rs`):**
   - Bounded `XerPatchOperation` set (`PatchActivity`, `CreateActivity`, `DeleteActivity`, `AddRelationship`, `PatchRelationship`, `DeleteRelationship`) scoped strictly to `selected_p6_proj_id`.
   - Preserves untouched rows, untouched columns, table/column order, original `XerEncoding` (`UTF-8`, `UTF-8 BOM`, `CP1252`, `CP1254`), exact `\r\n` vs `\n` line endings, unrelated projects, and shared dictionaries (`CURRTYPE`, `UMEASURE`, `CALENDAR`).
   - Fails closed on wrong project (`XER_PATCH_WRONG_PROJECT`), duplicate activity IDs (`XER_PATCH_DUPLICATE_ACTIVITY_ID`), ambiguous matches, implicit deletes (`XER_PATCH_IMPLICIT_DELETE_REJECTED`), and dangling `TASKPRED` references (`XER_PATCH_DANGLING_REFERENCE`).
2. **Read-Only Preview & Signed Approval Binding (`preview_xer_patch`):**
   - Computes `original_xer_sha256`, `canonical_patch_sha256`, before/after field deltas, impacted activity codes, probable schedule impact notes, and issues a `cemp.ptok.v1` `SignedApprovalToken` bound to patch hash, original XER hash, project ID/revision, destination path, and overwrite authorization.
3. **Advisory-Locked Transactional Commit, Journal & Recovery (`apply_xer_patch_transactional`, `reconcile_publication_journal`):**
   - Serializes concurrent writers via OS + intra-process `acquire_advisory_lock` on `.cemp/xer_publish.lock`.
   - Re-verifies token signature + replay nonce ledger, source SHA-256, `manifest.json` project/revision, and overwrite authorization inside the critical section.
   - Refuses overwriting the source XER; writes atomically, performs independent readback & `check_update_existing_isolation`, persists `.cemp/xer_publish_journal.json` (`Staged` → `ReadbackVerified` → `ManifestCommitted` / `RolledBack`), rolls back on interruption/failure, and registers `ArtifactType::ScheduleXer` in `manifest.json`.

---

## 2. Verification Summary

- `cargo fmt --all -- --check` — **PASSED**
- `cargo check --workspace --all-targets` — **PASSED**
- `cargo clippy --workspace --all-targets -- -D warnings` — **PASSED**
- `cargo test -p cemp-primavera --all-targets` — **PASSED** (including `p6_h3_preservation_patch_and_publish_tests` 3/3)
- `git diff --check` — **PASSED**

---

## 3. External Boundary

Human GUI import of an approved patched `.xer` into an isolated Primavera P6 Professional `25.12.0.54843` copy remains an operator-executed step outside automated CI.
