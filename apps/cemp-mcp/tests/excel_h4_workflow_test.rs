use cemp_excel::{
    assess_workbook_preservation, assess_workbook_preservation_with_mode, create_workbook,
    CellValue, PreservationMode, WorkbookSpec, WorksheetSpec,
};
use cemp_mcp::tools::{self, ExcelReadTableParams};
use cemp_mcp::workflows::{
    self, handle_excel_com_recalculate_export, handle_excel_inspect_formulas,
    handle_excel_patch_apply, handle_excel_patch_preview, resolve_default_python_config,
    ExcelCellPatch, ExcelComRecalculateParams, ExcelInspectFormulasParams, ExcelPatchApplyParams,
    ExcelPatchPreviewParams, ExcelTablePatch, PythonWorkerExecuteParams,
};
use cemp_project::manifest::ArtifactManifest;
use cemp_python_runtime::{PythonWorkerManager, PythonWorkerRegistry};
use rmcp::model::RawContent;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use tempfile::tempdir;

fn configured_python_manager(workspace: &Path) -> PythonWorkerManager {
    let mut cfg = resolve_default_python_config(workspace);
    let repo_venv = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("workers")
        .join("python-runtime")
        .join(".venv");
    if repo_venv.is_dir() && !cfg.managed_venv_dirs.contains(&repo_venv) {
        cfg.managed_venv_dirs.push(repo_venv);
    }
    let reg = PythonWorkerRegistry::with_builtin_workers().expect("builtin python registry");
    PythonWorkerManager::new(cfg, reg).expect("python worker manager builds")
}

fn extract_text(res: &rmcp::model::CallToolResult) -> String {
    match &res.content[0].raw {
        RawContent::Text(t) => t.text.clone(),
        other => panic!("unexpected content: {other:?}"),
    }
}

#[tokio::test]
async fn h4_excel_preservation_inspect_patch_manifest_and_security_flow() {
    let dir = tempdir().unwrap();
    let ws = dir.path();

    // Initialize CEMP project & manifest via standard MCP handler
    tools::handle_project_init(ws, "H4 Excel Test", None).unwrap();

    // 1. Flexible external table read on an unmanaged worksheet without __cemp_metadata
    let ext_path = ws.join("external_schedule.xlsx");
    create_workbook(
        &ext_path,
        &WorkbookSpec {
            worksheets: vec![WorksheetSpec {
                name: "Ozet".into(),
                rows: vec![
                    vec![
                        CellValue::Text("Part Code".into()),
                        CellValue::Text("Mass (g)".into()),
                    ],
                    vec![CellValue::Text("B-01".into()), CellValue::Number(12.5)],
                    vec![CellValue::Text("B-02".into()), CellValue::Number(7.5)],
                ],
            }],
        },
    )
    .unwrap();

    let ext_tbl = tools::handle_excel_read_table(
        ws,
        &ExcelReadTableParams {
            input_file: "external_schedule.xlsx".into(),
            worksheet: Some("Ozet".into()),
            header_row_index: Some(0),
            id_column: Some("Part Code".into()),
            allow_external: Some(true),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(ext_tbl.rows.len(), 2);
    assert_eq!(ext_tbl.rows[0].id, "B-01");

    let mgr = configured_python_manager(ws);
    let runtime_info = mgr.inspect_runtime(true).await;
    let pkgs = runtime_info
        .selected_interpreter
        .as_ref()
        .map(|i| &i.packages);
    let has_openpyxl = mgr
        .registry()
        .list_capabilities(pkgs, runtime_info.available)
        .into_iter()
        .find(|c| c.operation_id == "cemp.excel.inspect_and_patch.v1")
        .is_some_and(|c| c.available);
    if !has_openpyxl {
        return;
    }

    // Build styled multi-sheet workbook with PNG drawing, custom numFmt, merged range, and formula
    let py_exe = runtime_info.selected_interpreter.unwrap().executable;
    let src_path = ws.join("styled_drawings.xlsx");
    let py_script = r#"
import io, sys, openpyxl
from openpyxl.drawing.image import Image
from openpyxl.styles import Font
from PIL import Image as PILImage

wb = openpyxl.Workbook()
ws = wb.active
ws.title = "Ozet"
ws["A1"] = "Part Code"
ws["B1"] = "Mass (g)"
ws["A2"] = "B-01"
ws["B2"] = 12.5
ws["B2"].number_format = '#,##0.00'
ws["B2"].font = Font(bold=True)
ws["A3"] = "Total"
ws["B3"] = "=SUM(B2:B2)"
ws["B3"].number_format = '#,##0.00'
ws.merge_cells("C1:D1")
ws["C1"] = "Summary"

ws2 = wb.create_sheet("Kat_01")
ws2["A1"] = "Kat 01 Drawing Sheet"
buf = io.BytesIO()
PILImage.new("RGB", (24, 24), "red").save(buf, format="PNG")
ws2.add_image(Image(io.BytesIO(buf.getvalue())), "B2")
wb.save(sys.argv[1])
"#;
    let status = std::process::Command::new(&py_exe)
        .arg("-c")
        .arg(py_script)
        .arg(&src_path)
        .status()
        .unwrap();
    assert!(status.success());

    // StrictCanonical fails closed while NonDestructivePatch passes
    let strict_rep = assess_workbook_preservation(&src_path).unwrap();
    assert!(!strict_rep.is_preservation_safe);
    let h4_rep =
        assess_workbook_preservation_with_mode(&src_path, PreservationMode::NonDestructivePatch)
            .unwrap();
    assert!(h4_rep.is_preservation_safe);
    assert!(h4_rep.requires_python_openpyxl_worker);
    assert_eq!(h4_rep.inventory.media_parts, 1);
    assert_eq!(h4_rep.inventory.formula_cell_count, 1);

    // Direct cemp_python_worker_execute cannot bypass preview/approval for MutationApply ops
    let bypass = workflows::handle_python_worker_execute(
        &mgr,
        &PythonWorkerExecuteParams {
            operation_id: "cemp.excel.inspect_and_patch.v1".into(),
            payload: Some(json!({"action": "patch"})),
            worker_id: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(bypass.is_error, Some(true));
    assert!(extract_text(&bypass).contains("MutationApply"));

    // Inspect formulas & OOXML inventory
    let insp = handle_excel_inspect_formulas(
        ws,
        &mgr,
        &ExcelInspectFormulasParams {
            input_file: "styled_drawings.xlsx".into(),
            sheets: None,
            max_rows: None,
            max_cols: None,
            include_cells: true,
        },
    )
    .await
    .unwrap();
    assert_ne!(
        insp.is_error,
        Some(true),
        "inspect err: {}",
        extract_text(&insp)
    );
    let insp_json: Value = serde_json::from_str(&extract_text(&insp)).unwrap();
    assert_eq!(insp_json["openpyxl_inspection"]["total_formula_cells"], 1);
    assert_eq!(
        insp_json["openpyxl_inspection"]["sheets"][0]["formulas"][0]["formula"],
        "=SUM(B2:B2)"
    );

    // Preview rejects overwriting formula cell B3 without allow_overwrite_formula
    let bad_prev = handle_excel_patch_preview(
        ws,
        &mgr,
        &ExcelPatchPreviewParams {
            input_file: "styled_drawings.xlsx".into(),
            output_file: "out_bad.xlsx".into(),
            overwrite_authorized: false,
            cell_patches: vec![ExcelCellPatch {
                sheet: "Ozet".into(),
                cell: "B3".into(),
                value: json!(99.0),
                number_format: None,
                allow_overwrite_formula: false,
            }],
            table_patches: Vec::new(),
            allow_overwrite_formula: false,
            allow_formula_writes: false,
            expected_project_revision: Some(1),
        },
    )
    .await
    .unwrap();
    assert_eq!(bad_prev.is_error, Some(true));
    assert!(extract_text(&bad_prev).contains("ERR_EXCEL_FORMULA_OVERWRITE_FORBIDDEN"));

    // Valid preview + apply registers manifest artifact and preserves drawings/formulas
    let cell_patches = vec![ExcelCellPatch {
        sheet: "Ozet".into(),
        cell: "B2".into(),
        value: json!(42.25),
        number_format: None,
        allow_overwrite_formula: false,
    }];
    let table_patches = vec![ExcelTablePatch {
        sheet: "Kat_01".into(),
        start_cell: "A3".into(),
        headers: Some(vec![json!("Note"), json!("Status")]),
        rows: vec![vec![json!("Checked"), json!(true)]],
        number_formats: None,
        allow_overwrite_formula: false,
    }];
    let prev = handle_excel_patch_preview(
        ws,
        &mgr,
        &ExcelPatchPreviewParams {
            input_file: "styled_drawings.xlsx".into(),
            output_file: "patched.xlsx".into(),
            overwrite_authorized: false,
            cell_patches: cell_patches.clone(),
            table_patches: table_patches.clone(),
            allow_overwrite_formula: false,
            allow_formula_writes: false,
            expected_project_revision: Some(1),
        },
    )
    .await
    .unwrap();
    assert_ne!(
        prev.is_error,
        Some(true),
        "preview err: {}",
        extract_text(&prev)
    );
    let prev_json: Value = serde_json::from_str(&extract_text(&prev)).unwrap();
    let token = prev_json["preview_token"].as_str().unwrap().to_string();

    // Unapproved apply must fail closed
    let unapproved = handle_excel_patch_apply(
        ws,
        &mgr,
        &ExcelPatchApplyParams {
            input_file: "styled_drawings.xlsx".into(),
            output_file: "patched.xlsx".into(),
            overwrite_authorized: false,
            cell_patches: cell_patches.clone(),
            table_patches: table_patches.clone(),
            allow_overwrite_formula: false,
            allow_formula_writes: false,
            preview_token: token.clone(),
            approved: false,
            expected_project_revision: Some(1),
        },
    )
    .await
    .unwrap();
    assert_eq!(unapproved.is_error, Some(true));

    let applied = handle_excel_patch_apply(
        ws,
        &mgr,
        &ExcelPatchApplyParams {
            input_file: "styled_drawings.xlsx".into(),
            output_file: "patched.xlsx".into(),
            overwrite_authorized: false,
            cell_patches,
            table_patches,
            allow_overwrite_formula: false,
            allow_formula_writes: false,
            preview_token: token,
            approved: true,
            expected_project_revision: Some(1),
        },
    )
    .await
    .unwrap();
    assert_ne!(
        applied.is_error,
        Some(true),
        "apply err: {}",
        extract_text(&applied)
    );
    let applied_json: Value = serde_json::from_str(&extract_text(&applied)).unwrap();
    assert_eq!(applied_json["manifest_registered"], true);
    assert_eq!(
        applied_json["post_patch_preservation"]["inventory"]["media_parts"],
        1
    );
    assert_eq!(
        applied_json["post_patch_preservation"]["inventory"]["formula_cell_count"],
        1
    );

    let updated_manifest = ArtifactManifest::load_from_file(&ws.join("manifest.json")).unwrap();
    assert!(updated_manifest
        .artifacts
        .iter()
        .any(|a| a.path == "patched.xlsx"));

    // Unapproved COM call must fail closed
    let com_unapproved = handle_excel_com_recalculate_export(
        ws,
        &mgr,
        &ExcelComRecalculateParams {
            input_file: "patched.xlsx".into(),
            output_xlsx_file: Some("recalc.xlsx".into()),
            output_pdf_file: None,
            overwrite_authorized: false,
            timeout_seconds: None,
            approved: false,
            expected_project_revision: Some(1),
        },
    )
    .await
    .unwrap();
    assert_eq!(com_unapproved.is_error, Some(true));
}
