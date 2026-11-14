# CEMP Primavera PMXML Export Adapter Architecture (`crates/cemp-primavera`)

**Status:** Implemented (M7.6, Offline Structural & Streaming Self-Validation; Oracle XSD Not Bundled)
**Primary Modules:**
- `crates/cemp-primavera/src/pmxml_export.rs`
- `crates/cemp-primavera/src/export_canonical.rs`
- `crates/cemp-primavera/src/export_profile.rs`
- `crates/cemp-primavera/src/export_fs.rs`

**Schema Versions:**
- `cemp.primavera.export_manifest.v1` (`PrimaveraExportManifest`)
- `cemp.primavera.export_validation.v1` (`PrimaveraExportValidationReport`)

---

## 1. Native Oracle P6 Business Objects Format (Never MS Project XML)

[`export_schedule_model_to_pmxml`] emits native Oracle Primavera P6 XML rooted at `<APIBusinessObjects>` (never Microsoft Project MSPDI `<Project>` XML), bound explicitly to the target version's Oracle P6 Business Objects namespace (`PrimaveraExportVersion::pmxml_namespace()`):

- `20.12`: `http://xmlns.oracle.com/Primavera/P6/V20.12/API/BusinessObjects`
- `21.12`: `http://xmlns.oracle.com/Primavera/P6/V21.12/API/BusinessObjects`
- `22.12`: `http://xmlns.oracle.com/Primavera/P6/V22.12/API/BusinessObjects`
- `23.12`: `http://xmlns.oracle.com/Primavera/P6/V23.12/API/BusinessObjects`
- `24.12`: `http://xmlns.oracle.com/Primavera/P6/V24.12/API/BusinessObjects`

Unsupported versions fail closed under `Strict` mode (`PmxmlExportError::UnsupportedVersion`) without silent version fallback.

---

## 2. Deterministic Streaming XML Generation (`quick-xml`)

Using `quick_xml::Writer`, [`export_schedule_model_to_pmxml`] emits deterministically ordered business object collections:
1. `<Currency>` (`ObjectId`, `Id`, `Name`, `Symbol`, `DecimalPlaces`)
2. `<UnitOfMeasure>` (`ObjectId`, `Abbreviation`, `Name`)
3. `<Calendar>` (`ObjectId`, `Name`, `Type`, `IsDefault`, `HoursPerDay`, `HoursPerWeek`, `HoursPerMonth`, `HoursPerYear`, `<StandardWorkWeek>`, `<HolidayOrExceptions>`)
4. `<Resource>` (`ObjectId`, `Id`, `Name`, `ResourceType`, `DefaultUnitsPerTime`, `UnitOfMeasureObjectId`, `CurrencyObjectId`, `<PricePerUnit>` when known)
5. `<Project>` (`ObjectId`, `Id`, `Name`, `PlannedStartDate`, `MustFinishByDate`, `DataDate`, `CalendarObjectId`, `CurrencyObjectId`, plus nested `<WBS>`, `<Activity>`, `<ResourceAssignment>`)
6. `<Relationship>` (`ObjectId`, `PredecessorProjectObjectId`, `SuccessorProjectObjectId`, `PredecessorActivityObjectId`, `SuccessorActivityObjectId`, `Type`, `Lag`)

XML 1.0 disallowed control characters (`< 0x20` other than `\t`, `\n`, `\r`) are rejected under `Strict` mode (`EXPORT_XML_DISALLOWED_CONTROL_CHAR`), and standard XML special characters (`&`, `<`, `>`, etc.) are escaped strictly by `quick-xml`.

---

## 3. Honest XSD Provenance & Compatibility Gates (`PmxmlSchemaSource`)

- Because Oracle's copyrighted Primavera P6 XSD schema files are not bundled in this offline repository, [`PmxmlSchemaSource::NoneAvailable`] leaves `validation_report.xsd_schema_validated = false`.
- Under [`CompatibilityGatePolicy::RequireVerifiedNativeCompatibility`] in `Strict` mode, exporting with `PmxmlSchemaSource::NoneAvailable` blocks `ImportReady` (`PMXML_XSD_SCHEMA_NOT_AVAILABLE`) so synthetic profile checks are never mislabeled as official XSD verification.
- Under [`CompatibilityGatePolicy::AllowSyntheticProfileOnly`], outputs are certified as [`ExportArtifactCertification::StructurallyVerifiedSyntheticOnly`] with full `quick-xml` streaming self-validation (`pmxml_profile_validated = true`, `xsd_schema_validated = false`).

---

## 4. `quick-xml` Streaming Self-Validator

Every generated PMXML byte stream is re-parsed via `quick_xml::Reader` to verify:
1. Well-formed XML 1.0 structure (`syntax_well_formed`).
2. Root `<APIBusinessObjects>` tag and exact matching `xmlns` for `options.target_version`.
3. Unique integer `ObjectId` allocation across entity types.
4. Valid ISO 8601 `xsd:dateTime` timestamps (`%Y-%m-%dT%H:%M:%S`) with zero silent `00:00:00` date-only fabrication (`ScheduleDateTime::Date` without explicit time is rejected with `EXPORT_UNREPRESENTABLE_DATETIME` instead of inventing time-of-day).
5. Cross-entity foreign-key integrity (`WBS`, `Activity`, `Relationship`, `Resource`, `ResourceAssignment`, `Calendar`, `Currency`, `UnitOfMeasure`).
