//! H4 Excel preservation inspection, `openpyxl` patching, and Windows COM recalculation workflows.

use crate::tools::{
    acquire_workbook_lock, file_digest, load_project_and_manifest,
    register_excel_artifact_in_manifest,
};
use cemp_excel::{
    assess_workbook_preservation_with_mode, PreservationMode, WorkbookPreservationAssessment,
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
const OP_EXCEL_COM_RECALC_EXPORT: &str = "cemp.excel.com_recalculate_export.v1";
const EXCEL_H4_PATCH_TOKEN_DOMAIN: &str = "cemp.excel.h4_patch.v1";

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
