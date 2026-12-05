//! Typed XLSX inspection and creation for CEMP.
//!
//! This crate deliberately separates stored formulas from evaluated values:
//! it can write formulas and read cached cell values, but it does not calculate
//! formulas. A spreadsheet application or future calculation engine is required
//! to refresh formula results.

use calamine::{open_workbook_auto, Data, Reader};
use cemp_units::{
    EngineeringTable, EngineeringUnit, QuantityValue, SourceCoordinate, TableCell, TableCellValue,
    TableColumn, TableDataType, TableDefinition, TableDiagnostic, TableProvenance, TableRow,
};
use rust_xlsxwriter::Workbook;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use thiserror::Error;

pub mod preservation;
pub mod takeoff;

pub use preservation::{
    assess_workbook_preservation, assess_workbook_preservation_with_mode,
    inspect_workbook_features, ExcelTableInventory, FormulaCacheSummary, NamedRangeInventory,
    PageSetupInventory, PreservationMode, WorkbookFeatureInventory, WorkbookPackageInventory,
    WorkbookPreservationAssessment, WorkbookPreservationReport,
};
pub use takeoff::{
    compute_source_entity_id, extract_geometry_measurements,
    extract_geometry_measurements_with_policy, quantity_report_from_table, quantity_report_table,
    quantity_report_table_for_worksheet, read_quantity_report, read_quantity_report_from_worksheet,
    write_quantity_report, CalculationInput, GeometryDiagnostic, GeometryMeasurement,
    GeometryMeasurementKind, GeometryMeasurementReport, MeasurementCompleteness, MeasurementPolicy,
    QuantityDiagnostic, QuantityInput, QuantityKind, QuantityReport, QuantityRow, QuantitySource,
    ReconciliationDiagnostic, ReconciliationIssue, ReconciliationReport, SourceArtifactContext,
    ValidationStatus,
};

#[derive(Debug, Error)]
pub enum ExcelError {
    #[error("could not open workbook '{path}': {source}")]
    Open {
        path: String,
        source: calamine::Error,
    },
    #[error("could not read worksheet '{sheet}': {source}")]
    ReadSheet {
        sheet: String,
        source: calamine::Error,
    },
    #[error("could not write workbook '{path}': {source}")]
    Write {
        path: String,
        source: rust_xlsxwriter::XlsxError,
    },
    #[error("worksheet name '{0}' is invalid")]
    InvalidWorksheetName(String),
    #[error("worksheet '{sheet}' contains too many rows or columns")]
    WorksheetTooLarge { sheet: String },
    #[error("engineering table mapping failed: {0}")]
    TableMapping(String),
}

#[derive(Debug, Serialize, Deserialize)]
struct TableMetadata {
    id: String,
    name: String,
    worksheet: String,
    provenance: Option<TableProvenance>,
    sources: BTreeMap<String, SourceCoordinate>,
}

pub fn table_to_worksheet_spec(table: &EngineeringTable) -> Result<WorksheetSpec, ExcelError> {
    let diagnostics = table.validate();
    if !diagnostics.is_empty() {
        return Err(ExcelError::TableMapping(format_diagnostics(&diagnostics)));
    }
    let mut sources = BTreeMap::new();
    for (row_index, row) in table.rows.iter().enumerate() {
        for (column_index, cell) in row.cells.iter().enumerate() {
            if let Some(source) = &cell.source {
                sources.insert(
                    format!("{}:{}", row_index + 2, column_index + 1),
                    source.clone(),
                );
            }
        }
    }
    let metadata = TableMetadata {
        id: table.definition.id.clone(),
        name: table.definition.name.clone(),
        worksheet: table.definition.worksheet.clone(),
        provenance: table.definition.provenance.clone(),
        sources,
    };
    let metadata_json = serde_json::to_string(&metadata).map_err(|error| {
        ExcelError::TableMapping(format!("metadata serialization failed: {error}"))
    })?;
    let metadata_row = vec![
        CellValue::Text("__cemp_metadata".into()),
        CellValue::Text(metadata_json),
    ];
    let mut header = vec![CellValue::Text("__cemp_row_id".into())];
    for column in &table.definition.columns {
        let unit = match column.data_type {
            TableDataType::Quantity(unit) => format!("|{}", unit.symbol()),
            TableDataType::Integer => "|__cemp_i64".into(),
            TableDataType::Number => "|__cemp_number".into(),
            _ => String::new(),
        };
        header.push(CellValue::Text(format!(
            "{}|{}{}{}",
            column.id,
            column.name,
            unit,
            if column.required { "|required" } else { "" }
        )));
    }
    let mut rows = vec![metadata_row, header];
    for row in &table.rows {
        let mut values = vec![CellValue::Text(row.id.clone())];
        for cell in &row.cells {
            values.push(match &cell.value {
                TableCellValue::Empty => CellValue::Empty,
                TableCellValue::Text(value) => CellValue::Text(value.clone()),
                TableCellValue::Boolean(value) => CellValue::Boolean(*value),
                TableCellValue::Integer(value) => CellValue::Text(format!("__cemp_i64:{value}")),
                TableCellValue::Number(value) => CellValue::Number(*value),
                TableCellValue::Quantity(value) => CellValue::Number(value.value()),
            });
        }
        rows.push(values);
    }
    Ok(WorksheetSpec {
        name: table.definition.worksheet.clone(),
        rows,
    })
}

pub fn table_from_inspection(
    inspection: &WorksheetInspection,
) -> Result<EngineeringTable, ExcelError> {
    let width = inspection.column_count;
    if width == 0 {
        return Err(ExcelError::TableMapping("worksheet has no columns".into()));
    }
    let cell_at = |row: usize, column: usize| {
        inspection
            .cells
            .iter()
            .find(|cell| cell.row == row && cell.column == column)
    };
    let metadata_json = match cell_at(0, 0).map(|cell| &cell.value) {
        Some(CellValue::Text(value)) if value == "__cemp_metadata" => {
            match cell_at(0, 1).map(|cell| &cell.value) {
                Some(CellValue::Text(metadata)) => metadata,
                _ => {
                    return Err(ExcelError::TableMapping(
                        "worksheet metadata cell is missing".into(),
                    ))
                }
            }
        }
        _ => {
            return Err(ExcelError::TableMapping(
                "worksheet is missing CEMP metadata".into(),
            ))
        }
    };
    let metadata: TableMetadata = serde_json::from_str(metadata_json)
        .map_err(|error| ExcelError::TableMapping(format!("metadata parse failed: {error}")))?;
    match cell_at(1, 0).map(|cell| &cell.value) {
        Some(CellValue::Text(value)) if value == "__cemp_row_id" => {}
        _ => {
            return Err(ExcelError::TableMapping(
                "worksheet is missing the CEMP row-id header".into(),
            ))
        }
    }
    let mut columns = Vec::new();
    for column_index in 1..width {
        let header = match cell_at(1, column_index).map(|cell| &cell.value) {
            Some(CellValue::Text(value)) => value,
            _ => {
                return Err(ExcelError::TableMapping(format!(
                    "column {column_index} has no text header"
                )))
            }
        };
        let parts: Vec<_> = header.split('|').collect();
        if parts.len() < 2 || parts[0].is_empty() || parts[1].is_empty() {
            return Err(ExcelError::TableMapping(format!(
                "column {column_index} header must be id|name[|unit]"
            )));
        }
        let declared_type = parts.get(2).filter(|value| **value != "required");
        let data_type = if declared_type == Some(&"__cemp_i64") {
            TableDataType::Integer
        } else if declared_type == Some(&"__cemp_number") {
            TableDataType::Number
        } else if let Some(symbol) = declared_type.filter(|value| !value.is_empty()) {
            let unit = EngineeringUnit::parse(symbol).ok_or_else(|| {
                ExcelError::TableMapping(format!("unsupported engineering unit '{symbol}'"))
            })?;
            TableDataType::Quantity(unit)
        } else {
            infer_column_type(inspection, column_index)?
        };
        columns.push(TableColumn {
            id: parts[0].into(),
            name: parts[1].into(),
            data_type,
            required: parts.get(2) == Some(&"required") || parts.get(3) == Some(&"required"),
        });
    }
    let mut rows = Vec::new();
    for row_index in 2..inspection.row_count {
        if !(0..width).any(|column| cell_at(row_index, column).is_some()) {
            continue;
        }
        let row_id = match cell_at(row_index, 0).map(|cell| &cell.value) {
            Some(CellValue::Text(value)) if !value.is_empty() => value.clone(),
            Some(CellValue::Empty) | None => {
                return Err(ExcelError::TableMapping(format!(
                    "data row {row_index} is missing a row id"
                )))
            }
            _ => {
                return Err(ExcelError::TableMapping(format!(
                    "row {row_index} has an invalid row id"
                )))
            }
        };
        let mut cells = Vec::new();
        for column_index in 1..width {
            let (value, source) = match cell_at(row_index, column_index) {
                Some(cell) => (
                    cell.value.clone(),
                    metadata
                        .sources
                        .get(&format!("{}:{}", row_index, column_index))
                        .cloned(),
                ),
                None => (CellValue::Empty, None),
            };
            cells.push(TableCell {
                value: cell_to_table_value(value, columns[column_index - 1].data_type)?,
                source,
            });
        }
        rows.push(TableRow { id: row_id, cells });
    }
    let mut table = EngineeringTable::new(TableDefinition {
        id: metadata.id,
        name: metadata.name,
        worksheet: metadata.worksheet,
        columns,
        provenance: metadata.provenance,
    });
    for row in rows {
        table.add_row(row);
    }
    let diagnostics = table.validate();
    if !diagnostics.is_empty() {
        return Err(ExcelError::TableMapping(format_diagnostics(&diagnostics)));
    }
    Ok(table)
}

fn infer_column_type(
    inspection: &WorksheetInspection,
    column: usize,
) -> Result<TableDataType, ExcelError> {
    for cell in &inspection.cells {
        if cell.column == column && cell.row > 1 {
            return Ok(match cell.value {
                CellValue::Text(_) => TableDataType::Text,
                CellValue::Boolean(_) => TableDataType::Boolean,
                CellValue::Number(value) if value.fract() == 0.0 => TableDataType::Integer,
                CellValue::Number(_) => TableDataType::Number,
                CellValue::Empty => TableDataType::Optional,
                CellValue::Error(_) => {
                    return Err(ExcelError::TableMapping(
                        "formula/error cells are not supported in table import".into(),
                    ))
                }
            });
        }
    }
    Ok(TableDataType::Optional)
}

fn cell_to_table_value(
    cell: CellValue,
    data_type: TableDataType,
) -> Result<TableCellValue, ExcelError> {
    match (cell, data_type) {
        (CellValue::Empty, _) => Ok(TableCellValue::Empty),
        (CellValue::Text(value), TableDataType::Text) => Ok(TableCellValue::Text(value)),
        (CellValue::Boolean(value), TableDataType::Boolean) => Ok(TableCellValue::Boolean(value)),
        (CellValue::Text(value), TableDataType::Integer) => value
            .strip_prefix("__cemp_i64:")
            .ok_or_else(|| {
                ExcelError::TableMapping("integer cell is missing its CEMP encoding".into())
            })?
            .parse::<i64>()
            .map(TableCellValue::Integer)
            .map_err(|_| ExcelError::TableMapping("integer cell contains an invalid i64".into())),
        (CellValue::Number(value), TableDataType::Integer) => {
            if !value.is_finite() || value.fract() != 0.0 || value.abs() > 9_007_199_254_740_992.0 {
                return Err(ExcelError::TableMapping(
                    "integer cell is outside the exact representable i64 range or is non-integral"
                        .into(),
                ));
            }
            Ok(TableCellValue::Integer(value as i64))
        }
        (CellValue::Number(value), TableDataType::Number) => {
            if !value.is_finite() {
                return Err(ExcelError::TableMapping(
                    "number cell contains a non-finite value".into(),
                ));
            }
            Ok(TableCellValue::Number(value))
        }
        (CellValue::Number(value), TableDataType::Quantity(unit)) => {
            QuantityValue::new(value, unit)
                .map(TableCellValue::Quantity)
                .map_err(|error| ExcelError::TableMapping(error.to_string()))
        }
        (CellValue::Error(_), _) => Err(ExcelError::TableMapping(
            "formula/error cells are not supported in table import".into(),
        )),
        (_, expected) => Err(ExcelError::TableMapping(format!(
            "cell type does not match declared {expected:?} column"
        ))),
    }
}

/// Options for mapping an unmanaged / external worksheet without `__cemp_metadata` into [`EngineeringTable`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ExternalTableReadOptions {
    /// Optional explicit table ID; defaults to a deterministic slug of the worksheet name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table_id: Option<String>,
    /// Optional 0-based header row index; if omitted, detects the first row with >= 1 text headers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header_row_index: Option<usize>,
    /// Optional header name or column letter/slug used as row ID; otherwise generates `row-<1based>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id_column: Option<String>,
    /// Explicit unit overrides keyed by exact header name or slug (e.g. `"Length" -> "mm"`).
    #[serde(default)]
    pub column_units: BTreeMap<String, String>,
    /// When true (default), extracts trailing unit suffixes such as `"Mass (g)"` or `"Width [mm]"`.
    #[serde(default = "default_true_bool")]
    pub infer_header_units: bool,
}

impl Default for ExternalTableReadOptions {
    fn default() -> Self {
        Self {
            table_id: None,
            header_row_index: None,
            id_column: None,
            column_units: BTreeMap::new(),
            infer_header_units: true,
        }
    }
}

fn default_true_bool() -> bool {
    true
}

fn slugify_identifier(raw: &str, fallback: &str) -> String {
    let mut out = String::new();
    let mut prev_underscore = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_underscore = false;
        } else if !out.is_empty() && !prev_underscore {
            out.push('_');
            prev_underscore = true;
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed
    }
}

fn extract_bracketed_unit(header: &str) -> (String, Option<EngineeringUnit>) {
    let trimmed = header.trim();
    for (open, close) in [('(', ')'), ('[', ']')] {
        if trimmed.ends_with(close) {
            if let Some(idx) = trimmed.rfind(open) {
                let name = trimmed[..idx].trim();
                let unit_str = trimmed[idx + 1..trimmed.len() - 1].trim();
                if !name.is_empty() {
                    if let Some(unit) = EngineeringUnit::parse(unit_str) {
                        return (name.to_string(), Some(unit));
                    }
                }
            }
        }
    }
    (trimmed.to_string(), None)
}

/// Maps an external worksheet (with or without `__cemp_metadata`) into a typed [`EngineeringTable`].
pub fn read_external_table_from_worksheet(
    inspection: &WorksheetInspection,
    options: &ExternalTableReadOptions,
) -> Result<EngineeringTable, ExcelError> {
    if table_from_inspection(inspection).is_ok() {
        return table_from_inspection(inspection);
    }
    let width = inspection.column_count;
    let height = inspection.row_count;
    if width == 0 || height == 0 {
        return Err(ExcelError::TableMapping("worksheet has no cells".into()));
    }

    let cell_at = |row: usize, column: usize| {
        inspection
            .cells
            .iter()
            .find(|cell| cell.row == row && cell.column == column)
    };

    let header_row = if let Some(explicit_row) = options.header_row_index {
        if explicit_row >= height {
            return Err(ExcelError::TableMapping(format!(
                "header_row_index {explicit_row} is outside worksheet height {height}"
            )));
        }
        explicit_row
    } else {
        (0..height)
            .find(|&r| {
                (0..width).any(|c| {
                    matches!(
                        cell_at(r, c).map(|cell| &cell.value),
                        Some(CellValue::Text(s)) if !s.trim().is_empty()
                    )
                })
            })
            .ok_or_else(|| {
                ExcelError::TableMapping("could not locate a non-empty text header row".into())
            })?
    };

    let mut active_cols: Vec<(usize, String, Option<EngineeringUnit>)> = Vec::new();
    for c in 0..width {
        if let Some(cell) = cell_at(header_row, c) {
            let raw_header = match &cell.value {
                CellValue::Text(t) if !t.trim().is_empty() => t.trim().to_string(),
                _ => continue,
            };
            let (clean_name, bracket_unit) = if options.infer_header_units {
                extract_bracketed_unit(&raw_header)
            } else {
                (raw_header.clone(), None)
            };
            let explicit_unit = if let Some(u) = options
                .column_units
                .get(&raw_header)
                .or_else(|| options.column_units.get(&clean_name))
            {
                Some(EngineeringUnit::parse(u).ok_or_else(|| {
                    ExcelError::TableMapping(format!(
                        "unsupported explicit engineering unit '{u}' for column '{raw_header}'"
                    ))
                })?)
            } else {
                bracket_unit
            };
            active_cols.push((c, clean_name, explicit_unit));
        }
    }

    if active_cols.is_empty() {
        return Err(ExcelError::TableMapping(
            "selected header row contains no non-empty text column headers".into(),
        ));
    }

    let id_col_index = options.id_column.as_ref().and_then(|target| {
        active_cols
            .iter()
            .find(|(_, name, _)| {
                name.eq_ignore_ascii_case(target)
                    || slugify_identifier(name, "") == target.to_ascii_lowercase()
            })
            .map(|(idx, _, _)| *idx)
    });
    if options.id_column.is_some() && id_col_index.is_none() {
        return Err(ExcelError::TableMapping(format!(
            "specified id_column '{}' not found in header row",
            options.id_column.as_deref().unwrap_or("")
        )));
    }

    let mut used_col_ids = std::collections::BTreeSet::new();
    let mut columns = Vec::with_capacity(active_cols.len());
    for (col_idx, clean_name, unit_opt) in &active_cols {
        let mut col_id = slugify_identifier(clean_name, &format!("col_{col_idx}"));
        while !used_col_ids.insert(col_id.clone()) {
            col_id = format!("{col_id}_{col_idx}");
        }
        let data_type = if let Some(unit) = unit_opt {
            TableDataType::Quantity(*unit)
        } else {
            // Infer from non-empty cells below header row.
            let mut saw_text = false;
            let mut saw_bool = false;
            let mut saw_num = false;
            let mut all_integral = true;
            for r in (header_row + 1)..height {
                if let Some(cell) = cell_at(r, *col_idx) {
                    match &cell.value {
                        CellValue::Empty => {}
                        CellValue::Text(_) => saw_text = true,
                        CellValue::Boolean(_) => saw_bool = true,
                        CellValue::Number(n) => {
                            saw_num = true;
                            if n.fract() != 0.0 {
                                all_integral = false;
                            }
                        }
                        CellValue::Error(_) => saw_text = true,
                    }
                }
            }
            if saw_text || (saw_bool && saw_num) {
                TableDataType::Text
            } else if saw_bool {
                TableDataType::Boolean
            } else if saw_num && all_integral {
                TableDataType::Integer
            } else if saw_num {
                TableDataType::Number
            } else {
                TableDataType::Optional
            }
        };
        columns.push(TableColumn {
            id: col_id,
            name: clean_name.clone(),
            data_type,
            required: false,
        });
    }

    let table_id = options
        .table_id
        .clone()
        .unwrap_or_else(|| slugify_identifier(&inspection.name, "external_table"));
    let mut table = EngineeringTable::new(TableDefinition {
        id: table_id,
        name: inspection.name.clone(),
        worksheet: inspection.name.clone(),
        columns: columns.clone(),
        provenance: None,
    });

    let mut seen_row_ids = std::collections::BTreeSet::new();
    for r in (header_row + 1)..height {
        let row_has_values = active_cols
            .iter()
            .any(|(c, _, _)| cell_at(r, *c).is_some_and(|cell| cell.value != CellValue::Empty));
        if !row_has_values {
            continue;
        }
        let mut row_id = if let Some(id_c) = id_col_index {
            match cell_at(r, id_c).map(|c| &c.value) {
                Some(CellValue::Text(s)) if !s.trim().is_empty() => s.trim().to_string(),
                Some(CellValue::Number(n)) if n.is_finite() => {
                    if n.fract() == 0.0 {
                        format!("{}", *n as i64)
                    } else {
                        n.to_string()
                    }
                }
                _ => format!("row-{}", r + 1),
            }
        } else {
            format!("row-{}", r + 1)
        };
        if !seen_row_ids.insert(row_id.clone()) {
            row_id = format!("{row_id}-r{}", r + 1);
            seen_row_ids.insert(row_id.clone());
        }

        let mut cells = Vec::with_capacity(active_cols.len());
        for (idx, (c, _, _)) in active_cols.iter().enumerate() {
            let dt = columns[idx].data_type;
            let raw = cell_at(r, *c)
                .map(|cell| cell.value.clone())
                .unwrap_or(CellValue::Empty);
            let converted = match (raw, dt) {
                (CellValue::Empty, _) => TableCellValue::Empty,
                (CellValue::Text(s), TableDataType::Text) => TableCellValue::Text(s),
                (CellValue::Number(n), TableDataType::Text) if n.is_finite() => {
                    TableCellValue::Text(if n.fract() == 0.0 {
                        format!("{}", n as i64)
                    } else {
                        n.to_string()
                    })
                }
                (CellValue::Boolean(b), TableDataType::Text) => TableCellValue::Text(b.to_string()),
                (CellValue::Error(e), TableDataType::Text) => TableCellValue::Text(e),
                (CellValue::Boolean(b), TableDataType::Boolean) => TableCellValue::Boolean(b),
                (CellValue::Number(n), TableDataType::Integer)
                    if n.is_finite() && n.fract() == 0.0 && n.abs() <= 9_007_199_254_740_992.0 =>
                {
                    TableCellValue::Integer(n as i64)
                }
                (CellValue::Number(n), TableDataType::Number) if n.is_finite() => {
                    TableCellValue::Number(n)
                }
                (CellValue::Number(n), TableDataType::Quantity(u)) if n.is_finite() => {
                    TableCellValue::Quantity(
                        QuantityValue::new(n, u)
                            .map_err(|e| ExcelError::TableMapping(e.to_string()))?,
                    )
                }
                (other, expected) => {
                    return Err(ExcelError::TableMapping(format!(
                        "row {} column '{}' value {:?} is incompatible with {:?}",
                        r + 1,
                        columns[idx].name,
                        other,
                        expected
                    )));
                }
            };
            cells.push(TableCell {
                value: converted,
                source: None,
            });
        }
        table.add_row(TableRow { id: row_id, cells });
    }

    let diagnostics = table.validate();
    if !diagnostics.is_empty() {
        return Err(ExcelError::TableMapping(format_diagnostics(&diagnostics)));
    }
    Ok(table)
}

fn format_diagnostics(diagnostics: &[TableDiagnostic]) -> String {
    diagnostics
        .iter()
        .map(|diagnostic| diagnostic.message.as_str())
        .collect::<Vec<_>>()
        .join("; ")
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CellValue {
    Empty,
    Text(String),
    Number(f64),
    Boolean(bool),
    Error(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cell {
    pub row: usize,
    pub column: usize,
    pub value: CellValue,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorksheetInspection {
    pub name: String,
    pub row_count: usize,
    pub column_count: usize,
    pub cells: Vec<Cell>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkbookInspection {
    pub worksheets: Vec<WorksheetInspection>,
    pub formula_recalculation_supported: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feature_inventory: Option<WorkbookFeatureInventory>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WorksheetSpec {
    pub name: String,
    pub rows: Vec<Vec<CellValue>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WorkbookSpec {
    pub worksheets: Vec<WorksheetSpec>,
}

pub fn inspect_workbook(path: impl AsRef<Path>) -> Result<WorkbookInspection, ExcelError> {
    let path = path.as_ref();
    let path_text = path.display().to_string();
    let features = inspect_workbook_features(path);
    if features.is_xlsb {
        return Err(ExcelError::TableMapping(
            "ERR_EXCEL_XLSB_UNSUPPORTED: Binary .xlsb workbooks are unsupported; save as .xlsx first.".into(),
        ));
    }
    if features.is_encrypted_or_ole {
        return Err(ExcelError::TableMapping(
            "ERR_EXCEL_ENCRYPTED_WORKBOOK: Encrypted or legacy OLE2 workbooks cannot be opened safely.".into(),
        ));
    }
    let mut workbook = open_workbook_auto(path).map_err(|source| ExcelError::Open {
        path: path_text,
        source,
    })?;
    let mut worksheets = Vec::new();
    for name in workbook.sheet_names().to_owned() {
        let range = workbook
            .worksheet_range(&name)
            .map_err(|source| ExcelError::ReadSheet {
                sheet: name.clone(),
                source,
            })?;
        let (row_count, column_count) = range.get_size();
        if row_count > u32::MAX as usize || column_count > u16::MAX as usize {
            return Err(ExcelError::WorksheetTooLarge { sheet: name });
        }
        let cells = range
            .rows()
            .enumerate()
            .flat_map(|(row, values)| {
                values
                    .iter()
                    .enumerate()
                    .filter_map(move |(column, value)| {
                        let value = cell_value(value);
                        (!matches!(value, CellValue::Empty)).then_some(Cell { row, column, value })
                    })
            })
            .collect();
        worksheets.push(WorksheetInspection {
            name,
            row_count,
            column_count,
            cells,
        });
    }
    Ok(WorkbookInspection {
        worksheets,
        formula_recalculation_supported: false,
        feature_inventory: Some(features),
    })
}

pub fn workbook_to_buffer(spec: &WorkbookSpec) -> Result<Vec<u8>, ExcelError> {
    let mut workbook = Workbook::new();
    for worksheet_spec in &spec.worksheets {
        let worksheet = workbook.add_worksheet();
        worksheet
            .set_name(&worksheet_spec.name)
            .map_err(|_| ExcelError::InvalidWorksheetName(worksheet_spec.name.clone()))?;
        for (row, values) in worksheet_spec.rows.iter().enumerate() {
            for (column, value) in values.iter().enumerate() {
                let row = u32::try_from(row).map_err(|_| ExcelError::WorksheetTooLarge {
                    sheet: worksheet_spec.name.clone(),
                })?;
                let column = u16::try_from(column).map_err(|_| ExcelError::WorksheetTooLarge {
                    sheet: worksheet_spec.name.clone(),
                })?;
                match value {
                    CellValue::Empty => {}
                    CellValue::Text(value) => {
                        worksheet
                            .write_string(row, column, value)
                            .map_err(|source| ExcelError::Write {
                                path: "in-memory buffer".into(),
                                source,
                            })?;
                    }
                    CellValue::Number(value) => {
                        worksheet
                            .write_number(row, column, *value)
                            .map_err(|source| ExcelError::Write {
                                path: "in-memory buffer".into(),
                                source,
                            })?;
                    }
                    CellValue::Boolean(value) => {
                        worksheet
                            .write_boolean(row, column, *value)
                            .map_err(|source| ExcelError::Write {
                                path: "in-memory buffer".into(),
                                source,
                            })?;
                    }
                    CellValue::Error(value) => {
                        let formula = format!("={value}");
                        worksheet
                            .write_formula(row, column, formula.as_str())
                            .map_err(|source| ExcelError::Write {
                                path: "in-memory buffer".into(),
                                source,
                            })?;
                    }
                }
            }
        }
    }
    workbook
        .save_to_buffer()
        .map_err(|source| ExcelError::Write {
            path: "in-memory buffer".into(),
            source,
        })
}

pub fn create_workbook(path: impl AsRef<Path>, spec: &WorkbookSpec) -> Result<(), ExcelError> {
    let path = path.as_ref();
    let bytes = workbook_to_buffer(spec)?;
    std::fs::write(path, bytes).map_err(|source| ExcelError::Open {
        path: path.display().to_string(),
        source: calamine::Error::Io(source),
    })
}

fn cell_value(value: &Data) -> CellValue {
    match value {
        Data::Empty => CellValue::Empty,
        Data::String(value) => CellValue::Text(value.clone()),
        Data::Float(value) => CellValue::Number(*value),
        Data::Int(value) => CellValue::Number(*value as f64),
        Data::Bool(value) => CellValue::Boolean(*value),
        Data::Error(value) => CellValue::Error(value.to_string()),
        Data::DateTime(value) => CellValue::Number(value.as_f64()),
        Data::DateTimeIso(value) | Data::DurationIso(value) => CellValue::Text(value.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn creates_and_inspects_typed_workbook() {
        let directory = tempdir().unwrap();
        let path = directory.path().join("quantities.xlsx");
        create_workbook(
            &path,
            &WorkbookSpec {
                worksheets: vec![WorksheetSpec {
                    name: "Quantities".into(),
                    rows: vec![
                        vec![
                            CellValue::Text("Item".into()),
                            CellValue::Text("Length".into()),
                        ],
                        vec![CellValue::Text("Beam".into()), CellValue::Number(12.5)],
                        vec![CellValue::Boolean(true), CellValue::Error("#N/A".into())],
                    ],
                }],
            },
        )
        .unwrap();
        let report = inspect_workbook(&path).unwrap();
        assert!(!report.formula_recalculation_supported);
        assert_eq!(report.worksheets[0].name, "Quantities");
        assert_eq!(report.worksheets[0].row_count, 3);
        assert_eq!(report.worksheets[0].column_count, 2);
        assert_eq!(report.worksheets[0].cells.len(), 6);
        assert_eq!(
            report.worksheets[0].cells[1].value,
            CellValue::Text("Length".into())
        );
    }

    #[test]
    fn rejects_missing_workbook() {
        let error = inspect_workbook("missing.xlsx").unwrap_err();
        assert!(matches!(error, ExcelError::Open { .. }));
    }

    #[test]
    fn rejects_invalid_worksheet_names() {
        let directory = tempdir().unwrap();
        let error = create_workbook(
            directory.path().join("invalid.xlsx"),
            &WorkbookSpec {
                worksheets: vec![WorksheetSpec {
                    name: "invalid/name".into(),
                    rows: Vec::new(),
                }],
            },
        )
        .unwrap_err();
        assert!(matches!(error, ExcelError::InvalidWorksheetName(_)));
    }

    #[test]
    fn pr12_inspects_feature_inventory_formula_cache_and_rejects_xlsb_ole2() {
        use std::io::Write;
        use zip::write::SimpleFileOptions;

        let directory = tempdir().unwrap();
        let path = directory.path().join("inventory.xlsx");
        let base_path = directory.path().join("base.xlsx");
        create_workbook(
            &base_path,
            &WorkbookSpec {
                worksheets: vec![WorksheetSpec {
                    name: "Data".into(),
                    rows: vec![
                        vec![CellValue::Text("A".into()), CellValue::Text("B".into())],
                        vec![CellValue::Number(5.0), CellValue::Number(10.0)],
                    ],
                }],
            },
        )
        .unwrap();

        // Build a valid minimal OOXML workbook extending base parts + custom XML with
        // definedNames, uncached formula, cached error formula, cached zero formula,
        // tablePart, sheetProtection, and pageSetup.
        let file = std::fs::File::create(&path).unwrap();
        let mut zw = zip::ZipWriter::new(file);
        let opts = SimpleFileOptions::default();

        zw.start_file("[Content_Types].xml", opts).unwrap();
        zw.write_all(
            br#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
  <Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
  <Override PartName="/xl/tables/table1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml"/>
</Types>"#,
        )
        .unwrap();

        zw.start_file("_rels/.rels", opts).unwrap();
        zw.write_all(
            br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#,
        )
        .unwrap();

        zw.start_file("xl/workbook.xml", opts).unwrap();
        zw.write_all(
            br#"<?xml version="1.0" encoding="UTF-8"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets>
  <definedNames><definedName name="BeamLoad">Data!$A$2:$B$2</definedName></definedNames>
</workbook>"#,
        )
        .unwrap();

        zw.start_file("xl/_rels/workbook.xml.rels", opts).unwrap();
        zw.write_all(
            br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
</Relationships>"#,
        )
        .unwrap();

        zw.start_file("xl/worksheets/sheet1.xml", opts).unwrap();
        zw.write_all(
            br#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheetData>
    <row r="1"><c r="A1" t="inlineStr"><is><t>Val</t></is></c></row>
    <row r="2">
      <c r="A2"><v>5</v></c>
      <c r="B2"><f>A2*2</f></c>
      <c r="C2" t="e"><f>1/0</f><v>#DIV/0!</v></c>
      <c r="D2"><f>A2-5</f><v>0</v></c>
    </row>
  </sheetData>
  <sheetProtection sheet="1"/>
  <pageSetup orientation="landscape" paperSize="9"/>
  <tableParts count="1"><tablePart r:id="rId1"/></tableParts>
</worksheet>"#,
        )
        .unwrap();

        zw.start_file("xl/worksheets/_rels/sheet1.xml.rels", opts)
            .unwrap();
        zw.write_all(
            br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/table" Target="../tables/table1.xml"/>
</Relationships>"#,
        )
        .unwrap();

        zw.start_file("xl/tables/table1.xml", opts).unwrap();
        zw.write_all(
            br#"<?xml version="1.0" encoding="UTF-8"?>
<table xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" id="1" name="DataTbl" displayName="DataTbl" ref="A1:D2"/>"#,
        )
        .unwrap();
        zw.finish().unwrap();

        let report = inspect_workbook(&path).unwrap();
        let inv = report
            .feature_inventory
            .expect("feature_inventory must be populated");
        assert_eq!(inv.named_ranges.len(), 1);
        assert_eq!(inv.named_ranges[0].name, "BeamLoad");
        assert_eq!(inv.excel_tables.len(), 1);
        assert_eq!(inv.excel_tables[0].display_name, "DataTbl");
        assert_eq!(inv.protected_sheets, vec!["Data".to_string()]);
        assert_eq!(inv.page_setups.len(), 1);
        assert_eq!(inv.page_setups[0].orientation.as_deref(), Some("landscape"));
        assert_eq!(inv.formula_cache.total_formula_cells, 3);
        assert_eq!(inv.formula_cache.uncached_formula_cells, 1);
        assert_eq!(inv.formula_cache.error_formula_cells, 1);
        assert_eq!(inv.formula_cache.zero_cached_formula_cells, 1);

        let xlsb = directory.path().join("binary.xlsb");
        std::fs::write(&xlsb, b"PK\x03\x04dummy").unwrap();
        assert!(inspect_workbook(&xlsb).is_err());

        let ole = directory.path().join("encrypted.xlsx");
        std::fs::write(&ole, b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1dummy").unwrap();
        assert!(inspect_workbook(&ole).is_err());
    }
}
