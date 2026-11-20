//! Version-aware XER template loading, SHA-256 verification, and scope isolation.
//!
//! XER is a proprietary tab-delimited relational exchange format. Genuine P6
//! reference templates are NOT bundled in this repository; tests and offline
//! verification must mark synthetic fixtures explicitly as
//! [`XerTemplateOrigin::SyntheticTestTemplate`].

use crate::encoding::compute_xer_bytes_sha256;
use crate::export_profile::PrimaveraExportVersion;
use crate::xer_model::{XerDocument, XerParseMode, XerReadOptions, XerTable};
use crate::xer_parser::{parse_xer_bytes, XerParseError};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

/// Provenance origin of an XER template used during export.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum XerTemplateOrigin {
    /// Verified genuine export produced by an actual Primavera P6 installation.
    GenuineVerifiedP6Template,
    /// Synthetic template fixture used strictly for offline parser/writer verification.
    /// Outputs produced from synthetic templates can NEVER be marked `ImportReady`.
    SyntheticTestTemplate,
}

/// Caller-supplied XER template bytes and expected integrity/version metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XerTemplateSpec {
    pub raw_bytes: Vec<u8>,
    pub expected_sha256: String,
    pub expected_version: PrimaveraExportVersion,
    pub origin: XerTemplateOrigin,
    pub description: String,
}

/// Verified and parsed template with extracted global dictionaries and reserved IDs.
#[derive(Debug, Clone)]
pub struct ParsedXerTemplate {
    pub document: XerDocument,
    pub verified_sha256: String,
    pub version: PrimaveraExportVersion,
    pub origin: XerTemplateOrigin,
    pub description: String,
    /// Preserved global `CURRTYPE` mapping (`curr_short_name -> p6 curr_id`).
    pub currency_ids_by_code: BTreeMap<String, u64>,
    /// Preserved global `UMEASURE` mapping (`unit_abbrev -> p6 unit_id`).
    pub unit_ids_by_abbrev: BTreeMap<String, u64>,
    /// Preserved non-project global dictionary tables (`CURRTYPE`, `UMEASURE`).
    pub preserved_global_tables: Vec<XerTable>,
    /// All numeric primary keys observed across the template so newly allocated
    /// IDs never collide with template records.
    pub reserved_ids_by_table: BTreeMap<String, BTreeSet<u64>>,
    /// Any `PROJECT.proj_id` entries found inside the template (kept strictly isolated).
    pub unrelated_project_ids: Vec<String>,
}

/// Errors raised when loading or verifying an XER reference template.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum XerTemplateError {
    #[error("Template SHA-256 mismatch: expected '{expected}', computed '{actual}'")]
    Sha256Mismatch { expected: String, actual: String },
    #[error("Template parsing failed: {0}")]
    Parse(#[from] XerParseError),
    #[error(
        "Template XER version '{found}' does not match requested/expected export version '{expected:?}'"
    )]
    VersionMismatch {
        found: String,
        expected: PrimaveraExportVersion,
    },
    #[error("Requested export version {0:?} is unsupported for XER templates")]
    UnsupportedVersion(PrimaveraExportVersion),
    #[error("Template is missing required global reference table '{table}'")]
    MissingRequiredGlobalTable { table: &'static str },
}

/// Loads, hashes, strictly parses, and isolates an XER template prior to export.
pub fn load_and_verify_xer_template(
    spec: &XerTemplateSpec,
) -> Result<ParsedXerTemplate, XerTemplateError> {
    if matches!(
        spec.expected_version,
        PrimaveraExportVersion::Unsupported(_)
    ) {
        return Err(XerTemplateError::UnsupportedVersion(
            spec.expected_version.clone(),
        ));
    }

    let actual_sha = compute_xer_bytes_sha256(&spec.raw_bytes);
    if actual_sha != spec.expected_sha256 {
        return Err(XerTemplateError::Sha256Mismatch {
            expected: spec.expected_sha256.clone(),
            actual: actual_sha,
        });
    }

    let doc = parse_xer_bytes(
        &spec.raw_bytes,
        &XerReadOptions {
            parse_mode: XerParseMode::Strict,
            ..Default::default()
        },
    )?;

    let parsed_ver = PrimaveraExportVersion::parse_strict(&doc.header.version);
    if parsed_ver != spec.expected_version {
        return Err(XerTemplateError::VersionMismatch {
            found: doc.header.version,
            expected: spec.expected_version.clone(),
        });
    }

    if doc.table("CURRTYPE").is_none() {
        return Err(XerTemplateError::MissingRequiredGlobalTable { table: "CURRTYPE" });
    }
    if doc.table("UMEASURE").is_none() {
        return Err(XerTemplateError::MissingRequiredGlobalTable { table: "UMEASURE" });
    }

    let mut reserved_ids_by_table: BTreeMap<String, BTreeSet<u64>> = BTreeMap::new();
    for (tbl_name, pk_col) in [
        ("CURRTYPE", "curr_id"),
        ("UMEASURE", "unit_id"),
        ("CALENDAR", "clndr_id"),
        ("PROJECT", "proj_id"),
        ("PROJWBS", "wbs_id"),
        ("RSRC", "rsrc_id"),
        ("RSRCRATE", "rsrc_rate_id"),
        ("TASK", "task_id"),
        ("TASKPRED", "task_pred_id"),
        ("TASKRSRC", "taskrsrc_id"),
    ] {
        let mut set = BTreeSet::new();
        if let Some(tbl) = doc.table(tbl_name) {
            for row in &tbl.rows {
                if let Some(raw_pk) = row.get_non_empty(pk_col) {
                    if let Ok(id) = raw_pk.parse::<u64>() {
                        set.insert(id);
                    }
                }
            }
        }
        reserved_ids_by_table.insert(tbl_name.to_string(), set);
    }

    let mut currency_ids_by_code = BTreeMap::new();
    if let Some(curr_tbl) = doc.table("CURRTYPE") {
        for row in &curr_tbl.rows {
            if let (Some(id_s), Some(code)) = (
                row.get_non_empty("curr_id"),
                row.get_non_empty("curr_short_name"),
            ) {
                if let Ok(id) = id_s.parse::<u64>() {
                    currency_ids_by_code.insert(code.to_ascii_uppercase(), id);
                }
            }
        }
    }

    let mut unit_ids_by_abbrev = BTreeMap::new();
    if let Some(unit_tbl) = doc.table("UMEASURE") {
        for row in &unit_tbl.rows {
            if let (Some(id_s), Some(abbr)) = (
                row.get_non_empty("unit_id"),
                row.get_non_empty("unit_abbrev"),
            ) {
                if let Ok(id) = id_s.parse::<u64>() {
                    unit_ids_by_abbrev.insert(abbr.to_ascii_lowercase(), id);
                }
            }
        }
    }

    let unrelated_project_ids = doc
        .table("PROJECT")
        .map(|tbl| {
            tbl.rows
                .iter()
                .filter_map(|r| r.get_non_empty("proj_id").map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default();

    let mut preserved_global_tables = Vec::new();
    for global_name in ["CURRTYPE", "UMEASURE"] {
        if let Some(tbl) = doc.table(global_name) {
            preserved_global_tables.push(tbl.clone());
        }
    }

    Ok(ParsedXerTemplate {
        document: doc,
        verified_sha256: actual_sha,
        version: parsed_ver,
        origin: spec.origin,
        description: spec.description.clone(),
        currency_ids_by_code,
        unit_ids_by_abbrev,
        preserved_global_tables,
        reserved_ids_by_table,
        unrelated_project_ids,
    })
}

/// Builds a clearly labelled synthetic XER template for offline tests and diagnostics.
///
/// Explicitly marked [`XerTemplateOrigin::SyntheticTestTemplate`] so exports using this
/// helper are never represented as genuine Primavera P6 exports or `ImportReady`.
pub fn build_synthetic_test_xer_template(version: &PrimaveraExportVersion) -> XerTemplateSpec {
    let ver_str = version.xer_header_version().unwrap_or("22.12");
    let text = format!(
        concat!(
            "ERMHDR\t{ver}\t2026-06-01\tCempSyntheticTemplate\tsynthetic\tSYNDB\tUSD\n",
            "%T\tCURRTYPE\n",
            "%F\tcurr_id\tdecimal_digit_cnt\tcurr_symbol\tdecimal_symbol\tdigit_group_symbol\tpos_curr_fmt_type\tneg_curr_fmt_type\tcurr_type\tcurr_short_name\tgroup_digit_cnt\tbase_exch_rate\n",
            "%R\t1\t2\t$\t.\t,\t#1.1\t(#1.1)\tUS Dollar\tUSD\t3\t1\n",
            "%R\t2\t2\t€\t.\t,\t#1.1\t(#1.1)\tEuro\tEUR\t3\t1\n",
            "%R\t3\t2\tTL\t.\t,\t#1.1\t(#1.1)\tTurkish Lira\tTRY\t3\t1\n",
            "%T\tUMEASURE\n",
            "%F\tunit_id\tunit_abbrev\tunit_name\n",
            "%R\t10\thr\tHour\n",
            "%R\t11\tday\tDay\n",
            "%R\t12\tm3\tCubic Meter\n",
            "%R\t13\tm2\tSquare Meter\n",
            "%R\t14\tkg\tKilogram\n",
            "%R\t15\tt\tTonne\n",
            "%R\t16\tea\tEach\n",
            "%E\n"
        ),
        ver = ver_str
    );
    let raw_bytes = text.into_bytes();
    let expected_sha256 = compute_xer_bytes_sha256(&raw_bytes);
    XerTemplateSpec {
        raw_bytes,
        expected_sha256,
        expected_version: version.clone(),
        origin: XerTemplateOrigin::SyntheticTestTemplate,
        description: format!(
            "CEMP M7.6 synthetic offline test template for P6 {ver_str} (not genuine P6 export)"
        ),
    }
}
