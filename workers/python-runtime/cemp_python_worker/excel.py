"""Non-destructive Excel OOXML inspection, formula audit, openpyxl patching, and Windows Excel COM bridge (H4).

Provides two registered CEMP Python worker capabilities:

1. ``cemp.excel.inspect_and_patch.v1`` (``openpyxl``):
   - ``inspect``: reads formulas (``data_only=False``), cached formula values (``data_only=True``),
     merged cell ranges, custom ``number_format`` entries, and OOXML package media/drawing/chart
     inventory without mutating the workbook.
   - ``patch``: applies bounded ``cell_patches`` and ``table_patches`` to styled multi-sheet
     ``.xlsx`` workbooks while preserving styles, formulas, merged cells, charts, embedded PNG
     drawings, and untouched sheets, followed by atomic replacement and readback verification.

2. ``cemp.excel.com_recalculate_export.v1`` (Windows Office 16 Excel COM):
   - Headless, isolated automation with ``AutomationSecurity = 3`` (macros force-disabled) to
     execute ``CalculateFullRebuild()``, save recalculated ``.xlsx`` atomically, and/or export PDF.
   - Fails closed with ``ERR_EXCEL_COM_UNAVAILABLE`` on non-Windows hosts or hosts without Excel.
"""

from __future__ import annotations

import hashlib
import importlib.metadata
import math
import os
import re
import shutil
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path
from typing import Any, Dict, List, Optional, Tuple

from .protocol import (
    PYTHON_WORKER_PROTOCOL_VERSION,
    is_env_var_blocked_test_override,
    make_diagnostic,
    resolve_contained_artifact_path,
)

OP_EXCEL_INSPECT_AND_PATCH = "cemp.excel.inspect_and_patch.v1"
OP_EXCEL_WORKBOOK_AUTHOR = "cemp.excel.workbook_author.v1"
OP_EXCEL_COM_RECALC_EXPORT = "cemp.excel.com_recalculate_export.v1"

MAX_XLSX_BYTES = 64 * 1024 * 1024
MAX_PATCH_ITEMS = 5_000
MAX_INSPECT_ROWS_CAP = 2_000
MAX_INSPECT_COLS_CAP = 200
MAX_COM_TIMEOUT_SECONDS = 120

_A1_RE = re.compile(r"^\$?([A-Za-z]{1,3})\$?([1-9][0-9]{0,6})$")

_ALLOWED_INSPECT_PATCH_KEYS = frozenset(
    {
        "action",
        "workspace_root",
        "input_file",
        "output_file",
        "overwrite_authorized",
        "sheets",
        "max_rows",
        "max_cols",
        "include_cells",
        "cell_patches",
        "table_patches",
        "allow_overwrite_formula",
        "allow_formula_writes",
    }
)

_ALLOWED_COM_KEYS = frozenset(
    {
        "workspace_root",
        "input_file",
        "output_xlsx_file",
        "output_pdf_file",
        "overwrite_authorized",
        "timeout_seconds",
    }
)


def _file_sha256(path: str) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        while True:
            chunk = f.read(65536)
            if not chunk:
                break
            h.update(chunk)
    return h.hexdigest()


def probe_excel_backend() -> Dict[str, Any]:
    """Probes ``openpyxl`` availability cleanly without crashing."""
    if is_env_var_blocked_test_override("openpyxl"):
        return {
            "openpyxl_available": False,
            "openpyxl_version": None,
            "missing_required": ["openpyxl"],
        }
    try:
        # Metadata can survive an incomplete installation or a missing dependency.
        version = importlib.metadata.version("openpyxl")
        from openpyxl import load_workbook
        if not callable(load_workbook):
            raise ImportError("openpyxl loader unavailable")
        return {
            "openpyxl_available": True,
            "openpyxl_version": version,
            "missing_required": [],
        }
    except (importlib.metadata.PackageNotFoundError, ImportError, OSError):
        return {
            "openpyxl_available": False,
            "openpyxl_version": None,
            "missing_required": ["openpyxl"],
        }


def _find_excel_executable() -> Optional[str]:
    if sys.platform != "win32":
        return None
    candidates = [
        os.path.join(
            os.environ.get("ProgramFiles", r"C:\Program Files"),
            "Microsoft Office",
            "root",
            "Office16",
            "EXCEL.EXE",
        ),
        os.path.join(
            os.environ.get("ProgramFiles(x86)", r"C:\Program Files (x86)"),
            "Microsoft Office",
            "root",
            "Office16",
            "EXCEL.EXE",
        ),
    ]
    for path in candidates:
        if os.path.isfile(path):
            return path
    which_excel = shutil.which("excel.exe") or shutil.which("EXCEL.EXE")
    if which_excel and os.path.isfile(which_excel):
        return which_excel
    try:
        import winreg

        with winreg.OpenKey(winreg.HKEY_CLASSES_ROOT, r"Excel.Application\CLSID"):
            pass
        for hive in (winreg.HKEY_LOCAL_MACHINE, winreg.HKEY_CURRENT_USER):
            try:
                with winreg.OpenKey(
                    hive,
                    r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\excel.exe",
                ) as key:
                    val, _ = winreg.QueryValueEx(key, "")
                    if isinstance(val, str) and os.path.isfile(val):
                        return val
            except OSError:
                continue
        return "COM:Excel.Application"
    except OSError:
        return None


def probe_excel_com_backend() -> Dict[str, Any]:
    """Probes Windows Office Excel COM readiness without launching EXCEL.EXE."""
    if is_env_var_blocked_test_override("excel_com"):
        return {
            "excel_com_available": False,
            "excel_executable": None,
            "powershell_available": False,
            "reason": "Blocked by CEMP_PYTHON_BLOCKED_PACKAGES test override.",
        }
    if sys.platform != "win32":
        return {
            "excel_com_available": False,
            "excel_executable": None,
            "powershell_available": False,
            "reason": "Excel COM recalculation is supported only on Windows hosts.",
        }
    ps = shutil.which("powershell.exe") or shutil.which("pwsh.exe")
    excel_exe = _find_excel_executable()
    available = bool(ps and excel_exe)
    reason = None
    if not available:
        reason = (
            "Microsoft Excel COM automation ('EXCEL.EXE' / PowerShell) is not available on this host."
        )
    return {
        "excel_com_available": available,
        "excel_executable": excel_exe,
        "powershell_available": bool(ps),
        "reason": reason,
    }


def _scan_ooxml_zip_inventory(path: str) -> Dict[str, Any]:
    if not zipfile.is_zipfile(path):
        raise ValueError("Input file is not a valid XLSX/ZIP OOXML archive (ERR_CORRUPTED_XLSX).")
    drawing_parts = 0
    media_parts = 0
    chart_parts = 0
    external_link_parts = 0
    table_parts = 0
    has_vba_macros = False
    part_count = 0
    try:
        with zipfile.ZipFile(path, "r") as zf:
            names = zf.namelist()
            part_count = len(names)
            if part_count > 10_000:
                raise ValueError("XLSX archive exceeds maximum 10,000 package entries.")
            total_size = 0
            for info in zf.infolist():
                total_size += info.file_size
                if total_size > 128 * 1024 * 1024:
                    raise ValueError("XLSX archive uncompressed size exceeds 128 MiB limit.")
                low = info.filename.lower()
                if low.startswith("xl/drawings/") and low.endswith(".xml"):
                    drawing_parts += 1
                elif low.startswith("xl/media/"):
                    media_parts += 1
                elif low.startswith("xl/charts/") and low.endswith(".xml"):
                    chart_parts += 1
                elif low.startswith("xl/externallinks/"):
                    external_link_parts += 1
                elif low.startswith("xl/tables/") and low.endswith(".xml"):
                    table_parts += 1
                elif (
                    low == "xl/vbaproject.bin"
                    or low.endswith("/vbaproject.bin")
                    or low == "xl/vbadata.xml"
                ):
                    has_vba_macros = True
    except zipfile.BadZipFile as exc:
        raise ValueError(f"Corrupt XLSX ZIP archive: {exc}") from exc

    return {
        "part_count": part_count,
        "drawing_parts": drawing_parts,
        "media_parts": media_parts,
        "chart_parts": chart_parts,
        "external_link_parts": external_link_parts,
        "table_parts": table_parts,
        "has_vba_macros": has_vba_macros,
    }


def _sanitize_scalar(value: Any, *, allow_formula_writes: bool = False) -> Any:
    if value is None or isinstance(value, (bool, int)):
        return value
    if isinstance(value, float):
        if math.isnan(value) or math.isinf(value):
            raise ValueError("NaN and infinity values are forbidden in Excel cells.")
        return value
    if isinstance(value, str):
        if any(ord(ch) < 32 and ch not in ("\t", "\n", "\r") for ch in value):
            raise ValueError("Cell string contains forbidden control characters.")
        if value.lstrip().startswith("=") and not allow_formula_writes:
            raise ValueError(
                "Writing formula strings ('=...') requires explicit allow_formula_writes=True "
                "(ERR_EXCEL_FORMULA_WRITE_FORBIDDEN)."
            )
        return value
    raise ValueError(f"Unsupported Excel cell scalar value type: {type(value).__name__}")


def _serialize_cell_value(value: Any) -> Tuple[Any, str]:
    if value is None:
        return None, "empty"
    if isinstance(value, bool):
        return value, "boolean"
    if isinstance(value, (int, float)):
        return value, "number"
    if isinstance(value, str):
        return value, "formula" if value.startswith("=") else "text"
    return str(value), "text"


def _parse_a1_coord(cell_ref: str) -> Tuple[int, int]:
    from openpyxl.utils import column_index_from_string

    if not isinstance(cell_ref, str) or not _A1_RE.match(cell_ref.strip()):
        raise ValueError(f"Invalid Excel A1 cell coordinate '{cell_ref}'.")
    m = _A1_RE.match(cell_ref.strip())
    assert m is not None
    col = column_index_from_string(m.group(1).upper())
    row = int(m.group(2))
    return row, col


def _inspect_workbook_openpyxl(
    input_path: str,
    inv: Dict[str, Any],
    sheets_filter: Optional[List[str]],
    max_rows: int,
    max_cols: int,
    include_cells: bool,
) -> Dict[str, Any]:
    import openpyxl

    wb_formulas = openpyxl.load_workbook(
        input_path, read_only=False, data_only=False, keep_links=False
    )
    wb_cached = openpyxl.load_workbook(
        input_path, read_only=True, data_only=True, keep_links=False
    )
    try:
        all_sheet_names = list(wb_formulas.sheetnames)
        if sheets_filter is not None:
            missing = [s for s in sheets_filter if s not in all_sheet_names]
            if missing:
                raise ValueError(f"Requested sheet(s) not found in workbook: {missing}")
            target_names = list(sheets_filter)
        else:
            target_names = all_sheet_names

        cemp_metadata_present = False
        total_formula_cells = 0
        total_stale_formulas = 0
        sheet_summaries: List[Dict[str, Any]] = []

        for sname in target_names:
            ws_f = wb_formulas[sname]
            ws_c = wb_cached[sname]
            row_cap = min(ws_f.max_row or 0, max_rows)
            col_cap = min(ws_f.max_column or 0, max_cols)

            formulas: List[Dict[str, Any]] = []
            cells_out: List[Dict[str, Any]] = []
            custom_formats = set()

            cached_grid: Dict[Tuple[int, int], Any] = {}
            for r_idx, row_vals in enumerate(
                ws_c.iter_rows(min_row=1, max_row=row_cap, max_col=col_cap, values_only=True),
                start=1,
            ):
                for c_idx, val in enumerate(row_vals, start=1):
                    if val is not None:
                        cached_grid[(r_idx, c_idx)] = val

            for r in range(1, row_cap + 1):
                for c in range(1, col_cap + 1):
                    cell = ws_f.cell(row=r, column=c)
                    val_f = cell.value
                    if r == 1 and c == 1 and val_f == "__cemp_metadata":
                        cemp_metadata_present = True
                    fmt = cell.number_format
                    if fmt and fmt != "General":
                        custom_formats.add(fmt)

                    is_formula = isinstance(val_f, str) and val_f.startswith("=")
                    if is_formula:
                        total_formula_cells += 1
                        cached_val = cached_grid.get((r, c))
                        cached_ser, cached_kind = _serialize_cell_value(cached_val)
                        stale = cached_val is None
                        if stale:
                            total_stale_formulas += 1
                        formulas.append(
                            {
                                "cell": cell.coordinate,
                                "row": r,
                                "column": c,
                                "formula": val_f,
                                "cached_value": cached_ser,
                                "cached_value_type": cached_kind,
                                "cached_missing_or_stale": stale,
                                "number_format": fmt,
                            }
                        )

                    if include_cells and (val_f is not None):
                        ser_f, kind_f = _serialize_cell_value(val_f)
                        cells_out.append(
                            {
                                "cell": cell.coordinate,
                                "row": r,
                                "column": c,
                                "value": ser_f,
                                "value_type": kind_f,
                                "cached_value": (
                                    _serialize_cell_value(cached_grid.get((r, c)))[0]
                                    if is_formula
                                    else ser_f
                                ),
                                "number_format": fmt,
                            }
                        )

            sheet_summaries.append(
                {
                    "name": sname,
                    "sheet_state": ws_f.sheet_state,
                    "max_row": ws_f.max_row or 0,
                    "max_column": ws_f.max_column or 0,
                    "inspected_row_cap": row_cap,
                    "inspected_col_cap": col_cap,
                    "merged_ranges": sorted(str(rng) for rng in ws_f.merged_cells.ranges),
                    "images_count": len(getattr(ws_f, "_images", [])),
                    "charts_count": len(getattr(ws_f, "_charts", [])),
                    "custom_number_formats": sorted(custom_formats),
                    "formula_count": len(formulas),
                    "formulas": formulas,
                    "cells": cells_out,
                }
            )

        return {
            "action": "inspect",
            "sheet_count": len(all_sheet_names),
            "sheet_names": all_sheet_names,
            "cemp_metadata_present": cemp_metadata_present,
            "formula_recalculation_performed": False,
            "formulas_evaluated_by_openpyxl": False,
            "total_formula_cells": total_formula_cells,
            "total_cached_missing_formulas": total_stale_formulas,
            "package_inventory": inv,
            "sheets": sheet_summaries,
        }
    finally:
        wb_formulas.close()
        wb_cached.close()


def _normalize_cell_snapshot_value(v: Any) -> bytes:
    if isinstance(v, bool):
        return b"B:" + (b"1" if v else b"0")
    if isinstance(v, (int, float)):
        fv = float(v)
        if not math.isfinite(fv):
            return b"F:" + repr(fv).encode("utf-8")
        if fv == 0.0:
            fv = 0.0
        # XLSX writers (e.g. openpyxl vs ExcelJS/@oai) serialize IEEE-754 floats at 15 significant digits.
        return b"N:" + format(fv, ".14g").encode("ascii")
    return repr(v).encode("utf-8")


def _snapshot_untouched_sheets(
    wb: Any, touched_sheets: set[str]
) -> Dict[str, Tuple[int, int, str]]:
    snap: Dict[str, Tuple[int, int, str]] = {}
    for sname in wb.sheetnames:
        if sname in touched_sheets:
            continue
        ws = wb[sname]
        h = hashlib.sha256()
        for row in ws.iter_rows(values_only=True):
            for v in row:
                h.update(_normalize_cell_snapshot_value(v))
                h.update(b"\x1f")
            h.update(b"\x1e")
        snap[sname] = (ws.max_row or 0, ws.max_column or 0, h.hexdigest())
    return snap


def _patch_workbook_openpyxl(payload: Dict[str, Any], workspace_root: str, input_path: str) -> Tuple[Dict[str, Any], List[Dict[str, Any]]]:
    import openpyxl
    from openpyxl.utils import get_column_letter

    diagnostics: List[Dict[str, Any]] = []
    inv_before = _scan_ooxml_zip_inventory(input_path)
    if inv_before["has_vba_macros"] or input_path.lower().endswith(".xlsm"):
        raise ValueError(
            "Workbook contains VBA macros ('vbaProject.bin' / '.xlsm'); mutation is forbidden "
            "(ERR_EXCEL_MACRO_WORKBOOK_FORBIDDEN)."
        )

    output_rel = payload.get("output_file")
    if not isinstance(output_rel, str) or not output_rel.strip():
        raise ValueError("'output_file' is required when action='patch'.")
    if output_rel.strip().lower().endswith(".xlsm"):
        raise ValueError(
            "Writing '.xlsm' macro workbooks is forbidden (ERR_EXCEL_MACRO_WORKBOOK_FORBIDDEN)."
        )
    output_path = resolve_contained_artifact_path(workspace_root, output_rel, create_parents=True)
    overwrite_authorized = bool(payload.get("overwrite_authorized", False))
    if os.path.exists(output_path) and not overwrite_authorized:
        raise ValueError(
            f"Target workbook '{output_rel}' already exists and overwrite_authorized is false."
        )

    cell_patches = payload.get("cell_patches") or []
    table_patches = payload.get("table_patches") or []
    if not isinstance(cell_patches, list) or not isinstance(table_patches, list):
        raise ValueError("'cell_patches' and 'table_patches' must be lists.")
    if len(cell_patches) == 0 and len(table_patches) == 0:
        raise ValueError("Patch operation requires at least one cell_patch or table_patch.")
    if len(cell_patches) > MAX_PATCH_ITEMS or len(table_patches) > MAX_PATCH_ITEMS:
        raise ValueError(f"Patch item count exceeds limit of {MAX_PATCH_ITEMS}.")

    allow_overwrite_formula = bool(payload.get("allow_overwrite_formula", False))
    allow_formula_writes = bool(payload.get("allow_formula_writes", False))

    input_sha256 = _file_sha256(input_path)
    wb = openpyxl.load_workbook(input_path, data_only=False, keep_links=False)
    expected_cells: List[Tuple[str, str, Any, Optional[str]]] = []
    diffs: List[Dict[str, Any]] = []
    touched_sheets: set[str] = set()

    try:
        orig_sheet_order = list(wb.sheetnames)

        # Build concrete list of cell mutations first (validate before mutating anything).
        pending_writes: List[Tuple[str, int, int, str, Any, Optional[str], bool]] = []

        for idx, item in enumerate(cell_patches):
            if not isinstance(item, dict):
                raise ValueError(f"cell_patches[{idx}] must be an object.")
            sheet = item.get("sheet")
            cell_ref = item.get("cell")
            if not isinstance(sheet, str) or sheet not in wb.sheetnames:
                raise ValueError(f"Target worksheet '{sheet}' not found in workbook.")
            if "value" not in item:
                raise ValueError(f"cell_patches[{idx}] missing 'value'.")
            row, col = _parse_a1_coord(str(cell_ref))
            coord = f"{get_column_letter(col)}{row}"
            val = _sanitize_scalar(item["value"], allow_formula_writes=allow_formula_writes)
            num_fmt = item.get("number_format")
            if num_fmt is not None and not isinstance(num_fmt, str):
                raise ValueError(f"cell_patches[{idx}].number_format must be a string.")
            item_allow_formula = bool(item.get("allow_overwrite_formula", allow_overwrite_formula))
            pending_writes.append((sheet, row, col, coord, val, num_fmt, item_allow_formula))

        for t_idx, tbl in enumerate(table_patches):
            if not isinstance(tbl, dict):
                raise ValueError(f"table_patches[{t_idx}] must be an object.")
            sheet = tbl.get("sheet")
            start_cell = tbl.get("start_cell", "A1")
            if not isinstance(sheet, str) or sheet not in wb.sheetnames:
                raise ValueError(f"Target worksheet '{sheet}' not found in workbook.")
            start_row, start_col = _parse_a1_coord(str(start_cell))
            headers = tbl.get("headers")
            rows = tbl.get("rows")
            if rows is None or not isinstance(rows, list):
                raise ValueError(f"table_patches[{t_idx}].rows must be a list of lists.")
            num_fmts = tbl.get("number_formats") or []
            if num_fmts and not isinstance(num_fmts, list):
                raise ValueError(f"table_patches[{t_idx}].number_formats must be a list.")
            item_allow_formula = bool(tbl.get("allow_overwrite_formula", allow_overwrite_formula))

            write_row_offset = 0
            if headers is not None:
                if not isinstance(headers, list):
                    raise ValueError(f"table_patches[{t_idx}].headers must be a list.")
                for c_off, h_val in enumerate(headers):
                    r = start_row
                    c = start_col + c_off
                    coord = f"{get_column_letter(c)}{r}"
                    val = _sanitize_scalar(h_val, allow_formula_writes=False)
                    pending_writes.append((sheet, r, c, coord, val, None, item_allow_formula))
                write_row_offset = 1

            for r_off, row_vals in enumerate(rows):
                if not isinstance(row_vals, list):
                    raise ValueError(f"table_patches[{t_idx}].rows[{r_off}] must be a list.")
                for c_off, raw_val in enumerate(row_vals):
                    r = start_row + write_row_offset + r_off
                    c = start_col + c_off
                    coord = f"{get_column_letter(c)}{r}"
                    val = _sanitize_scalar(raw_val, allow_formula_writes=allow_formula_writes)
                    fmt = num_fmts[c_off] if c_off < len(num_fmts) else None
                    pending_writes.append((sheet, r, c, coord, val, fmt, item_allow_formula))

        if len(pending_writes) > MAX_PATCH_ITEMS:
            raise ValueError(
                f"Expanded cell write count ({len(pending_writes)}) exceeds cap ({MAX_PATCH_ITEMS})."
            )

        for sheet, _, _, _, _, _, _ in pending_writes:
            touched_sheets.add(sheet)

        untouched_snap_before = _snapshot_untouched_sheets(wb, touched_sheets)

        for sheet, row, col, coord, val, num_fmt, item_allow_formula in pending_writes:
            ws = wb[sheet]
            cell = ws.cell(row=row, column=col)
            before_val = cell.value
            if (
                isinstance(before_val, str)
                and before_val.startswith("=")
                and not item_allow_formula
            ):
                raise ValueError(
                    f"Refusing to overwrite formula cell {sheet}!{coord} ('{before_val}') "
                    "without allow_overwrite_formula=True (ERR_EXCEL_FORMULA_OVERWRITE_FORBIDDEN)."
                )
            cell.value = val
            if num_fmt is not None:
                cell.number_format = num_fmt
            expected_cells.append((sheet, coord, val, num_fmt))
            diffs.append(
                {
                    "sheet": sheet,
                    "cell": coord,
                    "before": _serialize_cell_value(before_val)[0],
                    "after": _serialize_cell_value(val)[0],
                    "number_format": cell.number_format,
                }
            )

        out_dir = os.path.dirname(output_path) or workspace_root
        os.makedirs(out_dir, exist_ok=True)
        fd, tmp_path = tempfile.mkstemp(prefix=".cemp_xlsx_", suffix=".xlsx", dir=out_dir)
        os.close(fd)
        try:
            wb.save(tmp_path)
            # Verify staged temp output BEFORE atomic commit to target output_path.
            inv_after = _scan_ooxml_zip_inventory(tmp_path)
            if inv_after["media_parts"] < inv_before["media_parts"]:
                raise ValueError(
                    f"Preservation readback failed: media parts dropped from {inv_before['media_parts']} to {inv_after['media_parts']}."
                )
            if inv_after["drawing_parts"] < inv_before["drawing_parts"]:
                raise ValueError(
                    f"Preservation readback failed: drawing parts dropped from {inv_before['drawing_parts']} to {inv_after['drawing_parts']}."
                )
            if inv_after["chart_parts"] < inv_before["chart_parts"]:
                raise ValueError(
                    f"Preservation readback failed: chart parts dropped from {inv_before['chart_parts']} to {inv_after['chart_parts']}."
                )

            wb_verify = openpyxl.load_workbook(tmp_path, data_only=False, keep_links=False)
            try:
                if list(wb_verify.sheetnames) != orig_sheet_order:
                    raise ValueError("Preservation readback failed: worksheet list/order changed.")
                untouched_snap_after = _snapshot_untouched_sheets(wb_verify, touched_sheets)
                if untouched_snap_after != untouched_snap_before:
                    raise ValueError(
                        "Preservation readback failed: untouched worksheet content changed."
                    )
                for sheet, coord, exp_val, exp_fmt in expected_cells:
                    got_cell = wb_verify[sheet][coord]
                    if got_cell.value != exp_val:
                        raise ValueError(
                            f"Readback verification mismatch at {sheet}!{coord}: expected {exp_val!r}, got {got_cell.value!r}."
                        )
                    if exp_fmt is not None and got_cell.number_format != exp_fmt:
                        raise ValueError(
                            f"Number format mismatch at {sheet}!{coord}: expected {exp_fmt!r}, got {got_cell.number_format!r}."
                        )
            finally:
                wb_verify.close()

            os.replace(tmp_path, output_path)
        except Exception:
            if os.path.exists(tmp_path):
                try:
                    os.unlink(tmp_path)
                except OSError:
                    pass
            raise

        output_sha256 = _file_sha256(output_path)
        if not any(isinstance(v, str) and v.startswith("=") for _, _, v, _ in expected_cells):
            diagnostics.append(
                make_diagnostic(
                    "EXCEL_PATCH_READBACK_VERIFIED",
                    "info",
                    (
                        f"Patched {len(diffs)} cell(s) across {len(touched_sheets)} sheet(s) while "
                        f"preserving {len(orig_sheet_order)} sheet(s), {inv_after['drawing_parts']} drawing(s), "
                        f"{inv_after['media_parts']} media item(s), and {inv_after['chart_parts']} chart(s)."
                    ),
                )
            )
        return {
            "action": "patch",
            "input_file": payload["input_file"],
            "output_file": output_rel,
            "input_sha256": input_sha256,
            "output_sha256": output_sha256,
            "patched_cell_count": len(diffs),
            "touched_sheets": sorted(touched_sheets),
            "sheet_count_preserved": len(orig_sheet_order),
            "untouched_sheets_verified": len(untouched_snap_before),
            "package_inventory_before": inv_before,
            "package_inventory_after": inv_after,
            "diffs": diffs[:200],
            "readback_verified": True,
            "formula_recalculation_performed": False,
        }, diagnostics
    finally:
        wb.close()


def inspect_and_patch_workbook(
    payload: Dict[str, Any],
) -> Tuple[Dict[str, Any], List[Dict[str, Any]], Dict[str, Any], str]:
    """Handler for ``cemp.excel.inspect_and_patch.v1``."""
    backend = probe_excel_backend()
    if not backend["openpyxl_available"]:
        raise RuntimeError(
            "Optional package 'openpyxl' is not installed; install with: "
            "pip install -e \"workers/python-runtime[excel]\""
        )

    if not isinstance(payload, dict):
        raise ValueError("Payload must be a JSON object.")
    unknown_keys = sorted(set(payload.keys()) - _ALLOWED_INSPECT_PATCH_KEYS)
    if unknown_keys:
        raise ValueError(f"Unsupported payload field(s): {unknown_keys}")

    action = payload.get("action")
    if action not in ("inspect", "patch"):
        raise ValueError("Field 'action' must be 'inspect' or 'patch'.")

    workspace_root = payload.get("workspace_root")
    input_rel = payload.get("input_file")
    if not isinstance(workspace_root, str) or not workspace_root.strip():
        raise ValueError("Field 'workspace_root' is required.")
    if not isinstance(input_rel, str) or not input_rel.strip():
        raise ValueError("Field 'input_file' is required.")

    input_path = resolve_contained_artifact_path(workspace_root, input_rel)
    if not os.path.isfile(input_path):
        raise ValueError(f"Input workbook '{input_rel}' does not exist.")
    file_size = os.path.getsize(input_path)
    if file_size > MAX_XLSX_BYTES:
        raise ValueError(f"Input workbook size ({file_size} B) exceeds {MAX_XLSX_BYTES} B cap.")

    inv = _scan_ooxml_zip_inventory(input_path)
    diagnostics: List[Dict[str, Any]] = []

    if action == "inspect":
        sheets = payload.get("sheets")
        if sheets is not None and (
            not isinstance(sheets, list) or not all(isinstance(s, str) for s in sheets)
        ):
            raise ValueError("Field 'sheets' must be an array of worksheet name strings.")
        max_rows = int(payload.get("max_rows", 200))
        max_cols = int(payload.get("max_cols", 50))
        if max_rows < 1 or max_rows > MAX_INSPECT_ROWS_CAP:
            raise ValueError(f"Field 'max_rows' must be between 1 and {MAX_INSPECT_ROWS_CAP}.")
        if max_cols < 1 or max_cols > MAX_INSPECT_COLS_CAP:
            raise ValueError(f"Field 'max_cols' must be between 1 and {MAX_INSPECT_COLS_CAP}.")
        include_cells = bool(payload.get("include_cells", False))

        result = _inspect_workbook_openpyxl(
            input_path, inv, sheets, max_rows, max_cols, include_cells
        )
        result["input_file"] = input_rel
        result["input_sha256"] = _file_sha256(input_path)
        if inv["has_vba_macros"]:
            diagnostics.append(
                make_diagnostic(
                    "EXCEL_CONTAINS_VBA_MACROS",
                    "warning",
                    "Workbook contains VBA macros; read-only inspection allowed, mutation is blocked.",
                )
            )
        if result["total_cached_missing_formulas"] > 0:
            diagnostics.append(
                make_diagnostic(
                    "EXCEL_CACHED_FORMULA_VALUES_MISSING",
                    "warning",
                    (
                        f"{result['total_cached_missing_formulas']} formula cell(s) have no cached value; "
                        "open/recalculate with Excel COM if evaluated values are needed."
                    ),
                )
            )
        provenance = {
            "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
            "operation_id": OP_EXCEL_INSPECT_AND_PATCH,
            "openpyxl_version": backend["openpyxl_version"],
            "input_sha256": result["input_sha256"],
        }
        return result, diagnostics, provenance, "Computed"

    result, patch_diags = _patch_workbook_openpyxl(payload, workspace_root, input_path)
    diagnostics.extend(patch_diags)
    provenance = {
        "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
        "operation_id": OP_EXCEL_INSPECT_AND_PATCH,
        "openpyxl_version": backend["openpyxl_version"],
        "input_sha256": result["input_sha256"],
        "output_sha256": result["output_sha256"],
    }
    return result, diagnostics, provenance, "NumericallyChecked"


_POWERSHELL_COM_SCRIPT = r"""
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
$stage = 'activation'
$inPath = $env:CEMP_COM_IN
$outXlsx = $env:CEMP_COM_OUT_XLSX
$outPdf = $env:CEMP_COM_OUT_PDF
$excel = $null
$wb = $null
try {
    $excel = New-Object -ComObject Excel.Application
    $excel.Visible = $false
    $excel.DisplayAlerts = $false
    $excel.EnableEvents = $false
    $excel.AskToUpdateLinks = $false
    # msoAutomationSecurityForceDisable = 3 (strictly disable VBA macros)
    $excel.AutomationSecurity = 3

    $stage = 'open'
    $wb = $excel.Workbooks.Open($inPath, 0, $true)
    $stage = 'calculate'
    $wb.ForceFullCalculation = $true
    $excel.CalculateFullRebuild()

    if ($outXlsx -and $outXlsx.Trim().Length -gt 0) {
        # 51 = xlOpenXMLWorkbook (.xlsx)
        $stage = 'save'
        $wb.SaveAs($outXlsx, 51)
    }
    if ($outPdf -and $outPdf.Trim().Length -gt 0) {
        # 0 = xlTypePDF
        $stage = 'pdf'
        $wb.ExportAsFixedFormat(0, $outPdf)
    }
    Write-Output ('OK:' + $wb.Worksheets.Count)
} catch {
    $cause = $_.Exception.GetBaseException()
    [Console]::Error.WriteLine(('CEMP_COM_ERROR {0} {1} 0x{2:X8}' -f $stage, $cause.GetType().Name, $cause.HResult))
    exit 1
} finally {
    if ($wb -ne $null) {
        try { $wb.Close($false) } catch {}
        try { [void][System.Runtime.InteropServices.Marshal]::ReleaseComObject($wb) } catch {}
    }
    if ($excel -ne $null) {
        try { $excel.Quit() } catch {}
        try { [void][System.Runtime.InteropServices.Marshal]::ReleaseComObject($excel) } catch {}
    }
    [GC]::Collect()
    [GC]::WaitForPendingFinalizers()
}
"""


def _com_failure(proc: subprocess.CompletedProcess) -> str:
    import re
    detail = re.search(r"^CEMP_COM_ERROR (activation|open|calculate|save|pdf) [A-Za-z0-9_]+ 0x[0-9a-fA-F]{8}$",
                       (proc.stderr or "").strip(), re.MULTILINE)
    code = detail.group() if detail else f"PowerShell exit {proc.returncode}"
    return f"Excel COM recalculation/export failed: {code}"


def _formula_cache_audit(path: str) -> Dict[str, Any]:
    """Count stored formula results independently of optional Python backends."""
    from xml.etree.ElementTree import iterparse

    _scan_ooxml_zip_inventory(path)
    sheets = formulas = missing = errors = 0
    with zipfile.ZipFile(path) as book:
        for part in book.namelist():
            if not part.startswith("xl/worksheets/") or not part.endswith(".xml"):
                continue
            sheets += 1
            with book.open(part) as data:
                for _, cell in iterparse(data, events=("end",)):
                    tag = cell.tag.rsplit("}", 1)[-1]
                    if tag == "c":
                        if cell.find("{*}f") is not None:
                            formulas += 1
                            value = cell.find("{*}v")
                            if value is None or (value.text is None and cell.get("t") != "str"):
                                missing += 1
                            if cell.get("t") == "e":
                                errors += 1
                        cell.clear()
                    elif tag == "row":
                        cell.clear()
    if not sheets:
        raise ValueError("No worksheet XML found in recalculated workbook.")
    return {"worksheet_count": sheets, "formula_count": formulas,
            "missing_cache_count": missing, "formula_error_count": errors}


def com_recalculate_and_export(
    payload: Dict[str, Any],
) -> Tuple[Dict[str, Any], List[Dict[str, Any]], Dict[str, Any], str]:
    """Handler for ``cemp.excel.com_recalculate_export.v1`` (Windows Excel COM)."""
    if not isinstance(payload, dict):
        raise ValueError("Payload must be a JSON object.")
    unknown_keys = sorted(set(payload.keys()) - _ALLOWED_COM_KEYS)
    if unknown_keys:
        raise ValueError(f"Unsupported payload field(s): {unknown_keys}")

    workspace_root = payload.get("workspace_root")
    input_rel = payload.get("input_file")
    out_xlsx_rel = payload.get("output_xlsx_file")
    out_pdf_rel = payload.get("output_pdf_file")
    overwrite_authorized = bool(payload.get("overwrite_authorized", False))
    timeout_seconds = int(payload.get("timeout_seconds", 45))
    if timeout_seconds < 5 or timeout_seconds > MAX_COM_TIMEOUT_SECONDS:
        raise ValueError(
            f"'timeout_seconds' must be between 5 and {MAX_COM_TIMEOUT_SECONDS}."
        )

    if not isinstance(workspace_root, str) or not workspace_root.strip():
        raise ValueError("Field 'workspace_root' is required.")
    if not isinstance(input_rel, str) or not input_rel.strip():
        raise ValueError("Field 'input_file' is required.")
    if not out_xlsx_rel and not out_pdf_rel:
        raise ValueError("At least one of 'output_xlsx_file' or 'output_pdf_file' is required.")

    input_path = resolve_contained_artifact_path(workspace_root, input_rel)
    if not os.path.isfile(input_path):
        raise ValueError(f"Input workbook '{input_rel}' does not exist.")
    if os.path.getsize(input_path) > MAX_XLSX_BYTES:
        raise ValueError("Input workbook exceeds maximum allowed size.")
    inv = _scan_ooxml_zip_inventory(input_path)
    if inv["has_vba_macros"] or input_path.lower().endswith(".xlsm"):
        raise ValueError(
            "COM execution refuses macro-enabled workbooks (ERR_EXCEL_MACRO_WORKBOOK_FORBIDDEN)."
        )

    out_xlsx_path = (
        resolve_contained_artifact_path(workspace_root, str(out_xlsx_rel), create_parents=True)
        if out_xlsx_rel
        else None
    )
    out_pdf_path = (
        resolve_contained_artifact_path(workspace_root, str(out_pdf_rel), create_parents=True)
        if out_pdf_rel
        else None
    )
    for target in (out_xlsx_path, out_pdf_path):
        if target and os.path.exists(target) and os.path.samefile(input_path, target):
            raise ValueError("COM export must preserve its source workbook.")
    if out_xlsx_path and os.path.exists(out_xlsx_path) and not overwrite_authorized:
        raise ValueError(
            f"Target file '{out_xlsx_rel}' exists and overwrite_authorized is false."
        )
    if out_pdf_path and os.path.exists(out_pdf_path) and not overwrite_authorized:
        raise ValueError(
            f"Target file '{out_pdf_rel}' exists and overwrite_authorized is false."
        )

    com_probe = probe_excel_com_backend()
    if not com_probe["excel_com_available"]:
        raise RuntimeError(
            f"ERR_EXCEL_COM_UNAVAILABLE: {com_probe['reason'] or 'Excel COM unavailable.'}"
        )

    ps_exe = shutil.which("powershell.exe") or shutil.which("pwsh.exe")
    if not ps_exe:
        raise RuntimeError("ERR_EXCEL_COM_UNAVAILABLE: PowerShell host is unavailable.")

    input_sha256 = _file_sha256(input_path)
    tmp_xlsx: Optional[str] = None
    tmp_pdf: Optional[str] = None
    ps_script_path: Optional[str] = None

    try:
        if out_xlsx_path:
            out_dir = os.path.dirname(out_xlsx_path) or workspace_root
            os.makedirs(out_dir, exist_ok=True)
            fd, tmp_xlsx = tempfile.mkstemp(prefix=".cemp_com_", suffix=".xlsx", dir=out_dir)
            os.close(fd)
            os.unlink(tmp_xlsx)  # Excel SaveAs refuses/prompts or fails if empty 0-byte file exists

        if out_pdf_path:
            out_dir = os.path.dirname(out_pdf_path) or workspace_root
            os.makedirs(out_dir, exist_ok=True)
            fd, tmp_pdf = tempfile.mkstemp(prefix=".cemp_com_", suffix=".pdf", dir=out_dir)
            os.close(fd)
            os.unlink(tmp_pdf)

        with tempfile.NamedTemporaryFile(
            mode="w", suffix=".ps1", delete=False, encoding="utf-8"
        ) as tf:
            tf.write(_POWERSHELL_COM_SCRIPT)
            ps_script_path = tf.name

        env = dict(os.environ)
        env["CEMP_COM_IN"] = str(Path(input_path).resolve())
        env["CEMP_COM_OUT_XLSX"] = str(Path(tmp_xlsx).resolve()) if tmp_xlsx else ""
        env["CEMP_COM_OUT_PDF"] = str(Path(tmp_pdf).resolve()) if tmp_pdf else ""

        run_kwargs: Dict[str, Any] = {
            "env": env,
            "capture_output": True,
            "text": True,
            "encoding": "utf-8",
            "errors": "replace",
            "timeout": timeout_seconds,
            "check": False,
        }
        if os.name == "nt":
            run_kwargs["creationflags"] = getattr(subprocess, "CREATE_NO_WINDOW", 0)
        proc = subprocess.run(
            [ps_exe, "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", ps_script_path],
            **run_kwargs,
        )
        if proc.returncode != 0:
            raise RuntimeError(_com_failure(proc))

        output_xlsx_sha256: Optional[str] = None
        output_pdf_sha256: Optional[str] = None
        recalculated_formulas: List[Dict[str, Any]] = []
        cache_audit = None
        if tmp_pdf and (not os.path.isfile(tmp_pdf) or not os.path.getsize(tmp_pdf)):
            raise RuntimeError("Excel COM did not produce PDF export output.")

        if tmp_xlsx and out_xlsx_path:
            if not os.path.isfile(tmp_xlsx):
                raise RuntimeError("Excel COM did not produce recalculated XLSX output.")
            cache_audit = _formula_cache_audit(tmp_xlsx)
            backend = probe_excel_backend()
            if backend["openpyxl_available"]:
                import openpyxl

                from contextlib import ExitStack, closing

                # Short-circuiting paired row generators can leave a ZIP member open.
                # Own both OS handles explicitly before publishing on Windows.
                with ExitStack() as stack:
                    def reader(data_only: bool):
                        stream = stack.enter_context(open(tmp_xlsx, "rb"))
                        book = openpyxl.load_workbook(stream, read_only=True, data_only=data_only)
                        return stack.enter_context(closing(book))

                    wb_f, wb_c = reader(False), reader(True)
                    for sname in wb_f.sheetnames:
                        if len(recalculated_formulas) >= 200:
                            break
                        ws_f = wb_f[sname]
                        ws_c = wb_c[sname]
                        rows = zip(ws_f.iter_rows(values_only=True), ws_c.iter_rows(values_only=True))
                        for r_idx, (f_row, c_row) in enumerate(rows):
                            if len(recalculated_formulas) >= 200:
                                break
                            for c_idx, fv in enumerate(f_row):
                                if len(recalculated_formulas) >= 200:
                                    break
                                if isinstance(fv, str) and fv.startswith("="):
                                    cv = c_row[c_idx] if c_idx < len(c_row) else None
                                    recalculated_formulas.append(
                                        {
                                            "sheet": sname,
                                            "row": r_idx + 1,
                                            "column": c_idx + 1,
                                            "formula": fv,
                                            "recalculated_value": _serialize_cell_value(cv)[0],
                                        }
                                    )
            os.replace(tmp_xlsx, out_xlsx_path)
            tmp_xlsx = None
            output_xlsx_sha256 = _file_sha256(out_xlsx_path)

        if tmp_pdf and out_pdf_path:
            if not os.path.isfile(tmp_pdf):
                raise RuntimeError("Excel COM did not produce PDF export output.")
            os.replace(tmp_pdf, out_pdf_path)
            tmp_pdf = None
            output_pdf_sha256 = _file_sha256(out_pdf_path)

        result = {
            "input_file": input_rel,
            "input_sha256": input_sha256,
            "output_xlsx_file": out_xlsx_rel,
            "output_xlsx_sha256": output_xlsx_sha256,
            "output_pdf_file": out_pdf_rel,
            "output_pdf_sha256": output_pdf_sha256,
            "recalculation_engine": "Microsoft Excel COM (CalculateFullRebuild)",
            "macros_disabled": True,
            "recalculated_formula_count": cache_audit["formula_count"] if cache_audit else None,
            "formula_cache_audit": cache_audit,
            "recalculated_formulas": recalculated_formulas[:200],
        }
        provenance = {
            "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
            "operation_id": OP_EXCEL_COM_RECALC_EXPORT,
            "excel_executable": com_probe["excel_executable"],
            "input_sha256": input_sha256,
            "output_xlsx_sha256": output_xlsx_sha256,
            "output_pdf_sha256": output_pdf_sha256,
        }
        diagnostics = [
            make_diagnostic(
                "EXCEL_COM_RECALCULATION_COMPLETED",
                "info",
                f"Excel COM completed full rebuild ({len(recalculated_formulas)} formula cell(s) read back).",
            )
        ]
        return result, diagnostics, provenance, "NumericallyChecked"
    finally:
        for leftover in (tmp_xlsx, tmp_pdf, ps_script_path):
            if leftover and os.path.exists(leftover):
                try:
                    os.unlink(leftover)
                except OSError:
                    pass


_ALLOWED_AUTHOR_KEYS = frozenset(
    {
        "workspace_root",
        "input_file",
        "output_file",
        "overwrite_authorized",
        "operations",
        "allow_formula_writes",
    }
)


def _check_author_security(input_path: Optional[str]) -> Dict[str, Any]:
    if not input_path:
        return {"part_count": 0, "drawing_parts": 0, "media_parts": 0, "chart_parts": 0}
    low = input_path.lower()
    if low.endswith(".xlsb"):
        raise ValueError("Binary .xlsb workbooks are unsupported (ERR_EXCEL_XLSB_UNSUPPORTED).")
    if low.endswith(".xlsm"):
        raise ValueError("Macro-enabled .xlsm workbooks cannot be authored (ERR_EXCEL_MACRO_WORKBOOK_FORBIDDEN).")
    with open(input_path, "rb") as f:
        head = f.read(8)
    if head == b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1":
        raise ValueError("Encrypted or legacy OLE2 workbooks are unsupported (ERR_EXCEL_ENCRYPTED_WORKBOOK).")
    inv = _scan_ooxml_zip_inventory(input_path)
    if inv["has_vba_macros"]:
        raise ValueError("Workbook contains VBA macros (ERR_EXCEL_MACRO_WORKBOOK_FORBIDDEN).")
    if inv["external_link_parts"] > 0:
        raise ValueError("Workbook contains external workbook links (ERR_EXCEL_EXTERNAL_LINKS_UNSUPPORTED).")
    return inv


def _parse_local_a1_range(ref_str: str) -> Tuple[int, int, int, int]:
    cleaned = ref_str.strip()
    if "[" in cleaned or "]" in cleaned:
        raise ValueError(f"External workbook references are forbidden in range '{ref_str}' (ERR_EXCEL_EXTERNAL_REF_FORBIDDEN).")
    if "!" in cleaned:
        cleaned = cleaned.split("!", 1)[1]
    parts = cleaned.split(":")
    if len(parts) == 1:
        r1, c1 = _parse_a1_coord(parts[0])
        return r1, c1, r1, c1
    if len(parts) == 2:
        r1, c1 = _parse_a1_coord(parts[0])
        r2, c2 = _parse_a1_coord(parts[1])
        if r2 < r1 or c2 < c1:
            raise ValueError(f"Range '{ref_str}' must satisfy top-left <= bottom-right.")
        return r1, c1, r2, c2
    raise ValueError(f"Invalid A1 range '{ref_str}'.")


def author_workbook(payload: Any) -> Tuple[Dict[str, Any], List[Dict[str, Any]], Dict[str, Any], str]:
    """Safely author workbook sheets, Excel tables, named ranges, formats/print setup, and charts via openpyxl."""
    if not isinstance(payload, dict):
        raise ValueError("Workbook author payload must be a JSON object.")
    unknown = sorted(set(payload.keys()) - _ALLOWED_AUTHOR_KEYS)
    if unknown:
        raise ValueError(f"Unsupported keys in workbook author payload: {unknown}")

    backend = probe_excel_backend()
    if not backend["openpyxl_available"]:
        raise RuntimeError(
            "Required dependency 'openpyxl' is not installed in the active Python environment "
            "(ERR_EXCEL_OPENPYXL_MISSING)."
        )

    import openpyxl
    from openpyxl.chart import BarChart, LineChart, Reference, ScatterChart
    from openpyxl.styles import Font, PatternFill
    from openpyxl.utils import get_column_letter
    from openpyxl.workbook.defined_name import DefinedName
    from openpyxl.worksheet.table import Table, TableStyleInfo

    workspace_root = payload.get("workspace_root")
    output_rel = payload.get("output_file")
    operations = payload.get("operations")
    if not isinstance(workspace_root, str) or not workspace_root.strip():
        raise ValueError("'workspace_root' is required.")
    if not isinstance(output_rel, str) or not output_rel.strip():
        raise ValueError("'output_file' is required.")
    if output_rel.strip().lower().endswith(".xlsm"):
        raise ValueError("Writing '.xlsm' macro workbooks is forbidden (ERR_EXCEL_MACRO_WORKBOOK_FORBIDDEN).")
    if output_rel.strip().lower().endswith(".xlsb"):
        raise ValueError("Writing '.xlsb' workbooks is forbidden (ERR_EXCEL_XLSB_UNSUPPORTED).")
    if not isinstance(operations, list) or len(operations) == 0:
        raise ValueError("'operations' must be a non-empty list.")
    if len(operations) > MAX_PATCH_ITEMS:
        raise ValueError(f"Operations count ({len(operations)}) exceeds bound of {MAX_PATCH_ITEMS}.")

    output_path = resolve_contained_artifact_path(workspace_root, output_rel, create_parents=True)
    overwrite_authorized = bool(payload.get("overwrite_authorized", False))
    if os.path.exists(output_path) and not overwrite_authorized:
        raise ValueError(f"Target workbook '{output_rel}' already exists and overwrite_authorized is false.")

    input_rel = payload.get("input_file")
    input_path: Optional[str] = None
    input_sha256: Optional[str] = None
    if isinstance(input_rel, str) and input_rel.strip():
        input_path = resolve_contained_artifact_path(workspace_root, input_rel, create_parents=False)
        if not os.path.isfile(input_path):
            raise ValueError(f"Input workbook '{input_rel}' does not exist.")
        _check_author_security(input_path)
        input_sha256 = _file_sha256(input_path)
        wb = openpyxl.load_workbook(input_path, data_only=False, keep_links=False)
        if wb.security and getattr(wb.security, "lockStructure", False):
            wb.close()
            raise ValueError("Workbook structure is protected/locked (ERR_EXCEL_PROTECTED_WORKBOOK).")
    else:
        wb = openpyxl.Workbook()

    allow_formula_writes = bool(payload.get("allow_formula_writes", False))
    applied_ops: List[Dict[str, Any]] = []

    try:
        for idx, raw_op in enumerate(operations):
            if not isinstance(raw_op, dict) or not isinstance(raw_op.get("op"), str):
                raise ValueError(f"operations[{idx}] must be an object with string 'op'.")
            op_name = raw_op["op"]

            if op_name == "create_sheet":
                sheet_name = raw_op.get("sheet_name")
                if not isinstance(sheet_name, str) or not sheet_name.strip():
                    raise ValueError(f"operations[{idx}] create_sheet requires 'sheet_name'.")
                if sheet_name in wb.sheetnames and not raw_op.get("overwrite_sheet", False):
                    raise ValueError(f"Worksheet '{sheet_name}' already exists.")
                if sheet_name in wb.sheetnames:
                    ws = wb[sheet_name]
                else:
                    index = raw_op.get("index")
                    ws = wb.create_sheet(title=sheet_name, index=index)
                headers = raw_op.get("headers") or []
                rows = raw_op.get("rows") or []
                for c_idx, hv in enumerate(headers, start=1):
                    ws.cell(row=1, column=c_idx, value=_sanitize_scalar(hv, allow_formula_writes=False))
                row_start = 2 if headers else 1
                for r_off, row_vals in enumerate(rows):
                    for c_off, cv in enumerate(row_vals, start=1):
                        ws.cell(
                            row=row_start + r_off,
                            column=c_off,
                            value=_sanitize_scalar(cv, allow_formula_writes=allow_formula_writes),
                        )
                applied_ops.append({"index": idx, "op": op_name, "sheet": ws.title})

            elif op_name == "copy_sheet":
                src = raw_op.get("source_sheet")
                dst = raw_op.get("target_sheet")
                if not isinstance(src, str) or src not in wb.sheetnames:
                    raise ValueError(f"operations[{idx}] copy_sheet source_sheet '{src}' not found.")
                if not isinstance(dst, str) or not dst.strip():
                    raise ValueError(f"operations[{idx}] copy_sheet requires non-empty target_sheet.")
                if dst in wb.sheetnames:
                    raise ValueError(f"Target worksheet '{dst}' already exists.")
                copied = wb.copy_worksheet(wb[src])
                copied.title = dst
                applied_ops.append({"index": idx, "op": op_name, "source_sheet": src, "target_sheet": dst})

            elif op_name == "create_or_resize_table":
                sheet_name = raw_op.get("sheet")
                tname = raw_op.get("table_name")
                if not isinstance(sheet_name, str) or sheet_name not in wb.sheetnames:
                    raise ValueError(f"operations[{idx}] table sheet '{sheet_name}' not found.")
                if not isinstance(tname, str) or not tname.strip() or not re.match(r"^[A-Za-z_][A-Za-z0-9_]*$", tname):
                    raise ValueError(f"operations[{idx}] invalid Excel table_name '{tname}'.")
                ws = wb[sheet_name]
                if ws.protection and ws.protection.sheet:
                    raise ValueError(f"Worksheet '{sheet_name}' is sheet-protected (ERR_EXCEL_PROTECTED_WORKBOOK).")

                headers = raw_op.get("headers")
                rows = raw_op.get("rows")
                ref_range = raw_op.get("ref_range")
                if rows is not None:
                    start_cell = raw_op.get("start_cell") or "A1"
                    sr, sc = _parse_a1_coord(str(start_cell))
                    r_off = 0
                    width = 1
                    if headers:
                        width = max(width, len(headers))
                        for c_off, hv in enumerate(headers):
                            ws.cell(row=sr, column=sc + c_off, value=_sanitize_scalar(hv, allow_formula_writes=False))
                        r_off = 1
                    for rr, rvals in enumerate(rows):
                        width = max(width, len(rvals))
                        for cc, rv in enumerate(rvals):
                            ws.cell(
                                row=sr + r_off + rr,
                                column=sc + cc,
                                value=_sanitize_scalar(rv, allow_formula_writes=allow_formula_writes),
                            )
                    er = sr + r_off + len(rows) - 1
                    ec = sc + width - 1
                    ref_range = f"{get_column_letter(sc)}{sr}:{get_column_letter(ec)}{er}"
                elif not isinstance(ref_range, str) or not ref_range.strip():
                    raise ValueError(f"operations[{idx}] requires ref_range or start_cell+rows.")
                else:
                    r1, c1, r2, c2 = _parse_local_a1_range(ref_range)
                    ref_range = f"{get_column_letter(c1)}{r1}:{get_column_letter(c2)}{r2}"

                if tname in ws.tables:
                    if not raw_op.get("overwrite_table", True):
                        raise ValueError(f"Excel Table '{tname}' already exists on '{sheet_name}'.")
                    ws.tables[tname].ref = ref_range
                else:
                    tbl = Table(displayName=tname, ref=ref_range)
                    style_name = raw_op.get("style_name") or "TableStyleMedium2"
                    tbl.tableStyleInfo = TableStyleInfo(
                        name=style_name, showFirstColumn=False, showLastColumn=False, showRowStripes=True, showColumnStripes=False
                    )
                    ws.add_table(tbl)
                applied_ops.append({"index": idx, "op": op_name, "sheet": sheet_name, "table_name": tname, "ref": ref_range})

            elif op_name == "set_named_range":
                nr_name = raw_op.get("name")
                if not isinstance(nr_name, str) or not nr_name.strip():
                    raise ValueError(f"operations[{idx}] set_named_range requires 'name'.")
                if raw_op.get("remove", False):
                    if nr_name in wb.defined_names:
                        del wb.defined_names[nr_name]
                    applied_ops.append({"index": idx, "op": op_name, "name": nr_name, "removed": True})
                    continue
                sheet_name = raw_op.get("sheet")
                ref_range = raw_op.get("ref_range")
                if not isinstance(sheet_name, str) or sheet_name not in wb.sheetnames:
                    raise ValueError(f"operations[{idx}] named range sheet '{sheet_name}' not found.")
                if not isinstance(ref_range, str) or not ref_range.strip():
                    raise ValueError(f"operations[{idx}] set_named_range requires 'ref_range'.")
                r1, c1, r2, c2 = _parse_local_a1_range(ref_range)
                abs_ref = f"'{sheet_name}'!${get_column_letter(c1)}${r1}:${get_column_letter(c2)}${r2}"
                local_idx = wb.sheetnames.index(sheet_name) if raw_op.get("local_only", False) else None
                wb.defined_names.add(DefinedName(nr_name, attr_text=abs_ref, localSheetId=local_idx))
                applied_ops.append({"index": idx, "op": op_name, "name": nr_name, "ref": abs_ref})

            elif op_name == "apply_sheet_format_and_print_setup":
                sheet_name = raw_op.get("sheet")
                if not isinstance(sheet_name, str) or sheet_name not in wb.sheetnames:
                    raise ValueError(f"operations[{idx}] format/print sheet '{sheet_name}' not found.")
                ws = wb[sheet_name]
                if ws.protection and ws.protection.sheet:
                    raise ValueError(f"Worksheet '{sheet_name}' is sheet-protected (ERR_EXCEL_PROTECTED_WORKBOOK).")
                col_widths = raw_op.get("column_widths") or {}
                if not isinstance(col_widths, dict) or len(col_widths) > 200:
                    raise ValueError("column_widths must be a dict with <= 200 entries.")
                for col_key, wval in col_widths.items():
                    if not isinstance(wval, (int, float)) or not math.isfinite(float(wval)) or float(wval) <= 0.0 or float(wval) > 255.0:
                        raise ValueError(f"Invalid column width '{wval}' for column '{col_key}'.")
                    ws.column_dimensions[str(col_key).upper()].width = float(wval)
                if raw_op.get("freeze_panes"):
                    fr, fc = _parse_a1_coord(str(raw_op["freeze_panes"]))
                    ws.freeze_panes = f"{get_column_letter(fc)}{fr}"
                if raw_op.get("print_area"):
                    r1, c1, r2, c2 = _parse_local_a1_range(str(raw_op["print_area"]))
                    ws.print_area = f"{get_column_letter(c1)}{r1}:{get_column_letter(c2)}{r2}"
                if raw_op.get("orientation"):
                    orient = str(raw_op["orientation"]).strip().lower()
                    if orient not in ("portrait", "landscape"):
                        raise ValueError("orientation must be 'portrait' or 'landscape'.")
                    ws.page_setup.orientation = orient
                if raw_op.get("fit_to_width") is not None or raw_op.get("fit_to_height") is not None:
                    ws.sheet_properties.pageSetUpPr.fitToPage = True
                    if raw_op.get("fit_to_width") is not None:
                        ws.page_setup.fitToWidth = int(raw_op["fit_to_width"])
                    if raw_op.get("fit_to_height") is not None:
                        ws.page_setup.fitToHeight = int(raw_op["fit_to_height"])
                cell_formats = raw_op.get("cell_formats") or []
                for fmt_spec in cell_formats[:500]:
                    row, col = _parse_a1_coord(str(fmt_spec["cell"]))
                    cell = ws.cell(row=row, column=col)
                    if fmt_spec.get("number_format"):
                        cell.number_format = str(fmt_spec["number_format"])
                    if fmt_spec.get("bold") is not None:
                        cell.font = Font(
                            name=cell.font.name if cell.font else "Calibri",
                            size=cell.font.size if cell.font else 11,
                            bold=bool(fmt_spec["bold"]),
                        )
                    if fmt_spec.get("fill_hex"):
                        hex_rgb = str(fmt_spec["fill_hex"]).lstrip("#").upper()
                        if re.match(r"^[0-9A-F]{6}$", hex_rgb):
                            cell.fill = PatternFill(start_color=hex_rgb, end_color=hex_rgb, fill_type="solid")
                applied_ops.append({"index": idx, "op": op_name, "sheet": sheet_name})

            elif op_name == "create_or_update_chart":
                sheet_name = raw_op.get("sheet")
                if not isinstance(sheet_name, str) or sheet_name not in wb.sheetnames:
                    raise ValueError(f"operations[{idx}] chart sheet '{sheet_name}' not found.")
                ws = wb[sheet_name]
                if ws.protection and ws.protection.sheet:
                    raise ValueError(f"Worksheet '{sheet_name}' is sheet-protected (ERR_EXCEL_PROTECTED_WORKBOOK).")
                ctype = str(raw_op.get("chart_type") or "bar").strip().lower()
                if ctype not in ("bar", "line", "scatter"):
                    raise ValueError(f"Unsupported chart_type '{ctype}' (allowed: bar, line, scatter).")
                data_ref_str = raw_op.get("data_ref")
                if not isinstance(data_ref_str, str) or not data_ref_str.strip():
                    raise ValueError(f"operations[{idx}] create_or_update_chart requires data_ref.")
                dr1, dc1, dr2, dc2 = _parse_local_a1_range(data_ref_str)
                data_ref = Reference(ws, min_col=dc1, min_row=dr1, max_col=dc2, max_row=dr2)

                cat_ref = None
                if raw_op.get("categories_ref"):
                    cr1, cc1, cr2, cc2 = _parse_local_a1_range(str(raw_op["categories_ref"]))
                    cat_ref = Reference(ws, min_col=cc1, min_row=cr1, max_col=cc2, max_row=cr2)

                chart_index = raw_op.get("chart_index")
                if chart_index is not None and 0 <= int(chart_index) < len(ws._charts):
                    chart = ws._charts[int(chart_index)]
                    chart.series.clear()
                else:
                    chart = BarChart() if ctype == "bar" else (LineChart() if ctype == "line" else ScatterChart())
                    anchor = str(raw_op.get("anchor_cell") or "E2")
                    ar, ac = _parse_a1_coord(anchor)
                    ws.add_chart(chart, f"{get_column_letter(ac)}{ar}")

                if raw_op.get("title"):
                    chart.title = str(raw_op["title"])
                chart.add_data(data_ref, titles_from_data=bool(raw_op.get("titles_from_data", True)))
                if cat_ref is not None:
                    chart.set_categories(cat_ref)
                applied_ops.append({"index": idx, "op": op_name, "sheet": sheet_name, "chart_type": ctype})

            else:
                raise ValueError(f"Unsupported workbook author operation '{op_name}'.")

        out_dir = os.path.dirname(output_path) or workspace_root
        os.makedirs(out_dir, exist_ok=True)
        fd, tmp_path = tempfile.mkstemp(prefix=".cemp_author_", suffix=".xlsx", dir=out_dir)
        os.close(fd)
        try:
            wb.save(tmp_path)
            wb_rb = openpyxl.load_workbook(tmp_path, read_only=True, data_only=False)
            sheet_count_rb = len(wb_rb.sheetnames)
            sheet_names_rb = list(wb_rb.sheetnames)
            wb_rb.close()
            inv_after = _scan_ooxml_zip_inventory(tmp_path)
            os.replace(tmp_path, output_path)
            tmp_path = None
        finally:
            if tmp_path and os.path.exists(tmp_path):
                try:
                    os.unlink(tmp_path)
                except OSError:
                    pass
    finally:
        wb.close()

    out_sha = _file_sha256(output_path)
    return (
        {
            "output_file": output_rel,
            "input_sha256": input_sha256,
            "output_sha256": out_sha,
            "applied_operation_count": len(applied_ops),
            "applied_operations": applied_ops,
            "readback_sheet_count": sheet_count_rb,
            "readback_sheet_names": sheet_names_rb,
            "chart_parts_after": inv_after["chart_parts"],
            "table_parts_after": inv_after["table_parts"],
        },
        [
            make_diagnostic(
                "EXCEL_WORKBOOK_AUTHORED",
                "info",
                f"Authored {len(applied_ops)} workbook operation(s) with readback verification ({sheet_count_rb} sheet(s)).",
            )
        ],
        {
            "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
            "operation_id": OP_EXCEL_WORKBOOK_AUTHOR,
            "input_sha256": input_sha256,
            "output_sha256": out_sha,
        },
        "NumericallyChecked",
    )
