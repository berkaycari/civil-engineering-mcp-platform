"""Trusted static operation registry and worker capability inventory."""

from __future__ import annotations

import platform
import sys
from typing import Any, Callable, Dict, List, Tuple

from . import __version__
from .excel import (
    OP_EXCEL_COM_RECALC_EXPORT,
    OP_EXCEL_INSPECT_AND_PATCH,
    OP_EXCEL_WORKBOOK_AUTHOR,
    author_workbook,
    com_recalculate_and_export,
    inspect_and_patch_workbook,
    probe_excel_backend,
    probe_excel_com_backend,
)
from .parametric import MODEL_ID_RECTANGULAR_SECTION, evaluate_rectangular_section
from .pdf_schedule import (
    OP_PDF_EXTRACT_SCHEDULE,
    extract_schedule_candidates,
    probe_pdf_backend,
)
from .probe import collect_probe_info
from .protocol import (
    DEFAULT_MAX_FRAME_BYTES,
    IPC_PROTOCOL_ID,
    IPC_PROTOCOL_MAJOR,
    IPC_PROTOCOL_MINOR,
    PYTHON_WORKER_PROTOCOL_VERSION,
    current_platform_constraint,
)
from .scientific import (
    OP_BALSA_COUPON_STATS,
    OP_KYH_RESPONSE_ENVELOPE,
    OP_LINEAR_SYSTEM_SOLVE,
    OP_PARAMETER_SENSITIVITY_SWEEP,
    compute_balsa_coupon_stats,
    compute_kyh_response_envelope,
    compute_parameter_sensitivity_sweep,
    probe_scientific_backend,
    solve_linear_system,
)

WORKER_ID_CORE = "cemp-python-core"
WORKER_ID_SCIENTIFIC = "cemp-python-scientific"

OP_RUNTIME_CAPABILITIES = "cemp.runtime.capabilities.v1"
OP_RUNTIME_HEALTH = "cemp.runtime.health.v1"

OperationHandler = Callable[
    [Dict[str, Any]],
    Tuple[Dict[str, Any], List[Dict[str, Any]], Dict[str, Any], str],
]


def _handle_runtime_health(_payload: Dict[str, Any]) -> Tuple[Dict[str, Any], List[Dict[str, Any]], Dict[str, Any], str]:
    probe = collect_probe_info()
    sci = probe_scientific_backend()
    excel = probe_excel_backend()
    excel_com = probe_excel_com_backend()
    result = {
        "healthy": True,
        "python_version": probe["version"],
        "implementation": probe["implementation"],
        "os": probe["os"],
        "arch": probe["arch"],
        "is_venv": probe["is_venv"],
        "isolated_mode": probe["isolated_mode"],
        "scientific_backend": sci,
        "excel_backend": excel,
        "excel_com_backend": excel_com,
    }
    provenance = {
        "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
        "operation_id": OP_RUNTIME_HEALTH,
        "engineering_certified": False,
    }
    return result, [], provenance, "Computed"


def _handle_runtime_capabilities(payload: Dict[str, Any]) -> Tuple[Dict[str, Any], List[Dict[str, Any]], Dict[str, Any], str]:
    worker_id = str(payload.get("worker_id") or WORKER_ID_CORE)
    caps = list_operation_specs(worker_id)
    result = {
        "worker_id": worker_id,
        "operations": caps,
    }
    provenance = {
        "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
        "operation_id": OP_RUNTIME_CAPABILITIES,
        "engineering_certified": False,
    }
    return result, [], provenance, "Computed"


def _all_operation_specs() -> Dict[str, Dict[str, Any]]:
    sci = probe_scientific_backend()
    sci_available = bool(sci["linear_system_available"])
    sci_reason = (
        None
        if sci_available
        else "Optional dependency 'numpy' is missing; install scientific extra to enable."
    )
    pdf = probe_pdf_backend()
    pdf_available = bool(pdf["pdf_schedule_available"])
    pdf_reason = (
        None
        if pdf_available
        else (
            f"Optional PDF package(s) {pdf['missing_required']} are missing; "
            "install with: pip install -e \"workers/python-runtime[pdf]\""
        )
    )
    excel = probe_excel_backend()
    excel_available = bool(excel["openpyxl_available"])
    excel_reason = (
        None
        if excel_available
        else (
            "Optional Excel package 'openpyxl' is missing; "
            "install with: pip install -e \"workers/python-runtime[excel]\""
        )
    )
    excel_com = probe_excel_com_backend()
    excel_com_available = bool(excel_com["excel_com_available"])
    excel_com_reason = None if excel_com_available else excel_com.get("reason")

    return {
        OP_RUNTIME_HEALTH: {
            "operation_id": OP_RUNTIME_HEALTH,
            "worker_id": WORKER_ID_CORE,
            "description": "Report Python worker runtime health, interpreter version, and dependency environment.",
            "input_schema_id": "cemp.runtime.health.in.v1",
            "output_schema_id": "cemp.runtime.health.out.v1",
            "required_dependencies": [],
            "optional_dependencies": ["numpy", "scipy", "pypdf", "pdfplumber", "openpyxl"],
            "deterministic": True,
            "permission_scope": "ReadOnly",
            "available": True,
            "unavailability_reason": None,
            "handler": _handle_runtime_health,
        },
        OP_RUNTIME_CAPABILITIES: {
            "operation_id": OP_RUNTIME_CAPABILITIES,
            "worker_id": WORKER_ID_CORE,
            "description": "List trusted registered Python operations and dependency availability.",
            "input_schema_id": "cemp.runtime.capabilities.in.v1",
            "output_schema_id": "cemp.runtime.capabilities.out.v1",
            "required_dependencies": [],
            "optional_dependencies": [],
            "deterministic": True,
            "permission_scope": "ReadOnly",
            "available": True,
            "unavailability_reason": None,
            "handler": _handle_runtime_capabilities,
        },
        MODEL_ID_RECTANGULAR_SECTION: {
            "operation_id": MODEL_ID_RECTANGULAR_SECTION,
            "worker_id": WORKER_ID_CORE,
            "description": "Evaluate parametric rectangular section geometric properties with explicit units and decimal semantics.",
            "input_schema_id": "cemp.parametric.rectangular_section.in.v1",
            "output_schema_id": "cemp.parametric.rectangular_section.out.v1",
            "required_dependencies": [],
            "optional_dependencies": [],
            "deterministic": True,
            "permission_scope": "ReadOnly",
            "available": True,
            "unavailability_reason": None,
            "handler": evaluate_rectangular_section,
        },
        OP_PDF_EXTRACT_SCHEDULE: {
            "operation_id": OP_PDF_EXTRACT_SCHEDULE,
            "worker_id": WORKER_ID_CORE,
            "description": "Extract evidence-backed schedule candidates (WBS, activities, dependencies, resources) from a digital PDF into cemp.schedule.extraction_batch.v1.",
            "input_schema_id": "cemp.pdf.extract_schedule_candidates.in.v1",
            "output_schema_id": "cemp.schedule.extraction_batch.v1",
            "required_dependencies": ["pypdf", "pdfplumber"],
            "optional_dependencies": [],
            "deterministic": True,
            "permission_scope": "ReadOnly",
            "available": pdf_available,
            "unavailability_reason": pdf_reason,
            "handler": extract_schedule_candidates,
        },
        OP_EXCEL_INSPECT_AND_PATCH: {
            "operation_id": OP_EXCEL_INSPECT_AND_PATCH,
            "worker_id": WORKER_ID_CORE,
            "description": "Inspect formulas/cached values/OOXML parts and apply non-destructive cell/table patches to styled multi-sheet Excel workbooks via openpyxl.",
            "input_schema_id": "cemp.excel.inspect_and_patch.in.v1",
            "output_schema_id": "cemp.excel.inspect_and_patch.out.v1",
            "required_dependencies": ["openpyxl"],
            "optional_dependencies": [],
            "deterministic": True,
            "permission_scope": "MutationApply",
            "available": excel_available,
            "unavailability_reason": excel_reason,
            "handler": inspect_and_patch_workbook,
        },
        OP_EXCEL_WORKBOOK_AUTHOR: {
            "operation_id": OP_EXCEL_WORKBOOK_AUTHOR,
            "worker_id": WORKER_ID_CORE,
            "description": "Author workbook sheets, Excel tables, named ranges, formats/print setup, and local charts via openpyxl with readback.",
            "input_schema_id": "cemp.excel.workbook_author.in.v1",
            "output_schema_id": "cemp.excel.workbook_author.out.v1",
            "required_dependencies": ["openpyxl"],
            "optional_dependencies": [],
            "deterministic": True,
            "permission_scope": "MutationApply",
            "available": excel_available,
            "unavailability_reason": excel_reason,
            "handler": author_workbook,
        },
        OP_EXCEL_COM_RECALC_EXPORT: {
            "operation_id": OP_EXCEL_COM_RECALC_EXPORT,
            "worker_id": WORKER_ID_CORE,
            "description": "Run isolated Windows Office Excel COM CalculateFullRebuild and optional PDF export with macros disabled.",
            "input_schema_id": "cemp.excel.com_recalculate_export.in.v1",
            "output_schema_id": "cemp.excel.com_recalculate_export.out.v1",
            "required_dependencies": [],
            "optional_dependencies": ["openpyxl"],
            "deterministic": False,
            "permission_scope": "MutationApply",
            "available": excel_com_available,
            "unavailability_reason": excel_com_reason,
            "handler": com_recalculate_and_export,
        },
        OP_LINEAR_SYSTEM_SOLVE: {
            "operation_id": OP_LINEAR_SYSTEM_SOLVE,
            "worker_id": WORKER_ID_SCIENTIFIC,
            "description": "Solve a bounded square linear system A*x=b using NumPy/SciPy with residual and condition diagnostics.",
            "input_schema_id": "cemp.scientific.linear_system.solve.in.v1",
            "output_schema_id": "cemp.scientific.linear_system.solve.out.v1",
            "required_dependencies": ["numpy"],
            "optional_dependencies": ["scipy"],
            "deterministic": True,
            "permission_scope": "ReadOnly",
            "available": sci_available,
            "unavailability_reason": sci_reason,
            "handler": solve_linear_system,
        },
        OP_BALSA_COUPON_STATS: {
            "operation_id": OP_BALSA_COUPON_STATS,
            "worker_id": WORKER_ID_SCIENTIFIC,
            "description": "Compute descriptive statistics, outlier flags, and density bounds for measured or estimated balsa coupons.",
            "input_schema_id": "cemp.scientific.balsa_coupon_stats.in.v1",
            "output_schema_id": "cemp.scientific.balsa_coupon_stats.out.v1",
            "required_dependencies": ["numpy"],
            "optional_dependencies": ["scipy"],
            "deterministic": True,
            "permission_scope": "ReadOnly",
            "available": sci_available,
            "unavailability_reason": sci_reason,
            "handler": compute_balsa_coupon_stats,
        },
        OP_KYH_RESPONSE_ENVELOPE: {
            "operation_id": OP_KYH_RESPONSE_ENVELOPE,
            "worker_id": WORKER_ID_SCIENTIFIC,
            "description": "Compute Newmark SDOF response spectra (Sa/Sd/Sv), Arias intensity, PGA/PGV, and drift/acceleration envelopes from KYH accelerograms.",
            "input_schema_id": "cemp.scientific.kyh_response_envelope.in.v1",
            "output_schema_id": "cemp.scientific.kyh_response_envelope.out.v1",
            "required_dependencies": ["numpy"],
            "optional_dependencies": ["scipy"],
            "deterministic": True,
            "permission_scope": "ReadOnly",
            "available": sci_available,
            "unavailability_reason": sci_reason,
            "handler": compute_kyh_response_envelope,
        },
        OP_PARAMETER_SENSITIVITY_SWEEP: {
            "operation_id": OP_PARAMETER_SENSITIVITY_SWEEP,
            "worker_id": WORKER_ID_SCIENTIFIC,
            "description": "Run a bounded deterministic stiffness/mass parameter sensitivity sweep (explicitly below EngineeringChecked).",
            "input_schema_id": "cemp.scientific.parameter_sensitivity_sweep.in.v1",
            "output_schema_id": "cemp.scientific.parameter_sensitivity_sweep.out.v1",
            "required_dependencies": ["numpy"],
            "optional_dependencies": ["scipy"],
            "deterministic": True,
            "permission_scope": "ReadOnly",
            "available": sci_available,
            "unavailability_reason": sci_reason,
            "handler": compute_parameter_sensitivity_sweep,
        },
    }


def list_operation_specs(worker_id: str) -> List[Dict[str, Any]]:
    specs = _all_operation_specs()
    out: List[Dict[str, Any]] = []
    for op_id, meta in specs.items():
        if worker_id == WORKER_ID_CORE and meta["worker_id"] != WORKER_ID_CORE:
            continue
        if worker_id == WORKER_ID_SCIENTIFIC and meta["worker_id"] != WORKER_ID_SCIENTIFIC:
            continue
        out.append(
            {
                "operation_id": op_id,
                "worker_id": meta["worker_id"],
                "description": meta["description"],
                "input_schema_id": meta["input_schema_id"],
                "output_schema_id": meta["output_schema_id"],
                "required_dependencies": list(meta["required_dependencies"]),
                "optional_dependencies": list(meta["optional_dependencies"]),
                "deterministic": bool(meta["deterministic"]),
                "permission_scope": meta.get("permission_scope", "ReadOnly"),
                "available": bool(meta["available"]),
                "unavailability_reason": meta["unavailability_reason"],
            }
        )
    return out


def get_operation_handler(worker_id: str, operation_id: str) -> OperationHandler:
    specs = _all_operation_specs()
    meta = specs.get(operation_id)
    if meta is None:
        raise KeyError(f"Operation '{operation_id}' is not registered")
    if worker_id in (WORKER_ID_CORE, WORKER_ID_SCIENTIFIC) and meta["worker_id"] != worker_id:
        raise KeyError(f"Operation '{operation_id}' is not registered on worker '{worker_id}'")
    if not meta["available"]:
        raise RuntimeError(meta["unavailability_reason"] or f"Operation '{operation_id}' is unavailable")
    return meta["handler"]


def get_worker_capabilities(worker_id: str) -> List[Dict[str, Any]]:
    """Builds cemp.worker.ipc CapabilityContract objects matching the Rust registry."""
    specs = list_operation_specs(worker_id)
    caps: List[Dict[str, Any]] = []
    for spec in specs:
        perm = spec.get("permission_scope", "ReadOnly")
        is_mut = perm != "ReadOnly"
        caps.append(
            {
                "id": spec["operation_id"],
                "description": spec["description"],
                "required_permission": perm,
                "requires_approval": is_mut,
                "supports_preview": False,
                "input_schema_id": spec["input_schema_id"],
                "output_schema_id": spec["output_schema_id"],
                "idempotency": (
                    "non_idempotent_mutation" if is_mut else "idempotent_read_only"
                ),
                "retry_policy": (
                    "reconciliation_required_before_retry"
                    if is_mut
                    else "safe_read_only_retry"
                ),
                "platform_constraints": [],
            }
        )
    return caps


def build_worker_descriptor(worker_id: str) -> Dict[str, Any]:
    platform_item = current_platform_constraint()
    display = (
        "CEMP Python Scientific Worker"
        if worker_id == WORKER_ID_SCIENTIFIC
        else "CEMP Python Core & Parametric Worker"
    )
    caps = get_worker_capabilities(worker_id)
    return {
        "worker_id": worker_id,
        "display_name": display,
        "implementation_version": __version__,
        "runtime": "Python",
        "target": "Generic",
        "supported_platforms": [platform_item],
        "protocol_range": {
            "protocol_id": IPC_PROTOCOL_ID,
            "major": IPC_PROTOCOL_MAJOR,
            "min_minor": 0,
            "max_minor": IPC_PROTOCOL_MINOR,
        },
        "startup_requirements": {
            "requires_installed_application": False,
            "required_runtime_version": "Python 3.12+",
            "single_flight_only": True,
            "max_frame_bytes": DEFAULT_MAX_FRAME_BYTES,
        },
        "capabilities": caps,
        "health": {
            "state": "healthy",
            "detail": f"{display} ready",
        },
    }


def build_python_handshake_info(worker_id: str) -> Dict[str, Any]:
    probe = collect_probe_info()
    ops = list_operation_specs(worker_id)
    req_deps: List[str] = []
    opt_deps: List[str] = []
    for op in ops:
        for d in op["required_dependencies"]:
            if d not in req_deps:
                req_deps.append(d)
        for d in op["optional_dependencies"]:
            if d not in opt_deps:
                opt_deps.append(d)

    installed = dict(probe["packages"])
    for blocked in ("numpy", "scipy", "pandas", "sympy", "pypdf", "pdfplumber", "openpyxl"):
        from .protocol import is_env_var_blocked_test_override

        if is_env_var_blocked_test_override(blocked):
            installed.pop(blocked, None)

    return {
        "worker_id": worker_id,
        "package_name": "cemp-python-worker",
        "package_version": __version__,
        "python_version": platform.python_version(),
        "python_implementation": platform.python_implementation(),
        "os": probe["os"],
        "arch": probe["arch"],
        "worker_protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
        "ipc_protocol": f"{IPC_PROTOCOL_ID} v{IPC_PROTOCOL_MAJOR}.{IPC_PROTOCOL_MINOR}",
        "supported_operations": [
            {
                "operation_id": op["operation_id"],
                "input_schema_id": op["input_schema_id"],
                "output_schema_id": op["output_schema_id"],
                "available": op["available"],
                "unavailability_reason": op["unavailability_reason"],
            }
            for op in ops
        ],
        "required_dependencies": req_deps,
        "optional_dependencies": opt_deps,
        "installed_dependencies": installed,
        "runtime_profile": "managed_venv" if probe["is_venv"] else "system_python",
        "isolated_mode": bool(getattr(sys.flags, "isolated", 0)),
        "capabilities": [op["operation_id"] for op in ops if op["available"]],
    }
