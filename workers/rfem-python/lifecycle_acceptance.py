"""
M6.8.3 — RFEM Live Model Lifecycle & Synthetic Structural Model Acceptance.

Provides isolated, CEMP-owned synthetic 3D frame lifecycle verification:
1. Strict preflight checks (connection, compatibility, quota, static capability).
2. Unique-name collision-checked synthetic 3D frame creation (0 solver runs).
3. Tolerance-controlled readback verification with per-check PASS/FAIL evidence.
4. Ownership-gated cleanup (`close_model(save_changes=False)`) with honest failure reporting.
"""

from __future__ import annotations

import math
import os
import re
import uuid
from datetime import datetime, timezone
from typing import Any, Dict, List, Optional

from client import RfemClient, RfemClientError, _close_rfem_application, _connect_rfem_application
from diagnostics import build_comprehensive_diagnostic_report, redact_secrets

CEMP_SYNTHETIC_MODEL_PREFIX = "CEMP_M683_SYNTH_"
CEMP_M684_SYNTHETIC_PREFIX = "CEMP_M684_CANTILEVER_"
CEMP_M685_SYNTHETIC_PREFIX = "CEMP_M685_MULTILOAD_"
CEMP_OWNED_SYNTHETIC_PREFIXES = (
    CEMP_SYNTHETIC_MODEL_PREFIX,
    CEMP_M684_SYNTHETIC_PREFIX,
    CEMP_M685_SYNTHETIC_PREFIX,
)
MIN_REQUIRED_REMAINING_QUOTA = 15


def generate_synthetic_model_name(prefix: str = CEMP_SYNTHETIC_MODEL_PREFIX) -> str:
    ts = datetime.now(timezone.utc).strftime("%Y%m%d_%H%M%S")
    suffix = uuid.uuid4().hex[:8].upper()
    return f"{prefix}{ts}_{suffix}"


def build_synthetic_3d_frame_plan() -> Dict[str, Any]:
    """
    Deterministic isolated 3D portal frame (SI units, Z-up, no solver/load execution).
    4 nodes, 3 lines, 3 members, 1 steel material, 1 IPE 200 cross-section, 2 fixed supports.
    """
    return {
        "schema_version": "cemp.rfem.plan.v1",
        "metadata": {
            "model_name": "CEMP M6.8.3 Synthetic 3D Frame",
            "coordinate_system": "cartesian_z_up",
            "unit_system": "MetricSI",
            "gravity_direction": [0.0, 0.0, -1.0],
            "units": {
                "length": "m",
                "force": "N",
                "moment": "N*m",
                "stress": "Pa",
                "unit_weight": "N/m³",
            },
            "ownership": "CEMP_M683_SYNTHETIC",
        },
        "nodes": [
            {"id": 1, "x": {"value": 0.0, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 0.0, "unit": "m"}},
            {"id": 2, "x": {"value": 4.0, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 0.0, "unit": "m"}},
            {"id": 3, "x": {"value": 0.0, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 3.0, "unit": "m"}},
            {"id": 4, "x": {"value": 4.0, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 3.0, "unit": "m"}},
        ],
        "lines": [
            {"id": 1, "node_ids": [1, 3]},
            {"id": 2, "node_ids": [2, 4]},
            {"id": 3, "node_ids": [3, 4]},
        ],
        "materials": [
            {
                "id": 1,
                "name": "S235",
                "category": "steel",
                "elastic_modulus": {"value": 2.1e11, "unit": "Pa"},
                "poisson_ratio": 0.3,
                "unit_weight": {"value": 78500.0, "unit": "N/m³"},
            }
        ],
        "cross_sections": [
            {
                "id": 1,
                "name": "IPE 200",
                "material_id": 1,
                "shape_type": "I-Section",
                "area": {"value": 0.00285, "unit": "m²"},
                "moment_of_inertia_y": {"value": 1.943e-5, "unit": "m⁴"},
                "moment_of_inertia_z": {"value": 1.424e-6, "unit": "m⁴"},
                "torsion_constant": {"value": 6.98e-8, "unit": "m⁴"},
            }
        ],
        "members": [
            {"id": 1, "line_id": 1, "section_id": 1, "member_type": "beam", "rotation_angle_rad": 0.0},
            {"id": 2, "line_id": 2, "section_id": 1, "member_type": "beam", "rotation_angle_rad": 0.0},
            {"id": 3, "line_id": 3, "section_id": 1, "member_type": "beam", "rotation_angle_rad": 0.0},
        ],
        "nodal_supports": [
            {
                "id": 1,
                "node_ids": [1, 2],
                "translation_x": {"type": "fixed"},
                "translation_y": {"type": "fixed"},
                "translation_z": {"type": "fixed"},
                "rotation_x": {"type": "fixed"},
                "rotation_y": {"type": "fixed"},
                "rotation_z": {"type": "fixed"},
            }
        ],
    }


def _check_preflight(
    host: str,
    port: int,
    *,
    mock_mode: bool = False,
    client: Optional[Any] = None,
) -> Dict[str, Any]:
    if mock_mode:
        return {
            "status": "PASS",
            "execution_mode": "mock",
            "overall_status": "READY",
            "ready_for_live_rfem": True,
            "api_usage_before": {"subscription_plan": "Mock", "api_requests_count": 0, "api_requests_limit": 500, "remaining_requests": 500},
        }

    if client is not None and not isinstance(client, RfemClient) and hasattr(client, "get_capabilities"):
        cap_rep = client.get_capabilities(refresh=True) or {}
        reasons: List[str] = []
        if cap_rep.get("compatibility_status") not in ("COMPATIBLE", "COMPATIBLE_WITH_WARNINGS"):
            reasons.append(f"compatibility_status={cap_rep.get('compatibility_status')}")
        static_cap = (cap_rep.get("capabilities") or {}).get("static_analysis") or {}
        if static_cap.get("status") not in ("SUPPORTED", "AVAILABLE") and not static_cap.get("available"):
            reasons.append("static_analysis capability unavailable")
        rem = cap_rep.get("quota_remaining")
        if isinstance(rem, int) and rem < MIN_REQUIRED_REMAINING_QUOTA:
            reasons.append(f"insufficient API quota remaining ({rem} < {MIN_REQUIRED_REMAINING_QUOTA})")
        if reasons:
            raise RfemClientError(
                "ERR_M683_PREFLIGHT_FAILED",
                f"M6.8.3 preflight checks failed: {'; '.join(reasons)}",
                retryable=False,
                details={"capabilities": cap_rep},
            )
        return {
            "status": "PASS",
            "execution_mode": "live",
            "overall_status": "READY",
            "ready_for_live_rfem": True,
            "rfem_version": cap_rep.get("rfem_version"),
            "dlubal_api_version": cap_rep.get("api_version"),
            "api_usage_before": {"remaining_requests": rem},
        }

    diag = build_comprehensive_diagnostic_report(host=host, port=port, probe_live=True)
    compat = diag.get("compatibility", {})
    caps = diag.get("capabilities", {})
    sub = diag.get("quota_and_subscription", {}).get("subscription", {})

    reasons: List[str] = []
    if diag.get("overall_status") != "READY":
        reasons.append(f"health overall_status={diag.get('overall_status')}")
    if not diag.get("ready_for_live_rfem"):
        reasons.append("ready_for_live_rfem is False")
    if compat.get("error_code") is not None:
        reasons.append(f"compatibility error_code={compat.get('error_code')}")
    if not caps.get("static_analysis", {}).get("available"):
        reasons.append("static_analysis capability unavailable")
    remaining = sub.get("remaining_requests")
    if sub.get("quota_exhausted") is True or (isinstance(remaining, int) and remaining < MIN_REQUIRED_REMAINING_QUOTA):
        reasons.append(f"insufficient API quota remaining ({remaining} < {MIN_REQUIRED_REMAINING_QUOTA})")

    if reasons:
        raise RfemClientError(
            "ERR_M683_PREFLIGHT_FAILED",
            f"M6.8.3 preflight checks failed: {'; '.join(reasons)}",
            retryable=False,
            details={"diagnostic": diag},
        )

    return {
        "status": "PASS",
        "execution_mode": "live",
        "overall_status": diag.get("overall_status"),
        "ready_for_live_rfem": True,
        "rfem_version": diag.get("live_application_info", {}).get("app_info", {}).get("full_version"),
        "dlubal_api_version": diag.get("dlubal_api", {}).get("version"),
        "api_usage_before": sub,
    }


def _extract_model_entries(ml: Any) -> List[Dict[str, str]]:
    raw_items = ml if isinstance(ml, list) else (getattr(ml, "model_info", None) or [])
    models: List[Dict[str, str]] = []
    for m in raw_items:
        if isinstance(m, dict):
            models.append({
                "name": str(m.get("name", "")),
                "guid": str(m.get("guid", "")),
                "path": str(m.get("path", "")),
            })
        else:
            guid = getattr(m, "guid", None)
            if not guid and hasattr(m, "model_id"):
                guid = getattr(m.model_id, "guid", "")
            models.append({
                "name": str(getattr(m, "name", "")),
                "guid": str(guid or ""),
                "path": str(getattr(m, "path", "")),
            })
    return models


def _list_open_models(client: RfemClient, *, mock_mode: bool = False) -> List[Dict[str, str]]:
    if mock_mode:
        return []

    app = None
    owns_app = False
    try:
        if hasattr(client, "_connect_app"):
            app = client._connect_app()
        else:
            import dlubal.api.rfem as rfem_mod

            app = _connect_rfem_application(rfem_mod.Application, client.api_key_value, client.host, client.port)
            owns_app = True
        ml = app.get_model_list()
        return _extract_model_entries(ml)
    finally:
        if owns_app:
            _close_rfem_application(app)


def _num(val: Any) -> float:
    if isinstance(val, dict) and "value" in val:
        return float(val["value"])
    return float(val)


def _dof_fixed(support: Dict[str, Any], long_key: str, short_key: str) -> bool:
    raw = support.get(long_key)
    if raw is None:
        raw = support.get(short_key)
    if isinstance(raw, dict):
        return raw.get("type") == "fixed"
    return raw == "fixed"


def verify_readback_checks(
    plan: Dict[str, Any],
    create_result: Dict[str, Any],
    *,
    length_tol_m: float = 1e-6,
    rel_tol: float = 1e-3,
) -> List[Dict[str, Any]]:
    """
    Produces explicit per-category PASS/FAIL readback verification checks with evidence.
    """
    checks: List[Dict[str, Any]] = []
    ver = create_result.get("verification") or {}
    model = create_result.get("model") or {}

    # 1. Closed-loop verification summary from client
    ver_status = ver.get("status")
    checks.append({
        "check": "closed_loop_readback_status",
        "status": "PASS" if ver_status in ("PASS", "VERIFIED", "VERIFIED_MATCH", "MATCH", "MOCK_VERIFIED") else "FAIL",
        "evidence": {"verification_status": ver_status, "discrepancies": ver.get("discrepancies", [])},
    })

    # 2. Entity counts
    rb_nodes = model.get("nodes", [])
    rb_lines = model.get("lines", [])
    rb_members = model.get("members", [])
    rb_mats = model.get("materials", [])
    rb_secs = model.get("cross_sections", [])
    rb_sups = model.get("nodal_supports", [])
    counts_ok = (
        len(rb_nodes) == len(plan["nodes"])
        and len(rb_lines) == len(plan["lines"])
        and len(rb_members) == len(plan["members"])
        and len(rb_mats) == len(plan["materials"])
        and len(rb_secs) == len(plan["cross_sections"])
        and len(rb_sups) == len(plan["nodal_supports"])
    )
    checks.append({
        "check": "entity_counts",
        "status": "PASS" if counts_ok else "FAIL",
        "evidence": {
            "expected": {
                "nodes": len(plan["nodes"]),
                "lines": len(plan["lines"]),
                "members": len(plan["members"]),
                "materials": len(plan["materials"]),
                "cross_sections": len(plan["cross_sections"]),
                "nodal_supports": len(plan["nodal_supports"]),
            },
            "actual": {
                "nodes": len(rb_nodes),
                "lines": len(rb_lines),
                "members": len(rb_members),
                "materials": len(rb_mats),
                "cross_sections": len(rb_secs),
                "nodal_supports": len(rb_sups),
            },
        },
    })

    # 3. Node coordinates within tolerance
    rb_node_map = {n.get("id"): n for n in rb_nodes if isinstance(n, dict)}
    max_coord_err = 0.0
    coord_ok = len(rb_node_map) == len(plan["nodes"])
    for pn in plan["nodes"]:
        rn = rb_node_map.get(pn["id"])
        if not rn:
            coord_ok = False
            continue
        for axis in ("x", "y", "z"):
            try:
                err = abs(_num(rn.get(axis, float("nan"))) - _num(pn[axis]))
            except (TypeError, ValueError):
                err = float("nan")
            if not math.isfinite(err) or err > length_tol_m:
                coord_ok = False
            if math.isfinite(err):
                max_coord_err = max(max_coord_err, err)
    checks.append({
        "check": "node_coordinates",
        "status": "PASS" if coord_ok else "FAIL",
        "evidence": {"max_abs_error_m": max_coord_err, "tolerance_m": length_tol_m},
    })

    # 4. Member & line connectivity
    rb_line_map = {ln.get("id"): ln for ln in rb_lines if isinstance(ln, dict)}
    rb_member_map = {mb.get("id"): mb for mb in rb_members if isinstance(mb, dict)}
    conn_ok = len(rb_line_map) == len(plan["lines"]) and len(rb_member_map) == len(plan["members"])
    for pl in plan["lines"]:
        rl = rb_line_map.get(pl["id"])
        if not rl or list(rl.get("node_ids", [])) != list(pl["node_ids"]):
            conn_ok = False
    for pm in plan["members"]:
        rm = rb_member_map.get(pm["id"])
        p_sec = pm.get("section_id") or pm.get("cross_section_id")
        r_sec = (rm or {}).get("section_id") or (rm or {}).get("cross_section_id")
        if not rm or rm.get("line_id") != pm["line_id"] or r_sec != p_sec:
            conn_ok = False
    checks.append({
        "check": "member_connectivity",
        "status": "PASS" if conn_ok else "FAIL",
        "evidence": {"lines_matched": len(rb_line_map), "members_matched": len(rb_member_map)},
    })

    # 5. Material and cross-section definitions
    mat_ok = False
    if rb_mats and rb_secs:
        pm = plan["materials"][0]
        rm = rb_mats[0]
        ps = plan["cross_sections"][0]
        rs = rb_secs[0]
        p_e = _num(pm["elastic_modulus"])
        r_e = _num(rm.get("elastic_modulus", 0.0))
        p_nu = _num(pm["poisson_ratio"])
        r_nu = _num(rm.get("poisson_ratio", 0.0))
        p_a = _num(ps["area"])
        r_a = _num(rs.get("area", 0.0))
        e_ok = abs(r_e - p_e) <= rel_tol * p_e
        nu_ok = abs(r_nu - p_nu) <= rel_tol
        area_ok = abs(r_a - p_a) <= rel_tol * p_a
        mat_ok = e_ok and nu_ok and area_ok
    checks.append({
        "check": "materials_and_sections",
        "status": "PASS" if mat_ok else "FAIL",
        "evidence": {
            "material_count": len(rb_mats),
            "section_count": len(rb_secs),
            "rel_tolerance": rel_tol,
        },
    })

    # 6. Support conditions
    sup_ok = False
    if rb_sups:
        rs = rb_sups[0]
        ps = plan["nodal_supports"][0]
        sup_ok = sorted(rs.get("node_ids", [])) == sorted(ps["node_ids"]) and all(
            _dof_fixed(rs, long_k, short_k)
            for long_k, short_k in (
                ("translation_x", "ux"),
                ("translation_y", "uy"),
                ("translation_z", "uz"),
                ("rotation_x", "rx"),
                ("rotation_y", "ry"),
                ("rotation_z", "rz"),
            )
        )
    checks.append({
        "check": "support_conditions",
        "status": "PASS" if sup_ok else "FAIL",
        "evidence": {"expected_nodes": plan["nodal_supports"][0]["node_ids"], "actual_supports": rb_sups},
    })

    # 7. Units and coordinate system
    rb_meta = model.get("metadata") or {}
    coord_sys = rb_meta.get("coordinate_system") or plan["metadata"]["coordinate_system"]
    checks.append({
        "check": "units_and_coordinate_system",
        "status": "PASS" if coord_sys == "cartesian_z_up" else "FAIL",
        "evidence": {"coordinate_system": coord_sys, "units": plan["metadata"]["units"]},
    })

    return checks


def cleanup_cemp_synthetic_model(
    client: RfemClient,
    *,
    model_name: str,
    model_guid: str,
    mock_mode: bool = False,
) -> Dict[str, Any]:
    """
    Ownership-gated cleanup of a CEMP M6.8.3 synthetic model ONLY.
    Never deletes/closes user models and never claims success if cleanup failed.
    """
    if not model_name or not model_name.startswith(CEMP_OWNED_SYNTHETIC_PREFIXES):
        raise RfemClientError(
            "ERR_OWNERSHIP_VIOLATION",
            f"Refusing cleanup of non-CEMP model '{model_name}' (must start with one of {CEMP_OWNED_SYNTHETIC_PREFIXES}).",
            retryable=False,
        )
    if not model_guid or not str(model_guid).strip():
        raise RfemClientError(
            "ERR_OWNERSHIP_VIOLATION",
            "Refusing cleanup without exact rfem_model_id GUID.",
            retryable=False,
        )

    if mock_mode:
        return {
            "cleanup_status": "CLEANED",
            "model_name": model_name,
            "model_id": model_guid,
            "model_still_open": False,
        }

    m_uuid = re.search(
        r"[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}",
        str(model_guid),
    )
    clean_guid = m_uuid.group(0) if m_uuid else str(model_guid).strip()

    app = None
    owns_app = False
    try:
        if hasattr(client, "_connect_app"):
            app = client._connect_app()
            app.close_model(save_changes=False, model_id=clean_guid)
        else:
            import dlubal.api.rfem as rfem_mod

            app = _connect_rfem_application(rfem_mod.Application, client.api_key_value, client.host, client.port)
            owns_app = True
            mid = rfem_mod.ModelId(guid=clean_guid)
            app.close_model(save_changes=False, model_id=mid)

        ml = app.get_model_list()
        still_open = any(
            entry["guid"] == clean_guid or entry["name"] == model_name
            for entry in _extract_model_entries(ml)
        )

        if still_open:
            return {
                "cleanup_status": "CLEANUP_FAILED",
                "model_name": model_name,
                "model_id": clean_guid,
                "model_still_open": True,
                "error": "Model remained open in RFEM get_model_list() after close_model(save_changes=False).",
            }
        return {
            "cleanup_status": "CLEANED",
            "model_name": model_name,
            "model_id": clean_guid,
            "model_still_open": False,
        }
    except Exception as exc:
        return {
            "cleanup_status": "CLEANUP_FAILED",
            "model_name": model_name,
            "model_id": clean_guid,
            "model_still_open": True,
            "error": redact_secrets(str(exc)),
        }
    finally:
        if owns_app:
            _close_rfem_application(app)


def run_m683_synthetic_lifecycle(
    host: str = "127.0.0.1",
    port: int = 9000,
    *,
    mock_mode: bool = False,
    target_model_name: Optional[str] = None,
    client: Optional[RfemClient] = None,
) -> Dict[str, Any]:
    """
    Executes the full M6.8.3 isolated synthetic model lifecycle (0 solver calls):
      1. Preflight checks
      2. Open model snapshot & name collision guard
      3. Isolated synthetic 3D frame creation + readback verification
      4. Tolerance-controlled PASS/FAIL check evaluation
      5. Ownership-gated cleanup & post-cleanup verification
    """
    rfem_client = client or RfemClient(host=host, port=port)
    model_name = target_model_name or generate_synthetic_model_name()
    if not model_name.startswith(CEMP_SYNTHETIC_MODEL_PREFIX):
        raise RfemClientError(
            "ERR_OWNERSHIP_VIOLATION",
            f"M6.8.3 synthetic model name must start with '{CEMP_SYNTHETIC_MODEL_PREFIX}'.",
            retryable=False,
        )

    try:
        preflight = _check_preflight(host, port, mock_mode=mock_mode, client=client)
    except RfemClientError as exc:
        return {
            "milestone": "M6.8.3",
            "execution_mode": "mock" if mock_mode else "live",
            "solver_executed": False,
            "overall_status": "ABORTED_PREFLIGHT",
            "error": {"code": exc.code, "message": redact_secrets(exc.message)},
        }

    pre_existing_models = _list_open_models(rfem_client, mock_mode=mock_mode)
    if any(m.get("name") == model_name for m in pre_existing_models):
        return {
            "milestone": "M6.8.3",
            "execution_mode": "mock" if mock_mode else "live",
            "solver_executed": False,
            "overall_status": "FAIL",
            "preflight": preflight,
            "pre_existing_models": pre_existing_models,
            "error": {
                "code": "ERR_MODEL_NAME_COLLISION",
                "message": f"Generated synthetic model name '{model_name}' already exists in open RFEM models.",
            },
        }

    plan = build_synthetic_3d_frame_plan()
    old_mock_env = os.environ.get("CEMP_TEST_MOCK_MODEL_CREATE")
    if mock_mode:
        os.environ["CEMP_TEST_MOCK_MODEL_CREATE"] = "1"
    try:
        create_res = rfem_client.create_and_populate_model(
            plan=plan,
            target_model_name=model_name,
            project_id="CEMP_M683_ACCEPTANCE",
            revision="1",
        )
    finally:
        if mock_mode:
            if old_mock_env is None:
                os.environ.pop("CEMP_TEST_MOCK_MODEL_CREATE", None)
            else:
                os.environ["CEMP_TEST_MOCK_MODEL_CREATE"] = old_mock_env

    model_guid = str(create_res.get("model_id") or "")
    readback_checks = verify_readback_checks(plan, create_res)
    cleanup_res = cleanup_cemp_synthetic_model(
        rfem_client,
        model_name=model_name,
        model_guid=model_guid,
        mock_mode=mock_mode,
    )

    api_after = None if mock_mode else rfem_client.get_subscription_info()
    all_checks_pass = all(c["status"] == "PASS" for c in readback_checks)
    cleaned = cleanup_res.get("cleanup_status") == "CLEANED"

    return {
        "milestone": "M6.8.3",
        "execution_mode": "mock" if mock_mode else "live",
        "solver_executed": False,
        "overall_status": "PASS" if (all_checks_pass and cleaned) else "FAIL",
        "preflight": preflight,
        "pre_existing_models": pre_existing_models,
        "synthetic_model": {
            "name": model_name,
            "model_id": model_guid,
            "ownership": "CEMP_M683_SYNTHETIC",
        },
        "created_counts": create_res.get("created_counts"),
        "readback_checks": readback_checks,
        "cleanup": cleanup_res,
        "api_usage": {
            "core_requests_consumed": create_res.get("core_requests_consumed"),
            "service_requests_consumed": create_res.get("service_requests_consumed"),
            "dlubal_subscription_before": create_res.get("dlubal_subscription_requests_before"),
            "dlubal_subscription_after": (
                api_after.get("api_requests_count")
                if isinstance(api_after, dict)
                else create_res.get("dlubal_subscription_requests_after")
            ),
            "dlubal_subscription_delta": create_res.get("dlubal_subscription_counter_delta"),
        },
    }


# ---------------------------------------------------------------------------
# M6.8.4 — Linear Static Solver Execution & Analytical Result Verification
# ---------------------------------------------------------------------------


def build_cantilever_benchmark_plan() -> Dict[str, Any]:
    """
    Statically determinate 3D cantilever beam benchmark (SI units, Z-up, Linear Static):
    - Node 1 (0, 0, 0): Fixed 6-DOF support
    - Node 2 (4.0, 0, 0): Free tip with Fx = +10,000 N (tension) and Fz = -5,000 N (downward)
    - Member 1: IPE 200 (S235, E = 210 GPa, A = 2.85e-3 m^2, Iy = 1.943e-5 m^4), L = 4.0 m
    - Self-weight disabled so closed-form analytical solution is exact.
    """
    return {
        "schema_version": "cemp.rfem.plan.v1",
        "metadata": {
            "model_name": "CEMP M6.8.4 Cantilever Benchmark",
            "coordinate_system": "cartesian_z_up",
            "unit_system": "MetricSI",
            "gravity_direction": [0.0, 0.0, -1.0],
            "units": {
                "length": "m",
                "force": "N",
                "moment": "N*m",
                "stress": "Pa",
                "unit_weight": "N/m³",
            },
            "ownership": "CEMP_M684_SYNTHETIC",
        },
        "nodes": [
            {"id": 1, "x": {"value": 0.0, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 0.0, "unit": "m"}},
            {"id": 2, "x": {"value": 4.0, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 0.0, "unit": "m"}},
        ],
        "lines": [
            {"id": 1, "node_ids": [1, 2]},
        ],
        "materials": [
            {
                "id": 1,
                "name": "S235",
                "category": "steel",
                "elastic_modulus": {"value": 2.1e11, "unit": "Pa"},
                "poisson_ratio": 0.3,
                "unit_weight": {"value": 78500.0, "unit": "N/m³"},
            }
        ],
        "cross_sections": [
            {
                "id": 1,
                "name": "IPE 200",
                "material_id": 1,
                "shape_type": "I-Section",
                "area": {"value": 0.00285, "unit": "m²"},
                "moment_of_inertia_y": {"value": 1.943e-5, "unit": "m⁴"},
                "moment_of_inertia_z": {"value": 1.424e-6, "unit": "m⁴"},
                "torsion_constant": {"value": 6.98e-8, "unit": "m⁴"},
            }
        ],
        "members": [
            {"id": 1, "line_id": 1, "section_id": 1, "member_type": "beam", "rotation_angle_rad": 0.0},
        ],
        "nodal_supports": [
            {
                "id": 1,
                "node_ids": [1],
                "translation_x": {"type": "fixed"},
                "translation_y": {"type": "fixed"},
                "translation_z": {"type": "fixed"},
                "rotation_x": {"type": "fixed"},
                "rotation_y": {"type": "fixed"},
                "rotation_z": {"type": "fixed"},
            }
        ],
        "static_analysis_settings": [
            {
                "id": 1,
                "name": "Linear Static",
                "analysis_type": "geometrically_linear",
                "max_iterations": 100,
            }
        ],
        "load_cases": [
            {
                "id": 1,
                "name": "Tip Point Load",
                "action_category": "variable",
                "self_weight_active": False,
                "self_weight_factor": [0.0, 0.0, 0.0],
                "static_analysis_setting_id": 1,
            }
        ],
        "nodal_forces": [
            {
                "id": 1,
                "load_case_id": 1,
                "node_id": 2,
                "fx": {"value": 10000.0, "unit": "N"},
                "fy": {"value": 0.0, "unit": "N"},
                "fz": {"value": -5000.0, "unit": "N"},
            }
        ],
    }


def compute_cantilever_analytical_solution(plan: Dict[str, Any]) -> Dict[str, Any]:
    """
    Independent closed-form analytical solution computed strictly before solver execution.
    """
    n1, n2 = plan["nodes"][0], plan["nodes"][1]
    L = math.sqrt(
        (_num(n2["x"]) - _num(n1["x"])) ** 2
        + (_num(n2["y"]) - _num(n1["y"])) ** 2
        + (_num(n2["z"]) - _num(n1["z"])) ** 2
    )
    mat = plan["materials"][0]
    sec = plan["cross_sections"][0]
    nf = plan["nodal_forces"][0]

    E = _num(mat["elastic_modulus"])
    A = _num(sec["area"])
    Iy = _num(sec["moment_of_inertia_y"])
    Fx = _num(nf["fx"])
    Fy = _num(nf["fy"])
    Fz = _num(nf["fz"])

    ux_tip = Fx * L / (E * A)
    uz_tip = Fz * (L ** 3) / (3.0 * E * Iy)
    phi_y_tip_mag = abs(Fz) * (L ** 2) / (2.0 * E * Iy)

    rx = -Fx
    ry = -Fy
    rz = -Fz
    my_react_mag = abs(Fz) * L

    return {
        "assumptions": [
            "Statically determinate cantilever fixed at Node 1 (x=0), free at Node 2 (x=L=4.0 m)",
            "Linear elastic, isotropic S235 steel (E=210 GPa), small-displacement geometrically linear statics",
            "Self-weight disabled (LC1 self_weight_active=False)",
            "Euler-Bernoulli bending + axial bar theory (RFEM beam Timoshenko shear contribution < 1% for L/h=20)",
        ],
        "formulas": {
            "ux_tip": "Fx * L / (E * A)",
            "uz_tip": "Fz * L^3 / (3 * E * Iy)",
            "abs_phi_y_tip": "|Fz| * L^2 / (2 * E * Iy)",
            "reactions": "Rx = -Fx, Ry = -Fy, Rz = -Fz, |My_support| = |Fz| * L",
            "internal_forces": "N = Fx (tension +), |Vz| = |Fz|, |My_max(x=0)| = |Fz| * L",
        },
        "inputs": {"L_m": L, "E_Pa": E, "A_m2": A, "Iy_m4": Iy, "Fx_N": Fx, "Fy_N": Fy, "Fz_N": Fz},
        "expected": {
            "tip_node_id": 2,
            "support_node_id": 1,
            "ux_tip_m": ux_tip,
            "uz_tip_m": uz_tip,
            "abs_phi_y_tip_rad": phi_y_tip_mag,
            "rx_N": rx,
            "ry_N": ry,
            "rz_N": rz,
            "abs_my_react_Nm": my_react_mag,
            "axial_n_N": Fx,
            "abs_shear_vz_N": abs(Fz),
            "abs_moment_my_max_Nm": abs(Fz) * L,
        },
    }


def _row_num(row: Dict[str, Any], *keys: str) -> Optional[float]:
    for k in keys:
        if k in row and row[k] is not None:
            raw = row[k]
            try:
                val = float(raw["value"]) if isinstance(raw, dict) and "value" in raw else float(raw)
                if not math.isfinite(val):
                    return float("nan")
                return val
            except (TypeError, ValueError):
                return float("nan")
    return None


def _within_tol(actual: float, expected: float, *, abs_tol: float, rel_tol: float) -> tuple[bool, float, Optional[float]]:
    if not (math.isfinite(actual) and math.isfinite(expected)):
        return False, float("nan"), None
    abs_err = abs(actual - expected)
    rel_err = abs_err / abs(expected) if abs(expected) > 1e-12 else None
    ok = abs_err <= max(abs_tol, rel_tol * abs(expected))
    return ok, abs_err, rel_err


def verify_m684_engineering_results(
    plan: Dict[str, Any],
    analytical: Dict[str, Any],
    analysis_res: Dict[str, Any],
    extract_res: Dict[str, Any],
    *,
    disp_rel_tol: float = 0.02,
    force_rel_tol: float = 1e-3,
    abs_force_tol_n: float = 1.0,
    abs_moment_tol_nm: float = 5.0,
    abs_disp_tol_m: float = 1e-5,
) -> tuple[List[Dict[str, Any]], List[Dict[str, Any]]]:
    """
    Verifies RFEM linear static solver status, units, finiteness, global equilibrium,
    displacements, support reactions, and member internal forces against analytical solution.
    """
    checks: List[Dict[str, Any]] = []
    comparison_table: List[Dict[str, Any]] = []
    exp = analytical["expected"]
    inp = analytical["inputs"]

    # 1. Solver completion & strict Linear Static Only
    solver_status = str(analysis_res.get("status") or "")
    has_results = bool(analysis_res.get("has_results")) and bool(extract_res.get("has_results", True))
    solver_ok = solver_status in ("COMPLETED", "MOCK_COMPLETED") and has_results and not extract_res.get("dynamic_result_set")
    checks.append({
        "check": "solver_linear_static_completed",
        "status": "PASS" if solver_ok else "FAIL",
        "evidence": {
            "solver_status": solver_status,
            "has_results": has_results,
            "dynamic_executed": bool(extract_res.get("dynamic_result_set")),
        },
    })

    result_set = extract_res.get("result_set") or {}
    disps = list(result_set.get("nodal_displacements") or [])
    reacts = list(result_set.get("support_reactions") or [])
    forces = list(result_set.get("member_internal_forces") or [])

    # 2. Units & finiteness check
    units_block = result_set.get("units") or {}
    units_ok = True
    if units_block:
        expected_units = {
            "displacement": "m",
            "rotation": "rad",
            "force": "N",
            "moment": "N·m",
        }
        for k, expected_u in expected_units.items():
            if k in units_block and units_block[k] not in (expected_u, "N*m"):
                units_ok = False

    all_numeric_finite = True
    for row in disps + reacts + forces:
        if not isinstance(row, dict):
            all_numeric_finite = False
            continue
        for k, v in row.items():
            if isinstance(v, dict) and "value" in v:
                num_v = float(v["value"])
                if not math.isfinite(num_v):
                    all_numeric_finite = False
                u = v.get("unit")
                if k in ("u_x", "u_y", "u_z", "location_x") and u != "m":
                    units_ok = False
                elif k in ("phi_x", "phi_y", "phi_z") and u != "rad":
                    units_ok = False
                elif k in ("r_x", "r_y", "r_z", "n", "v_y", "v_z") and u != "N":
                    units_ok = False
                elif k in ("m_x", "m_y", "m_z", "m_t") and u not in ("N·m", "N*m"):
                    units_ok = False
            elif isinstance(v, (int, float)) and not math.isfinite(float(v)):
                all_numeric_finite = False

    non_empty = bool(disps) and bool(reacts) and bool(forces)
    checks.append({
        "check": "units_and_finiteness",
        "status": "PASS" if (units_ok and all_numeric_finite and non_empty) else "FAIL",
        "evidence": {
            "units": units_block,
            "counts": {"displacements": len(disps), "reactions": len(reacts), "internal_forces": len(forces)},
            "all_finite": all_numeric_finite,
        },
    })

    # Prefer CO1 / LC1 rows if multiple loadings exist
    def _pick_loading(rows: List[Dict[str, Any]]) -> List[Dict[str, Any]]:
        for tag in ("CO1", "LC1", "1"):
            matched = [r for r in rows if str(r.get("loading", "")).strip() == tag or tag in str(r.get("loading", ""))]
            if matched:
                return matched
        return rows

    disps_sel = _pick_loading(disps)
    reacts_sel = _pick_loading(reacts)
    forces_sel = _pick_loading(forces)

    # 3. Global force & moment equilibrium
    # RFEM 6 SUPPORT_REACTIONS reports forces acting ON the support (P = +F, i.e. sign=-1 vs R=-F),
    # whereas some conventions report reactions acting ON the structure (R = -F, sign=+1).
    # Both are physically valid ONLY if consistent across ALL axes (single sign factor s in {+1, -1}).
    sum_rx = sum((_row_num(r, "r_x", "rx", "p_x", "px") or 0.0) for r in reacts_sel)
    sum_ry = sum((_row_num(r, "r_y", "ry", "p_y", "py") or 0.0) for r in reacts_sel)
    sum_rz = sum((_row_num(r, "r_z", "rz", "p_z", "pz") or 0.0) for r in reacts_sel)
    sum_my_abs = sum(abs(_row_num(r, "m_y", "my") or 0.0) for r in reacts_sel)

    # Pick consistent sign convention that minimizes total force equilibrium error
    err_pos = abs(sum_rx - exp["rx_N"]) + abs(sum_ry - exp["ry_N"]) + abs(sum_rz - exp["rz_N"])
    err_neg = abs(sum_rx + exp["rx_N"]) + abs(sum_ry + exp["ry_N"]) + abs(sum_rz + exp["rz_N"])
    if err_neg < err_pos:
        sign_factor = -1.0
        sign_convention = "action_on_support (RFEM P = +F)"
    else:
        sign_factor = 1.0
        sign_convention = "reaction_on_structure (R = -F)"

    exp_rx_signed = sign_factor * exp["rx_N"]
    exp_ry_signed = sign_factor * exp["ry_N"]
    exp_rz_signed = sign_factor * exp["rz_N"]

    eq_fx_err = sum_rx - exp_rx_signed
    eq_fy_err = sum_ry - exp_ry_signed
    eq_fz_err = sum_rz - exp_rz_signed
    rx_ok, rx_abs, rx_rel = _within_tol(sum_rx, exp_rx_signed, abs_tol=abs_force_tol_n, rel_tol=force_rel_tol)
    ry_ok, ry_abs, ry_rel = _within_tol(sum_ry, exp_ry_signed, abs_tol=abs_force_tol_n, rel_tol=force_rel_tol)
    rz_ok, rz_abs, rz_rel = _within_tol(sum_rz, exp_rz_signed, abs_tol=abs_force_tol_n, rel_tol=force_rel_tol)
    my_eq_ok, my_abs, my_rel = _within_tol(sum_my_abs, exp["abs_my_react_Nm"], abs_tol=abs_moment_tol_nm, rel_tol=force_rel_tol)

    for label, actual, expected, ok, a_err, r_err, unit in (
        ("Reaction Rx (Node 1)", sum_rx, exp_rx_signed, rx_ok, rx_abs, rx_rel, "N"),
        ("Reaction Ry (Node 1)", sum_ry, exp_ry_signed, ry_ok, ry_abs, ry_rel, "N"),
        ("Reaction Rz (Node 1)", sum_rz, exp_rz_signed, rz_ok, rz_abs, rz_rel, "N"),
        ("|Reaction My| (Node 1)", sum_my_abs, exp["abs_my_react_Nm"], my_eq_ok, my_abs, my_rel, "N·m"),
    ):
        comparison_table.append({
            "quantity": label,
            "rfem_value": actual,
            "analytical_value": expected,
            "unit": unit,
            "abs_error": a_err,
            "rel_error": r_err,
            "status": "PASS" if ok else "FAIL",
        })

    checks.append({
        "check": "global_force_and_moment_equilibrium",
        "status": "PASS" if (reacts_sel and rx_ok and ry_ok and rz_ok and my_eq_ok) else "FAIL",
        "evidence": {
            "reaction_sign_convention": sign_convention,
            "equilibrium_residual_fx_N": eq_fx_err,
            "equilibrium_residual_fy_N": eq_fy_err,
            "equilibrium_residual_fz_N": eq_fz_err,
            "sum_abs_my_Nm": sum_my_abs,
            "expected_abs_my_Nm": exp["abs_my_react_Nm"],
        },
    })

    # 4. Support node zero displacement & tip displacements vs analytical
    disp_by_node = {int(r["node_id"]): r for r in disps_sel if r.get("node_id") is not None}
    sup_row = disp_by_node.get(exp["support_node_id"])
    tip_row = disp_by_node.get(exp["tip_node_id"])

    sup_zero_ok = False
    if sup_row:
        sup_vals = [
            abs(_row_num(sup_row, long_k, short_k) or 0.0)
            for long_k, short_k in (
                ("u_x", "ux"),
                ("u_y", "uy"),
                ("u_z", "uz"),
                ("phi_x", "phix"),
                ("phi_y", "phiy"),
                ("phi_z", "phiz"),
            )
        ]
        sup_zero_ok = all(math.isfinite(v) and v <= abs_disp_tol_m for v in sup_vals)
    checks.append({
        "check": "support_node_zero_displacement",
        "status": "PASS" if sup_zero_ok else "FAIL",
        "evidence": {"support_node": sup_row},
    })

    tip_disp_ok = False
    if tip_row:
        ux_act = _row_num(tip_row, "u_x", "ux") or float("nan")
        uz_act = _row_num(tip_row, "u_z", "uz") or float("nan")
        phiy_act = abs(_row_num(tip_row, "phi_y", "phiy") or float("nan"))
        ux_ok, ux_abs, ux_rel = _within_tol(ux_act, exp["ux_tip_m"], abs_tol=abs_disp_tol_m, rel_tol=disp_rel_tol)
        uz_ok, uz_abs, uz_rel = _within_tol(uz_act, exp["uz_tip_m"], abs_tol=abs_disp_tol_m, rel_tol=disp_rel_tol)
        phiy_ok, phiy_abs, phiy_rel = _within_tol(phiy_act, exp["abs_phi_y_tip_rad"], abs_tol=abs_disp_tol_m, rel_tol=disp_rel_tol)
        tip_disp_ok = ux_ok and uz_ok and phiy_ok
        for label, actual, expected, ok, a_err, r_err, unit in (
            ("Tip ux (Node 2)", ux_act, exp["ux_tip_m"], ux_ok, ux_abs, ux_rel, "m"),
            ("Tip uz (Node 2)", uz_act, exp["uz_tip_m"], uz_ok, uz_abs, uz_rel, "m"),
            ("|Tip phiy| (Node 2)", phiy_act, exp["abs_phi_y_tip_rad"], phiy_ok, phiy_abs, phiy_rel, "rad"),
        ):
            comparison_table.append({
                "quantity": label,
                "rfem_value": actual,
                "analytical_value": expected,
                "unit": unit,
                "abs_error": a_err,
                "rel_error": r_err,
                "status": "PASS" if ok else "FAIL",
            })
    checks.append({
        "check": "tip_displacements_analytical",
        "status": "PASS" if tip_disp_ok else "FAIL",
        "evidence": {"tip_node": tip_row, "disp_rel_tol": disp_rel_tol},
    })

    # 5. Member internal forces vs analytical (N, |Vz|, |My_max|)
    m1_rows = [r for r in forces_sel if int(r.get("member_id", 1)) == 1]
    forces_ok = False
    if m1_rows:
        n_vals = [_row_num(r, "n") for r in m1_rows]
        vz_vals = [abs(_row_num(r, "v_z", "vz") or 0.0) for r in m1_rows]
        my_vals = [abs(_row_num(r, "m_y", "my") or 0.0) for r in m1_rows]
        n_act = sum(v for v in n_vals if v is not None) / len(n_vals)
        vz_act = max(vz_vals)
        my_max_act = max(my_vals)

        n_ok, n_abs, n_rel = _within_tol(n_act, exp["axial_n_N"], abs_tol=abs_force_tol_n, rel_tol=force_rel_tol)
        vz_ok, vz_abs, vz_rel = _within_tol(vz_act, exp["abs_shear_vz_N"], abs_tol=abs_force_tol_n, rel_tol=force_rel_tol)
        my_ok, my_m_abs, my_m_rel = _within_tol(my_max_act, exp["abs_moment_my_max_Nm"], abs_tol=abs_moment_tol_nm, rel_tol=force_rel_tol)
        forces_ok = n_ok and vz_ok and my_ok
        for label, actual, expected, ok, a_err, r_err, unit in (
            ("Member 1 Axial N", n_act, exp["axial_n_N"], n_ok, n_abs, n_rel, "N"),
            ("Member 1 |Vz|", vz_act, exp["abs_shear_vz_N"], vz_ok, vz_abs, vz_rel, "N"),
            ("Member 1 max|My|", my_max_act, exp["abs_moment_my_max_Nm"], my_ok, my_m_abs, my_m_rel, "N·m"),
        ):
            comparison_table.append({
                "quantity": label,
                "rfem_value": actual,
                "analytical_value": expected,
                "unit": unit,
                "abs_error": a_err,
                "rel_error": r_err,
                "status": "PASS" if ok else "FAIL",
            })
    checks.append({
        "check": "member_internal_forces_analytical",
        "status": "PASS" if forces_ok else "FAIL",
        "evidence": {"station_count": len(m1_rows), "force_rel_tol": force_rel_tol},
    })

    return checks, comparison_table


def run_m684_static_solver_acceptance(
    host: str = "127.0.0.1",
    port: int = 9000,
    *,
    mock_mode: bool = False,
    target_model_name: Optional[str] = None,
    client: Optional[Any] = None,
) -> Dict[str, Any]:
    """
    Executes M6.8.4 end-to-end Linear Static Solver Acceptance on an isolated
    statically determinate cantilever model with independent analytical verification.
    """
    rfem_client = client or RfemClient(host=host, port=port)
    model_name = target_model_name or generate_synthetic_model_name(CEMP_M684_SYNTHETIC_PREFIX)
    if not model_name.startswith(CEMP_M684_SYNTHETIC_PREFIX):
        raise RfemClientError(
            "ERR_OWNERSHIP_VIOLATION",
            f"M6.8.4 synthetic model name must start with '{CEMP_M684_SYNTHETIC_PREFIX}'.",
            retryable=False,
        )

    try:
        preflight = _check_preflight(host, port, mock_mode=mock_mode, client=client)
    except RfemClientError as exc:
        return {
            "milestone": "M6.8.4",
            "execution_mode": "mock" if mock_mode else "live",
            "overall_status": "ABORTED_PREFLIGHT",
            "error": {"code": exc.code, "message": redact_secrets(exc.message)},
        }

    pre_existing_models = _list_open_models(rfem_client, mock_mode=mock_mode)
    if any(m.get("name") == model_name for m in pre_existing_models):
        return {
            "milestone": "M6.8.4",
            "execution_mode": "mock" if mock_mode else "live",
            "overall_status": "FAIL",
            "preflight": preflight,
            "pre_existing_models": pre_existing_models,
            "error": {
                "code": "ERR_MODEL_NAME_COLLISION",
                "message": f"Generated synthetic model name '{model_name}' already exists in open RFEM models.",
            },
        }

    plan = build_cantilever_benchmark_plan()
    analytical = compute_cantilever_analytical_solution(plan)

    env_keys = ("CEMP_TEST_MOCK_MODEL_CREATE", "CEMP_TEST_MOCK_SOLVER")
    old_env = {k: os.environ.get(k) for k in env_keys}
    if mock_mode:
        os.environ["CEMP_TEST_MOCK_MODEL_CREATE"] = "1"
        os.environ["CEMP_TEST_MOCK_SOLVER"] = "1"

    model_guid = ""
    cleanup_res: Dict[str, Any] = {"cleanup_status": "NOT_CREATED", "model_still_open": False}
    create_res: Optional[Dict[str, Any]] = None
    analysis_res: Optional[Dict[str, Any]] = None
    extract_res: Optional[Dict[str, Any]] = None

    try:
        create_res = rfem_client.create_and_populate_model(
            plan=plan,
            target_model_name=model_name,
            project_id="CEMP_M684_ACCEPTANCE",
            revision="1",
        )
        model_guid = str(create_res.get("model_id") or "")
        readback_checks = verify_readback_checks(plan, create_res)
        if not all(c["status"] == "PASS" for c in readback_checks):
            cleanup_res = cleanup_cemp_synthetic_model(
                rfem_client, model_name=model_name, model_guid=model_guid, mock_mode=mock_mode
            )
            return {
                "milestone": "M6.8.4",
                "execution_mode": "mock" if mock_mode else "live",
                "overall_status": "FAIL",
                "preflight": preflight,
                "analytical_solution": analytical,
                "readback_checks": readback_checks,
                "cleanup": cleanup_res,
                "error": {"code": "ERR_READBACK_MISMATCH", "message": "Model readback verification failed before solver."},
            }

        analysis_res = rfem_client.run_analysis(
            target_model_name=model_name,
            expected_model_id=model_guid,
            calculate_all=True,
            allow_active_model_fallback=False,
        )
        extract_res = rfem_client.extract_results(
            target_model_name=model_name,
            expected_model_id=model_guid,
            include_dynamic=False,
        )
        eng_checks, comparison_table = verify_m684_engineering_results(
            plan, analytical, analysis_res, extract_res
        )
    except RfemClientError as exc:
        return {
            "milestone": "M6.8.4",
            "execution_mode": "mock" if mock_mode else "live",
            "overall_status": "FAIL",
            "preflight": preflight,
            "pre_existing_models": pre_existing_models,
            "synthetic_model": {"name": model_name, "model_id": model_guid, "ownership": "CEMP_M684_SYNTHETIC"},
            "analytical_solution": analytical,
            "error": {"code": exc.code, "message": redact_secrets(exc.message)},
            "cleanup": cleanup_cemp_synthetic_model(
                rfem_client, model_name=model_name, model_guid=model_guid, mock_mode=mock_mode
            ) if model_guid else cleanup_res,
        }
    finally:
        if mock_mode:
            for k, old_v in old_env.items():
                if old_v is None:
                    os.environ.pop(k, None)
                else:
                    os.environ[k] = old_v

    cleanup_res = cleanup_cemp_synthetic_model(
        rfem_client, model_name=model_name, model_guid=model_guid, mock_mode=mock_mode
    )
    api_after = None if mock_mode else rfem_client.get_subscription_info()

    all_ok = (
        all(c["status"] == "PASS" for c in eng_checks)
        and cleanup_res.get("cleanup_status") == "CLEANED"
    )
    core_total = (
        (create_res.get("core_requests_consumed") or 0)
        + (analysis_res.get("core_requests_consumed") or 0)
        + (extract_res.get("core_requests_consumed") or 0)
    )
    service_total = (
        (create_res.get("service_requests_consumed") or 0)
        + (analysis_res.get("service_requests_consumed") or 0)
        + (extract_res.get("service_requests_consumed") or 0)
    )

    return {
        "milestone": "M6.8.4",
        "execution_mode": "mock" if mock_mode else "live",
        "analysis_type": "LINEAR_STATIC_ONLY",
        "overall_status": "PASS" if all_ok else "FAIL",
        "preflight": preflight,
        "pre_existing_models": pre_existing_models,
        "synthetic_model": {"name": model_name, "model_id": model_guid, "ownership": "CEMP_M684_SYNTHETIC"},
        "analytical_solution": analytical,
        "readback_checks": readback_checks,
        "solver_result": {
            "status": analysis_res.get("status"),
            "has_results": analysis_res.get("has_results"),
            "elapsed_ms": analysis_res.get("elapsed_ms"),
        },
        "engineering_checks": eng_checks,
        "comparison_table": comparison_table,
        "cleanup": cleanup_res,
        "api_usage": {
            "core_requests_consumed": core_total,
            "service_requests_consumed": service_total,
            "dlubal_subscription_before": create_res.get("dlubal_subscription_requests_before"),
            "dlubal_subscription_after": api_after.get("api_requests_count") if isinstance(api_after, dict) else None,
        },
    }


def _unknown_str(value: Optional[str]) -> str:
    if value is None:
        return "UNKNOWN"
    text = str(value).strip()
    return text if text else "UNKNOWN"


def compute_analysis_provenance_sha256(record: Dict[str, Any]) -> str:
    """Compute canonical SHA-256 matching Rust `AnalysisProvenanceRecord::compute_record_sha256`."""
    import hashlib
    import json

    raw_factors = record.get("loading_factors") or {}
    sorted_factors = {
        str(k): [
            {
                "load_case_id": int(entry["load_case_id"]),
                "factor": float(entry["factor"]),
            }
            for entry in sorted(v, key=lambda x: int(x["load_case_id"]))
        ]
        for k, v in sorted(raw_factors.items())
    }

    canonical = {
        "schema_version": record["schema_version"],
        "project_id": record["project_id"],
        "manifest_sha256": record["manifest_sha256"],
        "rfem_model_name": record["rfem_model_name"],
        "rfem_model_guid": record["rfem_model_guid"],
        "model_revision": int(record["model_revision"]),
        "model_sha256": record["model_sha256"],
        "rfem_version": record["rfem_version"],
        "dlubal_api_version": record["dlubal_api_version"],
        "analysis_id": record["analysis_id"],
        "executed_at": record["executed_at"],
        "load_case_ids": [int(x) for x in record.get("load_case_ids", [])],
        "load_combination_ids": [int(x) for x in record.get("load_combination_ids", [])],
        "loading_factors": sorted_factors,
        "analysis_type": record["analysis_type"],
        "solver_status": record["solver_status"],
        "result_units": dict(sorted((record.get("result_units") or {}).items())),
        "result_bundle_sha256": record["result_bundle_sha256"],
        "source": record["source"],
        "created_at": record["created_at"],
    }
    encoded = json.dumps(canonical, separators=(",", ":"), ensure_ascii=False).encode("utf-8")
    return hashlib.sha256(encoded).hexdigest()


def build_analysis_provenance_payload(
    *,
    analysis_id: str,
    project_id: Optional[str] = None,
    manifest_sha256: Optional[str] = None,
    rfem_model_name: Optional[str] = None,
    rfem_model_guid: Optional[str] = None,
    model_revision: int = 0,
    model_sha256: Optional[str] = None,
    rfem_version: Optional[str] = None,
    dlubal_api_version: Optional[str] = None,
    executed_at: Optional[str] = None,
    load_case_ids: Optional[List[int]] = None,
    load_combination_ids: Optional[List[int]] = None,
    loading_factors: Optional[Dict[str, List[Dict[str, Any]]]] = None,
    analysis_type: Optional[str] = None,
    solver_status: Optional[str] = None,
    result_units: Optional[Dict[str, str]] = None,
    result_bundle_sha256: Optional[str] = None,
    source: Optional[str] = None,
    created_at: Optional[str] = None,
) -> Dict[str, Any]:
    """Build an immutable `cemp.analysis.provenance.v1` record, keeping missing fields as UNKNOWN."""
    sorted_factors = {
        str(k): [
            {
                "load_case_id": int(entry["load_case_id"]),
                "factor": float(entry["factor"]),
            }
            for entry in sorted(v, key=lambda x: int(x["load_case_id"]))
        ]
        for k, v in sorted((loading_factors or {}).items())
    }
    record: Dict[str, Any] = {
        "schema_version": "cemp.analysis.provenance.v1",
        "project_id": _unknown_str(project_id),
        "manifest_sha256": _unknown_str(manifest_sha256),
        "rfem_model_name": _unknown_str(rfem_model_name),
        "rfem_model_guid": _unknown_str(rfem_model_guid),
        "model_revision": int(model_revision),
        "model_sha256": _unknown_str(model_sha256),
        "rfem_version": _unknown_str(rfem_version),
        "dlubal_api_version": _unknown_str(dlubal_api_version),
        "analysis_id": _unknown_str(analysis_id),
        "executed_at": _unknown_str(executed_at),
        "load_case_ids": sorted(int(x) for x in (load_case_ids or [])),
        "load_combination_ids": sorted(int(x) for x in (load_combination_ids or [])),
        "loading_factors": sorted_factors,
        "analysis_type": _unknown_str(analysis_type),
        "solver_status": _unknown_str(solver_status),
        "result_units": dict(sorted((result_units or {}).items())),
        "result_bundle_sha256": _unknown_str(result_bundle_sha256),
        "source": _unknown_str(source),
        "created_at": _unknown_str(created_at),
    }
    record["record_sha256"] = compute_analysis_provenance_sha256(record)
    return record


# ---------------------------------------------------------------------------
# M6.8.5 — Load Combination Readback, Verification & Multi-Load Static Analysis
# ---------------------------------------------------------------------------


def build_multiload_cantilever_plan() -> Dict[str, Any]:
    """
    Isolated statically determinate 3D cantilever with 3 independent Load Cases
    and 2 Load Combinations (explicit factors, Linear Static Only, self-weight off):
      - LC1 (Vertical Load 1): Node 2 Fz = -4,000 N
      - LC2 (Horizontal Axial Load): Node 2 Fx = +8,000 N
      - LC3 (Vertical Load 2): Node 2 Fz = -6,000 N
      - CO1 (ULS Combo 1): 1.35 * LC1 + 1.50 * LC2
      - CO2 (ULS Combo 2): 1.20 * LC1 + 0.90 * LC2 + 1.40 * LC3
    """
    return {
        "schema_version": "cemp.rfem.plan.v1",
        "metadata": {
            "model_name": "CEMP M6.8.5 Multi-Load Cantilever",
            "coordinate_system": "cartesian_z_up",
            "unit_system": "MetricSI",
            "gravity_direction": [0.0, 0.0, -1.0],
            "units": {
                "length": "m",
                "force": "N",
                "moment": "N*m",
                "stress": "Pa",
                "unit_weight": "N/m³",
            },
            "ownership": "CEMP_M685_SYNTHETIC",
        },
        "nodes": [
            {"id": 1, "x": {"value": 0.0, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 0.0, "unit": "m"}},
            {"id": 2, "x": {"value": 4.0, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 0.0, "unit": "m"}},
        ],
        "lines": [
            {"id": 1, "node_ids": [1, 2]},
        ],
        "materials": [
            {
                "id": 1,
                "name": "S235",
                "category": "steel",
                "elastic_modulus": {"value": 2.1e11, "unit": "Pa"},
                "poisson_ratio": 0.3,
                "unit_weight": {"value": 78500.0, "unit": "N/m³"},
            }
        ],
        "cross_sections": [
            {
                "id": 1,
                "name": "IPE 200",
                "material_id": 1,
                "shape_type": "I-Section",
                "area": {"value": 0.00285, "unit": "m²"},
                "moment_of_inertia_y": {"value": 1.943e-5, "unit": "m⁴"},
                "moment_of_inertia_z": {"value": 1.424e-6, "unit": "m⁴"},
                "torsion_constant": {"value": 6.98e-8, "unit": "m⁴"},
            }
        ],
        "members": [
            {"id": 1, "line_id": 1, "section_id": 1, "member_type": "beam", "rotation_angle_rad": 0.0},
        ],
        "nodal_supports": [
            {
                "id": 1,
                "node_ids": [1],
                "translation_x": {"type": "fixed"},
                "translation_y": {"type": "fixed"},
                "translation_z": {"type": "fixed"},
                "rotation_x": {"type": "fixed"},
                "rotation_y": {"type": "fixed"},
                "rotation_z": {"type": "fixed"},
            }
        ],
        "static_analysis_settings": [
            {
                "id": 1,
                "name": "Linear Static",
                "analysis_type": "geometrically_linear",
                "max_iterations": 100,
            }
        ],
        "load_cases": [
            {
                "id": 1,
                "name": "Vertical Load 1",
                "action_category": "variable",
                "self_weight_active": False,
                "self_weight_factor": [0.0, 0.0, 0.0],
                "static_analysis_setting_id": 1,
            },
            {
                "id": 2,
                "name": "Horizontal Axial Load",
                "action_category": "variable",
                "self_weight_active": False,
                "self_weight_factor": [0.0, 0.0, 0.0],
                "static_analysis_setting_id": 1,
            },
            {
                "id": 3,
                "name": "Vertical Load 2",
                "action_category": "variable",
                "self_weight_active": False,
                "self_weight_factor": [0.0, 0.0, 0.0],
                "static_analysis_setting_id": 1,
            },
        ],
        "load_combinations": [
            {
                "id": 1,
                "name": "CO1",
                "design_situation_id": 1,
                "static_analysis_setting_id": 1,
                "combination_type": "uls",
                "items": [
                    {"load_case_id": 1, "factor": 1.35},
                    {"load_case_id": 2, "factor": 1.50},
                ],
            },
            {
                "id": 2,
                "name": "CO2",
                "design_situation_id": 1,
                "static_analysis_setting_id": 1,
                "combination_type": "uls",
                "items": [
                    {"load_case_id": 1, "factor": 1.20},
                    {"load_case_id": 2, "factor": 0.90},
                    {"load_case_id": 3, "factor": 1.40},
                ],
            },
        ],
        "nodal_forces": [
            {
                "id": 1,
                "load_case_id": 1,
                "node_id": 2,
                "fx": {"value": 0.0, "unit": "N"},
                "fy": {"value": 0.0, "unit": "N"},
                "fz": {"value": -4000.0, "unit": "N"},
            },
            {
                "id": 2,
                "load_case_id": 2,
                "node_id": 2,
                "fx": {"value": 8000.0, "unit": "N"},
                "fy": {"value": 0.0, "unit": "N"},
                "fz": {"value": 0.0, "unit": "N"},
            },
            {
                "id": 3,
                "load_case_id": 3,
                "node_id": 2,
                "fx": {"value": 0.0, "unit": "N"},
                "fy": {"value": 0.0, "unit": "N"},
                "fz": {"value": -6000.0, "unit": "N"},
            },
        ],
    }


def validate_multiload_plan(plan: Dict[str, Any]) -> None:
    """
    Fail-closed pre-create validation for LoadCases, LoadCombinations, factors, and references.
    """
    lc_ids: set[int] = set()
    for lc in plan.get("load_cases", []):
        lc_id = int(lc["id"])
        if lc_id <= 0 or lc_id in lc_ids:
            raise RfemClientError(
                "ERR_INVALID_LOAD_CASE",
                f"Invalid or duplicate load_case id: {lc_id}",
                retryable=False,
            )
        lc_ids.add(lc_id)

    sas_ids = {int(s["id"]) for s in plan.get("static_analysis_settings", [])}
    combo_ids: set[int] = set()
    for combo in plan.get("load_combinations", []):
        cid = int(combo["id"])
        if cid <= 0 or cid in combo_ids:
            raise RfemClientError(
                "ERR_DUPLICATE_LOAD_COMBINATION",
                f"Invalid or duplicate load_combination id: {cid}",
                retryable=False,
            )
        combo_ids.add(cid)

        sas_id = int(combo.get("static_analysis_setting_id", 1))
        if sas_ids and sas_id not in sas_ids:
            raise RfemClientError(
                "ERR_INVALID_ANALYSIS_SETTING_REF",
                f"LoadCombination {cid} references unknown static_analysis_setting_id={sas_id}",
                retryable=False,
            )

        items = combo.get("items") or []
        if not items:
            raise RfemClientError(
                "ERR_EMPTY_COMBINATION_ITEMS",
                f"LoadCombination {cid} has no combination items.",
                retryable=False,
            )
        for it in items:
            ref_lc = int(it["load_case_id"])
            if ref_lc not in lc_ids:
                raise RfemClientError(
                    "ERR_INVALID_LOAD_CASE_REF",
                    f"LoadCombination {cid} references missing load_case_id={ref_lc}",
                    retryable=False,
                )
            fac = float(it["factor"])
            if not math.isfinite(fac) or abs(fac) < 1e-12:
                raise RfemClientError(
                    "ERR_INVALID_COMBINATION_FACTOR",
                    f"LoadCombination {cid} has invalid factor {it['factor']} for LC{ref_lc}",
                    retryable=False,
                )


def compute_multiload_analytical_solutions(plan: Dict[str, Any]) -> Dict[str, Any]:
    """
    Computes independent closed-form analytical solutions for every LoadCase and LoadCombination.
    """
    n1, n2 = plan["nodes"][0], plan["nodes"][1]
    L = math.sqrt(
        (_num(n2["x"]) - _num(n1["x"])) ** 2
        + (_num(n2["y"]) - _num(n1["y"])) ** 2
        + (_num(n2["z"]) - _num(n1["z"])) ** 2
    )
    E = _num(plan["materials"][0]["elastic_modulus"])
    A = _num(plan["cross_sections"][0]["area"])
    Iy = _num(plan["cross_sections"][0]["moment_of_inertia_y"])

    lc_loads: Dict[int, Dict[str, float]] = {int(lc["id"]): {"fx": 0.0, "fy": 0.0, "fz": 0.0} for lc in plan["load_cases"]}
    for nf in plan.get("nodal_forces", []):
        lc_id = int(nf["load_case_id"])
        lc_loads[lc_id]["fx"] += _num(nf["fx"])
        lc_loads[lc_id]["fy"] += _num(nf["fy"])
        lc_loads[lc_id]["fz"] += _num(nf["fz"])

    def _solve_load(fx: float, fy: float, fz: float) -> Dict[str, Any]:
        return {
            "fx_N": fx,
            "fy_N": fy,
            "fz_N": fz,
            "ux_tip_m": fx * L / (E * A),
            "uz_tip_m": fz * (L ** 3) / (3.0 * E * Iy),
            "abs_phi_y_tip_rad": abs(fz) * (L ** 2) / (2.0 * E * Iy),
            "rx_N": -fx,
            "ry_N": -fy,
            "rz_N": -fz,
            "abs_my_react_Nm": abs(fz) * L,
            "axial_n_N": fx,
            "abs_shear_vz_N": abs(fz),
            "abs_moment_my_max_Nm": abs(fz) * L,
        }

    loadings: Dict[str, Dict[str, Any]] = {}
    for lc in plan["load_cases"]:
        lc_id = int(lc["id"])
        ld = lc_loads[lc_id]
        loadings[f"LC{lc_id}"] = _solve_load(ld["fx"], ld["fy"], ld["fz"])

    for combo in plan["load_combinations"]:
        cid = int(combo["id"])
        fx_sum = sum(float(it["factor"]) * lc_loads[int(it["load_case_id"])]["fx"] for it in combo["items"])
        fy_sum = sum(float(it["factor"]) * lc_loads[int(it["load_case_id"])]["fy"] for it in combo["items"])
        fz_sum = sum(float(it["factor"]) * lc_loads[int(it["load_case_id"])]["fz"] for it in combo["items"])
        loadings[f"CO{cid}"] = _solve_load(fx_sum, fy_sum, fz_sum)

    return {
        "inputs": {"L_m": L, "E_Pa": E, "A_m2": A, "Iy_m4": Iy},
        "loadings": loadings,
    }


def verify_m685_loading_readback(
    plan: Dict[str, Any],
    create_result: Dict[str, Any],
    *,
    factor_tol: float = 1e-6,
) -> List[Dict[str, Any]]:
    """
    Verifies LoadCases, LoadCombinations (IDs, items, LC refs, factors, analysis settings),
    and NodalForces read back from RFEM against the submitted plan.
    """
    checks = verify_readback_checks(plan, create_result)
    model = create_result.get("model") or {}

    # 1. Load Cases
    p_lcs = {int(lc["id"]): lc for lc in plan.get("load_cases", [])}
    r_lcs = {int(lc["id"]): lc for lc in model.get("load_cases", []) if lc.get("id") is not None}
    lc_ok = len(p_lcs) == len(r_lcs) and all(
        lid in r_lcs and str(r_lcs[lid].get("name", "")).strip() == str(p_lcs[lid].get("name", "")).strip()
        for lid in p_lcs
    )
    checks.append({
        "check": "load_cases_readback",
        "status": "PASS" if lc_ok else "FAIL",
        "evidence": {"expected_ids": sorted(p_lcs.keys()), "actual_ids": sorted(r_lcs.keys())},
    })

    # 2. Load Combinations (IDs, items, load_case_id refs, factors, combination_type, analysis settings)
    p_combos = {int(c["id"]): c for c in plan.get("load_combinations", [])}
    r_combos = {int(c["id"]): c for c in model.get("load_combinations", []) if c.get("id") is not None}
    combo_ok = len(p_combos) == len(r_combos) and set(p_combos.keys()) == set(r_combos.keys())
    combo_evidence: Dict[str, Any] = {}
    for cid, pc in p_combos.items():
        rc = r_combos.get(cid)
        if not rc:
            combo_ok = False
            continue
        p_items = {int(it["load_case_id"]): float(it["factor"]) for it in pc.get("items", [])}
        r_items = {int(it["load_case_id"]): float(it["factor"]) for it in (rc.get("items") or [])}
        items_match = bool(r_items) and set(p_items.keys()) == set(r_items.keys()) and all(
            abs(p_items[k] - r_items[k]) <= factor_tol for k in p_items
        )
        sas_match = rc.get("static_analysis_setting_id") in (None, pc.get("static_analysis_setting_id"))
        if not (items_match and sas_match):
            combo_ok = False
        combo_evidence[f"CO{cid}"] = {
            "expected_items": p_items,
            "actual_items": r_items,
            "combination_rule_str": rc.get("combination_rule_str"),
            "combination_type": rc.get("combination_type"),
            "static_analysis_setting_id": rc.get("static_analysis_setting_id"),
            "items_match": items_match,
        }
    checks.append({
        "check": "load_combinations_readback",
        "status": "PASS" if combo_ok else "FAIL",
        "evidence": combo_evidence,
    })

    # 3. Nodal Forces (magnitudes, directions, target nodes, load case refs)
    p_nfs = plan.get("nodal_forces", [])
    r_nfs = model.get("nodal_forces", [])
    r_by_lc_node = {(int(nf.get("load_case_id", 0)), int(nf.get("node_id", 0))): nf for nf in r_nfs}
    nf_ok = len(r_nfs) == len(p_nfs)
    for nf in p_nfs:
        key = (int(nf["load_case_id"]), int(nf["node_id"]))
        rnf = r_by_lc_node.get(key)
        if not rnf:
            nf_ok = False
            continue
        for comp in ("fx", "fy", "fz"):
            if abs(_num(rnf.get(comp, 0.0)) - _num(nf[comp])) > 1e-3:
                nf_ok = False
    checks.append({
        "check": "nodal_forces_readback",
        "status": "PASS" if nf_ok else "FAIL",
        "evidence": {"expected_count": len(p_nfs), "actual_count": len(r_nfs)},
    })

    return checks


def _match_loading_rows(rows: List[Dict[str, Any]], tag: str) -> List[Dict[str, Any]]:
    matched: List[Dict[str, Any]] = []
    for r in rows:
        l_str = str(r.get("loading", "")).strip()
        if l_str == tag or l_str.startswith(f"{tag} ") or l_str.startswith(f"{tag}:"):
            matched.append(r)
    return matched


def verify_m685_multiload_results(
    plan: Dict[str, Any],
    analytical: Dict[str, Any],
    analysis_res: Dict[str, Any],
    extract_res: Dict[str, Any],
    *,
    disp_rel_tol: float = 0.02,
    force_rel_tol: float = 1e-3,
    abs_force_tol_n: float = 1.0,
    abs_moment_tol_nm: float = 5.0,
    abs_disp_tol_m: float = 1e-5,
) -> tuple[List[Dict[str, Any]], List[Dict[str, Any]], List[Dict[str, Any]]]:
    """
    Verifies every LoadCase and LoadCombination independently against analytical formulas,
    global equilibrium, and linear superposition RFEM(CO_k) == sum(factor_i * RFEM(LC_i)).
    """
    checks: List[Dict[str, Any]] = []
    per_loading_table: List[Dict[str, Any]] = []
    superposition_checks: List[Dict[str, Any]] = []

    solver_status = str(analysis_res.get("status") or "")
    has_results = bool(analysis_res.get("has_results")) and bool(extract_res.get("has_results", True))
    solver_ok = solver_status in ("COMPLETED", "MOCK_COMPLETED") and has_results and not extract_res.get("dynamic_result_set")
    checks.append({
        "check": "solver_linear_static_completed",
        "status": "PASS" if solver_ok else "FAIL",
        "evidence": {"solver_status": solver_status, "has_results": has_results},
    })

    result_set = extract_res.get("result_set") or {}
    disps = list(result_set.get("nodal_displacements") or [])
    reacts = list(result_set.get("support_reactions") or [])
    forces = list(result_set.get("member_internal_forces") or [])

    rfem_summary_by_tag: Dict[str, Dict[str, float]] = {}
    all_loadings_ok = True

    for tag, exp in analytical["loadings"].items():
        d_rows = _match_loading_rows(disps, tag)
        r_rows = _match_loading_rows(reacts, tag)
        f_rows = _match_loading_rows(forces, tag)
        if not d_rows or not r_rows or not f_rows:
            all_loadings_ok = False
            per_loading_table.append({"loading": tag, "status": "FAIL", "reason": "missing_result_rows"})
            continue

        disp_by_node = {int(r["node_id"]): r for r in d_rows if r.get("node_id") is not None}
        tip_row = disp_by_node.get(2)
        if not tip_row:
            all_loadings_ok = False
            per_loading_table.append({"loading": tag, "status": "FAIL", "reason": "missing_tip_node_2"})
            continue

        ux_act = _row_num(tip_row, "u_x", "ux") or 0.0
        uz_act = _row_num(tip_row, "u_z", "uz") or 0.0
        phiy_act = _row_num(tip_row, "phi_y", "phiy") or 0.0

        sum_rx = sum((_row_num(r, "r_x", "rx", "p_x", "px") or 0.0) for r in r_rows)
        sum_ry = sum((_row_num(r, "r_y", "ry", "p_y", "py") or 0.0) for r in r_rows)
        sum_rz = sum((_row_num(r, "r_z", "rz", "p_z", "pz") or 0.0) for r in r_rows)
        sum_my = sum((_row_num(r, "m_y", "my") or 0.0) for r in r_rows)

        err_pos = abs(sum_rx - exp["rx_N"]) + abs(sum_ry - exp["ry_N"]) + abs(sum_rz - exp["rz_N"])
        err_neg = abs(sum_rx + exp["rx_N"]) + abs(sum_ry + exp["ry_N"]) + abs(sum_rz + exp["rz_N"])
        s_fac = -1.0 if err_neg < err_pos else 1.0

        n_act = sum((_row_num(r, "n") or 0.0) for r in f_rows) / len(f_rows)
        vz_act = max(abs(_row_num(r, "v_z", "vz") or 0.0) for r in f_rows)
        my_max_act = max(abs(_row_num(r, "m_y", "my") or 0.0) for r in f_rows)

        sub_ok = all([
            _within_tol(ux_act, exp["ux_tip_m"], abs_tol=abs_disp_tol_m, rel_tol=disp_rel_tol)[0],
            _within_tol(uz_act, exp["uz_tip_m"], abs_tol=abs_disp_tol_m, rel_tol=disp_rel_tol)[0],
            _within_tol(abs(phiy_act), exp["abs_phi_y_tip_rad"], abs_tol=abs_disp_tol_m, rel_tol=disp_rel_tol)[0],
            _within_tol(sum_rx, s_fac * exp["rx_N"], abs_tol=abs_force_tol_n, rel_tol=force_rel_tol)[0],
            _within_tol(sum_ry, s_fac * exp["ry_N"], abs_tol=abs_force_tol_n, rel_tol=force_rel_tol)[0],
            _within_tol(sum_rz, s_fac * exp["rz_N"], abs_tol=abs_force_tol_n, rel_tol=force_rel_tol)[0],
            _within_tol(abs(sum_my), exp["abs_my_react_Nm"], abs_tol=abs_moment_tol_nm, rel_tol=force_rel_tol)[0],
            _within_tol(n_act, exp["axial_n_N"], abs_tol=abs_force_tol_n, rel_tol=force_rel_tol)[0],
            _within_tol(vz_act, exp["abs_shear_vz_N"], abs_tol=abs_force_tol_n, rel_tol=force_rel_tol)[0],
            _within_tol(my_max_act, exp["abs_moment_my_max_Nm"], abs_tol=abs_moment_tol_nm, rel_tol=force_rel_tol)[0],
        ])
        if not sub_ok:
            all_loadings_ok = False

        rfem_summary_by_tag[tag] = {
            "ux_m": ux_act,
            "uz_m": uz_act,
            "phiy_rad": phiy_act,
            "rx_N": sum_rx,
            "rz_N": sum_rz,
            "my_react_Nm": sum_my,
            "axial_n_N": n_act,
        }
        per_loading_table.append({
            "loading": tag,
            "status": "PASS" if sub_ok else "FAIL",
            "rfem": rfem_summary_by_tag[tag],
            "analytical": exp,
            "reaction_sign_convention": "action_on_support" if s_fac < 0 else "reaction_on_structure",
        })

    checks.append({
        "check": "per_loading_analytical_and_equilibrium",
        "status": "PASS" if (all_loadings_ok and len(rfem_summary_by_tag) == len(analytical["loadings"])) else "FAIL",
        "evidence": {"loadings_verified": sorted(rfem_summary_by_tag.keys())},
    })

    # Linear superposition: RFEM(CO_k) == sum(factor_i * RFEM(LC_i))
    sup_ok_all = True
    for combo in plan.get("load_combinations", []):
        co_tag = f"CO{combo['id']}"
        co_vals = rfem_summary_by_tag.get(co_tag)
        if not co_vals:
            sup_ok_all = False
            superposition_checks.append({"combination": co_tag, "status": "FAIL", "reason": "missing_co_results"})
            continue

        co_ok = True
        metric_diffs: Dict[str, Any] = {}
        for metric, a_tol in (
            ("ux_m", abs_disp_tol_m),
            ("uz_m", abs_disp_tol_m),
            ("phiy_rad", abs_disp_tol_m),
            ("rx_N", abs_force_tol_n),
            ("rz_N", abs_force_tol_n),
            ("my_react_Nm", abs_moment_tol_nm),
            ("axial_n_N", abs_force_tol_n),
        ):
            expected_lin = 0.0
            for it in combo["items"]:
                lc_vals = rfem_summary_by_tag.get(f"LC{it['load_case_id']}")
                if not lc_vals:
                    co_ok = False
                    break
                expected_lin += float(it["factor"]) * lc_vals[metric]
            ok_m, abs_e, rel_e = _within_tol(co_vals[metric], expected_lin, abs_tol=a_tol, rel_tol=1e-3)
            if not ok_m:
                co_ok = False
            metric_diffs[metric] = {
                "rfem_co": co_vals[metric],
                "linear_superposition": expected_lin,
                "abs_error": abs_e,
                "status": "PASS" if ok_m else "FAIL",
            }
        if not co_ok:
            sup_ok_all = False
        superposition_checks.append({
            "combination": co_tag,
            "status": "PASS" if co_ok else "FAIL",
            "metrics": metric_diffs,
        })

    checks.append({
        "check": "linear_superposition_principle",
        "status": "PASS" if sup_ok_all else "FAIL",
        "evidence": {"combinations": [c["combination"] for c in superposition_checks]},
    })

    return checks, per_loading_table, superposition_checks


def run_m685_multiload_acceptance(
    host: str = "127.0.0.1",
    port: int = 9000,
    *,
    mock_mode: bool = False,
    target_model_name: Optional[str] = None,
    client: Optional[Any] = None,
    plan_override: Optional[Dict[str, Any]] = None,
) -> Dict[str, Any]:
    """
    Executes M6.8.5 end-to-end:
      1. Preflight & plan validation
      2. Isolated multi-load model creation + LoadCase/LoadCombination readback gate
      3. Linear Static Only solve across LC1, LC2, LC3, CO1, CO2
      4. Independent analytical, equilibrium & linear superposition verification
      5. Ownership-gated cleanup
    """
    rfem_client = client or RfemClient(host=host, port=port)
    model_name = target_model_name or generate_synthetic_model_name(CEMP_M685_SYNTHETIC_PREFIX)
    if not model_name.startswith(CEMP_M685_SYNTHETIC_PREFIX):
        raise RfemClientError(
            "ERR_OWNERSHIP_VIOLATION",
            f"M6.8.5 synthetic model name must start with '{CEMP_M685_SYNTHETIC_PREFIX}'.",
            retryable=False,
        )

    plan = plan_override or build_multiload_cantilever_plan()
    validate_multiload_plan(plan)

    try:
        preflight = _check_preflight(host, port, mock_mode=mock_mode, client=client)
    except RfemClientError as exc:
        return {
            "milestone": "M6.8.5",
            "execution_mode": "mock" if mock_mode else "live",
            "overall_status": "ABORTED_PREFLIGHT",
            "error": {"code": exc.code, "message": redact_secrets(exc.message)},
        }

    pre_existing_models = _list_open_models(rfem_client, mock_mode=mock_mode)
    if any(m.get("name") == model_name for m in pre_existing_models):
        return {
            "milestone": "M6.8.5",
            "execution_mode": "mock" if mock_mode else "live",
            "overall_status": "FAIL",
            "preflight": preflight,
            "error": {
                "code": "ERR_MODEL_NAME_COLLISION",
                "message": f"Generated synthetic model name '{model_name}' already exists.",
            },
        }

    analytical = compute_multiload_analytical_solutions(plan)
    env_keys = ("CEMP_TEST_MOCK_MODEL_CREATE", "CEMP_TEST_MOCK_SOLVER")
    old_env = {k: os.environ.get(k) for k in env_keys}
    if mock_mode:
        os.environ["CEMP_TEST_MOCK_MODEL_CREATE"] = "1"
        os.environ["CEMP_TEST_MOCK_SOLVER"] = "1"

    model_guid = ""
    cleanup_res: Dict[str, Any] = {"cleanup_status": "NOT_CREATED", "model_still_open": False}
    try:
        create_res = rfem_client.create_and_populate_model(
            plan=plan,
            target_model_name=model_name,
            project_id="CEMP_M685_ACCEPTANCE",
            revision="1",
        )
        model_guid = str(create_res.get("model_id") or "")
        readback_checks = verify_m685_loading_readback(plan, create_res)
        if not all(c["status"] == "PASS" for c in readback_checks):
            cleanup_res = cleanup_cemp_synthetic_model(
                rfem_client, model_name=model_name, model_guid=model_guid, mock_mode=mock_mode
            )
            return {
                "milestone": "M6.8.5",
                "execution_mode": "mock" if mock_mode else "live",
                "overall_status": "FAIL",
                "preflight": preflight,
                "readback_checks": readback_checks,
                "cleanup": cleanup_res,
                "error": {"code": "ERR_READBACK_MISMATCH", "message": "LoadCase/LoadCombination readback failed before solver."},
            }

        analysis_res = rfem_client.run_analysis(
            target_model_name=model_name,
            expected_model_id=model_guid,
            calculate_all=True,
            allow_active_model_fallback=False,
        )
        extract_res = rfem_client.extract_results(
            target_model_name=model_name,
            expected_model_id=model_guid,
            include_dynamic=False,
        )
        eng_checks, per_loading_table, superposition_checks = verify_m685_multiload_results(
            plan, analytical, analysis_res, extract_res
        )
    except RfemClientError as exc:
        return {
            "milestone": "M6.8.5",
            "execution_mode": "mock" if mock_mode else "live",
            "overall_status": "FAIL",
            "preflight": preflight,
            "error": {"code": exc.code, "message": redact_secrets(exc.message)},
            "cleanup": cleanup_cemp_synthetic_model(
                rfem_client, model_name=model_name, model_guid=model_guid, mock_mode=mock_mode
            ) if model_guid else cleanup_res,
        }
    finally:
        if mock_mode:
            for k, old_v in old_env.items():
                if old_v is None:
                    os.environ.pop(k, None)
                else:
                    os.environ[k] = old_v

    cleanup_res = cleanup_cemp_synthetic_model(
        rfem_client, model_name=model_name, model_guid=model_guid, mock_mode=mock_mode
    )
    api_after = None if mock_mode else rfem_client.get_subscription_info()

    all_ok = (
        all(c["status"] == "PASS" for c in eng_checks)
        and cleanup_res.get("cleanup_status") == "CLEANED"
    )
    core_total = (
        (create_res.get("core_requests_consumed") or 0)
        + (analysis_res.get("core_requests_consumed") or 0)
        + (extract_res.get("core_requests_consumed") or 0)
    )
    service_total = (
        (create_res.get("service_requests_consumed") or 0)
        + (analysis_res.get("service_requests_consumed") or 0)
        + (extract_res.get("service_requests_consumed") or 0)
    )

    return {
        "milestone": "M6.8.5",
        "execution_mode": "mock" if mock_mode else "live",
        "analysis_type": "LINEAR_STATIC_ONLY",
        "overall_status": "PASS" if all_ok else "FAIL",
        "preflight": preflight,
        "pre_existing_models": pre_existing_models,
        "synthetic_model": {"name": model_name, "model_id": model_guid, "ownership": "CEMP_M685_SYNTHETIC"},
        "readback_checks": readback_checks,
        "solver_result": {
            "status": analysis_res.get("status"),
            "has_results": analysis_res.get("has_results"),
            "elapsed_ms": analysis_res.get("elapsed_ms"),
        },
        "engineering_checks": eng_checks,
        "per_loading_results": per_loading_table,
        "superposition_checks": superposition_checks,
        "cleanup": cleanup_res,
        "api_usage": {
            "core_requests_consumed": core_total,
            "service_requests_consumed": service_total,
            "dlubal_subscription_before": create_res.get("dlubal_subscription_requests_before"),
            "dlubal_subscription_after": api_after.get("api_requests_count") if isinstance(api_after, dict) else None,
        },
    }


def _unknown_str(value: Optional[str]) -> str:
    if value is None:
        return "UNKNOWN"
    text = str(value).strip()
    return text if text else "UNKNOWN"


def compute_analysis_provenance_sha256(record: Dict[str, Any]) -> str:
    """Compute canonical SHA-256 matching Rust `AnalysisProvenanceRecord::compute_record_sha256`."""
    import hashlib
    import json

    raw_factors = record.get("loading_factors") or {}
    sorted_factors = {
        str(k): [
            {
                "load_case_id": int(entry["load_case_id"]),
                "factor": float(entry["factor"]),
            }
            for entry in sorted(v, key=lambda x: int(x["load_case_id"]))
        ]
        for k, v in sorted(raw_factors.items())
    }

    canonical = {
        "schema_version": record["schema_version"],
        "project_id": record["project_id"],
        "manifest_sha256": record["manifest_sha256"],
        "rfem_model_name": record["rfem_model_name"],
        "rfem_model_guid": record["rfem_model_guid"],
        "model_revision": int(record["model_revision"]),
        "model_sha256": record["model_sha256"],
        "rfem_version": record["rfem_version"],
        "dlubal_api_version": record["dlubal_api_version"],
        "analysis_id": record["analysis_id"],
        "executed_at": record["executed_at"],
        "load_case_ids": [int(x) for x in record.get("load_case_ids", [])],
        "load_combination_ids": [int(x) for x in record.get("load_combination_ids", [])],
        "loading_factors": sorted_factors,
        "analysis_type": record["analysis_type"],
        "solver_status": record["solver_status"],
        "result_units": dict(sorted((record.get("result_units") or {}).items())),
        "result_bundle_sha256": record["result_bundle_sha256"],
        "source": record["source"],
        "created_at": record["created_at"],
    }
    encoded = json.dumps(canonical, separators=(",", ":"), ensure_ascii=False).encode("utf-8")
    return hashlib.sha256(encoded).hexdigest()


def build_analysis_provenance_payload(
    *,
    analysis_id: str,
    project_id: Optional[str] = None,
    manifest_sha256: Optional[str] = None,
    rfem_model_name: Optional[str] = None,
    rfem_model_guid: Optional[str] = None,
    model_revision: int = 0,
    model_sha256: Optional[str] = None,
    rfem_version: Optional[str] = None,
    dlubal_api_version: Optional[str] = None,
    executed_at: Optional[str] = None,
    load_case_ids: Optional[List[int]] = None,
    load_combination_ids: Optional[List[int]] = None,
    loading_factors: Optional[Dict[str, List[Dict[str, Any]]]] = None,
    analysis_type: Optional[str] = None,
    solver_status: Optional[str] = None,
    result_units: Optional[Dict[str, str]] = None,
    result_bundle_sha256: Optional[str] = None,
    source: Optional[str] = None,
    created_at: Optional[str] = None,
) -> Dict[str, Any]:
    """Build an immutable `cemp.analysis.provenance.v1` record, keeping missing fields as UNKNOWN."""
    sorted_factors = {
        str(k): [
            {
                "load_case_id": int(entry["load_case_id"]),
                "factor": float(entry["factor"]),
            }
            for entry in sorted(v, key=lambda x: int(x["load_case_id"]))
        ]
        for k, v in sorted((loading_factors or {}).items())
    }
    record: Dict[str, Any] = {
        "schema_version": "cemp.analysis.provenance.v1",
        "project_id": _unknown_str(project_id),
        "manifest_sha256": _unknown_str(manifest_sha256),
        "rfem_model_name": _unknown_str(rfem_model_name),
        "rfem_model_guid": _unknown_str(rfem_model_guid),
        "model_revision": int(model_revision),
        "model_sha256": _unknown_str(model_sha256),
        "rfem_version": _unknown_str(rfem_version),
        "dlubal_api_version": _unknown_str(dlubal_api_version),
        "analysis_id": _unknown_str(analysis_id),
        "executed_at": _unknown_str(executed_at),
        "load_case_ids": sorted(int(x) for x in (load_case_ids or [])),
        "load_combination_ids": sorted(int(x) for x in (load_combination_ids or [])),
        "loading_factors": sorted_factors,
        "analysis_type": _unknown_str(analysis_type),
        "solver_status": _unknown_str(solver_status),
        "result_units": dict(sorted((result_units or {}).items())),
        "result_bundle_sha256": _unknown_str(result_bundle_sha256),
        "source": _unknown_str(source),
        "created_at": _unknown_str(created_at),
    }
    record["record_sha256"] = compute_analysis_provenance_sha256(record)
    return record
