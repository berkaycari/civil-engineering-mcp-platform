//! Versioned Primavera P6 XER & PMXML field mapping fidelity matrix (`P6-H2`).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Schema version for [`FieldMappingMatrix`].
pub const FIELD_MAPPING_MATRIX_SCHEMA_VERSION: &str = "cemp.primavera.field_mapping_matrix.v1";

/// Fidelity classification for each Primavera P6 field mapped into CEMP.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum FieldFidelityLevel {
    Exact,
    Normalized,
    PreservedRaw,
    Unsupported,
    OmittedWithApproval,
}

/// Single row in the Primavera P6 field mapping matrix.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FieldMappingEntry {
    pub entity: String,
    pub canonical_field: String,
    pub xer_field: String,
    pub pmxml_element: String,
    pub fidelity: FieldFidelityLevel,
    pub notes: String,
}

/// Complete versioned Primavera P6 field mapping matrix.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FieldMappingMatrix {
    pub schema_version: String,
    pub entries: Vec<FieldMappingEntry>,
}

fn entry(
    entity: &str,
    canonical_field: &str,
    xer_field: &str,
    pmxml_element: &str,
    fidelity: FieldFidelityLevel,
    notes: &str,
) -> FieldMappingEntry {
    FieldMappingEntry {
        entity: entity.to_string(),
        canonical_field: canonical_field.to_string(),
        xer_field: xer_field.to_string(),
        pmxml_element: pmxml_element.to_string(),
        fidelity,
        notes: notes.to_string(),
    }
}

/// Returns the versioned Primavera P6 XER / PMXML field mapping matrix.
pub fn primavera_field_mapping_matrix() -> FieldMappingMatrix {
    FieldMappingMatrix {
        schema_version: FIELD_MAPPING_MATRIX_SCHEMA_VERSION.to_string(),
        entries: vec![
            entry(
                "Project",
                "project_code / name",
                "PROJECT.proj_short_name / PROJECT.proj_name",
                "Project/Id / Project/Name",
                FieldFidelityLevel::Exact,
                "Scoped single-project selection required on multi-project files.",
            ),
            entry(
                "Project",
                "data_date / project_start / planned_project_finish",
                "PROJECT.last_recalc_date / plan_start_date / plan_end_date",
                "Project/DataDate / PlannedStartDate / MustFinishByDate",
                FieldFidelityLevel::Normalized,
                "Normalized to canonical ScheduleDateTime while preserving timezone/local semantics.",
            ),
            entry(
                "Project",
                "adapter_extensions.primavera_p6.sched_options",
                "SCHEDOPTIONS.*",
                "Project/ScheduleOptions (partial)",
                FieldFidelityLevel::PreservedRaw,
                "Retained losslessly in project adapter_extensions['primavera_p6']['sched_options']; does not mutate CPM without H4 parity.",
            ),
            entry(
                "Calendar",
                "default_working_week / exceptions",
                "CALENDAR.clndr_data",
                "Calendar/StandardWorkWeek / HolidayOrExceptions",
                FieldFidelityLevel::Normalized,
                "Split shifts and date exceptions parsed without guessing 8h/day on missing data.",
            ),
            entry(
                "Calendar",
                "adapter_extensions.primavera_p6.base_clndr_id",
                "CALENDAR.base_clndr_id / clndr_type / proj_id",
                "Calendar/BaseCalendarObjectId / Type / ProjectObjectId",
                FieldFidelityLevel::PreservedRaw,
                "Calendar scope and base calendar inheritance preserved in extensions.",
            ),
            entry(
                "WBS",
                "wbs_code / name / parent_wbs_id",
                "PROJWBS.wbs_short_name / wbs_name / parent_wbs_id",
                "WBS/Code / WBS/Name / WBS/ParentObjectId",
                FieldFidelityLevel::Normalized,
                "External EPS parent on project root mapped to None with raw ID preserved; duplicate branch short names deterministically disambiguated.",
            ),
            entry(
                "Activity",
                "activity_code / name / type / status / durations / dates",
                "TASK.task_code / task_name / task_type / status_code / *_drtn_hr_cnt / *_date",
                "Activity/Id / Name / Type / Status / *Duration / *Date",
                FieldFidelityLevel::Exact,
                "P6 pre-calculated early/late/float fields are never placed into calculation_results.",
            ),
            entry(
                "Activity",
                "constraints (primary & secondary)",
                "TASK.cstr_type/cstr_date & cstr_type2/cstr_date2",
                "Activity/PrimaryConstraint* & SecondaryConstraint*",
                FieldFidelityLevel::Normalized,
                "Primary and secondary constraints mapped to ScheduleConstraint plus raw extension preservation.",
            ),
            entry(
                "Relationship",
                "predecessor / successor / relationship_type / lag",
                "TASKPRED.pred_task_id / task_id / pred_type / lag_hr_cnt",
                "Relationship/PredecessorActivityObjectId / SuccessorActivityObjectId / Type / Lag",
                FieldFidelityLevel::Exact,
                "Cross-project external links counted and reported separately.",
            ),
            entry(
                "ResourceAssignment",
                "planned/actual/remaining quantities & costs",
                "TASKRSRC.target_*/act_reg_*/remain_*",
                "ResourceAssignment/Planned* / Actual* / Remaining*",
                FieldFidelityLevel::Exact,
                "Uses ExactDecimal money & quantities preserving Unknown vs 0.",
            ),
            entry(
                "ResourceRate",
                "effective-dated rate bands",
                "RSRCRATE.start_date / cost_per_qty / max_qty_per_hr",
                "Resource/ResourceRate/PricePerUnit",
                FieldFidelityLevel::PreservedRaw,
                "Primary rate mapped to unit_cost; multi-band counts flagged for H10.",
            ),
            entry(
                "ActivityCodes & UDFs",
                "adapter_extensions.primavera_p6",
                "ACTVTYPE / ACTVCODE / TASKACTV / UDFTYPE / UDFVALUE",
                "ActivityCodeType / ActivityCode / UDFType / Code / UDF",
                FieldFidelityLevel::Normalized,
                "Global vs project scope and typed UDF values preserved.",
            ),
            entry(
                "Expenses & Period Spreads",
                "PROJCOST / FINPERIOD / TASKFIN",
                "PROJCOST / FINPERIOD / TASKFIN",
                "ActivityExpense / FinancialPeriod",
                FieldFidelityLevel::Unsupported,
                "Preserved in XER provenance table counts; hard blocker for full financial reconstruction until H10.",
            ),
        ],
    }
}
