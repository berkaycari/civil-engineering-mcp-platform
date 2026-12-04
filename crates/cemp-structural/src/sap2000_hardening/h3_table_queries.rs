//! `SAP-H3` — Native SAP2000 table catalog, bounded paged table queries, CSV offload,
//! and key-matched unit-aware coordinate cross-checks.

use crate::Sap2000UnitPreset;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

/// Inspection detail levels supported across native model & table queries (`SAP-H3`).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Sap2000ModelDetailLevel {
    Summary,
    StructuralGeometry,
    AnalysisMesh,
    InputTables,
    OutputTables,
}

/// Classification of a native SAP2000 interactive database table.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Sap2000TableKind {
    InputModel,
    OutputResults,
    AnalysisStatus,
}

/// Schema definition of a single field in a native SAP2000 table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000TableFieldSchema {
    pub field_key: String,
    pub data_type: String,
    pub native_unit: String,
    pub is_primary_key: bool,
}

/// Discoverable catalog metadata for a native SAP2000 table (`SAP-H3`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000TableCatalogEntry {
    pub table_key: String,
    pub version: String,
    pub kind: Sap2000TableKind,
    pub importable: bool,
    pub output_applicable: bool,
    pub supports_group_filter: bool,
    pub supports_case_combo_filter: bool,
    pub fields: Vec<Sap2000TableFieldSchema>,
}

/// Explicit query outcome distinguishing empty results from missing solve output or unauthorized calls.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Sap2000TableQueryStatus {
    Ok,
    EmptyQuery,
    MissingResults,
    UnsupportedTable,
    Unauthorized,
}

/// Stable pagination cursor bound to model revision and output selection (`SAP-H3`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000TableCursor {
    pub model_sha256: String,
    pub output_selection_signature: String,
    pub table_key: String,
    pub offset: usize,
    pub page_size: usize,
}

/// Bounded native table query specification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000TableQueryRequest {
    pub table_key: String,
    pub model_sha256: String,
    pub unit_preset: Sap2000UnitPreset,
    #[serde(default)]
    pub group_name: Option<String>,
    #[serde(default)]
    pub output_cases: Vec<String>,
    #[serde(default)]
    pub output_combos: Vec<String>,
    #[serde(default)]
    pub object_names: Vec<String>,
    #[serde(default)]
    pub selected_fields: Option<Vec<String>>,
    #[serde(default)]
    pub offset: usize,
    #[serde(default = "default_page_size")]
    pub page_size: usize,
    #[serde(default)]
    pub cursor: Option<Sap2000TableCursor>,
    #[serde(default)]
    pub offload_csv: bool,
    #[serde(default = "default_true")]
    pub authorized: bool,
}

fn default_page_size() -> usize {
    100
}

fn default_true() -> bool {
    true
}

/// Paged native table response with schema, units, omission metadata, and optional CSV offload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000TableQueryResponse {
    pub status: Sap2000TableQueryStatus,
    pub table_key: String,
    pub table_version: String,
    pub unit_preset: Sap2000UnitPreset,
    pub field_keys: Vec<String>,
    pub field_units: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub total_rows: usize,
    pub returned_rows: usize,
    pub omitted_fields: Vec<String>,
    pub next_cursor: Option<Sap2000TableCursor>,
    pub csv_payload: Option<String>,
    pub csv_sha256: Option<String>,
    pub detail: String,
}

/// Maximum rows returned per MCP page to prevent response overflow.
pub const MAX_SAP2000_TABLE_PAGE_SIZE: usize = 250;

fn f(key: &str, ty: &str, unit: &str, pk: bool) -> Sap2000TableFieldSchema {
    Sap2000TableFieldSchema {
        field_key: key.to_string(),
        data_type: ty.to_string(),
        native_unit: unit.to_string(),
        is_primary_key: pk,
    }
}

/// Returns the baseline discoverable catalog of core SAP2000 input, status, and output tables.
pub fn build_sap2000_table_catalog() -> Vec<Sap2000TableCatalogEntry> {
    vec![
        Sap2000TableCatalogEntry {
            table_key: "Joint Coordinates".to_string(),
            version: "26.2".to_string(),
            kind: Sap2000TableKind::InputModel,
            importable: true,
            output_applicable: false,
            supports_group_filter: true,
            supports_case_combo_filter: false,
            fields: vec![
                f("Joint", "string", "id", true),
                f("CoordSys", "string", "id", false),
                f("XorR", "f64", "L", false),
                f("Y", "f64", "L", false),
                f("Z", "f64", "L", false),
                f("SpecialJt", "bool", "flag", false),
            ],
        },
        Sap2000TableCatalogEntry {
            table_key: "Connectivity - Frame".to_string(),
            version: "26.2".to_string(),
            kind: Sap2000TableKind::InputModel,
            importable: true,
            output_applicable: false,
            supports_group_filter: true,
            supports_case_combo_filter: false,
            fields: vec![
                f("Frame", "string", "id", true),
                f("JointI", "string", "id", false),
                f("JointJ", "string", "id", false),
            ],
        },
        Sap2000TableCatalogEntry {
            table_key: "Connectivity - Area".to_string(),
            version: "26.2".to_string(),
            kind: Sap2000TableKind::InputModel,
            importable: true,
            output_applicable: false,
            supports_group_filter: true,
            supports_case_combo_filter: false,
            fields: vec![
                f("Area", "string", "id", true),
                f("NumJoints", "i64", "count", false),
                f("Joint1", "string", "id", false),
                f("Joint2", "string", "id", false),
                f("Joint3", "string", "id", false),
                f("Joint4", "string", "id", false),
            ],
        },
        Sap2000TableCatalogEntry {
            table_key: "Frame Section Assignments".to_string(),
            version: "26.2".to_string(),
            kind: Sap2000TableKind::InputModel,
            importable: true,
            output_applicable: false,
            supports_group_filter: true,
            supports_case_combo_filter: false,
            fields: vec![
                f("Frame", "string", "id", true),
                f("AnalSect", "string", "id", false),
                f("DesignSect", "string", "id", false),
            ],
        },
        Sap2000TableCatalogEntry {
            table_key: "Area Section Assignments".to_string(),
            version: "26.2".to_string(),
            kind: Sap2000TableKind::InputModel,
            importable: true,
            output_applicable: false,
            supports_group_filter: true,
            supports_case_combo_filter: false,
            fields: vec![
                f("Area", "string", "id", true),
                f("Section", "string", "id", false),
            ],
        },
        Sap2000TableCatalogEntry {
            table_key: "Material Properties 02 - Basic Mechanical Properties".to_string(),
            version: "26.2".to_string(),
            kind: Sap2000TableKind::InputModel,
            importable: true,
            output_applicable: false,
            supports_group_filter: false,
            supports_case_combo_filter: false,
            fields: vec![
                f("Material", "string", "id", true),
                f("UnitWeight", "f64", "F/L^3", false),
                f("UnitMass", "f64", "M/L^3", false),
                f("E1", "f64", "F/L^2", false),
                f("U12", "f64", "ratio", false),
                f("A1", "f64", "1/T", false),
            ],
        },
        Sap2000TableCatalogEntry {
            table_key: "Load Pattern Definitions".to_string(),
            version: "26.2".to_string(),
            kind: Sap2000TableKind::InputModel,
            importable: true,
            output_applicable: false,
            supports_group_filter: false,
            supports_case_combo_filter: false,
            fields: vec![
                f("LoadPat", "string", "id", true),
                f("DesignType", "string", "enum", false),
                f("SelfWtMult", "f64", "factor", false),
            ],
        },
        Sap2000TableCatalogEntry {
            table_key: "Load Case Definitions".to_string(),
            version: "26.2".to_string(),
            kind: Sap2000TableKind::InputModel,
            importable: true,
            output_applicable: false,
            supports_group_filter: false,
            supports_case_combo_filter: false,
            fields: vec![
                f("Case", "string", "id", true),
                f("Type", "string", "enum", false),
                f("RunCase", "bool", "flag", false),
            ],
        },
        Sap2000TableCatalogEntry {
            table_key: "Combination Definitions".to_string(),
            version: "26.2".to_string(),
            kind: Sap2000TableKind::InputModel,
            importable: true,
            output_applicable: false,
            supports_group_filter: false,
            supports_case_combo_filter: false,
            fields: vec![
                f("ComboName", "string", "id", true),
                f("ComboType", "string", "enum", false),
                f("CaseName", "string", "id", true),
                f("ScaleFactor", "f64", "factor", false),
            ],
        },
        Sap2000TableCatalogEntry {
            table_key: "Joint Loads - Force".to_string(),
            version: "26.2".to_string(),
            kind: Sap2000TableKind::InputModel,
            importable: true,
            output_applicable: false,
            supports_group_filter: true,
            supports_case_combo_filter: false,
            fields: vec![
                f("Joint", "string", "id", true),
                f("LoadPat", "string", "id", true),
                f("F1", "f64", "F", false),
                f("F2", "f64", "F", false),
                f("F3", "f64", "F", false),
            ],
        },
        Sap2000TableCatalogEntry {
            table_key: "Frame Loads - Distributed".to_string(),
            version: "26.2".to_string(),
            kind: Sap2000TableKind::InputModel,
            importable: true,
            output_applicable: false,
            supports_group_filter: true,
            supports_case_combo_filter: false,
            fields: vec![
                f("Frame", "string", "id", true),
                f("LoadPat", "string", "id", true),
                f("Dir", "string", "enum", false),
                f("DistI", "f64", "ratio", false),
                f("DistJ", "f64", "ratio", false),
                f("FOverLA", "f64", "F/L", false),
                f("FOverLB", "f64", "F/L", false),
            ],
        },
        Sap2000TableCatalogEntry {
            table_key: "Area Loads - Uniform".to_string(),
            version: "26.2".to_string(),
            kind: Sap2000TableKind::InputModel,
            importable: true,
            output_applicable: false,
            supports_group_filter: true,
            supports_case_combo_filter: false,
            fields: vec![
                f("Area", "string", "id", true),
                f("LoadPat", "string", "id", true),
                f("Dir", "string", "enum", false),
                f("UnifLoad", "f64", "F/L^2", false),
            ],
        },
        Sap2000TableCatalogEntry {
            table_key: "Joint Constraint Assignments".to_string(),
            version: "26.2".to_string(),
            kind: Sap2000TableKind::InputModel,
            importable: true,
            output_applicable: false,
            supports_group_filter: true,
            supports_case_combo_filter: false,
            fields: vec![
                f("Joint", "string", "id", true),
                f("Constraint", "string", "id", true),
            ],
        },
        Sap2000TableCatalogEntry {
            table_key: "Analysis Case Status".to_string(),
            version: "26.2".to_string(),
            kind: Sap2000TableKind::AnalysisStatus,
            importable: false,
            output_applicable: true,
            supports_group_filter: false,
            supports_case_combo_filter: true,
            fields: vec![
                f("Case", "string", "id", true),
                f("Status", "string", "enum", false),
            ],
        },
        Sap2000TableCatalogEntry {
            table_key: "Joint Displacements".to_string(),
            version: "26.2".to_string(),
            kind: Sap2000TableKind::OutputResults,
            importable: false,
            output_applicable: true,
            supports_group_filter: true,
            supports_case_combo_filter: true,
            fields: vec![
                f("Joint", "string", "id", true),
                f("OutputCase", "string", "id", true),
                f("StepType", "string", "enum", false),
                f("U1", "f64", "L", false),
                f("U2", "f64", "L", false),
                f("U3", "f64", "L", false),
            ],
        },
        Sap2000TableCatalogEntry {
            table_key: "Element Forces - Frames".to_string(),
            version: "26.2".to_string(),
            kind: Sap2000TableKind::OutputResults,
            importable: false,
            output_applicable: true,
            supports_group_filter: true,
            supports_case_combo_filter: true,
            fields: vec![
                f("Frame", "string", "id", true),
                f("Station", "f64", "L", true),
                f("OutputCase", "string", "id", true),
                f("P", "f64", "F", false),
                f("V2", "f64", "F", false),
                f("M3", "f64", "F*L", false),
            ],
        },
        Sap2000TableCatalogEntry {
            table_key: "Element Forces - Area Shells".to_string(),
            version: "26.2".to_string(),
            kind: Sap2000TableKind::OutputResults,
            importable: false,
            output_applicable: true,
            supports_group_filter: true,
            supports_case_combo_filter: true,
            fields: vec![
                f("Area", "string", "id", true),
                f("AreaElem", "string", "id", true),
                f("OutputCase", "string", "id", true),
                f("M11", "f64", "F*L/L", false),
                f("M22", "f64", "F*L/L", false),
                f("M12", "f64", "F*L/L", false),
            ],
        },
        Sap2000TableCatalogEntry {
            table_key: "Modal Participating Mass Ratios".to_string(),
            version: "26.2".to_string(),
            kind: Sap2000TableKind::OutputResults,
            importable: false,
            output_applicable: true,
            supports_group_filter: false,
            supports_case_combo_filter: true,
            fields: vec![
                f("OutputCase", "string", "id", true),
                f("StepNum", "i64", "mode", true),
                f("Period", "f64", "T", false),
                f("UX", "f64", "ratio", false),
                f("UY", "f64", "ratio", false),
                f("RZ", "f64", "ratio", false),
            ],
        },
    ]
}

fn selection_signature(req: &Sap2000TableQueryRequest) -> String {
    format!(
        "grp={}|cases={}|combos={}|objs={}",
        req.group_name.as_deref().unwrap_or(""),
        req.output_cases.join(","),
        req.output_combos.join(","),
        req.object_names.join(",")
    )
}

/// Executes a bounded, cursor-verified query over native table rows (`SAP-H3`).
pub fn execute_table_query(
    catalog: &[Sap2000TableCatalogEntry],
    raw_rows: &[BTreeMap<String, String>],
    request: &Sap2000TableQueryRequest,
    has_results_for_selection: bool,
) -> Sap2000TableQueryResponse {
    if !request.authorized {
        return Sap2000TableQueryResponse {
            status: Sap2000TableQueryStatus::Unauthorized,
            table_key: request.table_key.clone(),
            table_version: String::new(),
            unit_preset: request.unit_preset,
            field_keys: Vec::new(),
            field_units: Vec::new(),
            rows: Vec::new(),
            total_rows: 0,
            returned_rows: 0,
            omitted_fields: Vec::new(),
            next_cursor: None,
            csv_payload: None,
            csv_sha256: None,
            detail: "Table query denied: caller lacks read authorization for this workspace."
                .to_string(),
        };
    }

    let Some(entry) = catalog.iter().find(|e| e.table_key == request.table_key) else {
        return Sap2000TableQueryResponse {
            status: Sap2000TableQueryStatus::UnsupportedTable,
            table_key: request.table_key.clone(),
            table_version: String::new(),
            unit_preset: request.unit_preset,
            field_keys: Vec::new(),
            field_units: Vec::new(),
            rows: Vec::new(),
            total_rows: 0,
            returned_rows: 0,
            omitted_fields: Vec::new(),
            next_cursor: None,
            csv_payload: None,
            csv_sha256: None,
            detail: format!(
                "Table '{}' is not in the supported catalog.",
                request.table_key
            ),
        };
    };

    let sel_sig = selection_signature(request);
    let offset = if let Some(cursor) = &request.cursor {
        if cursor.model_sha256 != request.model_sha256
            || cursor.output_selection_signature != sel_sig
            || cursor.table_key != request.table_key
        {
            return Sap2000TableQueryResponse {
                status: Sap2000TableQueryStatus::MissingResults,
                table_key: request.table_key.clone(),
                table_version: entry.version.clone(),
                unit_preset: request.unit_preset,
                field_keys: Vec::new(),
                field_units: Vec::new(),
                rows: Vec::new(),
                total_rows: 0,
                returned_rows: 0,
                omitted_fields: Vec::new(),
                next_cursor: None,
                csv_payload: None,
                csv_sha256: None,
                detail: "Cursor invalidated: model revision or output selection changed."
                    .to_string(),
            };
        }
        cursor.offset
    } else {
        request.offset
    };

    if entry.output_applicable && !has_results_for_selection {
        return Sap2000TableQueryResponse {
            status: Sap2000TableQueryStatus::MissingResults,
            table_key: entry.table_key.clone(),
            table_version: entry.version.clone(),
            unit_preset: request.unit_preset,
            field_keys: entry.fields.iter().map(|f| f.field_key.clone()).collect(),
            field_units: entry.fields.iter().map(|f| f.native_unit.clone()).collect(),
            rows: Vec::new(),
            total_rows: 0,
            returned_rows: 0,
            omitted_fields: Vec::new(),
            next_cursor: None,
            csv_payload: None,
            csv_sha256: None,
            detail: format!(
                "No analysis results exist for '{}' under the requested case/combo selection.",
                entry.table_key
            ),
        };
    }

    let object_filter: BTreeSet<&str> = request.object_names.iter().map(String::as_str).collect();
    let case_filter: BTreeSet<&str> = request
        .output_cases
        .iter()
        .chain(request.output_combos.iter())
        .map(String::as_str)
        .collect();

    let primary_obj_field = entry
        .fields
        .first()
        .map(|f| f.field_key.as_str())
        .unwrap_or("");
    let filtered: Vec<&BTreeMap<String, String>> = raw_rows
        .iter()
        .filter(|row| {
            if !object_filter.is_empty() {
                let obj = row.get(primary_obj_field).map(String::as_str).unwrap_or("");
                if !object_filter.contains(obj) {
                    return false;
                }
            }
            if !case_filter.is_empty() && entry.supports_case_combo_filter {
                let c = row
                    .get("OutputCase")
                    .or_else(|| row.get("Case"))
                    .map(String::as_str)
                    .unwrap_or("");
                if !case_filter.contains(c) {
                    return false;
                }
            }
            if let Some(grp) = &request.group_name {
                if let Some(row_grp) = row.get("_group") {
                    if row_grp != grp {
                        return false;
                    }
                }
            }
            true
        })
        .collect();

    let (selected_fields, omitted_fields): (Vec<&Sap2000TableFieldSchema>, Vec<String>) =
        if let Some(req_fields) = &request.selected_fields {
            let wanted: BTreeSet<&str> = req_fields.iter().map(String::as_str).collect();
            let kept = entry
                .fields
                .iter()
                .filter(|f| wanted.contains(f.field_key.as_str()))
                .collect();
            let omitted = entry
                .fields
                .iter()
                .filter(|f| !wanted.contains(f.field_key.as_str()))
                .map(|f| f.field_key.clone())
                .collect();
            (kept, omitted)
        } else {
            (entry.fields.iter().collect(), Vec::new())
        };

    let field_keys: Vec<String> = selected_fields
        .iter()
        .map(|f| f.field_key.clone())
        .collect();
    let field_units: Vec<String> = selected_fields
        .iter()
        .map(|f| f.native_unit.clone())
        .collect();

    let page_size = request.page_size.clamp(1, MAX_SAP2000_TABLE_PAGE_SIZE);
    let total_rows = filtered.len();
    let page_rows: Vec<Vec<String>> = filtered
        .iter()
        .skip(offset)
        .take(page_size)
        .map(|row| {
            field_keys
                .iter()
                .map(|k| row.get(k).cloned().unwrap_or_default())
                .collect()
        })
        .collect();
    let returned_rows = page_rows.len();

    let next_cursor = if offset + returned_rows < total_rows {
        Some(Sap2000TableCursor {
            model_sha256: request.model_sha256.clone(),
            output_selection_signature: sel_sig,
            table_key: entry.table_key.clone(),
            offset: offset + returned_rows,
            page_size,
        })
    } else {
        None
    };

    let (csv_payload, csv_sha256) = if request.offload_csv {
        let mut lines = Vec::with_capacity(filtered.len() + 1);
        lines.push(field_keys.join(","));
        for row in &filtered {
            let vals: Vec<String> = field_keys
                .iter()
                .map(|k| row.get(k).cloned().unwrap_or_default())
                .collect();
            lines.push(vals.join(","));
        }
        let csv = lines.join("\n");
        let mut hasher = Sha256::new();
        hasher.update(csv.as_bytes());
        let sha = hex::encode(hasher.finalize());
        (Some(csv), Some(sha))
    } else {
        (None, None)
    };

    let status = if total_rows == 0 {
        Sap2000TableQueryStatus::EmptyQuery
    } else {
        Sap2000TableQueryStatus::Ok
    };

    Sap2000TableQueryResponse {
        status,
        table_key: entry.table_key.clone(),
        table_version: entry.version.clone(),
        unit_preset: request.unit_preset,
        field_keys,
        field_units,
        rows: page_rows,
        total_rows,
        returned_rows,
        omitted_fields,
        next_cursor,
        csv_payload,
        csv_sha256,
        detail: format!("Returned {returned_rows} of {total_rows} rows."),
    }
}

/// Retained key/coordinate disagreement record for the `SAP-H3` Joint Coordinates cross-check.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JointCoordinateDisagreement {
    pub joint_name: String,
    pub reason: String,
    pub oapi_xyz: Option<[f64; 3]>,
    pub table_xyz: Option<[f64; 3]>,
    pub max_component_delta: Option<f64>,
}

/// Key-matched, unit-aware `Joint Coordinates` cross-check report replacing cardinality-only checks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JointCoordinateCrossCheckReport {
    pub oapi_count: usize,
    pub table_count: usize,
    pub matched_count: usize,
    pub unit_preset: Sap2000UnitPreset,
    pub tolerance_length: f64,
    pub agrees_within_tolerance: bool,
    pub disagreements: Vec<JointCoordinateDisagreement>,
}

/// Compares OAPI `PointObj` coordinates against `DatabaseTables` `Joint Coordinates` rows
/// by joint key and unit-aware numerical tolerance, retaining all disagreements.
pub fn verify_joint_coordinates_crosscheck(
    oapi_joints: &BTreeMap<String, [f64; 3]>,
    table_joints: &BTreeMap<String, [f64; 3]>,
    unit_preset: Sap2000UnitPreset,
    tolerance_length: f64,
) -> Result<JointCoordinateCrossCheckReport, String> {
    if !tolerance_length.is_finite() || tolerance_length <= 0.0 {
        return Err("tolerance_length must be finite and > 0".to_string());
    }

    let mut all_keys = BTreeSet::new();
    all_keys.extend(oapi_joints.keys().cloned());
    all_keys.extend(table_joints.keys().cloned());

    let mut matched_count = 0usize;
    let mut disagreements = Vec::new();

    for key in all_keys {
        match (oapi_joints.get(&key), table_joints.get(&key)) {
            (Some(o), Some(t)) => {
                if o.iter().any(|v| !v.is_finite()) || t.iter().any(|v| !v.is_finite()) {
                    return Err(format!("Joint '{key}' contains non-finite coordinates"));
                }
                let dx = (o[0] - t[0]).abs();
                let dy = (o[1] - t[1]).abs();
                let dz = (o[2] - t[2]).abs();
                let max_delta = dx.max(dy).max(dz);
                if max_delta <= tolerance_length {
                    matched_count += 1;
                } else {
                    disagreements.push(JointCoordinateDisagreement {
                        joint_name: key,
                        reason: format!(
                            "coordinate delta {max_delta:.6} exceeds tolerance {tolerance_length:.6}"
                        ),
                        oapi_xyz: Some(*o),
                        table_xyz: Some(*t),
                        max_component_delta: Some(max_delta),
                    });
                }
            }
            (Some(o), None) => disagreements.push(JointCoordinateDisagreement {
                joint_name: key,
                reason: "present in OAPI PointObj but missing in DatabaseTables".to_string(),
                oapi_xyz: Some(*o),
                table_xyz: None,
                max_component_delta: None,
            }),
            (None, Some(t)) => disagreements.push(JointCoordinateDisagreement {
                joint_name: key,
                reason: "present in DatabaseTables but missing in OAPI PointObj".to_string(),
                oapi_xyz: None,
                table_xyz: Some(*t),
                max_component_delta: None,
            }),
            (None, None) => {}
        }
    }

    Ok(JointCoordinateCrossCheckReport {
        oapi_count: oapi_joints.len(),
        table_count: table_joints.len(),
        matched_count,
        unit_preset,
        tolerance_length,
        agrees_within_tolerance: disagreements.is_empty(),
        disagreements,
    })
}
