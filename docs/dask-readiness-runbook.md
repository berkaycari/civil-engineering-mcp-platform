# CEMP DASK Competition Readiness & Operator Runbook (`H8`)

## 1. Stable `cemp-mcp.exe` Binary & `mcp_config.json` Recipe (`DASK-001`)

To prevent IDE sessions from running obsolete milestone binaries (e.g., `target\m6.6-release\release\cemp-mcp.exe`) or colliding with locked build outputs in `target\release`, build and stage the stable launcher:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/install-cemp-bin.ps1
```

This produces `bin/cemp-mcp.exe` (verified with `--system-info`). Point `C:\Users\Berkay\.gemini\config\mcp_config.json` (or `.gemini\antigravity\mcp_config.json`) at:

```json
{
  "mcpServers": {
    "cemp-yildirim-tower": {
      "command": "C:\\Users\\Berkay\\Desktop\\civil-engineering-mcp-platform\\bin\\cemp-mcp.exe",
      "args": [
        "--workspace",
        "C:\\Users\\Berkay\\Desktop\\dask yarışma",
        "--profiles",
        "core,cad,excel,rfem,schedule,python,dask"
      ],
      "cwd": "C:\\Users\\Berkay\\Desktop\\civil-engineering-mcp-platform",
      "timeoutSeconds": 300
    }
  }
}
```

> **Tip (Low-Context Discovery Mode):** Start with `--profiles minimal` (`5` active tools, **99%** lower schema token footprint) and activate domains on demand via `cemp_capabilities_search` / `cemp_capability_describe`.

---

## 2. End-to-End DASK Competition Workflows (`A`–`E`)

1. **Inspect & Rule Audit:** Call `cemp_dask_inspect_and_validate` on an isolated workspace copy of `Orgu_Avlu_R04_Model.json` (or `R05`). Audits `1.0.0–1.4.0` schemas, `1.4.0` `designRelations`, `wallAssemblies` splice status, `30–70 mm` wall spans, `6×6 mm` sections, and `>= 25 mm` baseplate margins.
2. **Mass, Stock & Revision Comparison:** Call `cemp_dask_reconcile_mass_and_stock` with optional `baseline_model_file` to reconcile `120/160/220 kg/m³` mass brackets, `<= 1,000 g` limits, `300` rod / `40` sheet stocks, and relocated column/wall deltas (`R04` vs `R05`). Never promotes `estimated` inventory values to `measured`.
3. **Lab Calibration & Scientific Stack (M8):**
   - Run `cemp_python_worker_execute` with `cemp.scientific.balsa_coupon_stats.v1` on weighed rod/sheet samples, `cemp.scientific.kyh_response_envelope.v1` on KYH accelerograms, and `cemp.scientific.parameter_sensitivity_sweep.v1` for stiffness studies.
   - Feed verified lab weights, orthotropic constants, joint test stiffnesses, and KYH records into `cemp_dask_calibration_update`.
4. **Cross-Discipline Model Conversion & Execution:**
   - Call `cemp_dask_convert_extended` to write SI `ExtendedStructuralModel` and `DaskEntityIdMap` JSON files cleanly (>1 MiB models automatically stay file-referenced).
   - Inspect/mutate CAD drawings via `cemp_autocad_*` / `cemp_dxf_*`; inspect/patch styled multi-sheet `.xlsx` schedules via `cemp_excel_inspect_formulas` + `cemp_excel_patch_preview`/`_apply`; solve & verify RFEM 6 models via `cemp_rfem_*` + `cemp_structural_verify`.
5. **Workshop Assembly CPM & Cross-Artifact Provenance:**
   - Call `cemp_dask_assembly_schedule` to map every DASK part, column splice, gusset, and story cure gate into an acyclic M7 `ScheduleModel` and export `.xer`/`.pmxml` via `cemp_schedule_primavera_export`.
   - Call `cemp_dask_cross_artifact_verify` (`register_artifacts=true`) to bind all discipline artifacts into `manifest.json` and `DaskCrossArtifactProvenanceBundle`.

---

## 3. Fail-Closed Governance Rules

- Level 7 `EngineeringChecked` promotion stays **blocked** whenever any balsa/joint mass/stiffness remains `Estimated`/`Unknown`, `wallAssemblies` splice capacity lacks `jointApproval`, or live RFEM/SAP2000 results + independent engineer review are absent.
- Original competition deliverables under `C:\Users\Berkay\Desktop\dask yarışma` must never be overwritten in place by automated verification harnesses; CEMP test suites always run against isolated temporary scratch clones.

---

## 4. Engineering Readiness Audits (`Workstreams A–D` / `Gates A–E`)

Before accepting any DASK structural model (`Orgu_Avlu_R05` or future revisions) for competition predictions:

1. **Offline Physical Topology, Material, Earthquake & Provenance Bypass Suites:**
   ```powershell
   cargo test -p cemp-structural --test engineering_readiness_test
   cargo test -p cemp-dask --test dask_engineering_readiness_test
   ```
   Runs `cemp_structural::engineering_readiness` and `cemp_dask::readiness` strictly read-only against R05 inputs (verifying Desktop source SHA-256 invariance, `1,183` raw / `777` merged components, `456` duplicate-coord pairs, `3,406` `0.1–15 mm` gaps, `85.38%` isotropic `G` anomaly, missing 13 ortho properties, identical KYH placeholders, and `TH-KYH2` `GlobalY` vs Spec §6.3 `GlobalX` axis defect).
2. **Closed-Loop SAP2000 Model Readback & Live Verification (`Stage 4`):**
   ```powershell
   cargo test -p cemp-mcp --test dask_engineering_readiness_e2e_test -- --include-ignored --test-threads=1 --nocapture
   ```
   Verifies readback across joint restraints, translational masses, frame connectivity/sections, area vertices, mass-source persistence (`GetMassSource`), and all 9 independent orthotropic constants, while proving raw uncoupled `Orgu_Avlu_R05` exhibits negative mechanism `f1 < 0 Hz` and keeps Gates A/B/C/E `BLOCKED`.
3. **Current Readiness Artifacts (`docs/engineering/dask-readiness/`):**
   - [`topology-audit-report.md`](engineering/dask-readiness/topology-audit-report.md) & [`topology-audit-report.json`](engineering/dask-readiness/topology-audit-report.json)
   - [`material-calibration-report.md`](engineering/dask-readiness/material-calibration-report.md) & [`material-provenance-record.json`](engineering/dask-readiness/material-provenance-record.json)
   - [`earthquake-record-validation-report.md`](engineering/dask-readiness/earthquake-record-validation-report.md) & [`earthquake-input-audit.json`](engineering/dask-readiness/earthquake-input-audit.json)
   - [`dask-engineering-readiness-acceptance-report.md`](engineering/dask-readiness/dask-engineering-readiness-acceptance-report.md)
