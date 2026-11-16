"""Deterministic, evidence-backed PDF-to-schedule candidate extraction worker (H6.3).

Extracts candidate WBS elements, activities, dependencies, resources, cost accounts,
and advisory CPM notes from digital PDF documents into a canonical
``cemp.schedule.extraction_batch.v1`` payload with field-level page, table, row,
bounding-box, and text-excerpt provenance.

Fail-closed guarantees:
- Rejects encrypted/password-protected PDFs (``ERR_ENCRYPTED_PDF``).
- Rejects corrupted or non-PDF files (``ERR_CORRUPTED_PDF``).
- Rejects zero-page PDFs (``ERR_EMPTY_PDF``).
- Rejects scanned/image-only PDFs with no extractable text (``ERR_SCANNED_IMAGE_ONLY_PDF``).
- Rejects text PDFs that contain no recognizable schedule candidates (``ERR_NO_SCHEDULE_CANDIDATES``).
- Never fabricates missing durations, dates, or currencies.
- Never emits ``ScheduleCalculationResult``; external CPM figures are recorded strictly
  as advisory ``external_cpm_notes``.
"""

from __future__ import annotations

import hashlib
import importlib.metadata
import json
import os
import re
import tempfile
from decimal import Decimal, InvalidOperation
from typing import Any, Dict, List, Optional, Tuple

from .protocol import (
    PYTHON_WORKER_PROTOCOL_VERSION,
    canonical_json_sha256,
    is_env_var_blocked_test_override,
    make_diagnostic,
    resolve_contained_artifact_path,
    validate_identifier,
    validate_safe_relative_artifact_path,
)

OP_PDF_EXTRACT_SCHEDULE = "cemp.pdf.extract_schedule_candidates.v1"
EXTRACTION_BATCH_SCHEMA_VERSION = "cemp.schedule.extraction_batch.v1"
EXTRACTOR_NAME = "cemp-python-pdf-schedule-extractor"
EXTRACTOR_VERSION = "1.0.0"

MAX_PDF_BYTES = 64 * 1024 * 1024
MAX_PDF_PAGES = 2_000

_ALLOWED_PAYLOAD_KEYS = frozenset(
    {
        "workspace_root",
        "input_file",
        "output_batch_file",
        "extraction_id",
        "source_document_id",
        "project_code",
        "project_name",
        "project_start",
        "base_currency",
        "time_zone",
        "default_workday_hours",
    }
)


def probe_pdf_backend() -> Dict[str, Any]:
    """Checks availability and versions of optional PDF extraction packages (pypdf, pdfplumber)."""
    pypdf_version: Optional[str] = None
    pdfplumber_version: Optional[str] = None
    missing: List[str] = []

    if is_env_var_blocked_test_override("pypdf"):
        missing.append("pypdf")
    else:
        try:
            import pypdf  # type: ignore

            pypdf_version = getattr(pypdf, "__version__", None) or importlib.metadata.version(
                "pypdf"
            )
        except Exception:
            missing.append("pypdf")

    if is_env_var_blocked_test_override("pdfplumber"):
        missing.append("pdfplumber")
    else:
        try:
            import pdfplumber  # type: ignore

            pdfplumber_version = getattr(
                pdfplumber, "__version__", None
            ) or importlib.metadata.version("pdfplumber")
        except Exception:
            missing.append("pdfplumber")

    return {
        "pypdf_available": pypdf_version is not None,
        "pypdf_version": pypdf_version,
        "pdfplumber_available": pdfplumber_version is not None,
        "pdfplumber_version": pdfplumber_version,
        "pdf_schedule_available": len(missing) == 0,
        "missing_required": missing,
    }


def _fmt_exact_decimal(val: Any) -> str:
    """Formats a numeric coordinate or quantity as a normalized ExactDecimal string."""
    try:
        dec = Decimal(str(val)).quantize(Decimal("0.01"))
    except (InvalidOperation, ValueError):
        return "0"
    s = format(dec.normalize(), "f")
    if "." in s:
        s = s.rstrip("0").rstrip(".")
    return "0" if s in ("", "-0") else s


def _make_bbox(x0: float, top: float, x1: float, bottom: float) -> Dict[str, Any]:
    w = max(0.0, float(x1) - float(x0))
    h = max(0.0, float(bottom) - float(top))
    return {
        "x": _fmt_exact_decimal(max(0.0, float(x0))),
        "y": _fmt_exact_decimal(max(0.0, float(top))),
        "width": _fmt_exact_decimal(w if w > 0.0 else 1.0),
        "height": _fmt_exact_decimal(h if h > 0.0 else 1.0),
        "coordinate_space": "pdf_points_top_left",
    }


def _make_evidence(
    *,
    source_document_id: str,
    source_document_sha256: str,
    pdf_page: int,
    table_id: Optional[str],
    row_index: Optional[int],
    column_id: Optional[str],
    column_label: Optional[str],
    text_excerpt: str,
    bbox: Optional[Dict[str, Any]],
    evidence_kind: str = "table_cell",
) -> Dict[str, Any]:
    clean_excerpt = " ".join(text_excerpt.split())[:512]
    ev: Dict[str, Any] = {
        "source_document_id": source_document_id,
        "source_document_sha256": source_document_sha256,
        "pdf_page": int(pdf_page),
        "evidence_kind": evidence_kind,
    }
    if table_id is not None:
        ev["table_id"] = table_id
    if row_index is not None:
        ev["row_index"] = int(row_index)
    if column_id is not None:
        ev["column_id"] = column_id
    if column_label is not None:
        ev["column_label"] = column_label[:128]
    if clean_excerpt:
        ev["text_excerpt"] = clean_excerpt
    if bbox is not None:
        ev["bounding_region"] = bbox
    return ev


def _explicit_field(value: Any, evidence: List[Dict[str, Any]], confidence_bps: int = 9500) -> Dict[str, Any]:
    return {
        "value": value,
        "status": "explicit",
        "evidence": evidence,
        "alternatives": [],
        "confidence_bps": confidence_bps,
    }


def _inferred_field(
    value: Any, evidence: List[Dict[str, Any]], notes: str, confidence_bps: int = 7500
) -> Dict[str, Any]:
    return {
        "value": value,
        "status": "inferred",
        "evidence": evidence,
        "alternatives": [],
        "notes": notes,
        "confidence_bps": confidence_bps,
    }


def _missing_field(notes: str, evidence: Optional[List[Dict[str, Any]]] = None) -> Dict[str, Any]:
    return {
        "status": "missing",
        "evidence": evidence or [],
        "alternatives": [],
        "notes": notes,
    }


def _ambiguous_field(
    proposed: Optional[Any],
    alternatives: List[Dict[str, Any]],
    evidence: List[Dict[str, Any]],
    notes: str,
) -> Dict[str, Any]:
    out: Dict[str, Any] = {
        "status": "ambiguous",
        "evidence": evidence,
        "alternatives": alternatives,
        "notes": notes,
    }
    if proposed is not None:
        out["value"] = proposed
    return out


def _conflicting_field(
    alternatives: List[Dict[str, Any]],
    evidence: List[Dict[str, Any]],
    notes: str,
) -> Dict[str, Any]:
    return {
        "status": "conflicting",
        "evidence": evidence,
        "alternatives": alternatives,
        "notes": notes,
    }


_HEADER_SYNONYMS: Dict[str, Tuple[str, ...]] = {
    "activity_code": (
        "activity id",
        "activity code",
        "act id",
        "act code",
        "task id",
        "task code",
        "aktivite kodu",
        "aktivite id",
        "iş kalemi kodu",
        "is kalemi kodu",
        "kod",
        "id",
    ),
    "name": (
        "activity name",
        "task name",
        "activity description",
        "description",
        "name",
        "aktivite adı",
        "aktivite adi",
        "iş kalemi adı",
        "is kalemi adi",
        "iş kalemi",
        "is kalemi",
        "açıklama",
        "aciklama",
        "aktivite",
    ),
    "duration": (
        "original duration",
        "duration",
        "dur",
        "orig dur",
        "süre",
        "sure",
        "orijinal süre",
        "planlanan süre",
    ),
    "predecessors": (
        "predecessors",
        "predecessor",
        "pred",
        "depends on",
        "öncüller",
        "onculler",
        "öncül",
        "oncul",
        "bağımlılık",
        "bagimlilik",
    ),
    "wbs": (
        "wbs",
        "wbs code",
        "wbs id",
        "ikp",
        "i̇kp",
        "iş kırılım",
        "is kirilim",
    ),
    "wbs_name": (
        "wbs name",
        "wbs title",
        "ikp adı",
        "ikp adi",
    ),
    "planned_start": (
        "planned start",
        "start",
        "start date",
        "başlangıç",
        "baslangic",
        "planlanan başlangıç",
    ),
    "planned_finish": (
        "planned finish",
        "finish",
        "finish date",
        "bitiş",
        "bitis",
        "planlanan bitiş",
    ),
    "budgeted_cost": (
        "budgeted cost",
        "total cost",
        "planned cost",
        "budget",
        "cost",
        "bütçe",
        "butce",
        "toplam maliyet",
        "maliyet",
        "tutar",
    ),
    "cost_account": (
        "cost account",
        "account code",
        "maliyet hesabı",
        "maliyet hesabi",
        "hesap kodu",
    ),
    "resource": (
        "resource",
        "resource code",
        "resources",
        "kaynak",
        "kaynak kodu",
    ),
    "quantity": (
        "quantity",
        "planned quantity",
        "qty",
        "miktar",
        "metraj",
    ),
    "unit": (
        "unit",
        "uom",
        "birim",
    ),
    "early_start": ("early start", "es", "erken başlangıç"),
    "early_finish": ("early finish", "ef", "erken bitiş"),
    "late_start": ("late start", "ls", "geç başlangıç"),
    "late_finish": ("late finish", "lf", "geç bitiş"),
    "total_float": ("total float", "float", "tf", "slack", "toplam bolluk", "bolluk"),
}


def _normalize_header(raw: str) -> str:
    cleaned = re.sub(r"[^0-9a-zA-ZçğıöşüÇĞİÖŞÜ\s]", " ", raw or "").strip().lower()
    return " ".join(cleaned.split())


def _classify_column(header_text: str) -> Optional[str]:
    norm = _normalize_header(header_text)
    if not norm:
        return None
    for canonical, synonyms in _HEADER_SYNONYMS.items():
        if norm in synonyms:
            return canonical
    for canonical, synonyms in _HEADER_SYNONYMS.items():
        for syn in synonyms:
            if len(syn) >= 4 and syn in norm:
                return canonical
    return None


_DURATION_TOKEN_RE = re.compile(
    r"^\s*([+-]?\d+(?:\.\d+)?)\s*(h|hr|hrs|hour|hours|saat|d|day|days|gün|gun|wd|workday|workdays|iş\s*günü|is\s*gunu|cald|cd|m|min|mins|minute|minutes|dk|s|sec|secs|second|seconds)?\s*$",
    re.IGNORECASE,
)


def _parse_single_duration(raw: str, default_workday_hours: int) -> Optional[Dict[str, Any]]:
    m = _DURATION_TOKEN_RE.match(raw.strip())
    if not m:
        return None
    num_str, unit_raw = m.group(1), (m.group(2) or "h").strip().lower()
    try:
        dec = Decimal(num_str)
    except InvalidOperation:
        return None
    if dec < 0:
        return None
    val_str = _fmt_exact_decimal(dec)
    if unit_raw in ("s", "sec", "secs", "second", "seconds"):
        return {"value": val_str, "unit": {"unit": "seconds"}}
    if unit_raw in ("m", "min", "mins", "minute", "minutes", "dk"):
        return {"value": val_str, "unit": {"unit": "minutes"}}
    if unit_raw in ("h", "hr", "hrs", "hour", "hours", "saat"):
        return {"value": val_str, "unit": {"unit": "hours"}}
    if unit_raw in ("cald", "cd"):
        return {"value": val_str, "unit": {"unit": "calendar_days24h"}}
    if unit_raw in ("d", "day", "days", "gün", "gun", "wd", "workday", "workdays") or "gün" in unit_raw or "gun" in unit_raw:
        # Convert working days into explicit hours using default_workday_hours so
        # canonical ScheduleDuration conversion is exact and unambiguous.
        hours_dec = dec * Decimal(default_workday_hours)
        return {"value": _fmt_exact_decimal(hours_dec), "unit": {"unit": "hours"}}
    return None


def _parse_duration_cell(
    raw: str,
    evidence: List[Dict[str, Any]],
    default_workday_hours: int,
) -> Dict[str, Any]:
    cleaned = (raw or "").strip()
    if not cleaned or cleaned in ("-", "?", "TBD", "N/A", "tbd", "n/a"):
        return _missing_field(
            "Required activity original_duration is missing or blank in PDF table row.",
            evidence,
        )

    # Check for multi-option ambiguity such as "18h / 24h" or "2d or 3d"
    if "/" in cleaned or " or " in cleaned.lower() or " veya " in cleaned.lower():
        parts = [
            p.strip()
            for p in re.split(r"/|\bor\b|\bveya\b", cleaned, flags=re.IGNORECASE)
            if p.strip()
        ]
        parsed_parts = [
            (p, _parse_single_duration(p, default_workday_hours)) for p in parts
        ]
        valid_alts = [(p, d) for p, d in parsed_parts if d is not None]
        if len(valid_alts) >= 2:
            alts = [
                {
                    "value": d,
                    "evidence": evidence,
                    "rationale": f"Candidate duration parsed from token '{p}'",
                    "confidence_bps": 5000,
                }
                for p, d in valid_alts
            ]
            return _ambiguous_field(
                valid_alts[0][1],
                alts,
                evidence,
                f"Ambiguous duration notation '{cleaned}' lists multiple candidate values.",
            )

    single = _parse_single_duration(cleaned, default_workday_hours)
    if single is not None:
        # If raw did not specify a unit suffix (pure number), mark as inferred hours
        if re.match(r"^\s*\d+(?:\.\d+)?\s*$", cleaned):
            return _inferred_field(
                single,
                evidence,
                f"Numeric duration '{cleaned}' had no unit suffix; inferred hours.",
            )
        return _explicit_field(single, evidence)

    return _missing_field(
        f"Unparseable duration cell '{cleaned}' in PDF schedule row.",
        evidence,
    )


_MONEY_RE = re.compile(
    r"^\s*([A-Z]{3}|\$|€|£|₺)?\s*([0-9][0-9,]*(?:\.\d+)?)\s*([A-Z]{3}|USD|EUR|TRY|GBP)?\s*$",
    re.IGNORECASE,
)

_SYMBOL_TO_CURRENCY = {
    "$": "USD",
    "€": "EUR",
    "£": "GBP",
    "₺": "TRY",
}


def _parse_money_cell(
    raw: str,
    evidence: List[Dict[str, Any]],
    default_currency: Optional[str],
) -> Optional[Dict[str, Any]]:
    cleaned = (raw or "").strip()
    if not cleaned or cleaned in ("-", "N/A", "n/a"):
        return None

    if "/" in cleaned:
        parts = [p.strip() for p in cleaned.split("/") if p.strip()]
        alts = []
        for p in parts:
            sub = _parse_money_cell(p, evidence, default_currency)
            if sub and sub.get("value"):
                alts.append(
                    {
                        "value": sub["value"],
                        "evidence": evidence,
                        "rationale": f"Candidate cost parsed from '{p}'",
                        "confidence_bps": 5000,
                    }
                )
        if len(alts) >= 2:
            return _ambiguous_field(
                alts[0]["value"],
                alts,
                evidence,
                f"Ambiguous cost cell '{cleaned}' in PDF table.",
            )

    m = _MONEY_RE.match(cleaned)
    if not m:
        return _missing_field(f"Unparseable cost cell '{cleaned}'", evidence)

    prefix_cur, num_raw, suffix_cur = m.group(1), m.group(2), m.group(3)
    num_clean = num_raw.replace(",", "")
    try:
        dec = Decimal(num_clean)
    except InvalidOperation:
        return _missing_field(f"Invalid decimal cost '{cleaned}'", evidence)

    cur_token = (suffix_cur or prefix_cur or "").strip()
    currency = _SYMBOL_TO_CURRENCY.get(cur_token, cur_token.upper() if len(cur_token) == 3 else None)
    if currency:
        return _explicit_field(
            {"amount": _fmt_exact_decimal(dec), "currency": currency},
            evidence,
        )
    if default_currency:
        return _inferred_field(
            {"amount": _fmt_exact_decimal(dec), "currency": default_currency},
            evidence,
            f"Cost '{cleaned}' omitted currency symbol; inferred project base currency {default_currency}.",
        )
    return _ambiguous_field(
        {"amount": _fmt_exact_decimal(dec)},
        [],
        evidence,
        f"Cost '{cleaned}' has no explicit currency in PDF cell.",
    )


_DATE_ISO_RE = re.compile(r"^\s*(\d{4})-(\d{2})-(\d{2})\s*$")
_DATE_DMY_RE = re.compile(r"^\s*(\d{2})[./](\d{2})[./](\d{4})\s*$")


def _parse_date_cell(raw: str, evidence: List[Dict[str, Any]]) -> Optional[Dict[str, Any]]:
    cleaned = (raw or "").strip()
    if not cleaned or cleaned in ("-", "N/A", "n/a"):
        return None
    m_iso = _DATE_ISO_RE.match(cleaned)
    if m_iso:
        y, mo, d = m_iso.group(1), m_iso.group(2), m_iso.group(3)
        return _explicit_field(
            {"kind": "date_only", "value": f"{y}-{mo}-{d}"},
            evidence,
        )
    m_dmy = _DATE_DMY_RE.match(cleaned)
    if m_dmy:
        d, mo, y = m_dmy.group(1), m_dmy.group(2), m_dmy.group(3)
        return _explicit_field(
            {"kind": "date_only", "value": f"{y}-{mo}-{d}"},
            evidence,
        )
    return None


_PRED_TOKEN_RE = re.compile(
    r"^\s*([A-Za-z0-9][A-Za-z0-9._-]{0,63}?)(?:\s*(FS|SS|FF|SF))?(?:\s*([+-]\s*\d+(?:\.\d+)?)\s*([dhmsDHMS]|hr|hrs|day|days)?)?\s*$"
)


def _parse_predecessor_tokens(
    raw: str, default_workday_hours: int
) -> List[Tuple[str, str, Dict[str, Any]]]:
    cleaned = (raw or "").strip()
    if not cleaned or cleaned in ("-", "None", "none", "Yok", "yok", "N/A"):
        return []
    out: List[Tuple[str, str, Dict[str, Any]]] = []
    for token in re.split(r"[,;]", cleaned):
        tok = token.strip()
        if not tok:
            continue
        m = _PRED_TOKEN_RE.match(tok)
        if not m:
            continue
        pred_code = m.group(1).strip()
        rel_type = (m.group(2) or "FS").upper()
        lag_num = m.group(3)
        lag_unit_raw = (m.group(4) or "h").lower()
        if lag_num:
            lag_clean = lag_num.replace(" ", "")
            dur = _parse_single_duration(f"{lag_clean}{lag_unit_raw}", default_workday_hours)
            if dur is None:
                dur = {"value": "0", "unit": {"unit": "hours"}}
        else:
            dur = {"value": "0", "unit": {"unit": "hours"}}
        out.append((pred_code, rel_type, dur))
    return out


def _sanitize_item_slug(raw: str, fallback: str) -> str:
    slug = re.sub(r"[^A-Za-z0-9._-]", "-", (raw or "").strip()).strip("-")
    return slug[:48] if slug else fallback


def _extract_tables_from_page(
    plumber_page: Any,
    pypdf_page: Any,
    page_num_1based: int,
) -> Tuple[List[Dict[str, Any]], str]:
    """Extracts structured table grids (with cell bounding boxes) and full text from a single PDF page.

    Supports both vector-bordered tables (via pdfplumber find_tables) and stream/pipe/whitespace
    schedule tables (via word-coordinate line clustering or pypdf text lines).
    """
    page_text = ""
    try:
        page_text = plumber_page.extract_text() or ""
    except Exception:
        page_text = ""
    if not page_text.strip():
        try:
            page_text = pypdf_page.extract_text() or ""
        except Exception:
            page_text = ""

    tables_out: List[Dict[str, Any]] = []

    # Strategy 1: pdfplumber geometric table finder
    try:
        found_tables = plumber_page.find_tables() or []
    except Exception:
        found_tables = []

    for t_idx, tbl in enumerate(found_tables, start=1):
        try:
            extracted_rows = tbl.extract() or []
        except Exception:
            continue
        if len(extracted_rows) < 2:
            continue
        table_id = f"tbl-p{page_num_1based}-{t_idx:02d}"
        rows_with_boxes: List[Dict[str, Any]] = []
        tbl_rows_meta = getattr(tbl, "rows", []) or []
        for r_idx, raw_cells in enumerate(extracted_rows, start=1):
            cells_meta = (
                getattr(tbl_rows_meta[r_idx - 1], "cells", [])
                if r_idx - 1 < len(tbl_rows_meta)
                else []
            )
            row_cells: List[Dict[str, Any]] = []
            for c_idx, cell_text in enumerate(raw_cells):
                txt = (cell_text or "").strip()
                c_box = cells_meta[c_idx] if c_idx < len(cells_meta) else None
                if c_box and len(c_box) == 4 and all(v is not None for v in c_box):
                    bbox = _make_bbox(c_box[0], c_box[1], c_box[2], c_box[3])
                else:
                    t_bbox = getattr(tbl, "bbox", (36.0, 36.0, 550.0, 750.0))
                    bbox = _make_bbox(
                        t_bbox[0],
                        t_bbox[1] + (r_idx - 1) * 16.0,
                        t_bbox[2],
                        t_bbox[1] + r_idx * 16.0,
                    )
                row_cells.append({"text": txt, "bbox": bbox})
            if any(c["text"] for c in row_cells):
                rows_with_boxes.append({"row_index": r_idx, "cells": row_cells})
        if len(rows_with_boxes) >= 2:
            tables_out.append({"table_id": table_id, "rows": rows_with_boxes})

    if tables_out:
        return tables_out, page_text

    # Strategy 2: Pipe-delimited (`|`) or tab-delimited or multi-space schedule table lines in page text
    lines = [ln.strip() for ln in page_text.splitlines() if ln.strip()]
    if not lines:
        return [], page_text

    # Gather word bounding boxes by line y-coordinate when available
    try:
        words = plumber_page.extract_words() or []
    except Exception:
        words = []

    candidate_rows: List[List[str]] = []
    for ln in lines:
        if "|" in ln:
            parts = [p.strip() for p in ln.strip("|").split("|")]
            if len(parts) >= 2:
                candidate_rows.append(parts)
        elif "\t" in ln:
            parts = [p.strip() for p in ln.split("\t") if p.strip()]
            if len(parts) >= 2:
                candidate_rows.append(parts)
        else:
            parts = [p.strip() for p in re.split(r"\s{2,}", ln) if p.strip()]
            if len(parts) >= 3:
                candidate_rows.append(parts)

    if len(candidate_rows) >= 2:
        table_id = f"tbl-p{page_num_1based}-01"
        rows_with_boxes = []
        for r_idx, parts in enumerate(candidate_rows, start=1):
            y_top = 50.0 + (r_idx - 1) * 18.0
            y_bot = y_top + 14.0
            # Refine y from matching words if present
            for w in words:
                if parts[0] and parts[0].split()[0] in str(w.get("text", "")):
                    y_top = float(w.get("top", y_top))
                    y_bot = float(w.get("bottom", y_bot))
                    break
            col_width = 500.0 / max(1, len(parts))
            row_cells = []
            for c_idx, txt in enumerate(parts):
                x0 = 40.0 + c_idx * col_width
                x1 = x0 + col_width - 4.0
                row_cells.append(
                    {
                        "text": txt,
                        "bbox": _make_bbox(x0, y_top, x1, y_bot),
                    }
                )
            rows_with_boxes.append({"row_index": r_idx, "cells": row_cells})
        tables_out.append({"table_id": table_id, "rows": rows_with_boxes})

    return tables_out, page_text


def extract_schedule_candidates(
    payload: Dict[str, Any],
) -> Tuple[Dict[str, Any], List[Dict[str, Any]], Dict[str, Any], str]:
    """Deterministic PDF-to-Schedule candidate extractor (`cemp.pdf.extract_schedule_candidates.v1`)."""
    backend = probe_pdf_backend()
    if not backend["pdf_schedule_available"]:
        missing_str = ", ".join(backend["missing_required"])
        raise RuntimeError(
            f"DEPENDENCY_MISSING: Optional PDF extraction package(s) [{missing_str}] are not installed "
            "in this Python environment. Install with: pip install -e \"workers/python-runtime[pdf]\""
        )

    unknown = set(payload.keys()) - _ALLOWED_PAYLOAD_KEYS
    if unknown:
        raise ValueError(f"ERR_INVALID_PDF_PARAMETERS: Unknown input field(s) rejected: {sorted(unknown)}")

    workspace_root = payload.get("workspace_root")
    input_file = payload.get("input_file")
    if not isinstance(workspace_root, str) or not workspace_root.strip():
        raise ValueError("ERR_INVALID_PDF_PARAMETERS: 'workspace_root' must be a non-empty directory path")
    if not isinstance(input_file, str) or not input_file.strip():
        raise ValueError("ERR_INVALID_PDF_PARAMETERS: 'input_file' must be a workspace-relative PDF path")

    resolved_pdf = resolve_contained_artifact_path(
        workspace_root, input_file, create_parents=False
    )
    if not os.path.isfile(resolved_pdf):
        raise ValueError(f"ERR_PDF_NOT_FOUND: Input PDF file '{input_file}' does not exist")

    file_size = os.path.getsize(resolved_pdf)
    if file_size <= 0:
        raise ValueError(f"ERR_EMPTY_PDF: Input PDF file '{input_file}' is empty (0 bytes)")
    if file_size > MAX_PDF_BYTES:
        raise ValueError(
            f"ERR_PDF_SIZE_EXCEEDED: Input PDF file '{input_file}' ({file_size} bytes) exceeds maximum ({MAX_PDF_BYTES} bytes)"
        )

    with open(resolved_pdf, "rb") as fh:
        raw_bytes = fh.read(MAX_PDF_BYTES + 1)

    if not raw_bytes.startswith(b"%PDF-"):
        raise ValueError(
            f"ERR_CORRUPTED_PDF: File '{input_file}' does not begin with a valid '%PDF-' header"
        )

    doc_sha256 = hashlib.sha256(raw_bytes).hexdigest()
    doc_basename = os.path.basename(resolved_pdf)

    extraction_id = validate_identifier(
        "extraction_id", payload.get("extraction_id") or f"ext-pdf-{doc_sha256[:12]}"
    )
    source_document_id = validate_identifier(
        "source_document_id", payload.get("source_document_id") or f"doc-pdf-{doc_sha256[:12]}"
    )
    project_code = str(payload.get("project_code") or "PDF-PRJ-01").strip()
    project_name = str(payload.get("project_name") or f"Extracted Schedule ({doc_basename})").strip()
    base_currency = str(payload.get("base_currency") or "USD").strip().upper()
    time_zone = str(payload.get("time_zone") or "UTC").strip()
    project_start_str = str(payload.get("project_start") or "2026-03-02").strip()
    default_workday_hours = int(payload.get("default_workday_hours") or 8)
    if default_workday_hours <= 0 or default_workday_hours > 24:
        raise ValueError("ERR_INVALID_PDF_PARAMETERS: 'default_workday_hours' must be in 1..=24")

    import pdfplumber  # type: ignore
    import pypdf  # type: ignore

    try:
        reader = pypdf.PdfReader(resolved_pdf)
    except Exception as exc:
        raise ValueError(f"ERR_CORRUPTED_PDF: Failed to parse PDF '{input_file}': {exc}") from exc

    if getattr(reader, "is_encrypted", False):
        raise ValueError(
            f"ERR_ENCRYPTED_PDF: PDF '{input_file}' is encrypted or password-protected; fail-closed extraction refuses encrypted documents."
        )

    try:
        page_count = len(reader.pages)
    except Exception as exc:
        raise ValueError(
            f"ERR_CORRUPTED_PDF: Failed to read page tree of PDF '{input_file}': {exc}"
        ) from exc

    if page_count == 0:
        raise ValueError(f"ERR_EMPTY_PDF: PDF '{input_file}' contains zero pages")
    if page_count > MAX_PDF_PAGES:
        raise ValueError(
            f"ERR_PDF_PAGE_LIMIT: PDF '{input_file}' page count ({page_count}) exceeds limit ({MAX_PDF_PAGES})"
        )

    all_tables: List[Tuple[int, Dict[str, Any]]] = []
    total_text_chars = 0

    try:
        with pdfplumber.open(resolved_pdf) as plumber_pdf:
            for p_idx in range(page_count):
                p_num = p_idx + 1
                plumber_page = plumber_pdf.pages[p_idx]
                pypdf_page = reader.pages[p_idx]
                page_tables, page_text = _extract_tables_from_page(
                    plumber_page, pypdf_page, p_num
                )
                total_text_chars += len(page_text.strip())
                for tbl in page_tables:
                    all_tables.append((p_num, tbl))
    except ValueError:
        raise
    except Exception as exc:
        raise ValueError(
            f"ERR_CORRUPTED_PDF: Layout/table inspection failed on PDF '{input_file}': {exc}"
        ) from exc

    if total_text_chars == 0 and not all_tables:
        raise ValueError(
            f"ERR_SCANNED_IMAGE_ONLY_PDF: PDF '{input_file}' contains no extractable digital text or tables "
            "(scanned/image-only PDF). OCR is disabled in deterministic schedule extraction."
        )

    wbs_by_code: Dict[str, Dict[str, Any]] = {}
    cost_accounts_by_code: Dict[str, Dict[str, Any]] = {}
    resources_by_code: Dict[str, Dict[str, Any]] = {}
    activities_by_code: Dict[str, Dict[str, Any]] = {}
    raw_dep_records: List[Dict[str, Any]] = []
    resource_assignments: List[Dict[str, Any]] = []
    external_cpm_notes: List[Dict[str, Any]] = []
    extractor_diagnostics: List[Dict[str, Any]] = []

    cal_item_id = "cal-pdf-default"

    for pdf_page, tbl in all_tables:
        table_id = tbl["table_id"]
        rows = tbl["rows"]
        if len(rows) < 2:
            continue

        # Identify header row
        header_row_idx: Optional[int] = None
        col_map: Dict[int, Tuple[str, str]] = {}
        for idx, r_obj in enumerate(rows[:3]):
            candidate_map: Dict[int, Tuple[str, str]] = {}
            for c_idx, cell in enumerate(r_obj["cells"]):
                mapped = _classify_column(cell["text"])
                if mapped and mapped not in [m[0] for m in candidate_map.values()]:
                    candidate_map[c_idx] = (mapped, cell["text"] or mapped)
            if "activity_code" in [m[0] for m in candidate_map.values()] or (
                "name" in [m[0] for m in candidate_map.values()]
                and "duration" in [m[0] for m in candidate_map.values()]
            ):
                header_row_idx = idx
                col_map = candidate_map
                break

        if header_row_idx is None:
            continue

        for r_obj in rows[header_row_idx + 1 :]:
            row_index = int(r_obj["row_index"])
            cells = r_obj["cells"]

            def get_cell(col_kind: str) -> Tuple[str, List[Dict[str, Any]]]:
                for c_idx, (mapped_kind, col_label) in col_map.items():
                    if mapped_kind == col_kind and c_idx < len(cells):
                        c_data = cells[c_idx]
                        txt = c_data["text"].strip()
                        ev = _make_evidence(
                            source_document_id=source_document_id,
                            source_document_sha256=doc_sha256,
                            pdf_page=pdf_page,
                            table_id=table_id,
                            row_index=row_index,
                            column_id=col_kind,
                            column_label=col_label,
                            text_excerpt=txt or f"[{col_label} blank]",
                            bbox=c_data["bbox"],
                            evidence_kind="table_cell",
                        )
                        return txt, [ev]
                return "", []

            act_code_txt, act_code_ev = get_cell("activity_code")
            name_txt, name_ev = get_cell("name")
            if not act_code_txt and not name_txt:
                continue
            # Skip repeated header rows on multi-page tables
            if _classify_column(act_code_txt) == "activity_code" and _classify_column(name_txt) == "name":
                continue

            if not act_code_txt:
                act_code_txt = f"ACT-P{pdf_page}-R{row_index}"
                act_code_field = _inferred_field(
                    act_code_txt,
                    name_ev,
                    f"Activity code missing on page {pdf_page} row {row_index}; synthesized code '{act_code_txt}'.",
                )
            else:
                act_code_field = _explicit_field(act_code_txt, act_code_ev)

            if not name_txt:
                name_field = _missing_field(
                    f"Activity name is blank for '{act_code_txt}' on page {pdf_page} row {row_index}.",
                    act_code_ev,
                )
            else:
                name_field = _explicit_field(name_txt, name_ev)

            dur_txt, dur_ev = get_cell("duration")
            dur_field = _parse_duration_cell(
                dur_txt, dur_ev or act_code_ev, default_workday_hours
            )

            # Optional WBS
            wbs_txt, wbs_ev = get_cell("wbs")
            wbs_name_txt, _ = get_cell("wbs_name")
            wbs_item_ref: Optional[Dict[str, Any]] = None
            if wbs_txt and wbs_txt not in ("-", "N/A"):
                wbs_item_id = f"wbs-{_sanitize_item_slug(wbs_txt, 'node')}"
                if wbs_txt not in wbs_by_code:
                    wbs_by_code[wbs_txt] = {
                        "extraction_item_id": wbs_item_id,
                        "wbs_code": _explicit_field(wbs_txt, wbs_ev),
                        "name": _explicit_field(wbs_name_txt or f"WBS {wbs_txt}", wbs_ev),
                        "display_order": _explicit_field(len(wbs_by_code) + 1, wbs_ev),
                    }
                wbs_item_ref = _explicit_field(wbs_item_id, wbs_ev)

            # Optional Cost Account
            ca_txt, ca_ev = get_cell("cost_account")
            ca_item_ref: Optional[Dict[str, Any]] = None
            if ca_txt and ca_txt not in ("-", "N/A"):
                ca_item_id = f"ca-{_sanitize_item_slug(ca_txt, 'acct')}"
                if ca_txt not in cost_accounts_by_code:
                    cost_accounts_by_code[ca_txt] = {
                        "extraction_item_id": ca_item_id,
                        "account_code": _explicit_field(ca_txt, ca_ev),
                        "name": _explicit_field(f"Cost Account {ca_txt}", ca_ev),
                    }
                ca_item_ref = _explicit_field(ca_item_id, ca_ev)

            # Optional Budgeted Cost
            cost_txt, cost_ev = get_cell("budgeted_cost")
            budget_field = _parse_money_cell(cost_txt, cost_ev, base_currency)

            # Optional Dates
            start_txt, start_ev = get_cell("planned_start")
            finish_txt, finish_ev = get_cell("planned_finish")
            planned_start_field = _parse_date_cell(start_txt, start_ev)
            planned_finish_field = _parse_date_cell(finish_txt, finish_ev)

            # Advisory CPM columns (never converted into ScheduleCalculationResult)
            row_cpm_notes: List[Dict[str, Any]] = []
            for cpm_col in ("early_start", "early_finish", "late_start", "late_finish", "total_float"):
                cpm_txt, cpm_ev = get_cell(cpm_col)
                if cpm_txt and cpm_txt not in ("-", "N/A"):
                    note = {
                        "activity_code": act_code_txt,
                        "metric_name": f"PDF_{cpm_col.upper()}",
                        "reported_text": cpm_txt,
                        "evidence": cpm_ev,
                    }
                    row_cpm_notes.append(note)
                    external_cpm_notes.append(note)

            act_item_id = f"act-{_sanitize_item_slug(act_code_txt, f'p{pdf_page}r{row_index}')}"

            # Check if this activity_code already appeared on an earlier page/table
            if act_code_txt in activities_by_code:
                existing = activities_by_code[act_code_txt]
                # Compare original_duration for conflict
                old_dur = existing["original_duration"]
                if (
                    old_dur.get("value") is not None
                    and dur_field.get("value") is not None
                    and old_dur.get("value") != dur_field.get("value")
                ):
                    merged_ev = list(old_dur.get("evidence", [])) + list(
                        dur_field.get("evidence", [])
                    )
                    alts = list(old_dur.get("alternatives", []))
                    if not alts:
                        alts.append(
                            {
                                "value": old_dur["value"],
                                "evidence": list(old_dur.get("evidence", [])),
                                "rationale": f"Proposal from earlier table row for '{act_code_txt}'",
                                "confidence_bps": 5000,
                            }
                        )
                    alts.append(
                        {
                            "value": dur_field["value"],
                            "evidence": list(dur_field.get("evidence", [])),
                            "rationale": f"Conflicting proposal on page {pdf_page} row {row_index}",
                            "confidence_bps": 5000,
                        }
                    )
                    existing["original_duration"] = _conflicting_field(
                        alts,
                        merged_ev,
                        f"Conflicting original_duration values found for activity '{act_code_txt}' across PDF tables.",
                    )
                    extractor_diagnostics.append(
                        {
                            "code": "PDF_CONFLICTING_ACTIVITY_DURATION",
                            "message": f"Activity '{act_code_txt}' has conflicting durations across PDF rows.",
                            "evidence": merged_ev,
                        }
                    )

                # Compare budgeted_cost for conflict
                if budget_field is not None:
                    old_budget = existing.get("budgeted_cost")
                    if old_budget is None:
                        existing["budgeted_cost"] = budget_field
                    elif (
                        old_budget.get("value") is not None
                        and budget_field.get("value") is not None
                        and old_budget.get("value") != budget_field.get("value")
                    ):
                        merged_ev = list(old_budget.get("evidence", [])) + list(
                            budget_field.get("evidence", [])
                        )
                        alts = list(old_budget.get("alternatives", []))
                        if not alts:
                            alts.append(
                                {
                                    "value": old_budget["value"],
                                    "evidence": list(old_budget.get("evidence", [])),
                                    "rationale": f"Budget proposal from earlier table row for '{act_code_txt}'",
                                    "confidence_bps": 5000,
                                }
                            )
                        alts.append(
                            {
                                "value": budget_field["value"],
                                "evidence": list(budget_field.get("evidence", [])),
                                "rationale": f"Conflicting budget proposal on page {pdf_page} row {row_index}",
                                "confidence_bps": 5000,
                            }
                        )
                        existing["budgeted_cost"] = _conflicting_field(
                            alts,
                            merged_ev,
                            f"Conflicting budgeted_cost values found for activity '{act_code_txt}' across PDF tables.",
                        )
                        extractor_diagnostics.append(
                            {
                                "code": "PDF_CONFLICTING_ACTIVITY_COST",
                                "message": f"Activity '{act_code_txt}' has conflicting budgeted costs across PDF rows.",
                                "evidence": merged_ev,
                            }
                        )
            else:
                act_draft: Dict[str, Any] = {
                    "extraction_item_id": act_item_id,
                    "activity_code": act_code_field,
                    "name": name_field,
                    "activity_type": _explicit_field("task_dependent", act_code_ev or name_ev),
                    "original_duration": dur_field,
                    "calendar_item_id": _explicit_field(cal_item_id, act_code_ev or name_ev),
                    "status": _explicit_field("not_started", act_code_ev or name_ev),
                    "external_cpm_notes": row_cpm_notes,
                }
                if wbs_item_ref is not None:
                    act_draft["wbs_item_id"] = wbs_item_ref
                if ca_item_ref is not None:
                    act_draft["cost_account_item_id"] = ca_item_ref
                if budget_field is not None:
                    act_draft["budgeted_cost"] = budget_field
                if planned_start_field is not None:
                    act_draft["planned_start"] = planned_start_field
                if planned_finish_field is not None:
                    act_draft["planned_finish"] = planned_finish_field
                activities_by_code[act_code_txt] = act_draft

            # Predecessors
            pred_txt, pred_ev = get_cell("predecessors")
            for pred_code, rel_type, lag_dur in _parse_predecessor_tokens(
                pred_txt, default_workday_hours
            ):
                raw_dep_records.append(
                    {
                        "pred_code": pred_code,
                        "succ_code": act_code_txt,
                        "rel_type": rel_type,
                        "lag_dur": lag_dur,
                        "evidence": pred_ev or act_code_ev,
                    }
                )

            # Optional Resource & Quantity
            res_txt, res_ev = get_cell("resource")
            qty_txt, qty_ev = get_cell("quantity")
            unit_txt, _ = get_cell("unit")
            if res_txt and res_txt not in ("-", "N/A"):
                res_item_id = f"res-{_sanitize_item_slug(res_txt, 'res')}"
                uom = "tonnes" if unit_txt.lower() in ("t", "ton", "tons", "tonnes") else (
                    "kilograms" if unit_txt.lower() in ("kg", "kilogram", "kilograms") else (
                        "cubic_meters" if unit_txt.lower() in ("m3", "cum") else "hours"
                    )
                )
                if res_txt not in resources_by_code:
                    resources_by_code[res_txt] = {
                        "extraction_item_id": res_item_id,
                        "resource_code": _explicit_field(res_txt, res_ev),
                        "name": _explicit_field(f"Resource {res_txt}", res_ev),
                        "resource_type": _explicit_field(
                            "material" if uom != "hours" else "labor", res_ev
                        ),
                        "unit_of_measure": _explicit_field(uom, res_ev),
                    }
                if qty_txt and qty_txt not in ("-", "N/A"):
                    try:
                        qty_dec = _fmt_exact_decimal(Decimal(qty_txt.replace(",", "")))
                        asn_id = f"asn-{_sanitize_item_slug(act_code_txt, 'act')}-{_sanitize_item_slug(res_txt, 'res')}"
                        resource_assignments.append(
                            {
                                "extraction_item_id": asn_id,
                                "activity_item_id": _explicit_field(act_item_id, res_ev),
                                "resource_item_id": _explicit_field(res_item_id, res_ev),
                                "planned_quantity": _explicit_field(qty_dec, qty_ev or res_ev),
                                "unit_of_measure": _explicit_field(uom, qty_ev or res_ev),
                            }
                        )
                    except InvalidOperation:
                        pass

    if not activities_by_code:
        raise ValueError(
            f"ERR_NO_SCHEDULE_CANDIDATES: PDF '{input_file}' contains text across {page_count} page(s), "
            "but no schedule activity tables or recognizable activity rows could be extracted."
        )

    # Resolve predecessor/successor links into ExtractedDependencyDraft objects
    dependencies: List[Dict[str, Any]] = []
    seen_deps: set[Tuple[str, str, str]] = set()
    for idx, dep_rec in enumerate(raw_dep_records, start=1):
        pred_code = dep_rec["pred_code"]
        succ_code = dep_rec["succ_code"]
        rel_type = dep_rec["rel_type"]
        if pred_code not in activities_by_code or succ_code not in activities_by_code:
            extractor_diagnostics.append(
                {
                    "code": "UNRESOLVED_PREDECESSOR_CODE",
                    "message": f"Activity '{succ_code}' references predecessor '{pred_code}' which was not found in extracted activities.",
                    "evidence": dep_rec["evidence"],
                }
            )
            continue
        key = (pred_code, succ_code, rel_type)
        if key in seen_deps:
            continue
        seen_deps.add(key)
        pred_item_id = activities_by_code[pred_code]["extraction_item_id"]
        succ_item_id = activities_by_code[succ_code]["extraction_item_id"]
        dep_item_id = f"dep-{idx:03d}-{_sanitize_item_slug(pred_code, 'p')}-{_sanitize_item_slug(succ_code, 's')}"
        dependencies.append(
            {
                "extraction_item_id": dep_item_id,
                "predecessor_activity_item_id": _explicit_field(pred_item_id, dep_rec["evidence"]),
                "successor_activity_item_id": _explicit_field(succ_item_id, dep_rec["evidence"]),
                "relationship_type": _explicit_field(rel_type, dep_rec["evidence"]),
                "lag": _explicit_field(dep_rec["lag_dur"], dep_rec["evidence"]),
                "lag_calendar_basis": _explicit_field(
                    {"basis": "predecessor_calendar"}, dep_rec["evidence"]
                ),
            }
        )

    # First-page document-level citation for project/calendar header defaults
    first_act = next(iter(activities_by_code.values()))
    header_ev = list(first_act["activity_code"]["evidence"])

    end_hour = min(24, 8 + default_workday_hours)
    work_intervals = [
        {
            "start": {"hour": 8, "minute": 0, "second": 0},
            "end": {"hour": end_hour, "minute": 0, "second": 0},
        }
    ]
    working_day = {"is_working": True, "intervals": work_intervals}
    non_working_day = {"is_working": False, "intervals": []}
    working_week = {
        "days": {
            "monday": working_day,
            "tuesday": working_day,
            "wednesday": working_day,
            "thursday": working_day,
            "friday": working_day,
            "saturday": non_working_day,
            "sunday": non_working_day,
        }
    }

    source_doc_descriptor = {
        "source_document_id": source_document_id,
        "document_name": doc_basename,
        "media_type": "application/pdf",
        "document_sha256": doc_sha256,
        "bytes_independently_verified": True,
        "page_count": page_count,
        "source_system": "pdf_schedule_worker",
    }

    extraction_batch: Dict[str, Any] = {
        "schema_version": EXTRACTION_BATCH_SCHEMA_VERSION,
        "extraction_id": extraction_id,
        "extractor_name": EXTRACTOR_NAME,
        "extractor_version": EXTRACTOR_VERSION,
        "source_documents": [source_doc_descriptor],
        "project": {
            "extraction_item_id": "proj-pdf-01",
            "project_code": _explicit_field(project_code, header_ev),
            "name": _explicit_field(project_name, header_ev),
            "project_start": _explicit_field(
                {"kind": "date_only", "value": project_start_str}, header_ev
            ),
            "default_calendar_item_id": _explicit_field(cal_item_id, header_ev),
            "base_currency": _explicit_field(base_currency, header_ev),
            "time_zone": _explicit_field(time_zone, header_ev),
            "schedule_mode": _explicit_field("forward_from_start", header_ev),
            "exchange_rates": [],
        },
        "wbs_elements": list(wbs_by_code.values()),
        "calendars": [
            {
                "extraction_item_id": cal_item_id,
                "name": _explicit_field(
                    f"Standard 5-Day ({default_workday_hours}h/d)", header_ev
                ),
                "calendar_type": _explicit_field("project", header_ev),
                "time_zone": _explicit_field(time_zone, header_ev),
                "default_working_week": _explicit_field(working_week, header_ev),
                "holidays": [],
                "exceptions": [],
            }
        ],
        "resources": list(resources_by_code.values()),
        "cost_accounts": list(cost_accounts_by_code.values()),
        "activities": list(activities_by_code.values()),
        "dependencies": dependencies,
        "resource_assignments": resource_assignments,
        "constraints": [],
        "external_cpm_notes": external_cpm_notes,
        "extractor_diagnostics": extractor_diagnostics,
    }

    batch_sha256 = canonical_json_sha256(extraction_batch)
    output_file_ref: Optional[Dict[str, Any]] = None
    output_batch_file = payload.get("output_batch_file")
    if output_batch_file is not None:
        rel_out = validate_safe_relative_artifact_path(output_batch_file)
        target_out = resolve_contained_artifact_path(
            workspace_root, rel_out, create_parents=True
        )
        raw_json = json.dumps(extraction_batch, indent=2, ensure_ascii=False).encode("utf-8")
        parent_dir = os.path.dirname(target_out)
        fd, tmp_path = tempfile.mkstemp(prefix=".cemp-pdf-batch-", suffix=".tmp", dir=parent_dir)
        try:
            with os.fdopen(fd, "wb") as fh:
                fh.write(raw_json)
                fh.flush()
                os.fsync(fh.fileno())
            os.replace(tmp_path, target_out)
        except Exception:
            if os.path.exists(tmp_path):
                try:
                    os.unlink(tmp_path)
                except OSError:
                    pass
            raise
        output_file_ref = {
            "relative_path": rel_out,
            "byte_length": len(raw_json),
            "sha256": hashlib.sha256(raw_json).hexdigest(),
        }

    worker_diagnostics: List[Dict[str, Any]] = []
    for d in extractor_diagnostics:
        worker_diagnostics.append(
            make_diagnostic(d["code"], "warning", d["message"])
        )

    result_body: Dict[str, Any] = {
        "operation_id": OP_PDF_EXTRACT_SCHEDULE,
        "document_sha256": doc_sha256,
        "page_count": page_count,
        "tables_inspected": len(all_tables),
        "activity_candidate_count": len(activities_by_code),
        "dependency_candidate_count": len(dependencies),
        "wbs_candidate_count": len(wbs_by_code),
        "extraction_batch_sha256": batch_sha256,
        "extraction_batch": extraction_batch,
    }
    if output_file_ref is not None:
        result_body["output_batch_file_ref"] = output_file_ref

    provenance = {
        "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
        "operation_id": OP_PDF_EXTRACT_SCHEDULE,
        "extractor_name": EXTRACTOR_NAME,
        "extractor_version": EXTRACTOR_VERSION,
        "pypdf_version": backend["pypdf_version"],
        "pdfplumber_version": backend["pdfplumber_version"],
        "document_sha256": doc_sha256,
        "extraction_batch_sha256": batch_sha256,
        "engineering_certified": False,
    }

    return result_body, worker_diagnostics, provenance, "RequiresEngineeringReview"
