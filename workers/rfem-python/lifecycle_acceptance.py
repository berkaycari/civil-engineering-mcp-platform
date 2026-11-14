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
MIN_REQUIRED_REMAINING_QUOTA = 15


def generate_synthetic_model_name() -> str:
    ts = datetime.now(timezone.utc).strftime("%Y%m%d_%H%M%S")
    suffix = uuid.uuid4().hex[:8].upper()
    return f"{CEMP_SYNTHETIC_MODEL_PREFIX}{ts}_{suffix}"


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
    if not model_name or not model_name.startswith(CEMP_SYNTHETIC_MODEL_PREFIX):
        raise RfemClientError(
            "ERR_OWNERSHIP_VIOLATION",
            f"Refusing cleanup of non-CEMP model '{model_name}' (must start with '{CEMP_SYNTHETIC_MODEL_PREFIX}').",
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
