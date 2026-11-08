use cemp_excel::{create_workbook, inspect_workbook, CellValue, WorkbookSpec, WorksheetSpec};

#[test]
fn round_trips_multiple_worksheets_and_cell_types() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("inspection.xlsx");
    create_workbook(
        &path,
        &WorkbookSpec {
            worksheets: vec![
                WorksheetSpec {
                    name: "Inputs".into(),
                    rows: vec![
                        vec![CellValue::Text("Count".into()), CellValue::Number(4.0)],
                        vec![CellValue::Text("Enabled".into()), CellValue::Boolean(true)],
                    ],
                },
                WorksheetSpec {
                    name: "Empty".into(),
                    rows: vec![vec![CellValue::Empty]],
                },
            ],
        },
    )
    .unwrap();

    let inspection = inspect_workbook(&path).unwrap();
    assert_eq!(
        inspection
            .worksheets
            .iter()
            .map(|sheet| sheet.name.as_str())
            .collect::<Vec<_>>(),
        vec!["Inputs", "Empty"]
    );
    assert_eq!(inspection.worksheets[0].cells.len(), 4);
    assert_eq!(inspection.worksheets[1].cells.len(), 0);
    assert!(!inspection.formula_recalculation_supported);
}
