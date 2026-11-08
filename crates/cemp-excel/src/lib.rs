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

pub use preservation::{assess_workbook_preservation, WorkbookPreservationReport};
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
}
