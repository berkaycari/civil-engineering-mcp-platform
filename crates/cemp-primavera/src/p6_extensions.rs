//! Typed Primavera P6 metadata structures stored inside `adapter_extensions["primavera_p6"]`.
//!
//! Keeps `cemp-schedule` 100% vendor-neutral while allowing deterministic, schema-validated
//! import, export, and round-trip checks for P6-specific concepts:
//! - Activity Codes (`ACTVTYPE`, `ACTVCODE`, `TASKACTV`)
//! - User Defined Fields (`UDFTYPE`, `UDFVALUE`)
//! - Linked Baseline Project summaries and task snapshots (`PROJECT.sum_base_proj_id` / `<BaselineProject>`)

use cemp_schedule::{ExactDecimal, ExtensionMap};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Key under `adapter_extensions` reserved for Primavera P6 metadata.
pub const PRIMAVERA_EXT_KEY: &str = "primavera_p6";

/// Sub-keys inside `model.adapter_extensions["primavera_p6"]` and entity extensions.
pub const EXT_ACTIVITY_CODE_TYPES: &str = "activity_code_types";
pub const EXT_ACTIVITY_CODE_VALUES: &str = "activity_code_values";
pub const EXT_ACTIVITY_CODES: &str = "activity_codes";
pub const EXT_UDF_DEFINITIONS: &str = "udf_definitions";
pub const EXT_UDFS: &str = "udfs";
pub const EXT_BASELINE: &str = "baseline";
pub const EXT_P6_ACCT_ID: &str = "p6_acct_id";

/// Primavera P6 Activity Code type scope.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Default,
    Serialize,
    Deserialize,
    JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PrimaveraActivityCodeScope {
    Global,
    Eps,
    #[default]
    Project,
}

impl PrimaveraActivityCodeScope {
    pub fn from_p6_xer(raw: &str) -> Self {
        match raw.trim() {
            "AS_Global" => Self::Global,
            "AS_EPS" => Self::Eps,
            _ => Self::Project,
        }
    }

    pub fn to_p6_xer(self) -> &'static str {
        match self {
            Self::Global => "AS_Global",
            Self::Eps => "AS_EPS",
            Self::Project => "AS_Project",
        }
    }

    pub fn to_pmxml_scope(self) -> &'static str {
        match self {
            Self::Global => "Global",
            Self::Eps => "EPS",
            Self::Project => "Project",
        }
    }
}

/// Typed P6 Activity Code Type definition (`ACTVTYPE`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PrimaveraActivityCodeType {
    pub code_type_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p6_actv_code_type_id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub scope: PrimaveraActivityCodeScope,
    #[serde(default = "default_short_len")]
    pub short_len: u32,
    #[serde(default)]
    pub seq_num: u32,
}

const fn default_short_len() -> u32 {
    20
}

/// Typed P6 Activity Code Value node (`ACTVCODE`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PrimaveraActivityCodeValue {
    pub code_value_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p6_actv_code_id: Option<String>,
    pub code_type_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_code_value_id: Option<String>,
    pub short_name: String,
    pub name: String,
    #[serde(default)]
    pub seq_num: u32,
}

/// Typed P6 Activity Code assignment on a single Activity (`TASKACTV`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PrimaveraActivityCodeAssignment {
    pub code_type_id: String,
    pub code_value_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub type_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// Primavera P6 User Defined Field logical data type (`UDFTYPE.logical_data_type`).
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Default,
    Serialize,
    Deserialize,
    JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PrimaveraUdfDataType {
    #[default]
    Text,
    Integer,
    Number,
    Cost,
    StartDate,
    FinishDate,
    Indicator,
}

impl PrimaveraUdfDataType {
    pub fn from_p6_xer(raw: &str) -> Self {
        match raw.trim() {
            "FT_INT" => Self::Integer,
            "FT_FLOAT" | "FT_FLOAT_2_DECIMALS" => Self::Number,
            "FT_MONEY" => Self::Cost,
            "FT_START_DATE" => Self::StartDate,
            "FT_END_DATE" => Self::FinishDate,
            "FT_STATICTYPE" => Self::Indicator,
            _ => Self::Text,
        }
    }

    pub fn to_p6_xer(self) -> &'static str {
        match self {
            Self::Text => "FT_TEXT",
            Self::Integer => "FT_INT",
            Self::Number => "FT_FLOAT_2_DECIMALS",
            Self::Cost => "FT_MONEY",
            Self::StartDate => "FT_START_DATE",
            Self::FinishDate => "FT_END_DATE",
            Self::Indicator => "FT_STATICTYPE",
        }
    }

    pub fn to_pmxml_type(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Integer => "Integer",
            Self::Number => "Double",
            Self::Cost => "Cost",
            Self::StartDate => "Start Date",
            Self::FinishDate => "Finish Date",
            Self::Indicator => "Indicator",
        }
    }
}

/// Target P6 XER table name for a User Defined Field.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PrimaveraUdfTargetTable {
    Project,
    ProjWbs,
    Task,
    Rsrc,
    TaskRsrc,
}

impl PrimaveraUdfTargetTable {
    pub fn from_p6_xer(raw: &str) -> Option<Self> {
        match raw.trim() {
            "PROJECT" => Some(Self::Project),
            "PROJWBS" => Some(Self::ProjWbs),
            "TASK" => Some(Self::Task),
            "RSRC" => Some(Self::Rsrc),
            "TASKRSRC" => Some(Self::TaskRsrc),
            _ => None,
        }
    }

    pub fn to_p6_xer(self) -> &'static str {
        match self {
            Self::Project => "PROJECT",
            Self::ProjWbs => "PROJWBS",
            Self::Task => "TASK",
            Self::Rsrc => "RSRC",
            Self::TaskRsrc => "TASKRSRC",
        }
    }

    pub fn to_pmxml_subject_area(self) -> &'static str {
        match self {
            Self::Project => "Project",
            Self::ProjWbs => "WBS",
            Self::Task => "Activity",
            Self::Rsrc => "Resource",
            Self::TaskRsrc => "Resource Assignment",
        }
    }
}

/// Typed P6 User Defined Field schema definition (`UDFTYPE`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PrimaveraUdfDefinition {
    pub udf_type_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p6_udf_type_id: Option<String>,
    pub table: PrimaveraUdfTargetTable,
    pub name: String,
    pub label: String,
    #[serde(default)]
    pub data_type: PrimaveraUdfDataType,
    #[serde(default)]
    pub super_flag: bool,
}

/// Typed P6 User Defined Field value attached to a single entity (`UDFVALUE`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PrimaveraUdfValue {
    pub udf_type_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number_value: Option<ExactDecimal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_id: Option<String>,
}

/// Per-activity baseline snapshot preserved from a linked baseline project (`TASK`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PrimaveraBaselineActivitySnapshot {
    pub activity_code: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p6_task_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planned_start: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planned_finish: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planned_duration_hours: Option<ExactDecimal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_start: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_finish: Option<String>,
}

/// Linked P6 baseline project summary & optional activity snapshots (`PROJECT.sum_base_proj_id`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PrimaveraBaselineSummary {
    pub baseline_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p6_baseline_proj_id: Option<String>,
    pub short_name: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_type: Option<String>,
    /// True when baseline rows were embedded in the XER/PMXML file; false when only an external ID reference was present.
    #[serde(default)]
    pub is_embedded_in_source: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planned_start: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planned_finish: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub activities: Vec<PrimaveraBaselineActivitySnapshot>,
}

/// Reads an optional typed field from `adapter_extensions["primavera_p6"][subkey]`.
pub fn read_p6_extension_field<T: for<'de> Deserialize<'de>>(
    exts: &ExtensionMap,
    subkey: &str,
) -> Result<Option<T>, String> {
    let Some(p6_map) = exts.get(PRIMAVERA_EXT_KEY) else {
        return Ok(None);
    };
    let Some(val) = p6_map.get(subkey) else {
        return Ok(None);
    };
    serde_json::from_value::<T>(val.clone())
        .map(Some)
        .map_err(|e| format!("Invalid adapter_extensions['{PRIMAVERA_EXT_KEY}']['{subkey}']: {e}"))
}

/// Writes a typed field into `adapter_extensions["primavera_p6"][subkey]`.
pub fn write_p6_extension_field<T: Serialize>(
    exts: &mut ExtensionMap,
    subkey: &str,
    value: &T,
) -> Result<(), serde_json::Error> {
    let serialized = serde_json::to_value(value)?;
    exts.entry(PRIMAVERA_EXT_KEY.to_string())
        .or_default()
        .insert(subkey.to_string(), serialized);
    Ok(())
}
