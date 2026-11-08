use crate::{inspect_workbook, table_from_inspection, ExcelError};
use quick_xml::events::Event;
use quick_xml::reader::Reader;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use zip::ZipArchive;

/// Maximum decompression size allowed for security (100 MB).
const MAX_TOTAL_DECOMPRESSED_BYTES: u64 = 100 * 1024 * 1024;
/// Maximum number of files in ZIP package.
const MAX_PACKAGE_ENTRIES: usize = 10_000;

/// Detailed preservation report evaluating whether an existing Excel workbook
/// can be safely updated by CEMP without losing workbook-level or sheet-level features.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkbookPreservationReport {
    /// True ONLY if every worksheet is a verified CEMP-managed table and the
    /// workbook package contains no unsupported styles, formulas, or OOXML parts.
    pub is_preservation_safe: bool,
    /// List of worksheets that are not verified CEMP engineering tables.
    pub unmanaged_worksheets: Vec<String>,
    /// Human-readable list of all preservation risks or unsupported features detected.
    pub issues: Vec<String>,
}

fn is_canonical_cemp_part(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == "[content_types].xml"
        || lower == "_rels/.rels"
        || lower == "xl/_rels/workbook.xml.rels"
        || lower == "xl/workbook.xml"
        || lower == "xl/styles.xml"
        || lower == "xl/theme/theme1.xml"
        || lower == "xl/sharedstrings.xml"
        || lower == "docprops/app.xml"
        || lower == "docprops/core.xml"
        || (lower.starts_with("xl/worksheets/sheet") && lower.ends_with(".xml"))
}

fn parse_attributes(e: &quick_xml::events::BytesStart) -> Result<Vec<(String, String)>, String> {
    let mut attrs = Vec::new();
    for attr in e.attributes() {
        let attr = attr.map_err(|e| format!("malformed XML attribute: {e}"))?;
        let key = attr.key.local_name().as_ref().to_string();
        let val = attr.value.as_ref().to_string();
        attrs.push((key, val));
    }
    Ok(attrs)
}

fn get_attr_value<'a>(attrs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v.as_str())
}

fn parse_content_types(xml: &str) -> Result<Vec<String>, String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    reader.config_mut().check_end_names = true;
    let mut buf = Vec::new();
    let mut issues = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                let local_name = e.local_name();
                let tag_name = local_name.as_ref();
                let attrs = parse_attributes(&e)?;
                if tag_name == "Default" {
                    if let Some(ext) = get_attr_value(&attrs, "Extension") {
                        let lower = ext.to_ascii_lowercase();
                        if lower != "rels" && lower != "xml" {
                            issues.push(format!(
                                "[Content_Types].xml contains unsupported default extension: '{ext}'"
                            ));
                        }
                    }
                } else if tag_name == "Override" {
                    if let Some(ct) = get_attr_value(&attrs, "ContentType") {
                        let lower = ct.to_ascii_lowercase();
                        let is_allowed = lower
                            == "application/vnd.openxmlformats-package.relationships+xml"
                            || lower
                                == "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"
                            || lower
                                == "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"
                            || lower
                                == "application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"
                            || lower
                                == "application/vnd.openxmlformats-officedocument.theme+xml"
                            || lower
                                == "application/vnd.openxmlformats-officedocument.spreadsheetml.sharedstrings+xml"
                            || lower
                                == "application/vnd.openxmlformats-package.core-properties+xml"
                            || lower
                                == "application/vnd.openxmlformats-officedocument.extended-properties+xml";
                        if !is_allowed {
                            issues.push(format!(
                                "[Content_Types].xml contains unsupported content type: '{ct}'"
                            ));
                        }
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("XML syntax error in '[Content_Types].xml': {e}")),
            _ => {}
        }
        buf.clear();
    }
    Ok(issues)
}

#[derive(Debug, Clone)]
struct RelationshipEntry {
    id: String,
    rel_type: String,
    target: String,
    target_mode: Option<String>,
}

fn parse_relationships(
    xml: &str,
    part_name: &str,
) -> Result<(Vec<RelationshipEntry>, Vec<String>), String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    reader.config_mut().check_end_names = true;
    let mut buf = Vec::new();
    let mut entries = Vec::new();
    let mut issues = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                if e.local_name().as_ref() == "Relationship" {
                    let attrs = parse_attributes(&e)?;
                    let id = get_attr_value(&attrs, "Id");
                    let rel_type = get_attr_value(&attrs, "Type");
                    let target = get_attr_value(&attrs, "Target");
                    let target_mode = get_attr_value(&attrs, "TargetMode").map(|s| s.to_string());

                    if id.is_none() {
                        issues.push(format!(
                            "{part_name} contains relationship entry missing required 'Id' attribute"
                        ));
                    }
                    if rel_type.is_none() {
                        issues.push(format!(
                            "{part_name} contains relationship entry missing required 'Type' attribute"
                        ));
                    }
                    if target.is_none() {
                        issues.push(format!(
                            "{part_name} contains relationship entry missing required 'Target' attribute"
                        ));
                    }

                    if let (Some(id), Some(rel_type), Some(target)) = (id, rel_type, target) {
                        entries.push(RelationshipEntry {
                            id: id.to_string(),
                            rel_type: rel_type.to_string(),
                            target: target.to_string(),
                            target_mode,
                        });
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("XML syntax error in '{part_name}': {e}")),
            _ => {}
        }
        buf.clear();
    }
    Ok((entries, issues))
}

#[derive(Debug, Clone)]
struct WorkbookSheetInfo {
    name: String,
    #[allow(dead_code)]
    sheet_id: String,
    rel_id: String,
}

fn parse_workbook_xml(xml: &str) -> Result<(Vec<WorkbookSheetInfo>, Vec<String>), String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    reader.config_mut().check_end_names = true;
    let mut buf = Vec::new();
    let mut sheets = Vec::new();
    let mut issues = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                let attrs = parse_attributes(&e)?;
                match e.local_name().as_ref() {
                    "sheet" => {
                        let name = get_attr_value(&attrs, "name");
                        let sheet_id = get_attr_value(&attrs, "sheetId");
                        let rel_id = get_attr_value(&attrs, "id"); // r:id local_name is "id"

                        if let Some(state) = get_attr_value(&attrs, "state") {
                            if state.eq_ignore_ascii_case("hidden")
                                || state.eq_ignore_ascii_case("veryHidden")
                            {
                                issues.push(
                                    "workbook contains hidden or very hidden worksheet(s)".into(),
                                );
                            }
                        }

                        match (name, sheet_id, rel_id) {
                            (Some(name), Some(sheet_id), Some(rel_id)) => {
                                if sheet_id.parse::<u32>().is_err() {
                                    issues.push(format!(
                                        "worksheet '{name}' has invalid non-integer sheetId '{sheet_id}'"
                                    ));
                                }
                                sheets.push(WorkbookSheetInfo {
                                    name: name.to_string(),
                                    sheet_id: sheet_id.to_string(),
                                    rel_id: rel_id.to_string(),
                                });
                            }
                            _ => {
                                issues.push(
                                    "worksheet entry in workbook.xml missing required name, sheetId, or relationship id"
                                        .into(),
                                );
                            }
                        }
                    }
                    "definedName" => {
                        issues.push("workbook contains defined names or named ranges".into());
                    }
                    "pivotCache" | "pivotCaches" => {
                        issues.push("workbook contains pivot table or cache parts".into());
                    }
                    "externalReference" | "externalReferences" => {
                        issues.push("workbook contains external references or links".into());
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("XML syntax error in 'xl/workbook.xml': {e}")),
            _ => {}
        }
        buf.clear();
    }
    Ok((sheets, issues))
}

fn parse_styles_xml(xml: &str) -> Result<Vec<String>, String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    reader.config_mut().check_end_names = true;
    let mut buf = Vec::new();
    let mut issues = Vec::new();

    let mut in_fonts = false;
    let mut font_count = 0;
    let mut in_fills = false;
    let mut fill_count = 0;
    let mut in_borders = false;
    let mut border_count = 0;
    let mut in_cell_xfs = false;
    let mut cell_xfs_count = 0;
    let mut cell_styles_count = 0;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let attrs = parse_attributes(&e)?;
                match e.local_name().as_ref() {
                    "numFmts" => {
                        if let Some(count) = get_attr_value(&attrs, "count") {
                            if count != "0" {
                                issues.push("workbook contains custom number formatting".into());
                            }
                        }
                    }
                    "numFmt" => {
                        issues.push("workbook contains custom number formatting".into());
                    }
                    "fonts" => {
                        in_fonts = true;
                    }
                    "font" if in_fonts => {
                        font_count += 1;
                    }
                    "fills" => {
                        in_fills = true;
                    }
                    "fill" if in_fills => {
                        fill_count += 1;
                    }
                    "borders" => {
                        in_borders = true;
                    }
                    "border" if in_borders => {
                        border_count += 1;
                    }
                    "cellXfs" => {
                        in_cell_xfs = true;
                    }
                    "xf" if in_cell_xfs => {
                        cell_xfs_count += 1;
                        let num_fmt = get_attr_value(&attrs, "numFmtId").unwrap_or("0");
                        let font_id = get_attr_value(&attrs, "fontId").unwrap_or("0");
                        let fill_id = get_attr_value(&attrs, "fillId").unwrap_or("0");
                        let border_id = get_attr_value(&attrs, "borderId").unwrap_or("0");
                        if num_fmt != "0" || font_id != "0" || fill_id != "0" || border_id != "0" {
                            issues.push(
                                "workbook contains custom cell styles or additional cellXfs records"
                                    .into(),
                            );
                        }
                    }
                    "cellStyle" => {
                        cell_styles_count += 1;
                        if let Some(name) = get_attr_value(&attrs, "name") {
                            if name != "Normal" {
                                issues.push(format!(
                                    "workbook contains custom named cell style: '{name}'"
                                ));
                            }
                        }
                    }
                    "dxfs" => {
                        if let Some(count) = get_attr_value(&attrs, "count") {
                            if count != "0" {
                                issues.push(
                                    "workbook contains differential/conditional styles".into(),
                                );
                            }
                        }
                    }
                    "dxf" => {
                        issues.push("workbook contains differential/conditional styles".into());
                    }
                    "tableStyles" => {
                        if let Some(count) = get_attr_value(&attrs, "count") {
                            if count != "0" {
                                issues.push("workbook contains custom table styles".into());
                            }
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(e)) => {
                let attrs = parse_attributes(&e)?;
                match e.local_name().as_ref() {
                    "numFmt" => {
                        issues.push("workbook contains custom number formatting".into());
                    }
                    "font" if in_fonts => {
                        font_count += 1;
                    }
                    "fill" if in_fills => {
                        fill_count += 1;
                    }
                    "border" if in_borders => {
                        border_count += 1;
                    }
                    "xf" if in_cell_xfs => {
                        cell_xfs_count += 1;
                        let num_fmt = get_attr_value(&attrs, "numFmtId").unwrap_or("0");
                        let font_id = get_attr_value(&attrs, "fontId").unwrap_or("0");
                        let fill_id = get_attr_value(&attrs, "fillId").unwrap_or("0");
                        let border_id = get_attr_value(&attrs, "borderId").unwrap_or("0");
                        if num_fmt != "0" || font_id != "0" || fill_id != "0" || border_id != "0" {
                            issues.push(
                                "workbook contains custom cell styles or additional cellXfs records"
                                    .into(),
                            );
                        }
                    }
                    "cellStyle" => {
                        cell_styles_count += 1;
                        if let Some(name) = get_attr_value(&attrs, "name") {
                            if name != "Normal" {
                                issues.push(format!(
                                    "workbook contains custom named cell style: '{name}'"
                                ));
                            }
                        }
                    }
                    "dxf" => {
                        issues.push("workbook contains differential/conditional styles".into());
                    }
                    _ => {}
                }
            }
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                "fonts" => in_fonts = false,
                "fills" => in_fills = false,
                "borders" => in_borders = false,
                "cellXfs" => in_cell_xfs = false,
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("XML syntax error in 'xl/styles.xml': {e}")),
            _ => {}
        }
        buf.clear();
    }

    if font_count > 1 {
        issues.push("workbook contains custom fonts or text styling".into());
    }
    // CEMP canonical workbooks contain at most 2 default fills (none and gray125)
    if fill_count > 2 {
        issues.push("workbook contains custom cell fill colors or patterns".into());
    }
    if border_count > 1 {
        issues.push("workbook contains custom cell borders".into());
    }
    if cell_xfs_count > 1 {
        issues.push("workbook contains custom cell styles or additional cellXfs records".into());
    }
    if cell_styles_count > 1 {
        issues.push("workbook contains multiple named cell styles".into());
    }

    Ok(issues)
}

fn parse_worksheet_xml(xml: &str, sheet_name: &str) -> Result<Vec<String>, String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    reader.config_mut().check_end_names = true;
    let mut buf = Vec::new();
    let mut issues = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                let attrs = parse_attributes(&e)?;
                match e.local_name().as_ref() {
                    "c" => {
                        if let Some(s) = get_attr_value(&attrs, "s") {
                            if s != "0" {
                                issues.push(format!(
                                    "worksheet '{sheet_name}' contains custom cell style references"
                                ));
                            }
                        }
                    }
                    "f" => {
                        issues.push(format!("worksheet '{sheet_name}' contains formula cells"));
                    }
                    "mergeCells" => {
                        if let Some(count) = get_attr_value(&attrs, "count") {
                            if count != "0" {
                                issues.push(format!(
                                    "worksheet '{sheet_name}' contains merged cells"
                                ));
                            }
                        } else {
                            issues.push(format!("worksheet '{sheet_name}' contains merged cells"));
                        }
                    }
                    "mergeCell" => {
                        issues.push(format!("worksheet '{sheet_name}' contains merged cells"));
                    }
                    "conditionalFormatting" => {
                        issues.push(format!(
                            "worksheet '{sheet_name}' contains conditional formatting"
                        ));
                    }
                    "hyperlinks" | "hyperlink" => {
                        issues.push(format!("worksheet '{sheet_name}' contains hyperlinks"));
                    }
                    "drawing" => {
                        issues.push(format!(
                            "worksheet '{sheet_name}' contains drawings or images"
                        ));
                    }
                    "dataValidations" | "dataValidation" => {
                        issues.push(format!(
                            "worksheet '{sheet_name}' contains data validations"
                        ));
                    }
                    "tableParts" | "tablePart" => {
                        issues.push(format!(
                            "worksheet '{sheet_name}' contains Excel table parts"
                        ));
                    }
                    "extLst" => {
                        issues.push(format!(
                            "worksheet '{sheet_name}' contains worksheet extensions"
                        ));
                    }
                    "customSheetViews" => {
                        issues.push(format!(
                            "worksheet '{sheet_name}' contains custom sheet views"
                        ));
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("XML syntax error in worksheet '{sheet_name}': {e}")),
            _ => {}
        }
        buf.clear();
    }
    Ok(issues)
}

fn normalize_package_path(path: &str) -> String {
    let mut normalized = path.replace('\\', "/");
    while normalized.starts_with('/') {
        normalized.remove(0);
    }
    normalized.to_ascii_lowercase()
}

fn normalize_workbook_rel_target(target: &str) -> String {
    let trimmed = target.replace('\\', "/");
    let trimmed = trimmed.trim_start_matches('/');
    let path = if trimmed.to_ascii_lowercase().starts_with("xl/") {
        trimmed.to_string()
    } else {
        format!("xl/{trimmed}")
    };
    normalize_package_path(&path)
}

/// Inspects an existing XLSX file for preservation safety under CEMP's fail-closed policy.
pub fn assess_workbook_preservation(
    path: impl AsRef<Path>,
) -> Result<WorkbookPreservationReport, ExcelError> {
    let path = path.as_ref();
    let path_text = path.display().to_string();

    let file = File::open(path).map_err(|source| ExcelError::Open {
        path: path_text.clone(),
        source: calamine::Error::Io(source),
    })?;

    let mut archive = ZipArchive::new(file).map_err(|source| ExcelError::Open {
        path: path_text.clone(),
        source: calamine::Error::Io(std::io::Error::other(source.to_string())),
    })?;

    if archive.len() > MAX_PACKAGE_ENTRIES {
        return Ok(WorkbookPreservationReport {
            is_preservation_safe: false,
            unmanaged_worksheets: Vec::new(),
            issues: vec![format!(
                "workbook package contains too many entries ({} > {})",
                archive.len(),
                MAX_PACKAGE_ENTRIES
            )],
        });
    }

    let mut issues = Vec::new();
    let mut sheet_entry_names: Vec<String> = Vec::new();
    let mut archive_part_names: BTreeSet<String> = BTreeSet::new();
    let mut content_types_xml_content = None;
    let mut root_rels_xml_content = None;
    let mut workbook_xml_content = None;
    let mut styles_xml_content = None;
    let mut workbook_rels_content = None;
    let mut total_decompressed_bytes: u64 = 0;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|source| ExcelError::Open {
            path: path_text.clone(),
            source: calamine::Error::Io(std::io::Error::other(source.to_string())),
        })?;

        let name_cow = match entry.name() {
            Ok(cow) => cow,
            Err(source) => {
                issues.push(format!("corrupt entry header in ZIP package: {source}"));
                continue;
            }
        };
        let name = name_cow.to_string();
        archive_part_names.insert(normalize_package_path(&name));

        if !is_canonical_cemp_part(&name) {
            issues.push(format!(
                "package contains unknown or unsupported part: '{name}'"
            ));
        }

        total_decompressed_bytes += entry.size();
        if total_decompressed_bytes > MAX_TOTAL_DECOMPRESSED_BYTES {
            issues.push(format!(
                "package total uncompressed size exceeds limit of {MAX_TOTAL_DECOMPRESSED_BYTES} bytes"
            ));
            break;
        }

        let name_lower = name.to_ascii_lowercase();
        if name_lower == "[content_types].xml" {
            let mut content = String::new();
            if let Err(e) = entry.read_to_string(&mut content) {
                issues.push(format!("failed to read '[Content_Types].xml': {e}"));
            } else {
                content_types_xml_content = Some(content);
            }
        } else if name_lower == "_rels/.rels" {
            let mut content = String::new();
            if let Err(e) = entry.read_to_string(&mut content) {
                issues.push(format!("failed to read '_rels/.rels': {e}"));
            } else {
                root_rels_xml_content = Some(content);
            }
        } else if name_lower == "xl/_rels/workbook.xml.rels" {
            let mut content = String::new();
            if let Err(e) = entry.read_to_string(&mut content) {
                issues.push(format!("failed to read 'xl/_rels/workbook.xml.rels': {e}"));
            } else {
                workbook_rels_content = Some(content);
            }
        } else if name_lower == "xl/workbook.xml" {
            let mut content = String::new();
            if let Err(e) = entry.read_to_string(&mut content) {
                issues.push(format!("failed to read 'xl/workbook.xml': {e}"));
            } else {
                workbook_xml_content = Some(content);
            }
        } else if name_lower == "xl/styles.xml" {
            let mut content = String::new();
            if let Err(e) = entry.read_to_string(&mut content) {
                issues.push(format!("failed to read 'xl/styles.xml': {e}"));
            } else {
                styles_xml_content = Some(content);
            }
        } else if name_lower.starts_with("xl/worksheets/") && name_lower.ends_with(".xml") {
            sheet_entry_names.push(name);
        }
    }

    // Required parts check
    if content_types_xml_content.is_none() {
        issues.push("workbook package is missing critical part '[Content_Types].xml'".into());
    }
    if root_rels_xml_content.is_none() {
        issues.push("workbook package is missing critical part '_rels/.rels'".into());
    }
    if workbook_rels_content.is_none() {
        issues
            .push("workbook package is missing critical part 'xl/_rels/workbook.xml.rels'".into());
    }
    if workbook_xml_content.is_none() {
        issues.push("workbook package is missing critical part 'xl/workbook.xml'".into());
    }
    if styles_xml_content.is_none() {
        issues.push("workbook package is missing critical part 'xl/styles.xml'".into());
    }

    // Parse [Content_Types].xml
    if let Some(ct_xml) = content_types_xml_content {
        match parse_content_types(&ct_xml) {
            Ok(mut ct_issues) => issues.append(&mut ct_issues),
            Err(err) => issues.push(err),
        }
    }

    // Parse _rels/.rels
    if let Some(root_rels_xml) = root_rels_xml_content {
        match parse_relationships(&root_rels_xml, "_rels/.rels") {
            Ok((rels, mut rel_issues)) => {
                issues.append(&mut rel_issues);
                for rel in rels {
                    if rel
                        .target_mode
                        .as_deref()
                        .unwrap_or("")
                        .eq_ignore_ascii_case("External")
                        || rel.target.contains("://")
                    {
                        issues.push(format!(
                            "package relationships contain external relationship target: '{}'",
                            rel.target
                        ));
                    }
                    let rel_lower = rel.rel_type.to_ascii_lowercase();
                    let is_allowed = rel_lower.ends_with("/relationships/officedocument")
                        || rel_lower.ends_with("/relationships/metadata/core-properties")
                        || rel_lower.ends_with("/relationships/extended-properties");
                    if !is_allowed {
                        issues.push(format!(
                            "package relationships contain unsupported relationship type: '{}'",
                            rel.rel_type
                        ));
                    }
                    let target_path = normalize_package_path(&rel.target);
                    if !archive_part_names.contains(&target_path) {
                        issues.push(format!(
                            "package relationship target '{}' does not resolve to an existing package part",
                            rel.target
                        ));
                    }
                }
            }
            Err(err) => issues.push(err),
        }
    }

    // Parse xl/_rels/workbook.xml.rels
    let mut workbook_rel_map: BTreeMap<String, RelationshipEntry> = BTreeMap::new();
    if let Some(rels_xml) = workbook_rels_content {
        match parse_relationships(&rels_xml, "xl/_rels/workbook.xml.rels") {
            Ok((rels, mut rel_issues)) => {
                issues.append(&mut rel_issues);
                for rel in rels {
                    if rel
                        .target_mode
                        .as_deref()
                        .unwrap_or("")
                        .eq_ignore_ascii_case("External")
                        || rel.target.contains("://")
                    {
                        issues.push(format!(
                            "workbook relationships contain external relationship target: '{}'",
                            rel.target
                        ));
                    }
                    let rel_lower = rel.rel_type.to_ascii_lowercase();
                    let is_worksheet = rel_lower.ends_with("/worksheet");
                    let is_allowed = is_worksheet
                        || rel_lower.ends_with("/styles")
                        || rel_lower.ends_with("/sharedstrings")
                        || rel_lower.ends_with("/theme");
                    if !is_allowed {
                        issues.push(format!(
                            "workbook relationships contain unsupported relationship type: '{}'",
                            rel.rel_type
                        ));
                    }
                    let resolved_target = normalize_workbook_rel_target(&rel.target);
                    if !archive_part_names.contains(&resolved_target) {
                        if is_worksheet {
                            issues.push(format!(
                                "worksheet relationship target '{}' does not resolve to an existing worksheet part",
                                rel.target
                            ));
                        } else {
                            issues.push(format!(
                                "workbook relationship target '{}' does not resolve to an existing package part",
                                rel.target
                            ));
                        }
                    }
                    workbook_rel_map.insert(rel.id.clone(), rel);
                }
            }
            Err(err) => issues.push(err),
        }
    }

    // Parse xl/workbook.xml and cross-reference with workbook relationships
    if let Some(workbook_xml) = workbook_xml_content {
        match parse_workbook_xml(&workbook_xml) {
            Ok((sheets, mut wb_issues)) => {
                issues.append(&mut wb_issues);
                let mut referenced_sheet_targets: BTreeSet<String> = BTreeSet::new();
                let mut referenced_rel_ids: BTreeSet<String> = BTreeSet::new();

                for sheet in &sheets {
                    referenced_rel_ids.insert(sheet.rel_id.clone());
                    match workbook_rel_map.get(&sheet.rel_id) {
                        Some(rel) => {
                            let rel_lower = rel.rel_type.to_ascii_lowercase();
                            if !rel_lower.ends_with("/worksheet") {
                                issues.push(format!(
                                    "relationship '{}' referenced by worksheet '{}' is not a worksheet relationship",
                                    sheet.rel_id, sheet.name
                                ));
                            } else {
                                let resolved = normalize_workbook_rel_target(&rel.target);
                                referenced_sheet_targets.insert(resolved);
                            }
                        }
                        None => {
                            issues.push(format!(
                                "worksheet '{}' references relationship '{}' which does not exist in workbook relationships",
                                sheet.name, sheet.rel_id
                            ));
                        }
                    }
                }

                // Check for unreferenced worksheet relationships
                for (id, rel) in &workbook_rel_map {
                    if rel.rel_type.to_ascii_lowercase().ends_with("/worksheet")
                        && !referenced_rel_ids.contains(id)
                    {
                        issues.push(format!(
                            "workbook relationships contain unreferenced worksheet relationship '{id}'"
                        ));
                    }
                }

                // Check for unreferenced worksheet parts in archive
                for sheet_part in &sheet_entry_names {
                    let normalized_sheet_part = normalize_package_path(sheet_part);
                    if !referenced_sheet_targets.contains(&normalized_sheet_part) {
                        issues.push(format!(
                            "package contains unreferenced worksheet part '{sheet_part}'"
                        ));
                    }
                }
            }
            Err(err) => issues.push(err),
        }
    }

    // Parse xl/styles.xml
    if let Some(styles_xml) = styles_xml_content {
        match parse_styles_xml(&styles_xml) {
            Ok(mut st_issues) => issues.append(&mut st_issues),
            Err(err) => issues.push(err),
        }
    }

    // Parse worksheets
    for sheet_name in sheet_entry_names {
        match archive.by_name(&sheet_name) {
            Ok(mut entry) => {
                let mut content = String::new();
                if let Err(e) = entry.read_to_string(&mut content) {
                    issues.push(format!("failed to read worksheet XML '{sheet_name}': {e}"));
                } else {
                    match parse_worksheet_xml(&content, &sheet_name) {
                        Ok(mut ws_issues) => issues.append(&mut ws_issues),
                        Err(err) => issues.push(err),
                    }
                }
            }
            Err(e) => {
                issues.push(format!(
                    "failed to decompress worksheet '{sheet_name}': {e}"
                ));
            }
        }
    }

    let mut unmanaged_worksheets = Vec::new();
    match inspect_workbook(path) {
        Ok(inspection) => {
            for sheet in &inspection.worksheets {
                if let Err(error) = table_from_inspection(sheet) {
                    unmanaged_worksheets.push(sheet.name.clone());
                    issues.push(format!(
                        "worksheet '{}' is not a CEMP-managed engineering table: {error}",
                        sheet.name
                    ));
                }
            }
        }
        Err(e) => {
            issues.push(format!("failed to inspect workbook structure: {e}"));
        }
    }

    issues.sort();
    issues.dedup();
    unmanaged_worksheets.sort();
    unmanaged_worksheets.dedup();

    let is_preservation_safe = issues.is_empty() && unmanaged_worksheets.is_empty();
    Ok(WorkbookPreservationReport {
        is_preservation_safe,
        unmanaged_worksheets,
        issues,
    })
}
