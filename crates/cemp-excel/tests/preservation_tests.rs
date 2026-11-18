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

#[test]
fn preservation_fails_closed_on_missing_content_types() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("missing_content_types.xlsx");
    let file = File::create(&path).unwrap();
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default();

    zip.start_file("_rels/.rels", options).unwrap();
    zip.write_all(
        b"<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"/>",
    )
    .unwrap();

    zip.start_file("xl/_rels/workbook.xml.rels", options)
        .unwrap();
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

    zip.finish().unwrap();

    let report = assess_workbook_preservation(&path).unwrap();
    assert!(!report.is_preservation_safe);
    assert!(report
        .issues
        .iter()
        .any(|i| i.contains("missing critical part '[Content_Types].xml'")));
}

#[test]
fn preservation_fails_closed_on_missing_root_rels() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("missing_root_rels.xlsx");
    let file = File::create(&path).unwrap();
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default();

    zip.start_file("[Content_Types].xml", options).unwrap();
    zip.write_all(
        b"<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"/>",
    )
    .unwrap();

    zip.start_file("xl/_rels/workbook.xml.rels", options)
        .unwrap();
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

    zip.finish().unwrap();

    let report = assess_workbook_preservation(&path).unwrap();
    assert!(!report.is_preservation_safe);
    assert!(report
        .issues
        .iter()
        .any(|i| i.contains("missing critical part '_rels/.rels'")));
}

#[test]
fn preservation_fails_closed_on_missing_workbook_rels() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("missing_wb_rels.xlsx");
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

    zip.finish().unwrap();

    let report = assess_workbook_preservation(&path).unwrap();
    assert!(!report.is_preservation_safe);
    assert!(report
        .issues
        .iter()
        .any(|i| i.contains("missing critical part 'xl/_rels/workbook.xml.rels'")));
}

#[test]
fn preservation_fails_closed_on_unresolvable_worksheet_target() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("unresolvable_sheet.xlsx");
    let file = File::create(&path).unwrap();
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default();

    zip.start_file("[Content_Types].xml", options).unwrap();
    zip.write_all(
        b"<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"/>",
    )
    .unwrap();

    zip.start_file("_rels/.rels", options).unwrap();
    zip.write_all(b"<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>").unwrap();

    zip.start_file("xl/_rels/workbook.xml.rels", options)
        .unwrap();
    zip.write_all(b"<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/ghost_sheet.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/></Relationships>").unwrap();

    zip.start_file("xl/workbook.xml", options).unwrap();
    zip.write_all(b"<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets><sheet name=\"Sheet1\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>").unwrap();

    zip.start_file("xl/styles.xml", options).unwrap();
    zip.write_all(
        b"<styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"/>",
    )
    .unwrap();

    zip.finish().unwrap();

    let report = assess_workbook_preservation(&path).unwrap();
    assert!(!report.is_preservation_safe);
    assert!(report
        .issues
        .iter()
        .any(|i| i.contains("worksheet relationship target 'worksheets/ghost_sheet.xml' does not resolve to an existing worksheet part")));
}

#[test]
fn preservation_fails_closed_on_relationship_missing_type_or_target() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("missing_attrs_rel.xlsx");
    let file = File::create(&path).unwrap();
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default();

    zip.start_file("[Content_Types].xml", options).unwrap();
    zip.write_all(
        b"<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"/>",
    )
    .unwrap();

    zip.start_file("_rels/.rels", options).unwrap();
    zip.write_all(b"<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Target=\"xl/workbook.xml\"/></Relationships>").unwrap();

    zip.start_file("xl/_rels/workbook.xml.rels", options)
        .unwrap();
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

    zip.finish().unwrap();

    let report = assess_workbook_preservation(&path).unwrap();
    assert!(!report.is_preservation_safe);
    assert!(report
        .issues
        .iter()
        .any(|i| i.contains("missing required 'Type' attribute")));
}

#[test]
fn preservation_fails_closed_on_external_relationship_target() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("external_rel.xlsx");
    let file = File::create(&path).unwrap();
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default();

    zip.start_file("[Content_Types].xml", options).unwrap();
    zip.write_all(
        b"<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"/>",
    )
    .unwrap();

    zip.start_file("_rels/.rels", options).unwrap();
    zip.write_all(b"<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>").unwrap();

    zip.start_file("xl/_rels/workbook.xml.rels", options)
        .unwrap();
    zip.write_all(b"<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"https://example.com/sheet.xml\" TargetMode=\"External\"/></Relationships>").unwrap();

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

    zip.finish().unwrap();

    let report = assess_workbook_preservation(&path).unwrap();
    assert!(!report.is_preservation_safe);
    assert!(report
        .issues
        .iter()
        .any(|i| i.contains("external relationship target")));
}

#[test]
fn preservation_fails_closed_on_custom_cell_styles_in_cell_xfs() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("custom_cell_styles.xlsx");
    let file = File::create(&path).unwrap();
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default();

    zip.start_file("[Content_Types].xml", options).unwrap();
    zip.write_all(
        b"<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"/>",
    )
    .unwrap();

    zip.start_file("_rels/.rels", options).unwrap();
    zip.write_all(b"<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>").unwrap();

    zip.start_file("xl/_rels/workbook.xml.rels", options)
        .unwrap();
    zip.write_all(b"<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/></Relationships>").unwrap();

    zip.start_file("xl/workbook.xml", options).unwrap();
    zip.write_all(
        b"<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"/>",
    )
    .unwrap();

    // Additional cellXfs entry with custom formatting
    zip.start_file("xl/styles.xml", options).unwrap();
    zip.write_all(b"<styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><cellXfs count=\"2\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/><xf numFmtId=\"164\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellXfs></styleSheet>").unwrap();

    zip.finish().unwrap();

    let report = assess_workbook_preservation(&path).unwrap();
    assert!(!report.is_preservation_safe);
    assert!(report
        .issues
        .iter()
        .any(|i| i.contains("custom cell styles or additional cellXfs records")));
}

#[test]
fn preservation_fails_closed_on_worksheet_cell_style_references() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("cell_style_ref.xlsx");
    let file = File::create(&path).unwrap();
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default();

    zip.start_file("[Content_Types].xml", options).unwrap();
    zip.write_all(
        b"<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"/>",
    )
    .unwrap();

    zip.start_file("_rels/.rels", options).unwrap();
    zip.write_all(b"<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>").unwrap();

    zip.start_file("xl/_rels/workbook.xml.rels", options)
        .unwrap();
    zip.write_all(b"<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/></Relationships>").unwrap();

    zip.start_file("xl/workbook.xml", options).unwrap();
    zip.write_all(b"<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets><sheet name=\"Sheet1\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>").unwrap();

    zip.start_file("xl/styles.xml", options).unwrap();
    zip.write_all(
        b"<styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"/>",
    )
    .unwrap();

    // Cell with custom style reference s="1"
    zip.start_file("xl/worksheets/sheet1.xml", options).unwrap();
    zip.write_all(b"<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData><row r=\"1\"><c r=\"A1\" s=\"1\"><v>100</v></c></row></sheetData></worksheet>").unwrap();

    zip.finish().unwrap();

    let report = assess_workbook_preservation(&path).unwrap();
    assert!(!report.is_preservation_safe);
    assert!(report
        .issues
        .iter()
        .any(|i| i.contains("contains custom cell style references")));
}

#[test]
fn preservation_fails_closed_on_custom_number_formats() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("custom_num_fmt.xlsx");
    let file = File::create(&path).unwrap();
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default();

    zip.start_file("[Content_Types].xml", options).unwrap();
    zip.write_all(
        b"<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"/>",
    )
    .unwrap();

    zip.start_file("_rels/.rels", options).unwrap();
    zip.write_all(b"<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>").unwrap();

    zip.start_file("xl/_rels/workbook.xml.rels", options)
        .unwrap();
    zip.write_all(b"<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/></Relationships>").unwrap();

    zip.start_file("xl/workbook.xml", options).unwrap();
    zip.write_all(
        b"<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"/>",
    )
    .unwrap();

    zip.start_file("xl/styles.xml", options).unwrap();
    zip.write_all(b"<styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><numFmts count=\"1\"><numFmt numFmtId=\"164\" formatCode=\"$#,##0.00\"/></numFmts></styleSheet>").unwrap();

    zip.finish().unwrap();

    let report = assess_workbook_preservation(&path).unwrap();
    assert!(!report.is_preservation_safe);
    assert!(report
        .issues
        .iter()
        .any(|i| i.contains("custom number formatting")));
}

#[test]
fn preservation_fails_closed_on_unreferenced_worksheet_part() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("unreferenced_part.xlsx");
    let file = File::create(&path).unwrap();
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default();

    zip.start_file("[Content_Types].xml", options).unwrap();
    zip.write_all(
        b"<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"/>",
    )
    .unwrap();

    zip.start_file("_rels/.rels", options).unwrap();
    zip.write_all(b"<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>").unwrap();

    zip.start_file("xl/_rels/workbook.xml.rels", options)
        .unwrap();
    zip.write_all(b"<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/></Relationships>").unwrap();

    zip.start_file("xl/workbook.xml", options).unwrap();
    zip.write_all(b"<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets><sheet name=\"Sheet1\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>").unwrap();

    zip.start_file("xl/styles.xml", options).unwrap();
    zip.write_all(
        b"<styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"/>",
    )
    .unwrap();

    zip.start_file("xl/worksheets/sheet1.xml", options).unwrap();
    zip.write_all(
        b"<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"/>",
    )
    .unwrap();

    // Sheet2 is in zip but not referenced in workbook.xml or rels!
    zip.start_file("xl/worksheets/sheet2.xml", options).unwrap();
    zip.write_all(
        b"<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"/>",
    )
    .unwrap();

    zip.finish().unwrap();

    let report = assess_workbook_preservation(&path).unwrap();
    assert!(!report.is_preservation_safe);
    assert!(report
        .issues
        .iter()
        .any(|i| i.contains("unreferenced worksheet part 'xl/worksheets/sheet2.xml'")));
}

#[test]
fn preservation_fails_closed_on_malformed_xml_attributes() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("malformed_attr.xlsx");
    let file = File::create(&path).unwrap();
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default();

    zip.start_file("[Content_Types].xml", options).unwrap();
    zip.write_all(
        b"<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"/>",
    )
    .unwrap();

    zip.start_file("_rels/.rels", options).unwrap();
    zip.write_all(b"<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>").unwrap();

    zip.start_file("xl/_rels/workbook.xml.rels", options)
        .unwrap();
    // Attribute value is unquoted / malformed XML
    zip.write_all(b"<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=malformed Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/></Relationships>").unwrap();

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

    zip.finish().unwrap();

    let report = assess_workbook_preservation(&path).unwrap();
    assert!(!report.is_preservation_safe);
    assert!(report
        .issues
        .iter()
        .any(|i| i.contains("malformed XML attribute") || i.contains("XML syntax error")));
}

#[test]
fn non_destructive_patch_mode_allows_styled_drawings_and_formulas_while_blocking_vba() {
    use cemp_excel::{assess_workbook_preservation_with_mode, PreservationMode};

    let dir = tempdir().unwrap();
    let styled_path = dir.path().join("styled_complex.xlsx");
    {
        let file = File::create(&styled_path).unwrap();
        let mut zip = ZipWriter::new(file);
        let options = SimpleFileOptions::default();

        zip.start_file("[Content_Types].xml", options).unwrap();
        zip.write_all(
            br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
                <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
                <Default Extension="xml" ContentType="application/xml"/>
                <Default Extension="png" ContentType="image/png"/>
                <Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
                <Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
                <Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>
                <Override PartName="/xl/drawings/drawing1.xml" ContentType="application/vnd.openxmlformats-officedocument.drawing+xml"/>
            </Types>"#,
        ).unwrap();

        zip.start_file("_rels/.rels", options).unwrap();
        zip.write_all(
            br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
                <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
            </Relationships>"#,
        ).unwrap();

        zip.start_file("xl/_rels/workbook.xml.rels", options)
            .unwrap();
        zip.write_all(
            br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
                <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
                <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
            </Relationships>"#,
        ).unwrap();

        zip.start_file("xl/workbook.xml", options).unwrap();
        zip.write_all(
            br#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
                <sheets><sheet name="Ozet" sheetId="1" r:id="rId1"/></sheets>
            </workbook>"#,
        ).unwrap();

        zip.start_file("xl/styles.xml", options).unwrap();
        zip.write_all(
            br##"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
                <numFmts count="1"><numFmt numFmtId="200" formatCode="#,##0.00"/></numFmts>
                <cellXfs count="2"><xf/><xf numFmtId="200"/></cellXfs>
            </styleSheet>"##,
        )
        .unwrap();

        zip.start_file("xl/worksheets/sheet1.xml", options).unwrap();
        zip.write_all(
            br#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
                <sheetData>
                    <row r="1"><c r="A1" t="inlineStr" s="1"><is><t>Part</t></is></c><c r="B1" t="inlineStr"><is><t>Total</t></is></c></row>
                    <row r="2"><c r="A2" t="inlineStr"><is><t>W1</t></is></c><c r="B2" s="1"><f>10+20</f><v>30</v></c></row>
                </sheetData>
                <mergeCells count="1"><mergeCell ref="C1:D1"/></mergeCells>
            </worksheet>"#,
        ).unwrap();

        zip.start_file("xl/drawings/drawing1.xml", options).unwrap();
        zip.write_all(
            br#"<wsDr xmlns="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing"/>"#,
        ).unwrap();
        zip.start_file("xl/media/image1.png", options).unwrap();
        zip.write_all(b"PNGDATA").unwrap();
        zip.finish().unwrap();
    }

    let strict =
        assess_workbook_preservation_with_mode(&styled_path, PreservationMode::StrictCanonical)
            .unwrap();
    assert!(!strict.is_preservation_safe);
    assert!(!strict.blocking_reasons.is_empty());

    let patch =
        assess_workbook_preservation_with_mode(&styled_path, PreservationMode::NonDestructivePatch)
            .unwrap();
    assert!(
        patch.is_preservation_safe,
        "expected patch mode safe, blocking={:?}",
        patch.blocking_reasons
    );
    assert!(patch.requires_python_openpyxl_worker);
    assert_eq!(patch.inventory.drawing_parts, 1);
    assert_eq!(patch.inventory.media_parts, 1);
    assert_eq!(patch.inventory.formula_cell_count, 1);
    assert_eq!(patch.inventory.merged_range_count, 1);

    // VBA macro workbooks must stay blocked even in NonDestructivePatch mode.
    let vba_path = dir.path().join("macro.xlsm");
    {
        let file = File::create(&vba_path).unwrap();
        let mut zip = ZipWriter::new(file);
        let options = SimpleFileOptions::default();
        zip.start_file("[Content_Types].xml", options).unwrap();
        zip.write_all(
            br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>"#,
        )
        .unwrap();
        zip.start_file("_rels/.rels", options).unwrap();
        zip.write_all(br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#).unwrap();
        zip.start_file("xl/_rels/workbook.xml.rels", options)
            .unwrap();
        zip.write_all(br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"/>"#).unwrap();
        zip.start_file("xl/workbook.xml", options).unwrap();
        zip.write_all(
            br#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"/>"#,
        )
        .unwrap();
        zip.start_file("xl/styles.xml", options).unwrap();
        zip.write_all(
            br#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"/>"#,
        )
        .unwrap();
        zip.start_file("xl/vbaProject.bin", options).unwrap();
        zip.write_all(b"VBA").unwrap();
        zip.finish().unwrap();
    }
    let vba =
        assess_workbook_preservation_with_mode(&vba_path, PreservationMode::NonDestructivePatch)
            .unwrap();
    assert!(!vba.is_preservation_safe);
    assert!(vba.inventory.has_vba_macros);
    assert!(vba.blocking_reasons.iter().any(|r| r.contains("VBA")));
}
