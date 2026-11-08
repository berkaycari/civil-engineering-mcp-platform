//! Typed XLSX inspection and creation for CEMP.
//!
//! This crate deliberately separates stored formulas from evaluated values:
//! it can write formulas and read cached cell values, but it does not calculate
//! formulas. A spreadsheet application or future calculation engine is required
//! to refresh formula results.

use calamine::{open_workbook_auto, Data, Reader};
use rust_xlsxwriter::Workbook;
use serde::{Deserialize, Serialize};
use std::path::Path;
use thiserror::Error;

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

pub fn create_workbook(path: impl AsRef<Path>, spec: &WorkbookSpec) -> Result<(), ExcelError> {
    let path = path.as_ref();
    let path_text = path.display().to_string();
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
                                path: path_text.clone(),
                                source,
                            })?;
                    }
                    CellValue::Number(value) => {
                        worksheet
                            .write_number(row, column, *value)
                            .map_err(|source| ExcelError::Write {
                                path: path_text.clone(),
                                source,
                            })?;
                    }
                    CellValue::Boolean(value) => {
                        worksheet
                            .write_boolean(row, column, *value)
                            .map_err(|source| ExcelError::Write {
                                path: path_text.clone(),
                                source,
                            })?;
                    }
                    CellValue::Error(value) => {
                        let formula = format!("={value}");
                        worksheet
                            .write_formula(row, column, formula.as_str())
                            .map_err(|source| ExcelError::Write {
                                path: path_text.clone(),
                                source,
                            })?;
                    }
                }
            }
        }
    }
    workbook.save(path).map_err(|source| ExcelError::Write {
        path: path_text,
        source,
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
