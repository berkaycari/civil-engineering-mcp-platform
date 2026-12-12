//! H4 Excel preservation inspection, `openpyxl` patching, and Windows COM recalculation workflows.

use crate::tools::{
    acquire_workbook_lock, file_digest, load_project_and_manifest,
    register_excel_artifact_in_manifest,
};
use cemp_excel::{
    assess_workbook_preservation_with_mode, inspect_workbook, inspect_workbook_features,
    PreservationMode, WorkbookFeatureInventory, WorkbookPreservationAssessment,
};
use cemp_project::manifest::{resolve_safe_workspace_path, ArtifactType};
use cemp_project::security::{SignedApprovalToken, DEFAULT_APPROVAL_TTL_SECONDS};
use cemp_python_runtime::PythonWorkerManager;
use rmcp::{
    model::{CallToolResult, Content},
    ErrorData as McpError,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const OP_EXCEL_INSPECT_AND_PATCH: &str = "cemp.excel.inspect_and_patch.v1";
const OP_EXCEL_WORKBOOK_AUTHOR: &str = "cemp.excel.workbook_author.v1";
const OP_EXCEL_COM_RECALC_EXPORT: &str = "cemp.excel.com_recalculate_export.v1";
const EXCEL_H4_PATCH_TOKEN_DOMAIN: &str = "cemp.excel.h4_patch.v1";
const EXCEL_WORKBOOK_AUTHOR_TOKEN_DOMAIN: &str = "cemp.excel.workbook_author.v1";

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExcelInspectFormulasParams {
    /// Workspace-relative `.xlsx` path.
    pub input_file: String,
    /// Optional worksheet filter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheets: Option<Vec<String>>,
    /// Maximum rows per sheet to scan (1..=2000, defaults to 200).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_rows: Option<u32>,
    /// Maximum columns per sheet to scan (1..=200, defaults to 50).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_cols: Option<u32>,
    /// Include non-empty cell values in addition to formulas and sheet inventory.
    #[serde(default)]
    pub include_cells: bool,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExcelCellPatch {
    pub sheet: String,
    pub cell: String,
    pub value: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number_format: Option<String>,
    #[serde(default)]
    pub allow_overwrite_formula: bool,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExcelTablePatch {
    pub sheet: String,
    #[serde(default = "default_start_cell")]
    pub start_cell: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headers: Option<Vec<Value>>,
    pub rows: Vec<Vec<Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number_formats: Option<Vec<Option<String>>>,
    #[serde(default)]
    pub allow_overwrite_formula: bool,
}

fn default_start_cell() -> String {
    "A1".to_string()
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExcelPatchPreviewParams {
    pub input_file: String,
    pub output_file: String,
    #[serde(default)]
    pub overwrite_authorized: bool,
    #[serde(default)]
    pub cell_patches: Vec<ExcelCellPatch>,
    #[serde(default)]
    pub table_patches: Vec<ExcelTablePatch>,
    #[serde(default)]
    pub allow_overwrite_formula: bool,
    #[serde(default)]
    pub allow_formula_writes: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_project_revision: Option<u64>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExcelPatchApplyParams {
    pub input_file: String,
    pub output_file: String,
    #[serde(default)]
    pub overwrite_authorized: bool,
    #[serde(default)]
    pub cell_patches: Vec<ExcelCellPatch>,
    #[serde(default)]
    pub table_patches: Vec<ExcelTablePatch>,
    #[serde(default)]
    pub allow_overwrite_formula: bool,
    #[serde(default)]
    pub allow_formula_writes: bool,
    pub preview_token: String,
    pub approved: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_project_revision: Option<u64>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExcelComRecalculateParams {
    pub input_file: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_xlsx_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_pdf_file: Option<String>,
    #[serde(default)]
    pub overwrite_authorized: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_seconds: Option<u32>,
    pub approved: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_project_revision: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExcelInspectFormulasReport {
    pub input_file: String,
    pub input_sha256: String,
    pub preservation: WorkbookPreservationAssessment,
    pub openpyxl_inspection: Value,
    pub diagnostics: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExcelPatchPreviewReport {
    pub preview_token: String,
    pub input_file: String,
    pub input_sha256: String,
    pub output_file: String,
    pub target_exists: bool,
    pub overwrite_authorized: bool,
    pub touched_sheets: Vec<String>,
    pub cell_patch_count: usize,
    pub table_patch_count: usize,
    pub formula_overwrites_detected: Vec<String>,
    pub preservation: WorkbookPreservationAssessment,
    pub expected_project_revision: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExcelPatchApplyReport {
    pub status: String,
    pub input_file: String,
    pub output_file: String,
    pub input_sha256: String,
    pub output_sha256: String,
    pub manifest_registered: bool,
    pub manifest_warnings: Vec<String>,
    pub post_patch_preservation: WorkbookPreservationAssessment,
    pub patch_result: Value,
    pub diagnostics: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExcelComRecalculateReport {
    pub status: String,
    pub input_file: String,
    pub output_xlsx_file: Option<String>,
    pub output_pdf_file: Option<String>,
    pub registered_artifacts: Vec<String>,
    pub manifest_warnings: Vec<String>,
    pub com_result: Value,
    pub diagnostics: Value,
}

fn validate_xlsx_relative_path(workspace: &Path, rel: &str) -> Result<std::path::PathBuf, String> {
    let lower = rel.trim().to_ascii_lowercase();
    if lower.ends_with(".xlsm") {
        return Err(
            "macro-enabled '.xlsm' workbooks are forbidden by H4 policy (ERR_EXCEL_MACRO_WORKBOOK_FORBIDDEN)".into(),
        );
    }
    if !lower.ends_with(".xlsx") {
        return Err("only '.xlsx' workbooks are supported by H4 Excel workflows".into());
    }
    resolve_safe_workspace_path(workspace, rel).map_err(|e| e.to_string())
}

fn canonical_a1_parse(cell: &str) -> Result<(u32, u32, String), String> {
    let trimmed = cell.trim().replace('$', "");
    let split_idx = trimmed
        .find(|c: char| c.is_ascii_digit())
        .ok_or_else(|| format!("invalid Excel A1 cell coordinate '{cell}'"))?;
    let col_part = &trimmed[..split_idx];
    let row_part = &trimmed[split_idx..];
    if col_part.is_empty()
        || col_part.len() > 3
        || !col_part.chars().all(|c| c.is_ascii_alphabetic())
        || row_part.is_empty()
        || !row_part.chars().all(|c| c.is_ascii_digit())
    {
        return Err(format!("invalid Excel A1 cell coordinate '{cell}'"));
    }
    let row: u32 = row_part
        .parse()
        .map_err(|_| format!("invalid Excel row in coordinate '{cell}'"))?;
    if row == 0 {
        return Err(format!("invalid Excel row 0 in coordinate '{cell}'"));
    }
    let mut col: u32 = 0;
    for ch in col_part.to_ascii_uppercase().chars() {
        col = col * 26 + ((ch as u32) - ('A' as u32) + 1);
    }
    Ok((
        row,
        col,
        format!("{}{}", col_part.to_ascii_uppercase(), row),
    ))
}

fn a1_from_row_col(row: u32, col: u32) -> String {
    let mut n = col;
    let mut letters = Vec::new();
    while n > 0 {
        let rem = (n - 1) % 26;
        letters.push((b'A' + (rem as u8)) as char);
        n = (n - 1) / 26;
    }
    letters.reverse();
    format!("{}{}", letters.into_iter().collect::<String>(), row)
}

#[allow(clippy::too_many_arguments)]
fn patch_payload_sha256(
    input_file: &str,
    input_sha256: &str,
    output_file: &str,
    overwrite_authorized: bool,
    allow_overwrite_formula: bool,
    allow_formula_writes: bool,
    cell_patches: &[ExcelCellPatch],
    table_patches: &[ExcelTablePatch],
    project_id: Option<&str>,
    project_revision: Option<u64>,
) -> Result<String, String> {
    let value = json!({
        "kind": "cemp_excel_h4_patch_v1",
        "input_file": input_file,
        "input_sha256": input_sha256,
        "output_file": output_file,
        "overwrite_authorized": overwrite_authorized,
        "allow_overwrite_formula": allow_overwrite_formula,
        "allow_formula_writes": allow_formula_writes,
        "cell_patches": cell_patches,
        "table_patches": table_patches,
        "project_id": project_id,
        "project_revision": project_revision,
    });
    let bytes = serde_json::to_vec(&value)
        .map_err(|e| format!("failed to serialize patch preview payload: {e}"))?;
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    Ok(hex::encode(hasher.finalize()))
}

fn to_mcp_result<T: Serialize>(
    res: Result<T, String>,
    err_prefix: &str,
) -> Result<CallToolResult, McpError> {
    match res {
        Ok(val) => {
            let text = serde_json::to_string_pretty(&val).map_err(|e| {
                McpError::internal_error(format!("Serialization failed: {e}"), None)
            })?;
            Ok(CallToolResult::success(vec![Content::text(text)]))
        }
        Err(err) => Ok(CallToolResult::error(vec![Content::text(format!(
            "{err_prefix}: {err}"
        ))])),
    }
}

pub async fn handle_excel_inspect_formulas(
    workspace: &Path,
    python_runtime: &PythonWorkerManager,
    params: &ExcelInspectFormulasParams,
) -> Result<CallToolResult, McpError> {
    let res = inspect_formulas_impl(workspace, python_runtime, params).await;
    to_mcp_result(res, "Excel formula inspection failed")
}

async fn inspect_formulas_impl(
    workspace: &Path,
    python_runtime: &PythonWorkerManager,
    params: &ExcelInspectFormulasParams,
) -> Result<ExcelInspectFormulasReport, String> {
    let input_path = validate_xlsx_relative_path(workspace, &params.input_file)?;
    if !input_path.is_file() {
        return Err(format!(
            "input workbook '{}' does not exist",
            params.input_file
        ));
    }
    let (input_sha256, _) = file_digest(&input_path)?;
    let preservation =
        assess_workbook_preservation_with_mode(&input_path, PreservationMode::NonDestructivePatch)
            .map_err(|e| e.to_string())?;

    let payload = json!({
        "action": "inspect",
        "workspace_root": workspace.display().to_string(),
        "input_file": params.input_file,
        "sheets": params.sheets,
        "max_rows": params.max_rows.unwrap_or(200),
        "max_cols": params.max_cols.unwrap_or(50),
        "include_cells": params.include_cells,
    });
    let worker_res = python_runtime
        .execute(OP_EXCEL_INSPECT_AND_PATCH, payload)
        .await
        .map_err(|e| format!("{}: {}", e.code, e.message))?;

    Ok(ExcelInspectFormulasReport {
        input_file: params.input_file.clone(),
        input_sha256,
        preservation,
        openpyxl_inspection: worker_res.result,
        diagnostics: json!(worker_res.diagnostics),
    })
}

pub async fn handle_excel_patch_preview(
    workspace: &Path,
    python_runtime: &PythonWorkerManager,
    params: &ExcelPatchPreviewParams,
) -> Result<CallToolResult, McpError> {
    let res = patch_preview_impl(workspace, python_runtime, params).await;
    to_mcp_result(res, "Excel patch preview failed")
}

async fn patch_preview_impl(
    workspace: &Path,
    python_runtime: &PythonWorkerManager,
    params: &ExcelPatchPreviewParams,
) -> Result<ExcelPatchPreviewReport, String> {
    if params.cell_patches.is_empty() && params.table_patches.is_empty() {
        return Err("patch preview requires at least one cell_patch or table_patch".into());
    }
    let input_path = validate_xlsx_relative_path(workspace, &params.input_file)?;
    if !input_path.is_file() {
        return Err(format!(
            "input workbook '{}' does not exist",
            params.input_file
        ));
    }
    let output_path = validate_xlsx_relative_path(workspace, &params.output_file)?;
    let target_exists = output_path.exists();
    if target_exists && !params.overwrite_authorized {
        return Err(format!(
            "output workbook '{}' already exists; set overwrite_authorized=true to replace",
            params.output_file
        ));
    }

    let (project, manifest) = load_project_and_manifest(workspace)?;
    let project_id = project
        .as_ref()
        .map(|p| p.id.as_str())
        .or_else(|| manifest.as_ref().map(|m| m.project_id.as_str()));
    let project_revision = project
        .as_ref()
        .map(|p| p.revision)
        .or_else(|| manifest.as_ref().map(|m| m.project_revision));
    if let Some(expected) = params.expected_project_revision {
        if project_revision != Some(expected) {
            return Err(format!(
                "project revision precondition failed: expected {expected}, current {project_revision:?}"
            ));
        }
    }

    let (input_sha256, _) = file_digest(&input_path)?;
    let preservation =
        assess_workbook_preservation_with_mode(&input_path, PreservationMode::NonDestructivePatch)
            .map_err(|e| e.to_string())?;
    if !preservation.is_preservation_safe {
        return Err(format!(
            "workbook '{}' failed NonDestructivePatch safety check: {}",
            params.input_file,
            preservation.blocking_reasons.join("; ")
        ));
    }

    let mut touched = BTreeSet::new();
    let mut target_cells_by_sheet: BTreeMap<String, Vec<(String, bool)>> = BTreeMap::new();

    for cp in &params.cell_patches {
        if let Some(s) = cp.value.as_str() {
            if s.trim_start().starts_with('=') && !params.allow_formula_writes {
                return Err(
                    "writing formula strings ('=...') requires explicit allow_formula_writes=true"
                        .into(),
                );
            }
        }
        let (_, _, norm_cell) = canonical_a1_parse(&cp.cell)?;
        touched.insert(cp.sheet.clone());
        target_cells_by_sheet
            .entry(cp.sheet.clone())
            .or_default()
            .push((
                norm_cell,
                cp.allow_overwrite_formula || params.allow_overwrite_formula,
            ));
    }

    for tp in &params.table_patches {
        let (start_row, start_col, _) = canonical_a1_parse(&tp.start_cell)?;
        let mut r_off = 0u32;
        if let Some(hdrs) = &tp.headers {
            for (c_off, _) in hdrs.iter().enumerate() {
                target_cells_by_sheet
                    .entry(tp.sheet.clone())
                    .or_default()
                    .push((
                        a1_from_row_col(start_row, start_col + (c_off as u32)),
                        tp.allow_overwrite_formula || params.allow_overwrite_formula,
                    ));
            }
            r_off = 1;
        }
        for (ri, row) in tp.rows.iter().enumerate() {
            for (ci, v) in row.iter().enumerate() {
                if let Some(s) = v.as_str() {
                    if s.trim_start().starts_with('=') && !params.allow_formula_writes {
                        return Err(
                            "writing formula strings ('=...') requires allow_formula_writes=true"
                                .into(),
                        );
                    }
                }
                target_cells_by_sheet
                    .entry(tp.sheet.clone())
                    .or_default()
                    .push((
                        a1_from_row_col(start_row + r_off + (ri as u32), start_col + (ci as u32)),
                        tp.allow_overwrite_formula || params.allow_overwrite_formula,
                    ));
            }
        }
        touched.insert(tp.sheet.clone());
    }

    let touched_vec: Vec<String> = touched.into_iter().collect();
    let inspect_payload = json!({
        "action": "inspect",
        "workspace_root": workspace.display().to_string(),
        "input_file": params.input_file,
        "sheets": touched_vec,
        "max_rows": 2000,
        "max_cols": 200,
        "include_cells": false,
    });
    let inspect_res = python_runtime
        .execute(OP_EXCEL_INSPECT_AND_PATCH, inspect_payload)
        .await
        .map_err(|e| format!("{}: {}", e.code, e.message))?;

    let mut formula_overwrites_detected = Vec::new();
    if let Some(sheets_arr) = inspect_res.result.get("sheets").and_then(Value::as_array) {
        for sheet_obj in sheets_arr {
            let sname = sheet_obj.get("name").and_then(Value::as_str).unwrap_or("");
            let Some(targets) = target_cells_by_sheet.get(sname) else {
                continue;
            };
            let formula_cells: BTreeSet<&str> = sheet_obj
                .get("formulas")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|f| f.get("cell").and_then(Value::as_str))
                        .collect()
                })
                .unwrap_or_default();
            for (coord, allowed) in targets {
                if formula_cells.contains(coord.as_str()) {
                    formula_overwrites_detected.push(format!("{sname}!{coord}"));
                    if !allowed {
                        return Err(format!(
                            "patch targets formula cell {sname}!{coord} without allow_overwrite_formula=true (ERR_EXCEL_FORMULA_OVERWRITE_FORBIDDEN)"
                        ));
                    }
                }
            }
        }
    }

    let digest = patch_payload_sha256(
        &params.input_file,
        &input_sha256,
        &params.output_file,
        params.overwrite_authorized,
        params.allow_overwrite_formula,
        params.allow_formula_writes,
        &params.cell_patches,
        &params.table_patches,
        project_id,
        project_revision,
    )?;
    let preview_token = SignedApprovalToken::issue(
        EXCEL_H4_PATCH_TOKEN_DOMAIN,
        &digest,
        project_id,
        project_revision,
        DEFAULT_APPROVAL_TTL_SECONDS,
    )?;

    Ok(ExcelPatchPreviewReport {
        preview_token,
        input_file: params.input_file.clone(),
        input_sha256,
        output_file: params.output_file.clone(),
        target_exists,
        overwrite_authorized: params.overwrite_authorized,
        touched_sheets: touched_vec,
        cell_patch_count: params.cell_patches.len(),
        table_patch_count: params.table_patches.len(),
        formula_overwrites_detected,
        preservation,
        expected_project_revision: project_revision,
    })
}

pub async fn handle_excel_patch_apply(
    workspace: &Path,
    python_runtime: &PythonWorkerManager,
    params: &ExcelPatchApplyParams,
) -> Result<CallToolResult, McpError> {
    let res = patch_apply_impl(workspace, python_runtime, params).await;
    to_mcp_result(res, "Excel patch apply failed")
}

async fn patch_apply_impl(
    workspace: &Path,
    python_runtime: &PythonWorkerManager,
    params: &ExcelPatchApplyParams,
) -> Result<ExcelPatchApplyReport, String> {
    if !params.approved {
        return Err("apply requires explicit approved=true after reviewing preview".into());
    }
    let input_path = validate_xlsx_relative_path(workspace, &params.input_file)?;
    if !input_path.is_file() {
        return Err(format!(
            "input workbook '{}' does not exist",
            params.input_file
        ));
    }
    let output_path = validate_xlsx_relative_path(workspace, &params.output_file)?;
    let _lock = acquire_workbook_lock(&output_path)?;

    let (project, manifest) = load_project_and_manifest(workspace)?;
    let project_id = project
        .as_ref()
        .map(|p| p.id.as_str())
        .or_else(|| manifest.as_ref().map(|m| m.project_id.as_str()));
    let project_revision = project
        .as_ref()
        .map(|p| p.revision)
        .or_else(|| manifest.as_ref().map(|m| m.project_revision));
    if let Some(expected) = params.expected_project_revision {
        if project_revision != Some(expected) {
            return Err(format!(
                "project revision precondition failed: expected {expected}, current {project_revision:?}"
            ));
        }
    }

    let (current_input_sha256, _) = file_digest(&input_path)?;
    let expected_digest = patch_payload_sha256(
        &params.input_file,
        &current_input_sha256,
        &params.output_file,
        params.overwrite_authorized,
        params.allow_overwrite_formula,
        params.allow_formula_writes,
        &params.cell_patches,
        &params.table_patches,
        project_id,
        project_revision,
    )?;
    SignedApprovalToken::verify_and_consume(
        Some(workspace),
        &params.preview_token,
        EXCEL_H4_PATCH_TOKEN_DOMAIN,
        &expected_digest,
        project_id,
        project_revision,
    )?;

    let patch_payload = json!({
        "action": "patch",
        "workspace_root": workspace.display().to_string(),
        "input_file": params.input_file,
        "output_file": params.output_file,
        "overwrite_authorized": params.overwrite_authorized,
        "cell_patches": params.cell_patches,
        "table_patches": params.table_patches,
        "allow_overwrite_formula": params.allow_overwrite_formula,
        "allow_formula_writes": params.allow_formula_writes,
    });
    let worker_res = python_runtime
        .execute(OP_EXCEL_INSPECT_AND_PATCH, patch_payload)
        .await
        .map_err(|e| format!("{}: {}", e.code, e.message))?;

    let post_patch_preservation =
        assess_workbook_preservation_with_mode(&output_path, PreservationMode::NonDestructivePatch)
            .map_err(|e| e.to_string())?;
    if !post_patch_preservation.is_preservation_safe {
        return Err(format!(
            "patched workbook '{}' failed post-write preservation verification: {}",
            params.output_file,
            post_patch_preservation.blocking_reasons.join("; ")
        ));
    }
    let (output_sha256, _) = file_digest(&output_path)?;
    let (manifest_registered, manifest_warnings) = register_excel_artifact_in_manifest(
        workspace,
        &params.output_file,
        ArtifactType::ScheduleXlsx,
    )?;

    Ok(ExcelPatchApplyReport {
        status: "Committed".to_string(),
        input_file: params.input_file.clone(),
        output_file: params.output_file.clone(),
        input_sha256: current_input_sha256,
        output_sha256,
        manifest_registered,
        manifest_warnings,
        post_patch_preservation,
        patch_result: worker_res.result,
        diagnostics: json!(worker_res.diagnostics),
    })
}

#[test]
fn com_rebuild_contract_is_distinct_from_patch_approval() {
    let mut request = serde_json::json!({"input_file":"source.xlsx","output_xlsx_file":"computed.xlsx","approved":true});
    let params: ExcelComRecalculateParams = serde_json::from_value(request.clone()).unwrap();
    assert!(!params.overwrite_authorized);
    request["approval_reference"] = serde_json::json!("unexpected");
    assert!(serde_json::from_value::<ExcelComRecalculateParams>(request)
        .unwrap_err()
        .to_string()
        .contains("approval_reference"));
}

pub async fn handle_excel_com_recalculate_export(
    workspace: &Path,
    python_runtime: &PythonWorkerManager,
    params: &ExcelComRecalculateParams,
) -> Result<CallToolResult, McpError> {
    let res = com_recalc_impl(workspace, python_runtime, params).await;
    to_mcp_result(res, "Excel COM recalculation/export failed")
}

async fn com_recalc_impl(
    workspace: &Path,
    python_runtime: &PythonWorkerManager,
    params: &ExcelComRecalculateParams,
) -> Result<ExcelComRecalculateReport, String> {
    if !params.approved {
        return Err("Excel COM execution requires explicit approved=true".into());
    }
    if params.output_xlsx_file.is_none() && params.output_pdf_file.is_none() {
        return Err("specify at least one of output_xlsx_file or output_pdf_file".into());
    }
    let input_path = validate_xlsx_relative_path(workspace, &params.input_file)?;
    if !input_path.is_file() {
        return Err(format!(
            "input workbook '{}' does not exist",
            params.input_file
        ));
    }
    let out_xlsx_path = match &params.output_xlsx_file {
        Some(rel) => Some(validate_xlsx_relative_path(workspace, rel)?),
        None => None,
    };
    let out_pdf_path = match &params.output_pdf_file {
        Some(rel) => {
            if !rel.trim().to_ascii_lowercase().ends_with(".pdf") {
                return Err("output_pdf_file must have '.pdf' extension".into());
            }
            Some(resolve_safe_workspace_path(workspace, rel).map_err(|e| e.to_string())?)
        }
        None => None,
    };

    let (project, manifest) = load_project_and_manifest(workspace)?;
    let project_revision = project
        .as_ref()
        .map(|p| p.revision)
        .or_else(|| manifest.as_ref().map(|m| m.project_revision));
    if let Some(expected) = params.expected_project_revision {
        if project_revision != Some(expected) {
            return Err(format!(
                "project revision precondition failed: expected {expected}, current {project_revision:?}"
            ));
        }
    }

    let preservation =
        assess_workbook_preservation_with_mode(&input_path, PreservationMode::NonDestructivePatch)
            .map_err(|e| e.to_string())?;
    if !preservation.is_preservation_safe {
        return Err(format!(
            "workbook '{}' failed pre-COM safety check: {}",
            params.input_file,
            preservation.blocking_reasons.join("; ")
        ));
    }

    let _lock = if let Some(ref p) = out_xlsx_path {
        Some(acquire_workbook_lock(p)?)
    } else if let Some(ref p) = out_pdf_path {
        Some(acquire_workbook_lock(p)?)
    } else {
        None
    };

    let payload = json!({
        "workspace_root": workspace.display().to_string(),
        "input_file": params.input_file,
        "output_xlsx_file": params.output_xlsx_file,
        "output_pdf_file": params.output_pdf_file,
        "overwrite_authorized": params.overwrite_authorized,
        "timeout_seconds": params.timeout_seconds.unwrap_or(45),
    });
    let worker_res = python_runtime
        .execute(OP_EXCEL_COM_RECALC_EXPORT, payload)
        .await
        .map_err(|e| format!("{}: {}", e.code, e.message))?;

    let mut registered_artifacts = Vec::new();
    let mut manifest_warnings = Vec::new();
    if let Some(rel) = &params.output_xlsx_file {
        let (reg, mut warns) =
            register_excel_artifact_in_manifest(workspace, rel, ArtifactType::ScheduleXlsx)?;
        if reg {
            registered_artifacts.push(rel.clone());
        }
        manifest_warnings.append(&mut warns);
    }
    if let Some(rel) = &params.output_pdf_file {
        let (reg, mut warns) =
            register_excel_artifact_in_manifest(workspace, rel, ArtifactType::ReportPdf)?;
        if reg {
            registered_artifacts.push(rel.clone());
        }
        manifest_warnings.append(&mut warns);
    }

    Ok(ExcelComRecalculateReport {
        status: "Committed".to_string(),
        input_file: params.input_file.clone(),
        output_xlsx_file: params.output_xlsx_file.clone(),
        output_pdf_file: params.output_pdf_file.clone(),
        registered_artifacts,
        manifest_warnings,
        com_result: worker_res.result,
        diagnostics: json!(worker_res.diagnostics),
    })
}

// ---------------------------------------------------------------------------
// PR-12: Bounded Excel Workbook Authoring (Sheets, Tables, Named Ranges, Format/Print, Charts)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExcelCellFormatSpec {
    pub cell: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number_format: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill_hex: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ExcelWorkbookAuthorOp {
    CreateSheet {
        sheet_name: String,
        #[serde(default)]
        headers: Vec<String>,
        #[serde(default)]
        rows: Vec<Vec<Value>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        index: Option<usize>,
        #[serde(default)]
        overwrite_sheet: bool,
    },
    CopySheet {
        source_sheet: String,
        target_sheet: String,
    },
    CreateOrResizeTable {
        sheet: String,
        table_name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ref_range: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        start_cell: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        headers: Option<Vec<String>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rows: Option<Vec<Vec<Value>>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        style_name: Option<String>,
        #[serde(default)]
        overwrite_table: bool,
    },
    SetNamedRange {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sheet: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ref_range: Option<String>,
        #[serde(default)]
        local_only: bool,
        #[serde(default)]
        remove: bool,
    },
    ApplySheetFormatAndPrintSetup {
        sheet: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        column_widths: Option<BTreeMap<String, f64>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        freeze_panes: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        print_area: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        orientation: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fit_to_width: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fit_to_height: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cell_formats: Option<Vec<ExcelCellFormatSpec>>,
    },
    CreateOrUpdateChart {
        sheet: String,
        chart_type: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        data_ref: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        categories_ref: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        anchor_cell: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chart_index: Option<usize>,
        #[serde(default)]
        titles_from_data: bool,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExcelWorkbookPreviewParams {
    /// Optional source/template `.xlsx` path; omit to create a new workbook.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_file: Option<String>,
    /// Target workspace-relative `.xlsx` path.
    pub output_file: String,
    #[serde(default)]
    pub overwrite_authorized: bool,
    #[serde(default)]
    pub allow_formula_writes: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_project_revision: Option<u64>,
    pub operations: Vec<ExcelWorkbookAuthorOp>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExcelWorkbookApplyParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_file: Option<String>,
    pub output_file: String,
    #[serde(default)]
    pub overwrite_authorized: bool,
    #[serde(default)]
    pub allow_formula_writes: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_project_revision: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_input_sha256: Option<String>,
    pub preview_token: String,
    pub approved: bool,
    pub approval_reference: String,
    pub operations: Vec<ExcelWorkbookAuthorOp>,
}

fn validate_author_operations(
    operations: &[ExcelWorkbookAuthorOp],
    allow_formula_writes: bool,
) -> Result<(), String> {
    if operations.is_empty() {
        return Err("workbook authoring requires at least one operation".into());
    }
    if operations.len() > 5000 {
        return Err("workbook authoring operation count exceeds 5000 cap".into());
    }
    for (idx, op) in operations.iter().enumerate() {
        match op {
            ExcelWorkbookAuthorOp::CreateSheet {
                sheet_name, rows, ..
            } => {
                if sheet_name.trim().is_empty() {
                    return Err(format!(
                        "operations[{idx}] create_sheet requires sheet_name"
                    ));
                }
                if !allow_formula_writes
                    && rows
                        .iter()
                        .flatten()
                        .any(|v| v.as_str().is_some_and(|s| s.trim_start().starts_with('=')))
                {
                    return Err(
                        "ERR_EXCEL_FORMULA_WRITE_FORBIDDEN: writing formula strings requires allow_formula_writes=true"
                            .into(),
                    );
                }
            }
            ExcelWorkbookAuthorOp::CopySheet {
                source_sheet,
                target_sheet,
            } => {
                if source_sheet.trim().is_empty() || target_sheet.trim().is_empty() {
                    return Err(format!(
                        "operations[{idx}] copy_sheet requires source_sheet and target_sheet"
                    ));
                }
            }
            ExcelWorkbookAuthorOp::CreateOrResizeTable {
                sheet,
                table_name,
                ref_range,
                rows,
                ..
            } => {
                if sheet.trim().is_empty() || table_name.trim().is_empty() {
                    return Err(format!(
                        "operations[{idx}] create_or_resize_table requires sheet and table_name"
                    ));
                }
                if rows.is_none() && ref_range.as_deref().is_none_or(|s| s.trim().is_empty()) {
                    return Err(format!(
                        "operations[{idx}] create_or_resize_table requires rows or ref_range"
                    ));
                }
            }
            ExcelWorkbookAuthorOp::SetNamedRange {
                name,
                sheet,
                ref_range,
                remove,
                ..
            } => {
                if name.trim().is_empty() {
                    return Err(format!("operations[{idx}] set_named_range requires name"));
                }
                if !remove
                    && (sheet.as_deref().is_none_or(|s| s.trim().is_empty())
                        || ref_range.as_deref().is_none_or(|s| s.trim().is_empty()))
                {
                    return Err(format!(
                        "operations[{idx}] set_named_range requires sheet and ref_range when remove=false"
                    ));
                }
            }
            ExcelWorkbookAuthorOp::ApplySheetFormatAndPrintSetup {
                sheet,
                column_widths,
                orientation,
                ..
            } => {
                if sheet.trim().is_empty() {
                    return Err(format!(
                        "operations[{idx}] apply_sheet_format_and_print_setup requires sheet"
                    ));
                }
                if let Some(cw) = column_widths {
                    if cw
                        .values()
                        .any(|w| !w.is_finite() || *w <= 0.0 || *w > 255.0)
                    {
                        return Err(format!(
                            "operations[{idx}] column_widths values must be finite in (0, 255]"
                        ));
                    }
                }
                if let Some(o) = orientation {
                    let ol = o.trim().to_ascii_lowercase();
                    if ol != "portrait" && ol != "landscape" {
                        return Err(format!(
                            "operations[{idx}] orientation must be 'portrait' or 'landscape'"
                        ));
                    }
                }
            }
            ExcelWorkbookAuthorOp::CreateOrUpdateChart {
                sheet,
                chart_type,
                data_ref,
                categories_ref,
                ..
            } => {
                if sheet.trim().is_empty() || data_ref.trim().is_empty() {
                    return Err(format!(
                        "operations[{idx}] create_or_update_chart requires sheet and data_ref"
                    ));
                }
                let ct = chart_type.trim().to_ascii_lowercase();
                if ct != "bar" && ct != "line" && ct != "scatter" {
                    return Err(format!(
                        "operations[{idx}] chart_type must be 'bar', 'line', or 'scatter'"
                    ));
                }
                if data_ref.contains('[')
                    || categories_ref.as_deref().is_some_and(|c| c.contains('['))
                {
                    return Err(
                        "ERR_EXCEL_EXTERNAL_REF_FORBIDDEN: chart references must point to local workbook ranges only"
                            .into(),
                    );
                }
            }
        }
    }
    Ok(())
}

fn check_workbook_author_safety(input_path: &Path) -> Result<WorkbookFeatureInventory, String> {
    let features = inspect_workbook_features(input_path);
    if features.is_xlsb {
        return Err("ERR_EXCEL_XLSB_UNSUPPORTED: Binary .xlsb workbooks are unsupported.".into());
    }
    if features.is_encrypted_or_ole {
        return Err(
            "ERR_EXCEL_ENCRYPTED_WORKBOOK: Encrypted or legacy binary OLE2 workbooks cannot be authored."
                .into(),
        );
    }
    if features.has_vba_macros {
        return Err(
            "ERR_EXCEL_MACRO_WORKBOOK_FORBIDDEN: Workbook contains VBA macros; authoring refuses macro workbooks."
                .into(),
        );
    }
    if features.external_link_parts > 0 {
        return Err(
            "ERR_EXCEL_EXTERNAL_LINKS_UNSUPPORTED: Workbook contains external workbook links."
                .into(),
        );
    }
    if features.workbook_protected || !features.protected_sheets.is_empty() {
        return Err(format!(
            "ERR_EXCEL_PROTECTED_WORKBOOK: Workbook or sheet protection active (workbook_protected={}, protected_sheets={:?}).",
            features.workbook_protected, features.protected_sheets
        ));
    }
    let preservation =
        assess_workbook_preservation_with_mode(input_path, PreservationMode::NonDestructivePatch)
            .map_err(|e| e.to_string())?;
    if !preservation.is_preservation_safe {
        return Err(format!(
            "Workbook failed NonDestructivePatch check: {}",
            preservation.blocking_reasons.join("; ")
        ));
    }
    Ok(features)
}

fn workbook_author_plan_sha256(
    input_file: Option<&str>,
    output_file: &str,
    input_sha256: Option<&str>,
    operations: &[ExcelWorkbookAuthorOp],
    allow_formula_writes: bool,
    project_id: Option<&str>,
    project_revision: Option<u64>,
) -> Result<String, String> {
    let payload = json!({
        "kind": "cemp_excel_workbook_author_v1",
        "input_file": input_file,
        "output_file": output_file,
        "input_sha256": input_sha256,
        "operations": operations,
        "allow_formula_writes": allow_formula_writes,
        "project_id": project_id,
        "project_revision": project_revision,
    });
    let bytes = serde_json::to_vec(&payload).map_err(|e| e.to_string())?;
    Ok(hex::encode(Sha256::digest(&bytes)))
}

pub async fn handle_excel_workbook_preview(
    workspace: &Path,
    _python_runtime: &PythonWorkerManager,
    params: &ExcelWorkbookPreviewParams,
) -> Result<CallToolResult, McpError> {
    let res = workbook_preview_impl(workspace, params);
    to_mcp_result(res, "Excel workbook preview failed")
}

fn workbook_preview_impl(
    workspace: &Path,
    params: &ExcelWorkbookPreviewParams,
) -> Result<Value, String> {
    validate_author_operations(&params.operations, params.allow_formula_writes)?;
    let output_path = validate_xlsx_relative_path(workspace, &params.output_file)?;
    if output_path.exists() && !params.overwrite_authorized {
        return Err(format!(
            "output workbook '{}' already exists; set overwrite_authorized=true to replace",
            params.output_file
        ));
    }

    let (input_sha256, feature_inv) = if let Some(ref raw_in) = params.input_file {
        let in_path = resolve_safe_workspace_path(workspace, raw_in).map_err(|e| e.to_string())?;
        if !in_path.is_file() {
            return Err(format!("input workbook '{raw_in}' does not exist"));
        }
        let features = check_workbook_author_safety(&in_path)?;
        let (sha, _) = file_digest(&in_path)?;
        (Some(sha), Some(features))
    } else {
        (None, None)
    };

    let (project, manifest) = load_project_and_manifest(workspace)?;
    let project_id = project
        .as_ref()
        .map(|p| p.id.as_str())
        .or_else(|| manifest.as_ref().map(|m| m.project_id.as_str()));
    let project_revision = project
        .as_ref()
        .map(|p| p.revision)
        .or_else(|| manifest.as_ref().map(|m| m.project_revision));
    if let Some(expected) = params.expected_project_revision {
        if project_revision != Some(expected) {
            return Err(format!(
                "project revision precondition failed: expected {expected}, current {project_revision:?}"
            ));
        }
    }

    let plan_sha = workbook_author_plan_sha256(
        params.input_file.as_deref(),
        &params.output_file,
        input_sha256.as_deref(),
        &params.operations,
        params.allow_formula_writes,
        project_id,
        project_revision,
    )?;
    let preview_token = SignedApprovalToken::issue(
        EXCEL_WORKBOOK_AUTHOR_TOKEN_DOMAIN,
        &plan_sha,
        project_id,
        project_revision,
        DEFAULT_APPROVAL_TTL_SECONDS,
    )
    .map_err(|e| e.to_string())?;

    Ok(json!({
        "status": "PreviewReady",
        "input_file": params.input_file,
        "output_file": params.output_file,
        "input_sha256": input_sha256,
        "operation_count": params.operations.len(),
        "plan_sha256": plan_sha,
        "preview_token": preview_token,
        "source_feature_inventory": feature_inv,
    }))
}

pub async fn handle_excel_workbook_apply(
    workspace: &Path,
    python_runtime: &PythonWorkerManager,
    params: &ExcelWorkbookApplyParams,
) -> Result<CallToolResult, McpError> {
    let res = workbook_apply_impl(workspace, python_runtime, params).await;
    to_mcp_result(res, "Excel workbook apply failed")
}

async fn workbook_apply_impl(
    workspace: &Path,
    python_runtime: &PythonWorkerManager,
    params: &ExcelWorkbookApplyParams,
) -> Result<Value, String> {
    if !params.approved {
        return Err("Refusing Excel workbook apply: approved=true is required.".into());
    }
    if params.approval_reference.trim().is_empty() {
        return Err("approval_reference cannot be empty".into());
    }
    validate_author_operations(&params.operations, params.allow_formula_writes)?;
    let output_path = validate_xlsx_relative_path(workspace, &params.output_file)?;
    if output_path.exists() && !params.overwrite_authorized {
        return Err(format!(
            "output workbook '{}' already exists; set overwrite_authorized=true to replace",
            params.output_file
        ));
    }

    let actual_input_sha = if let Some(ref raw_in) = params.input_file {
        let in_path = resolve_safe_workspace_path(workspace, raw_in).map_err(|e| e.to_string())?;
        if !in_path.is_file() {
            return Err(format!("input workbook '{raw_in}' does not exist"));
        }
        let _ = check_workbook_author_safety(&in_path)?;
        let (sha, _) = file_digest(&in_path)?;
        if let Some(ref exp_sha) = params.expected_input_sha256 {
            if !sha.eq_ignore_ascii_case(exp_sha) {
                return Err(format!(
                    "STALE_INPUT_WORKBOOK: expected SHA-256 '{exp_sha}', actual '{sha}'"
                ));
            }
        }
        Some(sha)
    } else {
        None
    };

    let (project, manifest) = load_project_and_manifest(workspace)?;
    let project_id = project
        .as_ref()
        .map(|p| p.id.as_str())
        .or_else(|| manifest.as_ref().map(|m| m.project_id.as_str()));
    let project_revision = project
        .as_ref()
        .map(|p| p.revision)
        .or_else(|| manifest.as_ref().map(|m| m.project_revision));
    if let Some(expected) = params.expected_project_revision {
        if project_revision != Some(expected) {
            return Err(format!(
                "project revision precondition failed: expected {expected}, current {project_revision:?}"
            ));
        }
    }

    let plan_sha = workbook_author_plan_sha256(
        params.input_file.as_deref(),
        &params.output_file,
        actual_input_sha.as_deref(),
        &params.operations,
        params.allow_formula_writes,
        project_id,
        project_revision,
    )?;
    SignedApprovalToken::verify_and_consume(
        Some(workspace),
        &params.preview_token,
        EXCEL_WORKBOOK_AUTHOR_TOKEN_DOMAIN,
        &plan_sha,
        project_id,
        project_revision,
    )
    .map_err(|e| e.to_string())?;

    let _lock = acquire_workbook_lock(&output_path)?;
    let payload = json!({
        "workspace_root": workspace.display().to_string(),
        "input_file": params.input_file,
        "output_file": params.output_file,
        "overwrite_authorized": params.overwrite_authorized,
        "allow_formula_writes": params.allow_formula_writes,
        "operations": params.operations,
    });
    let worker_res = python_runtime
        .execute(OP_EXCEL_WORKBOOK_AUTHOR, payload)
        .await
        .map_err(|e| format!("{}: {}", e.code, e.message))?;

    // Independent Rust readback & feature inventory verification on committed output
    let rb = inspect_workbook(&output_path).map_err(|e| format!("Readback failed: {e}"))?;
    let (registered, manifest_warnings) = register_excel_artifact_in_manifest(
        workspace,
        &params.output_file,
        ArtifactType::ScheduleXlsx,
    )?;

    Ok(json!({
        "status": "Committed",
        "approval_reference": params.approval_reference,
        "output_file": params.output_file,
        "manifest_registered": registered,
        "manifest_warnings": manifest_warnings,
        "worker_result": worker_res.result,
        "readback_worksheet_count": rb.worksheets.len(),
        "readback_feature_inventory": rb.feature_inventory,
    }))
}
