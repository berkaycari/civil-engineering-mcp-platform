use cemp_excel::{assess_workbook_preservation, create_workbook};
use cemp_units::{
    EngineeringTable, TableCell, TableCellValue, TableColumn, TableDataType, TableDefinition,
    TableRow,
};
use std::fs::File;
use std::io::Write;
use tempfile::tempdir;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

fn sample_table() -> EngineeringTable {
    EngineeringTable {
        definition: TableDefinition {
            id: "schedule".into(),
            name: "Schedule".into(),
            worksheet: "Schedule".into(),
            columns: vec![TableColumn {
                id: "count".into(),
                name: "Count".into(),
                data_type: TableDataType::Integer,
                required: true,
            }],
            provenance: None,
        },
        rows: vec![TableRow {
            id: "R-1".into(),
            cells: vec![TableCell {
                value: TableCellValue::Integer(42),
                source: None,
            }],
        }],
    }
}

#[test]
fn preservation_accepts_clean_cemp_workbook() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("clean.xlsx");
    let spec = cemp_excel::WorkbookSpec {
        worksheets: vec![cemp_excel::table_to_worksheet_spec(&sample_table()).unwrap()],
    };
    create_workbook(&path, &spec).unwrap();

    let report = assess_workbook_preservation(&path).unwrap();
    assert!(report.is_preservation_safe);
    assert!(report.issues.is_empty());
    assert!(report.unmanaged_worksheets.is_empty());
}

#[test]
fn preservation_fails_closed_on_unknown_package_parts() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("with_drawing.xlsx");
    let file = File::create(&path).unwrap();
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default();

    zip.start_file("[Content_Types].xml", options).unwrap();
    zip.write_all(
        b"<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"/>",
    )
    .unwrap();

    zip.start_file("_rels/.rels", options).unwrap();
    zip.write_all(
        b"<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"/>",
    )
    .unwrap();

    zip.start_file("xl/workbook.xml", options).unwrap();
    zip.write_all(
        b"<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"/>",
    )
    .unwrap();

    zip.start_file("xl/styles.xml", options).unwrap();
    zip.write_all(
        b"<styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"/>",
    )
    .unwrap();

    // Unknown part not in canonical CEMP profile
    zip.start_file("xl/drawings/drawing1.xml", options).unwrap();
    zip.write_all(
        b"<wsDr xmlns=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\"/>",
    )
    .unwrap();

    zip.finish().unwrap();

    let report = assess_workbook_preservation(&path).unwrap();
    assert!(!report.is_preservation_safe);
    assert!(report
        .issues
        .iter()
        .any(|i| i.contains("xl/drawings/drawing1.xml")));
}

#[test]
fn preservation_fails_closed_on_xml_namespace_prefixed_formulas() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("prefixed_formula.xlsx");
    let file = File::create(&path).unwrap();
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default();

    zip.start_file("[Content_Types].xml", options).unwrap();
    zip.write_all(
        b"<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"/>",
    )
    .unwrap();

    zip.start_file("_rels/.rels", options).unwrap();
    zip.write_all(
        b"<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"/>",
    )
    .unwrap();

    zip.start_file("xl/workbook.xml", options).unwrap();
    zip.write_all(b"<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheets><sheet name=\"Sheet1\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>").unwrap();

    zip.start_file("xl/styles.xml", options).unwrap();
    zip.write_all(
        b"<styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"/>",
    )
    .unwrap();

    // Worksheet with namespace-prefixed formula tag <x:f>
    zip.start_file("xl/worksheets/sheet1.xml", options).unwrap();
    zip.write_all(b"<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:x=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData><row r=\"1\"><c r=\"A1\"><x:f>SUM(B1:B2)</x:f><v>42</v></c></row></sheetData></worksheet>").unwrap();

    zip.finish().unwrap();

    let report = assess_workbook_preservation(&path).unwrap();
    assert!(!report.is_preservation_safe);
    assert!(report
        .issues
        .iter()
        .any(|i| i.contains("contains formula cells")));
}

#[test]
fn preservation_fails_closed_on_corrupt_xml() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("corrupt.xlsx");
    let file = File::create(&path).unwrap();
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default();

    zip.start_file("[Content_Types].xml", options).unwrap();
    zip.write_all(
        b"<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"/>",
    )
    .unwrap();

    zip.start_file("_rels/.rels", options).unwrap();
    zip.write_all(
        b"<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"/>",
    )
    .unwrap();

    zip.start_file("xl/styles.xml", options).unwrap();
    zip.write_all(
        b"<styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"/>",
    )
    .unwrap();

    // Corrupt XML with unclosed/malformed syntax
    zip.start_file("xl/workbook.xml", options).unwrap();
    zip.write_all(b"<workbook><sheets attribute=\"unclosed")
        .unwrap();

    zip.finish().unwrap();

    let report = assess_workbook_preservation(&path).unwrap();
    assert!(!report.is_preservation_safe);
    assert!(report.issues.iter().any(|i| i.contains("XML syntax error")));
}

#[test]
fn preservation_fails_closed_on_missing_styles_xml() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("no_styles.xlsx");
    let file = File::create(&path).unwrap();
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default();

    zip.start_file("[Content_Types].xml", options).unwrap();
    zip.write_all(
        b"<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"/>",
    )
    .unwrap();

    zip.start_file("_rels/.rels", options).unwrap();
    zip.write_all(
        b"<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"/>",
    )
    .unwrap();

    zip.start_file("xl/workbook.xml", options).unwrap();
    zip.write_all(
        b"<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"/>",
    )
    .unwrap();

    zip.finish().unwrap();

    let report = assess_workbook_preservation(&path).unwrap();
    assert!(!report.is_preservation_safe);
    assert!(report
        .issues
        .iter()
        .any(|i| i.contains("missing critical part 'xl/styles.xml'")));
}

#[test]
fn preservation_fails_closed_on_hidden_worksheets() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("hidden_sheet.xlsx");
    let file = File::create(&path).unwrap();
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default();

    zip.start_file("[Content_Types].xml", options).unwrap();
    zip.write_all(
        b"<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"/>",
    )
    .unwrap();

    zip.start_file("_rels/.rels", options).unwrap();
    zip.write_all(
        b"<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"/>",
    )
    .unwrap();

    zip.start_file("xl/styles.xml", options).unwrap();
    zip.write_all(
        b"<styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"/>",
    )
    .unwrap();

    zip.start_file("xl/workbook.xml", options).unwrap();
    zip.write_all(b"<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheets><sheet name=\"Secret\" sheetId=\"1\" state=\"hidden\"/></sheets></workbook>").unwrap();

    zip.finish().unwrap();

    let report = assess_workbook_preservation(&path).unwrap();
    assert!(!report.is_preservation_safe);
    assert!(report
        .issues
        .iter()
        .any(|i| i.contains("hidden or very hidden")));
}
