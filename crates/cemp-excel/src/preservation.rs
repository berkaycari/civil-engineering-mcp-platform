use crate::{inspect_workbook, table_from_inspection, ExcelError};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use zip::ZipArchive;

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

    let mut issues = Vec::new();
    let mut sheet_entry_names: Vec<String> = Vec::new();
    let mut workbook_xml_content = None;
    let mut styles_xml_content = None;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|source| ExcelError::Open {
            path: path_text.clone(),
            source: calamine::Error::Io(std::io::Error::other(source.to_string())),
        })?;
        let name_cow = entry.name().map_err(|source| ExcelError::Open {
            path: path_text.clone(),
            source: calamine::Error::Io(std::io::Error::other(source.to_string())),
        })?;
        let name = name_cow.to_string();

        if name.starts_with("xl/drawings/") {
            issues.push("workbook contains drawing or shape parts".into());
        } else if name.starts_with("xl/charts/") {
            issues.push("workbook contains chart parts".into());
        } else if name.starts_with("xl/media/") {
            issues.push("workbook contains image or media parts".into());
        } else if name.starts_with("xl/pivotTables/")
            || name.starts_with("xl/pivotCache/")
            || name.starts_with("xl/slicers/")
        {
            issues.push("workbook contains pivot table or slicer parts".into());
        } else if name.starts_with("xl/vbaProject") || name.ends_with(".bin") {
            issues.push("workbook contains VBA macros or binary code".into());
        } else if name.starts_with("xl/externalLinks/") {
            issues.push("workbook contains external link parts".into());
        } else if name.starts_with("xl/comments") || name.starts_with("xl/threadedComments/") {
            issues.push("workbook contains cell comments or notes".into());
        } else if name.starts_with("xl/calcChain") {
            issues.push("workbook contains formula calculation chain".into());
        } else if name.starts_with("customXml/") {
            issues.push("workbook contains custom XML parts".into());
        } else if name == "xl/workbook.xml" {
            let mut content = String::new();
            let _ = entry.read_to_string(&mut content);
            workbook_xml_content = Some(content);
        } else if name == "xl/styles.xml" {
            let mut content = String::new();
            let _ = entry.read_to_string(&mut content);
            styles_xml_content = Some(content);
        } else if name.starts_with("xl/worksheets/") && name.ends_with(".xml") {
            sheet_entry_names.push(name);
        }
    }

    if let Some(workbook_xml) = workbook_xml_content {
        if workbook_xml.contains("state=\"hidden\"")
            || workbook_xml.contains("state=\"veryHidden\"")
        {
            issues.push("workbook contains hidden or very hidden worksheet(s)".into());
        }
        if (workbook_xml.contains("<definedNames>") || workbook_xml.contains("<definedNames "))
            && !workbook_xml.contains("<definedNames/>")
            && !workbook_xml.contains("<definedNames />")
        {
            issues.push("workbook contains defined names or named ranges".into());
        }
    }

    for sheet_name in sheet_entry_names {
        if let Ok(mut entry) = archive.by_name(&sheet_name) {
            let mut content = String::new();
            if entry.read_to_string(&mut content).is_ok() {
                if content.contains("<f>") || content.contains("<f ") {
                    issues.push(format!("worksheet '{sheet_name}' contains formula cells"));
                }
                if content.contains("<mergeCells") && !content.contains("<mergeCells count=\"0\"") {
                    issues.push(format!("worksheet '{sheet_name}' contains merged cells"));
                }
                if content.contains("<conditionalFormatting") {
                    issues.push(format!(
                        "worksheet '{sheet_name}' contains conditional formatting"
                    ));
                }
                if content.contains("<hyperlinks") {
                    issues.push(format!("worksheet '{sheet_name}' contains hyperlinks"));
                }
                if content.contains("<tableParts") {
                    issues.push(format!(
                        "worksheet '{sheet_name}' contains Excel table parts"
                    ));
                }
                if content.contains("<drawing ") {
                    issues.push(format!(
                        "worksheet '{sheet_name}' contains drawings or images"
                    ));
                }
                if content.contains("<dataValidations") {
                    issues.push(format!(
                        "worksheet '{sheet_name}' contains data validations"
                    ));
                }
            }
        }
    }

    if let Some(styles_xml) = styles_xml_content {
        if styles_xml.contains("<numFmts") && !styles_xml.contains("<numFmts count=\"0\"") {
            issues.push("workbook contains custom number formatting".into());
        }
        if styles_xml.contains("<fonts")
            && !styles_xml.contains("<fonts count=\"1\"")
            && !styles_xml.contains("<fonts count=\"0\"")
        {
            issues.push("workbook contains custom fonts or text styling".into());
        }
        if styles_xml.contains("<fills")
            && !styles_xml.contains("<fills count=\"2\"")
            && !styles_xml.contains("<fills count=\"0\"")
            && !styles_xml.contains("<fills count=\"1\"")
        {
            issues.push("workbook contains custom cell fill colors or patterns".into());
        }
        if styles_xml.contains("<borders")
            && !styles_xml.contains("<borders count=\"1\"")
            && !styles_xml.contains("<borders count=\"0\"")
        {
            issues.push("workbook contains custom cell borders".into());
        }
        if styles_xml.contains("<dxfs") && !styles_xml.contains("<dxfs count=\"0\"") {
            issues.push("workbook contains differential/conditional styles".into());
        }
    }

    let inspection = inspect_workbook(path)?;
    let mut unmanaged_worksheets = Vec::new();
    for sheet in &inspection.worksheets {
        if let Err(error) = table_from_inspection(sheet) {
            unmanaged_worksheets.push(sheet.name.clone());
            issues.push(format!(
                "worksheet '{}' is not a CEMP-managed engineering table: {error}",
                sheet.name
            ));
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
