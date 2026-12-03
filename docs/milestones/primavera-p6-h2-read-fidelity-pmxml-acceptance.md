# P6-H2 Acceptance Record — XER Read Fidelity, Bounded PMXML Ingestion & Local XSD Validation

- **Milestone:** `P6-H2` (completing the `P6-H0` → `P6-H1` → `P6-H2` hardening trilogy)
- **Status:** **PASSED (Software & Offline / Local XSD Contract); Live P6 Host Round-Trip & Official Copyrighted Oracle `p6apibo.xsd` Remain External Operator Boundaries**
- **Branch:** `main`
- **Crates / Binaries:** `crates/cemp-primavera`, `apps/cemp-mcp`

---

## 1. Delivered Capabilities Across P6-H0, P6-H1, and P6-H2

| Phase | Commit / Scope | Primary Modules |
|---|---|---|
| `P6-H0` | Trustworthy capability matrix (`default_primavera_capability_matrix`), P0 fake XSD hash gate fix (`VerifiedXsdSource` cannot satisfy `xsd_schema_validated`), truthful Desktop `"PARTIAL"` discovery, preview write labeling, and approved sanitized fixture corpus + strict host-fixture gate. | `capability_matrix.rs`, `fixture_catalog.rs`, `pmxml_export.rs`, `desktop_introspection.rs`, `primavera.rs` |
| `P6-H1` | Scoped stable-identity round-trip comparator (`compare_schedule_roundtrip`), P6 v25 import settings allowlist (`P6ImportSettingsAllowlist`), `UpdateExistingProject` unrelated-project/dictionary leak detector (`check_update_existing_isolation`), disposable Turkish & progressed handoff cases, and reviewable evidence contract. | `host_roundtrip.rs`, `docs/milestones/primavera-p6-h1-roundtrip-evidence.md` |
| `P6-H2` | Cheap XER inventory (`inspect_xer_inventory`), versioned field mapping fidelity matrix (`primavera_field_mapping_matrix`), extended XER preservation (`SCHEDOPTIONS`, `base_clndr_id`, `cstr_type2`/`cstr_date2`, `PROJCOST`, multi-band `RSRCRATE`), bounded DTD/XXE-safe PMXML ingestion & audit (`inspect_pmxml_inventory`, `read_and_map_pmxml_bytes`), network-disabled local XSD validator (`validate_pmxml_against_local_xsd`), XER ↔ PMXML shared-field parity (`compare_xer_and_pmxml_shared_fields`), and MCP tools (`cemp_schedule_pmxml_audit` + `cemp_schedule_xer_audit` `inventory_only`). | `xer_inventory.rs`, `field_mapping_matrix.rs`, `pmxml_xsd.rs`, `pmxml_parser.rs`, `xer_mapping.rs`, `xer_calendar.rs`, `apps/cemp-mcp` |

---

## 2. Quality Gate Verification

All workspace Rust gates ran after the final edit and exited cleanly:

- `cargo fmt --all -- --check` — **PASSED**
- `cargo check --workspace --all-targets` — **PASSED**
- `cargo clippy --workspace --all-targets -- -D warnings` — **PASSED** (0 warnings)
- `cargo test --workspace --all-targets` — **PASSED**
- `cargo test --workspace --release` — **PASSED**
- `git diff --check` — **PASSED**

---

## 3. Explicitly Preserved External Boundaries

1. **Live Primavera P6 Professional GUI/DB Import & Re-Export:** Operator-executed on Windows P6 Professional `25.12.0.54843` per [`primavera-p6-h1-roundtrip-evidence.md`](primavera-p6-h1-roundtrip-evidence.md). Until host-originated re-exports are archived and verified, `M7.8` remains `PARTIAL` and offline exports never claim `ExportArtifactCertification::ImportReady`.
2. **Official Copyrighted Oracle `p6apibo.xsd` Bundle:** CEMP's local XSD validator executes deterministically with network/external resolution and DTD/XXE disabled against caller-supplied local XSD files, without bundling Oracle's copyrighted XSD in the repository.
