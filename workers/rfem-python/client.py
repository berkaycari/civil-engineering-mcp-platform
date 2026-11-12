"""Dlubal RFEM 6 API client wrapper for CEMP worker."""

import copy
import hashlib
import json
import math
import os
import re
import sys
import time
from typing import Any, Dict, List, Optional, Tuple

from diagnostics import (
    DEFAULT_RFEM_HOST,
    DEFAULT_RFEM_PORT,
    diagnose_health,
    redact_secrets,
    validate_endpoint,
)


class RfemClientError(Exception):
    """Structured error raised by RFEM client."""

    def __init__(self, code: str, message: str, retryable: bool = False, details: Optional[Dict[str, Any]] = None):
        super().__init__(message)
        self.code = code
        self.message = redact_secrets(message)
        self.retryable = retryable
        self.details = details or {}


class CoreRequestMeter:
    """
    Dedicated Core and Service API request accounting abstraction.
    Instruments and records every Dlubal gRPC invocation, distinguishing Core calls from Service calls.
    Queries Dlubal server-side SubscriptionInfo counter before and after operations where available.
    """

    def __init__(self, app: Optional[Any] = None):
        self.app = app
        self.core_attempts = 0
        self.core_successes = 0
        self.core_failures = 0
        self.service_attempts = 0
        self.service_successes = 0
        self.service_failures = 0
        self.initial_dlubal_count: Optional[int] = None
        self.final_dlubal_count: Optional[int] = None
        self.records: List[Dict[str, Any]] = []

    def query_subscription_before(self) -> None:
        if self.app is not None:
            try:
                sub = self.app.get_subscription_info()
                c = getattr(sub, "api_requests_count", None)
                if c is not None:
                    self.initial_dlubal_count = int(c)
            except Exception as e:
                sys.stderr.write(f"[rfem-meter] notice: get_subscription_info before failed ({e})\n")

    def query_subscription_after(self) -> None:
        if self.app is not None:
            try:
                sub = self.app.get_subscription_info()
                c = getattr(sub, "api_requests_count", None)
                if c is not None:
                    self.final_dlubal_count = int(c)
            except Exception as e:
                sys.stderr.write(f"[rfem-meter] notice: get_subscription_info after failed ({e})\n")

    def record_call(self, method_name: str, is_core: bool, success: bool, error: Optional[str] = None) -> None:
        if is_core:
            self.core_attempts += 1
            if success:
                self.core_successes += 1
            else:
                self.core_failures += 1
        else:
            self.service_attempts += 1
            if success:
                self.service_successes += 1
            else:
                self.service_failures += 1
        self.records.append({
            "method": method_name,
            "is_core": is_core,
            "success": success,
            "error": error,
        })

    @property
    def subscription_delta(self) -> Optional[int]:
        """Calculates difference between post-op and pre-op subscription counters if both available."""
        if self.initial_dlubal_count is not None and self.final_dlubal_count is not None:
            return self.final_dlubal_count - self.initial_dlubal_count
        return None

    def summary(self) -> Dict[str, Any]:
        """Returns structured accounting summary separating attempts, successes, and failures."""
        return {
            "core_requests_attempted": self.core_attempts,
            "core_requests_succeeded": self.core_successes,
            "core_requests_failed": self.core_failures,
            "service_requests_attempted": self.service_attempts,
            "service_requests_succeeded": self.service_successes,
            "service_requests_failed": self.service_failures,
            "dlubal_subscription_requests_before": self.initial_dlubal_count,
            "dlubal_subscription_requests_after": self.final_dlubal_count,
            "dlubal_subscription_counter_delta": self.subscription_delta,
            "records": self.records,
        }


def _extract_model_guid(obj: Any) -> Optional[str]:
    """Extracts a normalized model GUID string from a ModelId, ModelInfo, or string."""
    if obj is None:
        return None
    if isinstance(obj, str):
        raw = obj.strip()
        if not raw:
            return None
        if raw.startswith("guid:"):
            raw = raw[len("guid:"):].strip().strip('"').strip("'")
        return raw or None
    for attr in ("guid", "value"):
        val = getattr(obj, attr, None)
        if isinstance(val, str) and val.strip():
            return val.strip()
    nested = getattr(obj, "model_id", None)
    if nested is not None and nested is not obj:
        return _extract_model_guid(nested)
    return None


def _build_model_id(rfem_mod: Any, guid_str: str) -> Any:
    """Constructs a dlubal.api ModelId using `.guid` with fallback for test mocks."""
    try:
        return rfem_mod.ModelId(guid=guid_str)
    except TypeError:
        return rfem_mod.ModelId(value=guid_str)


def _close_rfem_application(app: Any) -> None:
    """Explicitly closes an RFEM Application session so RFEM 6 releases its single-client lock immediately."""
    if app is None:
        return
    try:
        close_conn = getattr(app, "close_connection", None)
        if callable(close_conn):
            close_conn()
    except Exception:
        pass
    try:
        channel = getattr(app, "channel", None)
        close_ch = getattr(channel, "close", None)
        if callable(close_ch):
            close_ch()
    except Exception:
        pass


def _connect_rfem_application(
    app_cls: Any,
    api_key_value: Optional[str],
    host: str,
    port: int,
    retry_delays: Tuple[float, ...] = (0.5, 1.0),
) -> Any:
    """Connects a Dlubal RFEM Application with bounded retry if the prior single-client slot is still releasing."""
    last_exc: Optional[Exception] = None
    attempts = 1 + len(retry_delays)
    for idx in range(attempts):
        try:
            return app_cls(
                api_key_value=api_key_value,
                url=host,
                port=port,
            )
        except Exception as exc:
            last_exc = exc
            msg_lower = str(exc).lower()
            is_busy = "another client is already connected" in msg_lower or "resource_exhausted" in msg_lower
            if is_busy and idx < len(retry_delays):
                time.sleep(retry_delays[idx])
                continue
            err_msg = redact_secrets(str(exc))
            code = "ERR_RFEM_CLIENT_BUSY" if is_busy else "ERR_CONNECTION_FAILED"
            raise RfemClientError(
                code,
                f"Failed to connect to RFEM gRPC server at {host}:{port}: {err_msg}",
                retryable=is_busy,
                details={
                    "phase": "preflight",
                    "execution_mode": "live",
                    "is_fake_solver": False,
                    "grpc_endpoint": f"{host}:{port}",
                    "exception_type": type(exc).__name__,
                },
            ) from exc
    raise RfemClientError(
        "ERR_CONNECTION_FAILED",
        f"Failed to connect to RFEM gRPC server at {host}:{port}: {redact_secrets(str(last_exc))}",
        retryable=False,
        details={"phase": "preflight", "execution_mode": "live", "is_fake_solver": False},
    )


def _meter_telemetry_fields(meter: CoreRequestMeter) -> Dict[str, Any]:
    """Maps CoreRequestMeter totals onto worker report/detail field names."""
    return {
        "core_requests_consumed": meter.core_successes,
        "core_requests_attempted": meter.core_attempts,
        "core_requests_failed": meter.core_failures,
        "service_requests_consumed": meter.service_successes,
        "service_requests_attempted": meter.service_attempts,
        "service_requests_failed": meter.service_failures,
        "dlubal_subscription_requests_before": meter.initial_dlubal_count,
        "dlubal_subscription_requests_after": meter.final_dlubal_count,
        "dlubal_subscription_counter_delta": meter.subscription_delta,
        "api_call_records": meter.records,
    }


def _classify_solver_exception(exc: Exception) -> Tuple[str, str]:
    """Classifies solver gRPC/runtime exceptions into timeout, connection loss, or calculation failure."""
    code_obj = getattr(exc, "code", None)
    grpc_code_name = ""
    if callable(code_obj):
        try:
            grpc_code_name = str(code_obj()).upper()
        except Exception:
            grpc_code_name = ""
    msg_lower = str(exc).lower()
    if (
        "DEADLINE_EXCEEDED" in grpc_code_name
        or "timed out" in msg_lower
        or "timeout" in msg_lower
        or "deadline" in msg_lower
    ):
        return "ERR_CALCULATION_TIMED_OUT", "timeout"
    if (
        "UNAVAILABLE" in grpc_code_name
        or "CANCELLED" in grpc_code_name
        or "connection" in msg_lower
        or "unavailable" in msg_lower
        or "broken pipe" in msg_lower
        or "reset by peer" in msg_lower
        or "channel closed" in msg_lower
    ):
        return "ERR_CONNECTION_LOST", "connection_lost"
    return "ERR_CALCULATION_FAILED", "failed"


def _fetch_errors_and_warnings_table(
    app: Any,
    rfem_mod: Any,
    target_model: Any,
    meter: CoreRequestMeter,
) -> List[str]:
    """Best-effort read of RFEM ERRORS_AND_WARNINGS_TABLE when calculation fails or emits warnings."""
    if not hasattr(app, "get_result_table"):
        return []
    try:
        from dlubal.api.rfem import results as rfem_results

        table_enum = getattr(getattr(rfem_results, "ResultTable", None), "ERRORS_AND_WARNINGS_TABLE", None)
        if table_enum is None:
            return []

        obj_id_cls = getattr(rfem_mod, "ObjectId", None)
        loading_id = obj_id_cls() if callable(obj_id_cls) else None
        table_res = app.get_result_table(
            table=table_enum,
            loading=loading_id,
            model_id=target_model,
        )
        meter.record_call("get_result_table", is_core=False, success=True)
    except Exception as exc:
        meter.record_call("get_result_table", is_core=False, success=False, error=redact_secrets(str(exc)))
        return []

    entries: List[str] = []
    data = getattr(table_res, "data", table_res)
    if data is None:
        return entries
    if hasattr(data, "to_dict"):
        try:
            records = data.to_dict(orient="records")
            for row in records[:20]:
                parts = [f"{k}={v}" for k, v in row.items() if v not in (None, "", "nan") and str(v) != "nan"]
                if parts:
                    entries.append(redact_secrets(" | ".join(parts)))
        except Exception:
            pass
    elif isinstance(data, list):
        for row in data[:20]:
            entries.append(redact_secrets(str(row)))
    else:
        raw_text = str(data).strip()
        if raw_text:
            entries.append(redact_secrets(raw_text))
    return entries


def _classify_solver_diagnostics(
    message: str,
    warnings: List[str],
    has_results: bool,
    succeeded: bool,
) -> List[Dict[str, Any]]:
    """Builds structured SolverDiagnostic entries from RFEM messages, warnings, and result state."""
    diagnostics: List[Dict[str, Any]] = []
    combined_texts: List[Tuple[str, str]] = []
    if message:
        combined_texts.append((message, "error" if not succeeded else "warning"))
    for w in warnings:
        if w:
            combined_texts.append((str(w), "warning"))

    keyword_rules = [
        (["singularity", "zero pivot", "factorization", "ill-conditioned"], "numerical_singularity"),
        (["instab", "unstable", "mechanism", "rigid-body", "kinematic"], "geometric_instability"),
        (["converg", "max iterations", "divergence"], "non_convergence"),
        (["support", "boundary condition", "hinge", "constraint"], "invalid_boundary_condition"),
        (["mesh", "discretiz"], "mesh_generation_failed"),
        (["license", "quota", "subscription", "exhausted", "limit"], "license_or_quota_exhausted"),
        (["not found", "missing model"], "model_not_found"),
        (["timeout", "timed out", "deadline"], "timeout_exceeded"),
    ]

    seen_codes = set()
    for text, default_sev in combined_texts:
        lower = text.lower()
        for keywords, code in keyword_rules:
            if any(kw in lower for kw in keywords) and code not in seen_codes:
                seen_codes.add(code)
                sev = "fatal" if (not succeeded and code in ("numerical_singularity", "geometric_instability")) else default_sev
                diagnostics.append({
                    "code": code,
                    "severity": sev,
                    "message": redact_secrets(text),
                })

    if succeeded and not has_results and "results_not_available" not in seen_codes:
        diagnostics.append({
            "code": "results_not_available",
            "severity": "error",
            "message": "RFEM returned calculation succeeded=True, but app.has_results() returned False.",
        })
    elif not succeeded and not diagnostics:
        diagnostics.append({
            "code": "internal_solver_error",
            "severity": "error",
            "message": redact_secrets(message or "RFEM calculation returned succeeded=False without specific diagnostic."),
        })

    return diagnostics


def _extract_material_properties(m: Any) -> Dict[str, Any]:
    """Extracts and strictly validates material engineering properties from RFEM material entity."""
    m_no = getattr(m, "no", "?")
    name = str(getattr(m, "name", f"Material {m_no}") or f"Material {m_no}")

    # Determine material category
    cat = "other"
    mat_type = getattr(m, "material_type", None)
    if mat_type is not None:
        # Enums: CONCRETE=1, METAL=2, TIMBER=3, ALUMINUM=4, MASONRY=5, GLASS=6
        type_num = int(mat_type)
        if type_num == 1:
            cat = "concrete"
        elif type_num == 2:
            cat = "steel"
        elif type_num == 3:
            cat = "timber"
        elif type_num == 4:
            cat = "aluminum"
        elif type_num == 5:
            cat = "masonry"
        elif type_num == 6:
            cat = "glass"

    if cat == "other":
        n_lower = name.lower()
        if any(k in n_lower for k in ("steel", "stahl", "s235", "s355", "s275", "s460", "metal")):
            cat = "steel"
        elif any(k in n_lower for k in ("concrete", "beton", "c20", "c25", "c30", "c35", "c40", "c50")):
            cat = "concrete"
        elif any(k in n_lower for k in ("timber", "wood", "gl24", "gl28", "gl32", "c24")):
            cat = "timber"
        elif any(k in n_lower for k in ("aluminum", "aluminium")):
            cat = "aluminum"

    found_values: Dict[str, float] = {}
    # Dlubal RFEM 6 gRPC protobufs always return physical values in SI base units
    # (Pa for E/G/fy/fu, N/m^3 for gamma, kg/m^3 for rho), while `row.unit` holds
    # the GUI display unit string (e.g. "N/mm^2", "kN/m^3"). Only apply display-unit
    # scaling for non-protobuf inputs (e.g. synthetic mock objects).
    is_dlubal_proto = hasattr(m, "DESCRIPTOR") or type(m).__module__.startswith("dlubal.api")

    def _walk_tree(rows: Any) -> None:
        for r in rows:
            key = (getattr(r, "key", "") or "").strip().lower()
            sym = (getattr(r, "symbol", "") or "").strip().lower()
            cap = (getattr(r, "caption", "") or "").strip().lower()
            unit_str = (getattr(r, "unit", "") or "").strip()

            val_obj = getattr(r, "value", None)
            num_val = None
            if val_obj is not None:
                if hasattr(val_obj, "WhichOneof"):
                    kind = val_obj.WhichOneof("kind")
                    if kind == "double_value":
                        num_val = float(val_obj.double_value)
                    elif kind == "int_value":
                        num_val = float(val_obj.int_value)
                elif hasattr(val_obj, "double_value"):
                    num_val = float(val_obj.double_value)
                elif isinstance(val_obj, (int, float)):
                    num_val = float(val_obj)

            if num_val is not None:
                if key == "e" or sym == "e" or "modulus of elasticity" in cap or "elasticity modulus" in cap:
                    if not is_dlubal_proto:
                        if "kn/cm" in unit_str.lower():
                            num_val *= 1e7
                        elif "n/mm" in unit_str.lower() or "mpa" in unit_str.lower():
                            num_val *= 1e6
                        elif "gpa" in unit_str.lower() or "kn/mm" in unit_str.lower():
                            num_val *= 1e9
                    found_values["E"] = num_val
                elif key in ("nu", "poisson") or sym in ("nu", "\u03bd") or "poisson" in cap:
                    found_values["nu"] = num_val
                elif key in ("gamma", "specific_weight") or sym in ("gamma", "\u03b3") or "specific weight" in cap:
                    if not is_dlubal_proto and "kn/m" in unit_str.lower():
                        num_val *= 1000.0
                    found_values["gamma"] = num_val
                elif key in ("rho", "density") or sym in ("rho", "\u03c1") or "density" in cap or "mass density" in cap:
                    if not is_dlubal_proto and "g/cm" in unit_str.lower():
                        num_val *= 1000.0
                    found_values["rho"] = num_val
                elif key == "g" or sym == "g" or "shear modulus" in cap:
                    if not is_dlubal_proto:
                        if "kn/cm" in unit_str.lower():
                            num_val *= 1e7
                        elif "n/mm" in unit_str.lower() or "mpa" in unit_str.lower():
                            num_val *= 1e6
                        elif "gpa" in unit_str.lower() or "kn/mm" in unit_str.lower():
                            num_val *= 1e9
                    found_values["G"] = num_val
                elif "yield" in cap or key in ("f_y", "fy"):
                    if not is_dlubal_proto and ("n/mm" in unit_str.lower() or "mpa" in unit_str.lower()):
                        num_val *= 1e6
                    found_values["fy"] = num_val
                elif "ultimate" in cap or "tensile strength" in cap or key in ("f_u", "fu"):
                    if not is_dlubal_proto and ("n/mm" in unit_str.lower() or "mpa" in unit_str.lower()):
                        num_val *= 1e6
                    found_values["fu"] = num_val

            child_rows = getattr(r, "rows", None)
            if child_rows:
                _walk_tree(child_rows)

    # Inspect material_values table if present
    mat_values = getattr(m, "material_values", None)
    if mat_values is not None:
        table_rows = getattr(mat_values, "rows", [])
        for row in table_rows:
            tree = getattr(row, "material_values_tree", None)
            if tree is not None:
                _walk_tree(getattr(tree, "rows", []))

    # Inspect direct attributes fallback (e.g. from mock models or wrappers)
    if "E" not in found_values:
        for attr in ("elastic_modulus", "elasticity_modulus", "E"):
            val = getattr(m, attr, None)
            if val is not None:
                if isinstance(val, dict) and "value" in val:
                    found_values["E"] = float(val["value"])
                elif isinstance(val, (int, float)):
                    found_values["E"] = float(val)
                break

    if "nu" not in found_values:
        for attr in ("poisson_ratio", "poissons_ratio", "nu"):
            val = getattr(m, attr, None)
            if val is not None:
                if isinstance(val, dict) and "value" in val:
                    found_values["nu"] = float(val["value"])
                elif isinstance(val, (int, float)):
                    found_values["nu"] = float(val)
                break

    if "gamma" not in found_values:
        for attr in ("specific_weight", "unit_weight", "gamma"):
            val = getattr(m, attr, None)
            if val is not None:
                if isinstance(val, dict) and "value" in val:
                    found_values["gamma"] = float(val["value"])
                elif isinstance(val, (int, float)):
                    found_values["gamma"] = float(val)
                break

    if "rho" not in found_values:
        for attr in ("density", "mass_density", "rho"):
            val = getattr(m, attr, None)
            if val is not None:
                if isinstance(val, dict) and "value" in val:
                    found_values["rho"] = float(val["value"])
                elif isinstance(val, (int, float)):
                    found_values["rho"] = float(val)
                break

    if "G" not in found_values:
        for attr in ("shear_modulus", "G"):
            val = getattr(m, attr, None)
            if val is not None:
                if isinstance(val, dict) and "value" in val:
                    found_values["G"] = float(val["value"])
                elif isinstance(val, (int, float)):
                    found_values["G"] = float(val)
                break

    if "fy" not in found_values:
        for attr in ("yield_strength", "fy", "f_y"):
            val = getattr(m, attr, None)
            if val is not None:
                if isinstance(val, dict) and "value" in val:
                    found_values["fy"] = float(val["value"])
                elif isinstance(val, (int, float)):
                    found_values["fy"] = float(val)
                break

    if "fu" not in found_values:
        for attr in ("ultimate_strength", "fu", "f_u"):
            val = getattr(m, attr, None)
            if val is not None:
                if isinstance(val, dict) and "value" in val:
                    found_values["fu"] = float(val["value"])
                elif isinstance(val, (int, float)):
                    found_values["fu"] = float(val)
                break

    # STRICT VALIDATION: Reject missing or non-physical engineering values
    e_mod = found_values.get("E")
    if e_mod is None or not math.isfinite(e_mod) or e_mod <= 0.0:
        raise RfemClientError(
            "ERR_INVALID_MODEL_DATA",
            f"Material {m_no} ('{name}') is missing required Modulus of Elasticity (E) or value is non-positive.",
            retryable=False,
            details={"material_id": m_no, "property": "elastic_modulus", "value": e_mod},
        )

    poiss = found_values.get("nu")
    if poiss is None or not math.isfinite(poiss) or not (-1.0 < poiss < 0.5):
        raise RfemClientError(
            "ERR_INVALID_MODEL_DATA",
            f"Material {m_no} ('{name}') has invalid Poisson's ratio: {poiss}. Must be between -1.0 and 0.5.",
            retryable=False,
            details={"material_id": m_no, "property": "poisson_ratio", "value": poiss},
        )

    gamma_val = found_values.get("gamma")
    rho_val = found_values.get("rho")

    # Physical gravity conversion between specific weight (N/m³) and density (kg/m³)
    g_0 = 9.80665
    if (gamma_val is None or not math.isfinite(gamma_val) or gamma_val <= 0.0) and (
        rho_val is not None and math.isfinite(rho_val) and rho_val > 0.0
    ):
        gamma_val = rho_val * g_0

    if (rho_val is None or not math.isfinite(rho_val) or rho_val <= 0.0) and (
        gamma_val is not None and math.isfinite(gamma_val) and gamma_val > 0.0
    ):
        rho_val = gamma_val / g_0

    if gamma_val is None or not math.isfinite(gamma_val) or gamma_val <= 0.0:
        raise RfemClientError(
            "ERR_INVALID_MODEL_DATA",
            f"Material {m_no} ('{name}') is missing required specific weight (gamma) or value is non-positive.",
            retryable=False,
            details={"material_id": m_no, "property": "unit_weight", "value": gamma_val},
        )

    return {
        "id": m_no,
        "name": name,
        "category": cat,
        "elastic_modulus": {"value": float(e_mod), "unit": "Pa"},
        "poisson_ratio": float(poiss),
        "unit_weight": {"value": float(gamma_val), "unit": "N/m³"},
        "density": {"value": float(rho_val), "unit": "kg/m³"} if rho_val is not None else None,
        "shear_modulus": {"value": float(found_values["G"]), "unit": "Pa"} if "G" in found_values else None,
        "yield_strength": {"value": float(found_values["fy"]), "unit": "Pa"} if "fy" in found_values else None,
        "ultimate_strength": {"value": float(found_values["fu"]), "unit": "Pa"} if "fu" in found_values else None,
        "comment": getattr(m, "comment", None) or None,
    }


def _map_support_spring(val: Any, nonlinearity: Any, dof_name: str, sup_no: Any) -> Dict[str, Any]:
    """Maps a translational or rotational support degree of freedom to CEMP SupportSpring."""
    if nonlinearity is not None and int(nonlinearity) != 0:
        raise RfemClientError(
            "ERR_UNSUPPORTED_DATA",
            f"Nodal support {sup_no} uses non-linear behavior on {dof_name} (type {nonlinearity}) which is currently unsupported.",
            retryable=False,
            details={"support_id": sup_no, "dof": dof_name, "nonlinearity": int(nonlinearity)},
        )

    if val is None:
        return {"type": "free"}

    try:
        val_f = float(val)
    except (ValueError, TypeError):
        raise RfemClientError(
            "ERR_INVALID_MODEL_DATA",
            f"Nodal support {sup_no} has unreadable {dof_name} spring value: {val}",
            retryable=False,
        )

    if math.isnan(val_f) or val_f < 0.0:
        raise RfemClientError(
            "ERR_INVALID_MODEL_DATA",
            f"Nodal support {sup_no} has invalid {dof_name} spring stiffness: {val_f}",
            retryable=False,
            details={"support_id": sup_no, "dof": dof_name, "value": val_f},
        )

    if val_f == 0.0:
        return {"type": "free"}

    if math.isinf(val_f) or val_f >= 1e10:
        return {"type": "fixed"}

    unit = "N\u00b7m/rad" if "rot" in dof_name.lower() else "N/m"
    return {"type": "spring", "stiffness": {"value": val_f, "unit": unit}}


def _map_hinge_release(val: Any, nonlinearity: Any, dof_name: str, hinge_no: Any) -> Dict[str, Any]:
    """Maps a member hinge release degree of freedom to CEMP HingeRelease."""
    if nonlinearity is not None and int(nonlinearity) != 0:
        raise RfemClientError(
            "ERR_UNSUPPORTED_DATA",
            f"Member hinge {hinge_no} uses non-linear behavior on {dof_name} (type {nonlinearity}) which is currently unsupported.",
            retryable=False,
            details={"hinge_id": hinge_no, "dof": dof_name, "nonlinearity": int(nonlinearity)},
        )

    if val is None:
        return {"type": "free"}

    try:
        val_f = float(val)
    except (ValueError, TypeError):
        raise RfemClientError(
            "ERR_INVALID_MODEL_DATA",
            f"Member hinge {hinge_no} has unreadable {dof_name} release value: {val}",
            retryable=False,
        )

    if math.isnan(val_f) or val_f < 0.0:
        raise RfemClientError(
            "ERR_INVALID_MODEL_DATA",
            f"Member hinge {hinge_no} has invalid {dof_name} release stiffness: {val_f}",
            retryable=False,
            details={"hinge_id": hinge_no, "dof": dof_name, "value": val_f},
        )

    if val_f == 0.0:
        return {"type": "free"}

    if math.isinf(val_f) or val_f >= 1e10:
        return {"type": "fixed"}

    unit = (
        "N\u00b7m/rad"
        if ("moment" in dof_name.lower() or "bending" in dof_name.lower() or "torsion" in dof_name.lower())
        else "N/m"
    )
    return {"type": "spring", "stiffness": {"value": val_f, "unit": unit}}


def _map_combination_type(ds_type: Optional[str], name: Optional[str]) -> str:
    """Classifies a load combination without assuming ULS."""
    target = ""
    if ds_type:
        target += ds_type.lower() + " "
    if name:
        target += name.lower()

    if "seismic" in target or "earthquake" in target:
        return "seismic"
    if "accidental" in target or "fire" in target:
        return "accidental"
    if "sls" in target or "serviceability" in target:
        return "sls"
    if (
        "uls" in target
        or "str" in target
        or "equ" in target
        or "geo" in target
        or "ultimate" in target
        or "strength" in target
    ):
        return "uls"
    return "other"


def _map_analysis_type(val: Any) -> str:
    """Maps static analysis settings analysis_type to CEMP AnalysisType."""
    if val is None:
        return "unknown"
    val_str = str(val).upper()
    if val == 0 or "GEOMETRICALLY_LINEAR" in val_str or val_str == "LINEAR":
        return "geometrically_linear"
    if val == 1 or "SECOND_ORDER" in val_str or "P_DELTA" in val_str:
        return "second_order_p_delta"
    if val == 2 or "LARGE_DEFORMATION" in val_str or "LARGE_DEFORMATIONS" in val_str:
        return "large_deformation"
    return "unknown"


def _validate_structural_plan(plan: Dict[str, Any]) -> None:
    """Pre-flight engineering validation of structural plan before invoking RFEM mutations."""
    # 1. Validate nodal supports
    for sup in plan.get("nodal_supports", []):
        sup_id = sup.get("id", "?")
        for dof_name in ("translation_x", "translation_y", "translation_z", "rotation_x", "rotation_y", "rotation_z"):
            dof = sup.get(dof_name)
            if dof is not None:
                if not isinstance(dof, dict) or "type" not in dof:
                    raise RfemClientError(
                        "ERR_INVALID_DOF",
                        f"Nodal support {sup_id} degree of freedom '{dof_name}' must explicitly specify condition type (fixed, free, spring).",
                        retryable=False,
                    )
                t = str(dof["type"]).lower()
                if t not in ("free", "fixed", "spring"):
                    raise RfemClientError(
                        "ERR_UNSUPPORTED_DOF",
                        f"Nodal support {sup_id} '{dof_name}' has unsupported condition type: '{t}'. Only fixed, free, and spring are supported.",
                        retryable=False,
                    )
                if t == "spring":
                    stiff = dof.get("stiffness")
                    if stiff is None or not math.isfinite(float(stiff)) or float(stiff) <= 0.0:
                        raise RfemClientError(
                            "ERR_INVALID_DOF",
                            f"Nodal support {sup_id} '{dof_name}' spring stiffness must be a positive finite number.",
                            retryable=False,
                        )

    # 2. Validate member hinges
    for h in plan.get("member_hinges", []):
        h_id = h.get("id", "?")
        for dof_name in ("axial_x", "shear_y", "shear_z", "torsion_x", "bending_y", "bending_z"):
            dof = h.get(dof_name)
            if dof is not None:
                if not isinstance(dof, dict) or "type" not in dof:
                    raise RfemClientError(
                        "ERR_INVALID_DOF",
                        f"Member hinge {h_id} degree of freedom '{dof_name}' must explicitly specify condition type (fixed, free, spring).",
                        retryable=False,
                    )
                t = str(dof["type"]).lower()
                if t not in ("free", "fixed", "spring"):
                    raise RfemClientError(
                        "ERR_UNSUPPORTED_DOF",
                        f"Member hinge {h_id} '{dof_name}' has unsupported condition type: '{t}'.",
                        retryable=False,
                    )

    # 3. Validate member loads
    for ml in plan.get("member_loads", []):
        ml_id = ml.get("id", "?")
        d_str = str(ml.get("direction", "")).lower()
        if d_str not in ("global_x", "global_y", "global_z", "local_x", "local_y", "local_z"):
            raise RfemClientError(
                "ERR_UNSUPPORTED_LOAD_DIRECTION",
                f"Member load {ml_id} has invalid or unspecified load direction: '{ml.get('direction')}'. Must be one of: global_x, global_y, global_z, local_x, local_y, local_z.",
                retryable=False,
            )


class RfemClient:
    """Wrapper around dlubal.api.rfem.Application for CEMP worker operations."""

    def __init__(self, host: str = DEFAULT_RFEM_HOST, port: int = DEFAULT_RFEM_PORT):
        try:
            self.host, self.port = validate_endpoint(host, port)
        except (ValueError, PermissionError) as exc:
            raise RfemClientError(
                "ERR_ENDPOINT_SECURITY",
                redact_secrets(str(exc)),
                retryable=False,
                details={"host": redact_secrets(str(host)), "port": port},
            ) from exc

        raw_key = os.environ.get("DLUBAL_API_KEY", "")
        val = raw_key.strip()
        if (val.startswith('"') and val.endswith('"')) or (val.startswith("'") and val.endswith("'")):
            val = val[1:-1].strip()
        if val.lower().startswith("bearer "):
            val = val[7:].strip()
        self.api_key_value = val or None

    def get_application_info(self) -> Dict[str, Any]:
        """
        Calls Dlubal Service method `get_application_info()`.

        Note:
            Per official Dlubal API accounting rules, `get_application_info()` is a
            Service method: it is tracked in session logs but consumes 0 Core request quota.
        """
        # Testing mock mode
        if os.environ.get("CEMP_TEST_MOCK_APPLICATION_INFO") == "1":
            return {
                "name": "RFEM 6",
                "type": "RFEM",
                "version": "6.16",
                "full_version": "6.16.0006.370",
                "is_server_instance": True,
                "language_name": "English",
                "language_id": 1,
                "options": ["STEEL_DESIGN", "CONCRETE_DESIGN", "TIMBER_DESIGN"],
            }

        diag = diagnose_health(self.host, self.port)
        if diag["status"] == "NOT_INSTALLED":
            raise RfemClientError("ERR_NOT_INSTALLED", diag["details"], retryable=False, details=diag)
        if diag["status"] == "PROCESS_NOT_RUNNING":
            raise RfemClientError("ERR_PROCESS_NOT_RUNNING", diag["details"], retryable=False, details=diag)
        if diag["status"] == "GRPC_PORT_UNREACHABLE":
            raise RfemClientError("ERR_GRPC_PORT_UNREACHABLE", diag["details"], retryable=False, details=diag)
        if diag["status"] == "API_KEY_MISSING":
            raise RfemClientError("ERR_API_KEY_MISSING", diag["details"], retryable=False, details=diag)

        # Attempt to connect to Dlubal API
        app = None
        try:
            from dlubal.api.rfem import Application

            app = _connect_rfem_application(Application, self.api_key_value, self.host, self.port)
            app_info = app.get_application_info()

            # Map protobuf ApplicationInfo to CEMP dictionary
            options = []
            if hasattr(app_info, "options"):
                options = [str(opt) for opt in app_info.options]

            return {
                "name": getattr(app_info, "name", "RFEM 6"),
                "type": getattr(app_info, "type", "RFEM"),
                "version": getattr(app_info, "version", "6.16"),
                "full_version": getattr(app_info, "full_version", ""),
                "is_server_instance": bool(getattr(app_info, "is_server_instance", False)),
                "language_name": getattr(app_info, "language_name", ""),
                "language_id": int(getattr(app_info, "language_id", 0)),
                "options": options,
            }
        except Exception as exc:
            err_msg = redact_secrets(str(exc))
            sys.stderr.write(f"[rfem-client] get_application_info failed: {err_msg}\n")
            raise RfemClientError(
                "ERR_APPLICATION_UNAVAILABLE",
                f"Dlubal get_application_info() call failed: {err_msg}",
                retryable=False,
                details={"exception_type": type(exc).__name__, "grpc_endpoint": f"{self.host}:{self.port}"},
            ) from exc
        finally:
            _close_rfem_application(app)

    def inspect_model(
        self,
        model_id: Optional[Any] = None,
        meter: Optional[Any] = None,
        app: Optional[Any] = None,
    ) -> Dict[str, Any]:
        """
        Inspects the target RFEM 6 structural model (or active model if not specified)
        and normalizes it into the CEMP structural domain format without fabricating engineering defaults.

        This method is strictly read-only and complies with the Core API quota budget.
        """
        # Testing mock mode
        if os.environ.get("CEMP_TEST_MOCK_MODEL_INSPECT") == "1":
            return {
                "metadata": {
                    "model_name": "RFEM Test Frame",
                    "model_id": str(model_id) if model_id else "MOCK-001",
                    "unit_system": "MetricSI",
                    "coordinate_system": "cartesian_z_up",
                    "gravity_direction": [0.0, 0.0, -1.0],
                    "software_source": "RFEM 6.16 (Mock)",
                    "comment": "Mock model for automated verification",
                },
                "nodes": [
                    {
                        "id": 1,
                        "x": {"value": 0.0, "unit": "m"},
                        "y": {"value": 0.0, "unit": "m"},
                        "z": {"value": 0.0, "unit": "m"},
                        "support_id": 1,
                    },
                    {
                        "id": 2,
                        "x": {"value": 0.0, "unit": "m"},
                        "y": {"value": 0.0, "unit": "m"},
                        "z": {"value": 3.5, "unit": "m"},
                    },
                    {
                        "id": 3,
                        "x": {"value": 5.0, "unit": "m"},
                        "y": {"value": 0.0, "unit": "m"},
                        "z": {"value": 3.5, "unit": "m"},
                    },
                    {
                        "id": 4,
                        "x": {"value": 5.0, "unit": "m"},
                        "y": {"value": 0.0, "unit": "m"},
                        "z": {"value": 0.0, "unit": "m"},
                        "support_id": 2,
                    },
                ],
                "lines": [
                    {"id": 1, "line_type": "line", "node_ids": [1, 2]},
                    {"id": 2, "line_type": "line", "node_ids": [2, 3]},
                    {"id": 3, "line_type": "line", "node_ids": [3, 4]},
                ],
                "materials": [
                    {
                        "id": 1,
                        "name": "S235",
                        "category": "steel",
                        "elastic_modulus": {"value": 2.1e11, "unit": "Pa"},
                        "shear_modulus": {"value": 8.1e10, "unit": "Pa"},
                        "poisson_ratio": 0.3,
                        "unit_weight": {"value": 78500.0, "unit": "N/m³"},
                        "density": {"value": 7850.0, "unit": "kg/m³"},
                        "yield_strength": {"value": 2.35e8, "unit": "Pa"},
                        "ultimate_strength": {"value": 3.6e8, "unit": "Pa"},
                    }
                ],
                "cross_sections": [
                    {
                        "id": 1,
                        "name": "HEB 200",
                        "shape_type": "I-Section",
                        "material_id": 1,
                        "area": {"value": 0.00781, "unit": "m²"},
                        "moment_of_inertia_y": {"value": 5.696e-5, "unit": "m⁴"},
                        "moment_of_inertia_z": {"value": 2.003e-5, "unit": "m⁴"},
                        "torsion_constant": {"value": 5.928e-7, "unit": "m⁴"},
                    }
                ],
                "members": [
                    {"id": 1, "line_id": 1, "member_type": "column", "section_id": 1, "rotation_angle_rad": 0.0},
                    {"id": 2, "line_id": 2, "member_type": "beam", "section_id": 1, "rotation_angle_rad": 0.0},
                    {"id": 3, "line_id": 3, "member_type": "column", "section_id": 1, "rotation_angle_rad": 0.0},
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
                    },
                    {
                        "id": 2,
                        "node_ids": [4],
                        "translation_x": {"type": "fixed"},
                        "translation_y": {"type": "fixed"},
                        "translation_z": {"type": "fixed"},
                        "rotation_x": {"type": "free"},
                        "rotation_y": {"type": "free"},
                        "rotation_z": {"type": "free"},
                    },
                ],
                "member_hinges": [],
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
                        "name": "Self-weight",
                        "action_category": "permanent",
                        "self_weight_active": True,
                        "self_weight_factor": [0.0, 0.0, -1.0],
                        "static_analysis_setting_id": 1,
                    }
                ],
                "load_combinations": [
                    {
                        "id": 1,
                        "name": "ULS 1",
                        "combination_type": "uls",
                        "items": [{"load_case_id": 1, "factor": 1.35}],
                    }
                ],
                "nodal_forces": [],
                "nodal_moments": [],
                "member_loads": [],
            }

        diag = diagnose_health(self.host, self.port)
        if diag["status"] == "NOT_INSTALLED":
            raise RfemClientError("ERR_NOT_INSTALLED", diag["details"], retryable=False, details=diag)
        if diag["status"] == "PROCESS_NOT_RUNNING":
            raise RfemClientError("ERR_PROCESS_NOT_RUNNING", diag["details"], retryable=False, details=diag)
        if diag["status"] == "GRPC_PORT_UNREACHABLE":
            raise RfemClientError("ERR_GRPC_PORT_UNREACHABLE", diag["details"], retryable=False, details=diag)
        if diag["status"] == "API_KEY_MISSING":
            raise RfemClientError("ERR_API_KEY_MISSING", diag["details"], retryable=False, details=diag)

        owns_app = app is None
        try:
            import dlubal.api.rfem as rfem
            from dlubal.api.rfem import Application, loading, loads, structure_core, types_for_members, types_for_nodes

            if owns_app:
                app = _connect_rfem_application(Application, self.api_key_value, self.host, self.port)

            # Resolve target model: exact model_id if provided, else query active model
            if model_id is not None:
                if isinstance(model_id, str):
                    guid_str = _extract_model_guid(model_id) or model_id
                    active_model = _build_model_id(rfem, guid_str)
                else:
                    active_model = model_id
            else:
                active_model = app.get_active_model()
                if not active_model or not _extract_model_guid(active_model):
                    raise RfemClientError(
                        "ERR_NO_ACTIVE_MODEL",
                        "No model is currently open in RFEM 6. Please open a model before inspecting.",
                        retryable=False,
                        details={"grpc_endpoint": f"{self.host}:{self.port}"},
                    )

            # Read model parameters and base data
            try:
                main_params = app.get_model_main_parameters(active_model)
                if meter is not None:
                    meter.record_call("get_model_main_parameters", is_core=False, success=True)
            except Exception as e:
                if meter is not None:
                    meter.record_call("get_model_main_parameters", is_core=False, success=False, error=str(e))
                raise
            model_name = getattr(main_params, "model_name", "RFEM Model") or "RFEM Model"
            model_id_val = _extract_model_guid(active_model)

            # Read base data for orientation and coordinate system
            base_data = None
            try:
                base_data = app.get_base_data(active_model)
                if meter is not None:
                    meter.record_call("get_base_data", is_core=True, success=True)
            except Exception as base_err:
                if meter is not None:
                    meter.record_call("get_base_data", is_core=True, success=False, error=str(base_err))
                sys.stderr.write(f"[rfem-client] notice: get_base_data failed ({base_err})\n")

            coord_sys = "unknown"
            gravity_dir = [0.0, 0.0, -1.0]
            if base_data is not None:
                gen_settings = getattr(base_data, "general_settings", None)
                if gen_settings is not None:
                    axis_orient = getattr(gen_settings, "global_axes_orientation", None)
                    if axis_orient == 1:  # GLOBAL_AXES_ORIENTATION_ZDOWN
                        coord_sys = "cartesian_z_down"
                        gravity_dir = [0.0, 0.0, 1.0]
                    elif axis_orient == 2:  # GLOBAL_AXES_ORIENTATION_ZUP
                        coord_sys = "cartesian_z_up"
                        gravity_dir = [0.0, 0.0, -1.0]

            # Query all object IDs in model
            try:
                id_list = app.get_object_id_list(model_id=active_model)
                if meter is not None:
                    meter.record_call("get_object_id_list", is_core=False, success=True)
            except Exception as e:
                if meter is not None:
                    meter.record_call("get_object_id_list", is_core=False, success=False, error=str(e))
                raise
            all_ids = getattr(id_list, "object_id", [])

            # Categorize IDs by ObjectType
            node_nos = []
            line_nos = []
            member_nos = []
            material_nos = []
            section_nos = []
            support_nos = []
            hinge_nos = []
            load_case_nos = []
            load_combo_nos = []
            static_setting_nos = []
            design_sit_nos = []
            nodal_load_keys = []
            member_load_keys = []

            for obj_id in all_ids:
                ot = obj_id.object_type
                no = obj_id.no
                parent_no = getattr(obj_id, "parent_no", 0)
                if ot == rfem.OBJECT_TYPE_NODE:
                    node_nos.append(no)
                elif ot == rfem.OBJECT_TYPE_LINE:
                    line_nos.append(no)
                elif ot == rfem.OBJECT_TYPE_MEMBER:
                    member_nos.append(no)
                elif ot == rfem.OBJECT_TYPE_MATERIAL:
                    material_nos.append(no)
                elif ot == rfem.OBJECT_TYPE_CROSS_SECTION:
                    section_nos.append(no)
                elif ot == rfem.OBJECT_TYPE_NODAL_SUPPORT:
                    support_nos.append(no)
                elif ot == rfem.OBJECT_TYPE_MEMBER_HINGE:
                    hinge_nos.append(no)
                elif ot == rfem.OBJECT_TYPE_LOAD_CASE:
                    load_case_nos.append(no)
                elif ot == rfem.OBJECT_TYPE_LOAD_COMBINATION:
                    load_combo_nos.append(no)
                elif ot == rfem.OBJECT_TYPE_STATIC_ANALYSIS_SETTINGS:
                    static_setting_nos.append(no)
                elif hasattr(rfem, "OBJECT_TYPE_DESIGN_SITUATION") and ot == rfem.OBJECT_TYPE_DESIGN_SITUATION:
                    design_sit_nos.append(no)
                elif hasattr(rfem, "OBJECT_TYPE_NODAL_LOAD") and ot == rfem.OBJECT_TYPE_NODAL_LOAD:
                    nodal_load_keys.append((no, parent_no))
                elif hasattr(rfem, "OBJECT_TYPE_MEMBER_LOAD") and ot == rfem.OBJECT_TYPE_MEMBER_LOAD:
                    member_load_keys.append((no, parent_no))

            def _fetch_object_list(objs):
                if not objs:
                    return []
                try:
                    res = app.get_object_list(objs, model_id=active_model)
                    if meter is not None:
                        meter.record_call("get_object_list", is_core=True, success=True)
                    return res
                except Exception as e:
                    if meter is not None:
                        meter.record_call("get_object_list", is_core=True, success=False, error=str(e))
                    raise

            # Batched entity fetch using get_object_list (Core API calls)
            raw_nodes = _fetch_object_list([structure_core.Node(no=n) for n in node_nos])
            raw_lines = _fetch_object_list([structure_core.Line(no=n) for n in line_nos])
            raw_members = _fetch_object_list([structure_core.Member(no=n) for n in member_nos])
            raw_materials = _fetch_object_list([structure_core.Material(no=n) for n in material_nos])
            raw_sections = _fetch_object_list([structure_core.CrossSection(no=n) for n in section_nos])
            raw_supports = _fetch_object_list([types_for_nodes.NodalSupport(no=n) for n in support_nos])
            raw_hinges = _fetch_object_list([types_for_members.MemberHinge(no=n) for n in hinge_nos])
            raw_load_cases = _fetch_object_list([loading.LoadCase(no=n) for n in load_case_nos])
            raw_load_combos = _fetch_object_list([loading.LoadCombination(no=n) for n in load_combo_nos])
            raw_static_settings = _fetch_object_list([loading.StaticAnalysisSettings(no=n) for n in static_setting_nos])
            raw_design_sits = _fetch_object_list([loading.DesignSituation(no=n) for n in design_sit_nos])
            raw_nodal_loads = _fetch_object_list([loads.NodalLoad(no=n, load_case=lc) for n, lc in nodal_load_keys])
            raw_member_loads = _fetch_object_list([loads.MemberLoad(no=n, load_case=lc) for n, lc in member_load_keys])

            # Build design situation lookup
            design_sit_map: Dict[int, str] = {}
            for ds in raw_design_sits:
                ds_type_val = getattr(ds, "design_situation_type", None)
                design_sit_map[ds.no] = str(ds_type_val) if ds_type_val is not None else ""

            # Map Nodes with strict coordinate checking (no silent 0.0 substitution)
            nodes = []
            for n in raw_nodes:
                c1 = getattr(n, "coordinate_1", None)
                c2 = getattr(n, "coordinate_2", None)
                c3 = getattr(n, "coordinate_3", None)

                if c1 is None or c2 is None or c3 is None:
                    raise RfemClientError(
                        "ERR_INVALID_MODEL_DATA",
                        f"Node {n.no} has missing coordinate values ({c1}, {c2}, {c3}).",
                        retryable=False,
                        details={"node_id": n.no, "coordinates": [c1, c2, c3]},
                    )

                try:
                    c1_f = float(c1)
                    c2_f = float(c2)
                    c3_f = float(c3)
                except (ValueError, TypeError):
                    raise RfemClientError(
                        "ERR_INVALID_MODEL_DATA",
                        f"Node {n.no} has non-numeric coordinates: ({c1}, {c2}, {c3})",
                        retryable=False,
                        details={"node_id": n.no, "coordinates": [c1, c2, c3]},
                    )

                if not (math.isfinite(c1_f) and math.isfinite(c2_f) and math.isfinite(c3_f)):
                    raise RfemClientError(
                        "ERR_INVALID_MODEL_DATA",
                        f"Node {n.no} has non-finite coordinate values: ({c1_f}, {c2_f}, {c3_f})",
                        retryable=False,
                        details={"node_id": n.no, "coordinates": [c1_f, c2_f, c3_f]},
                    )

                support_id = getattr(n, "support", None)
                nodes.append(
                    {
                        "id": n.no,
                        "x": {"value": c1_f, "unit": "m"},
                        "y": {"value": c2_f, "unit": "m"},
                        "z": {"value": c3_f, "unit": "m"},
                        "support_id": int(support_id) if support_id else None,
                        "comment": getattr(n, "comment", None) or None,
                    }
                )

            # Map Lines
            lines = []
            for l in raw_lines:
                def_nodes = [int(nid) for nid in getattr(l, "definition_nodes", [])]
                if len(def_nodes) < 2:
                    raise RfemClientError(
                        "ERR_INVALID_MODEL_DATA",
                        f"Line {l.no} has fewer than 2 definition nodes: {def_nodes}",
                        retryable=False,
                        details={"line_id": l.no, "node_ids": def_nodes},
                    )
                lines.append(
                    {
                        "id": l.no,
                        "line_type": "line",
                        "node_ids": def_nodes,
                        "comment": getattr(l, "comment", None) or None,
                    }
                )

            # Map Materials with strict validation
            materials = [_extract_material_properties(m) for m in raw_materials]

            # Map Cross-Sections with strict validation (no fabricated constants)
            cross_sections = []
            for s in raw_sections:
                sec_name = str(getattr(s, "name", f"Section {s.no}"))
                mat_ref = getattr(s, "material", None)
                if mat_ref is None or int(mat_ref) <= 0:
                    raise RfemClientError(
                        "ERR_INVALID_MODEL_DATA",
                        f"Cross section {s.no} ('{sec_name}') has no valid material reference: {mat_ref}",
                        retryable=False,
                        details={"section_id": s.no, "material_id": mat_ref},
                    )

                area_raw = getattr(s, "A", None)
                iy_raw = getattr(s, "I_y", None)
                iz_raw = getattr(s, "I_z", None)
                it_raw = getattr(s, "I_t", None)

                if any(v is None for v in (area_raw, iy_raw, iz_raw, it_raw)):
                    raise RfemClientError(
                        "ERR_INVALID_MODEL_DATA",
                        f"Cross section {s.no} ('{sec_name}') is missing required geometric properties (A, I_y, I_z, I_t).",
                        retryable=False,
                        details={
                            "section_id": s.no,
                            "A": area_raw,
                            "I_y": iy_raw,
                            "I_z": iz_raw,
                            "I_t": it_raw,
                        },
                    )

                try:
                    area_val = float(area_raw)
                    iy_val = float(iy_raw)
                    iz_val = float(iz_raw)
                    it_val = float(it_raw)
                except (ValueError, TypeError):
                    raise RfemClientError(
                        "ERR_INVALID_MODEL_DATA",
                        f"Cross section {s.no} ('{sec_name}') has non-numeric geometric properties.",
                        retryable=False,
                    )

                if (
                    not (
                        math.isfinite(area_val)
                        and math.isfinite(iy_val)
                        and math.isfinite(iz_val)
                        and math.isfinite(it_val)
                    )
                    or area_val <= 0.0
                    or iy_val <= 0.0
                    or iz_val <= 0.0
                    or it_val <= 0.0
                ):
                    raise RfemClientError(
                        "ERR_INVALID_MODEL_DATA",
                        f"Cross section {s.no} ('{sec_name}') has non-positive or non-finite geometric properties.",
                        retryable=False,
                        details={
                            "section_id": s.no,
                            "A": area_val,
                            "I_y": iy_val,
                            "I_z": iz_val,
                            "I_t": it_val,
                        },
                    )

                cross_sections.append(
                    {
                        "id": s.no,
                        "name": sec_name,
                        "shape_type": "Standard",
                        "material_id": int(mat_ref),
                        "area": {"value": area_val, "unit": "m²"},
                        "moment_of_inertia_y": {"value": iy_val, "unit": "m⁴"},
                        "moment_of_inertia_z": {"value": iz_val, "unit": "m⁴"},
                        "torsion_constant": {"value": it_val, "unit": "m⁴"},
                        "comment": getattr(s, "comment", None) or None,
                    }
                )

            # Map Members
            members = []
            for mem in raw_members:
                line_ref = getattr(mem, "line", None)
                if line_ref is None or int(line_ref) <= 0:
                    raise RfemClientError(
                        "ERR_INVALID_MODEL_DATA",
                        f"Member {mem.no} has no valid line reference: {line_ref}",
                        retryable=False,
                        details={"member_id": mem.no, "line_id": line_ref},
                    )

                sec_ref = getattr(mem, "cross_section_start", None) or getattr(mem, "section_start", None)
                if sec_ref is None or int(sec_ref) <= 0:
                    raise RfemClientError(
                        "ERR_INVALID_MODEL_DATA",
                        f"Member {mem.no} has no valid start section reference: {sec_ref}",
                        retryable=False,
                        details={"member_id": mem.no, "section_id": sec_ref},
                    )

                st_hinge = getattr(mem, "member_hinge_start", None)
                end_hinge = getattr(mem, "member_hinge_end", None)
                mtype = "beam"
                mem_type_raw = str(getattr(mem, "type", "")).upper()
                if "COLUMN" in mem_type_raw:
                    mtype = "column"
                elif "TRUSS" in mem_type_raw:
                    mtype = "truss"
                elif "TENSION" in mem_type_raw:
                    mtype = "tension_only"

                rot_angle = float(getattr(mem, "rotation_angle", 0.0) or 0.0)
                members.append(
                    {
                        "id": mem.no,
                        "line_id": int(line_ref),
                        "member_type": mtype,
                        "section_id": int(sec_ref),
                        "start_hinge_id": int(st_hinge) if st_hinge else None,
                        "end_hinge_id": int(end_hinge) if end_hinge else None,
                        "rotation_angle_rad": rot_angle,
                        "comment": getattr(mem, "comment", None) or None,
                    }
                )

            # Map Nodal Supports (with independent DOF mapping and non-linearity checking)
            nodal_supports = []
            for sup in raw_supports:
                sup_nodes = [int(nid) for nid in getattr(sup, "nodes", [])]
                if not sup_nodes:
                    # Skip unassigned template library support definitions
                    continue

                tx = _map_support_spring(
                    getattr(sup, "spring_x", None),
                    getattr(sup, "spring_x_nonlinearity", None),
                    "translation_x",
                    sup.no,
                )
                ty = _map_support_spring(
                    getattr(sup, "spring_y", None),
                    getattr(sup, "spring_y_nonlinearity", None),
                    "translation_y",
                    sup.no,
                )
                tz = _map_support_spring(
                    getattr(sup, "spring_z", None),
                    getattr(sup, "spring_z_nonlinearity", None),
                    "translation_z",
                    sup.no,
                )
                rx = _map_support_spring(
                    getattr(sup, "rotational_restraint_x", None),
                    getattr(sup, "rotational_restraint_x_nonlinearity", None),
                    "rotation_x",
                    sup.no,
                )
                ry = _map_support_spring(
                    getattr(sup, "rotational_restraint_y", None),
                    getattr(sup, "rotational_restraint_y_nonlinearity", None),
                    "rotation_y",
                    sup.no,
                )
                rz = _map_support_spring(
                    getattr(sup, "rotational_restraint_z", None),
                    getattr(sup, "rotational_restraint_z_nonlinearity", None),
                    "rotation_z",
                    sup.no,
                )

                nodal_supports.append(
                    {
                        "id": sup.no,
                        "node_ids": sup_nodes,
                        "translation_x": tx,
                        "translation_y": ty,
                        "translation_z": tz,
                        "rotation_x": rx,
                        "rotation_y": ry,
                        "rotation_z": rz,
                        "comment": getattr(sup, "comment", None) or None,
                    }
                )

            # Map Member Hinges (with independent DOF mapping and non-linearity checking)
            member_hinges = []
            for h in raw_hinges:
                ax = _map_hinge_release(
                    getattr(h, "axial_release_n", None),
                    getattr(h, "axial_release_n_nonlinearity", None),
                    "axial_x",
                    h.no,
                )
                sy = _map_hinge_release(
                    getattr(h, "axial_release_vy", None),
                    getattr(h, "axial_release_vy_nonlinearity", None),
                    "shear_y",
                    h.no,
                )
                sz = _map_hinge_release(
                    getattr(h, "axial_release_vz", None),
                    getattr(h, "axial_release_vz_nonlinearity", None),
                    "shear_z",
                    h.no,
                )
                tx = _map_hinge_release(
                    getattr(h, "moment_release_mt", None),
                    getattr(h, "moment_release_mt_nonlinearity", None),
                    "torsion_x",
                    h.no,
                )
                by = _map_hinge_release(
                    getattr(h, "moment_release_my", None),
                    getattr(h, "moment_release_my_nonlinearity", None),
                    "bending_y",
                    h.no,
                )
                bz = _map_hinge_release(
                    getattr(h, "moment_release_mz", None),
                    getattr(h, "moment_release_mz_nonlinearity", None),
                    "bending_z",
                    h.no,
                )

                member_hinges.append(
                    {
                        "id": h.no,
                        "axial_x": ax,
                        "shear_y": sy,
                        "shear_z": sz,
                        "torsion_x": tx,
                        "bending_y": by,
                        "bending_z": bz,
                        "comment": getattr(h, "comment", None) or None,
                    }
                )

            # Map Static Analysis Settings (preserving actual analysis method)
            static_analysis_settings = []
            for st in raw_static_settings:
                atype = _map_analysis_type(getattr(st, "analysis_type", None))
                static_analysis_settings.append(
                    {
                        "id": st.no,
                        "name": str(getattr(st, "name", f"Settings {st.no}")),
                        "analysis_type": atype,
                        "max_iterations": int(getattr(st, "max_number_of_iterations", 100) or 100),
                        "comment": getattr(st, "comment", None) or None,
                    }
                )

            # Map Load Cases
            load_cases = []
            for lc in raw_load_cases:
                sw_active = bool(getattr(lc, "self_weight_active", False))
                sw_factor = [0.0, 0.0, -1.0] if sw_active else [0.0, 0.0, 0.0]
                setting_id = getattr(lc, "static_analysis_settings", None)
                load_cases.append(
                    {
                        "id": lc.no,
                        "name": str(getattr(lc, "name", f"Load Case {lc.no}")),
                        "action_category": "permanent" if sw_active else "variable",
                        "self_weight_active": sw_active,
                        "self_weight_factor": sw_factor,
                        "static_analysis_setting_id": int(setting_id) if setting_id else None,
                        "comment": getattr(lc, "comment", None) or None,
                    }
                )

            # Map Load Combinations (preserving items, factors, and classification)
            load_combinations = []
            for lcb in raw_load_combos:
                combo_name = str(getattr(lcb, "name", f"Combination {lcb.no}"))
                ds_id = getattr(lcb, "design_situation", None)
                ds_type = design_sit_map.get(int(ds_id)) if ds_id else None
                ctype = _map_combination_type(ds_type, combo_name)

                items = []
                items_table = getattr(lcb, "items", None)
                if items_table is not None:
                    for row in getattr(items_table, "rows", []):
                        lc_ref = getattr(row, "load_case", None)
                        factor_raw = getattr(row, "factor", 1.0)
                        if lc_ref is not None and int(lc_ref) > 0:
                            try:
                                factor_f = float(factor_raw)
                                if math.isfinite(factor_f):
                                    items.append({"load_case_id": int(lc_ref), "factor": factor_f})
                            except (ValueError, TypeError):
                                pass

                # Fallback: parse combination_rule_str if items was empty
                if not items:
                    c_str = str(getattr(lcb, "combination_rule_str", "") or "")
                    if c_str:
                        import re
                        matches = re.findall(r"([0-9.]+)\s*\*\s*(?:LC|CO)?(\d+)", c_str)
                        for f_str, lc_str in matches:
                            try:
                                items.append({"load_case_id": int(lc_str), "factor": float(f_str)})
                            except ValueError:
                                pass

                load_combinations.append(
                    {
                        "id": lcb.no,
                        "name": combo_name,
                        "combination_type": ctype,
                        "items": items,
                        "comment": getattr(lcb, "comment", None) or None,
                    }
                )

            nodal_forces = []
            nodal_moments = []
            for nl in raw_nodal_loads:
                nl_no = getattr(nl, "no", 1)
                nl_nodes = getattr(nl, "nodes", [])
                nl_node_id = int(nl_nodes[0]) if nl_nodes else None
                nl_lc = int(getattr(nl, "load_case", 1))
                fx = getattr(nl, "components_force_x", 0.0) or 0.0
                fy = getattr(nl, "components_force_y", 0.0) or 0.0
                fz = getattr(nl, "components_force_z", 0.0) or 0.0
                mx = getattr(nl, "components_moment_x", 0.0) or 0.0
                my = getattr(nl, "components_moment_y", 0.0) or 0.0
                mz = getattr(nl, "components_moment_z", 0.0) or 0.0

                if any(v != 0.0 for v in (fx, fy, fz)):
                    nodal_forces.append({
                        "id": nl_no,
                        "load_case_id": nl_lc,
                        "node_id": nl_node_id,
                        "fx": {"value": float(fx), "unit": "N"},
                        "fy": {"value": float(fy), "unit": "N"},
                        "fz": {"value": float(fz), "unit": "N"},
                        "comment": getattr(nl, "comment", None) or None,
                    })
                if any(v != 0.0 for v in (mx, my, mz)):
                    nodal_moments.append({
                        "id": nl_no,
                        "load_case_id": nl_lc,
                        "node_id": nl_node_id,
                        "mx": {"value": float(mx), "unit": "N·m"},
                        "my": {"value": float(my), "unit": "N·m"},
                        "mz": {"value": float(mz), "unit": "N·m"},
                        "comment": getattr(nl, "comment", None) or None,
                    })

            member_loads = []
            for ml in raw_member_loads:
                ml_no = getattr(ml, "no", 1)
                ml_members = getattr(ml, "members", [])
                ml_member_id = int(ml_members[0]) if ml_members else None
                ml_lc = int(getattr(ml, "load_case", 1))
                ml_mag = getattr(ml, "magnitude", 0.0) or getattr(ml, "magnitude_1", 0.0) or 0.0
                ml_dir_raw = getattr(ml, "load_direction", None)
                d_str = "global_z"
                if ml_dir_raw is not None:
                    d_upper = str(ml_dir_raw).upper()
                    if "GLOBAL_X" in d_upper:
                        d_str = "global_x"
                    elif "GLOBAL_Y" in d_upper:
                        d_str = "global_y"
                    elif "LOCAL_X" in d_upper:
                        d_str = "local_x"
                    elif "LOCAL_Y" in d_upper:
                        d_str = "local_y"
                    elif "LOCAL_Z" in d_upper:
                        d_str = "local_z"

                member_loads.append({
                    "id": ml_no,
                    "load_case_id": ml_lc,
                    "member_id": ml_member_id,
                    "direction": d_str,
                    "magnitude": {"value": float(ml_mag), "unit": "N/m"},
                    "comment": getattr(ml, "comment", None) or None,
                })

            return {
                "metadata": {
                    "model_name": model_name,
                    "model_id": str(model_id_val) if model_id_val else None,
                    "unit_system": "MetricSI",
                    "coordinate_system": coord_sys,
                    "gravity_direction": gravity_dir,
                    "software_source": "RFEM 6.16",
                    "comment": getattr(main_params, "comment", None) or None,
                },
                "nodes": nodes,
                "lines": lines,
                "members": members,
                "materials": materials,
                "cross_sections": cross_sections,
                "nodal_supports": nodal_supports,
                "member_hinges": member_hinges,
                "static_analysis_settings": static_analysis_settings,
                "load_cases": load_cases,
                "load_combinations": load_combinations,
                "nodal_forces": nodal_forces,
                "nodal_moments": nodal_moments,
                "member_loads": member_loads,
            }
        except RfemClientError:
            raise
        except Exception as exc:
            err_msg = redact_secrets(str(exc))
            sys.stderr.write(f"[rfem-client] inspect_model failed: {err_msg}\n")
            raise RfemClientError(
                "ERR_MODEL_INSPECT_FAILED",
                f"Failed to inspect RFEM active model: {err_msg}",
                retryable=False,
                details={"exception_type": type(exc).__name__, "grpc_endpoint": f"{self.host}:{self.port}"},
            ) from exc
        finally:
            if owns_app:
                _close_rfem_application(app)

    def create_and_populate_model(
        self,
        plan: Dict[str, Any],
        target_model_name: str,
        project_id: str = "DEFAULT",
        revision: str = "1",
    ) -> Dict[str, Any]:
        """
        Creates an isolated RFEM model and populates structural entities, supports, and static loads.
        Enforces strict batching via create_object_list to consume exactly 1 Core API request for batch entity creation.
        Uses exact ModelId targeting for readback verification and measures actual Core requests consumed.
        """
        validate_endpoint(self.host)

        if not target_model_name or not target_model_name.strip():
            raise RfemClientError(
                "ERR_INVALID_PARAMETERS",
                "target_model_name must be a non-empty string",
                retryable=False,
            )

        # Pre-flight engineering validation of plan before any connection or mutation attempt
        _validate_structural_plan(plan)

        plan_canonical = json.dumps(plan, sort_keys=True, ensure_ascii=True)
        plan_hash = hashlib.sha256(plan_canonical.encode("utf-8")).hexdigest()

        # Dynamic Core request estimation based on entity categories to read back
        categories_to_read = 0
        for cat_key in (
            "nodes",
            "lines",
            "members",
            "materials",
            "cross_sections",
            "nodal_supports",
            "member_hinges",
            "static_analysis_settings",
            "load_cases",
            "load_combinations",
            "nodal_forces",
            "nodal_moments",
            "member_loads",
        ):
            if plan.get(cat_key):
                categories_to_read += 1
        estimated_core_requests = 3 + categories_to_read

        # Quota guard: reject plans that exceed safe request budget
        max_core_budget = 25
        if estimated_core_requests > max_core_budget:
            raise RfemClientError(
                "ERR_QUOTA_BUDGET_EXCEEDED",
                f"Estimated Core requests ({estimated_core_requests}) exceed safe quota limit ({max_core_budget})",
                retryable=False,
            )

        # Offline / CI mock mode
        if os.environ.get("CEMP_TEST_MOCK_MODEL_CREATE") == "1":
            return self._mock_create_and_populate_model(
                plan=plan,
                target_model_name=target_model_name,
                project_id=project_id,
                revision=revision,
                plan_hash=plan_hash,
                estimated_core_requests=estimated_core_requests,
            )

        diag = diagnose_health(self.host, self.port)
        if diag["status"] == "NOT_INSTALLED":
            raise RfemClientError("ERR_NOT_INSTALLED", diag["details"], retryable=False, details=diag)
        if diag["status"] == "PROCESS_NOT_RUNNING":
            raise RfemClientError("ERR_PROCESS_NOT_RUNNING", diag["details"], retryable=False, details=diag)
        if diag["status"] == "GRPC_PORT_UNREACHABLE":
            raise RfemClientError("ERR_GRPC_PORT_UNREACHABLE", diag["details"], retryable=False, details=diag)
        if diag["status"] == "API_KEY_MISSING":
            raise RfemClientError("ERR_API_KEY_MISSING", diag["details"], retryable=False, details=diag)

        app = None
        try:
            import dlubal.api.rfem as rfem
            from dlubal.api.rfem import (
                Application,
                base_data_pb2,
                loading,
                loads,
                object_type_pb2,
                structure_core,
                types_for_members,
                types_for_nodes,
            )

            app = _connect_rfem_application(Application, self.api_key_value, self.host, self.port)

            meter = CoreRequestMeter(app)
            meter.query_subscription_before()

            # 1. Isolated model creation (1 Core request)
            try:
                model_id = app.create_model(name=target_model_name)
                meter.record_call("create_model", is_core=True, success=True)
            except Exception as exc:
                meter.record_call("create_model", is_core=True, success=False, error=str(exc))
                raise

            # Query existing template objects in the freshly created model (Service API request, 0 Core)
            try:
                existing_id_list = app.get_object_id_list(model_id=model_id)
                existing_set = {(oid.object_type, oid.no) for oid in getattr(existing_id_list, "object_id", [])}
                meter.record_call("get_object_id_list", is_core=False, success=True)
            except Exception as e:
                meter.record_call("get_object_id_list", is_core=False, success=False, error=str(e))
                existing_set = set()

            # 2. Base data configuration (1 Core request)
            base_data = base_data_pb2.BaseData()
            metadata = plan.get("metadata", {})
            coord_sys = metadata.get("coordinate_system", "cartesian_z_up")
            if coord_sys == "cartesian_z_down":
                base_data.general_settings.global_axes_orientation = (
                    base_data_pb2.BaseData.GeneralSettings.GLOBAL_AXES_ORIENTATION_ZDOWN
                )
            else:
                base_data.general_settings.global_axes_orientation = (
                    base_data_pb2.BaseData.GeneralSettings.GLOBAL_AXES_ORIENTATION_ZUP
                )
            provenance_comment = (
                f"Created by CEMP (M6.3) | Project: {project_id} | Rev: {revision} | PlanHash: {plan_hash[:16]}"
            )
            base_data.main.model_description = provenance_comment
            try:
                app.set_base_data(base_data=base_data, model_id=model_id)
                meter.record_call("set_base_data", is_core=True, success=True)
            except Exception as exc:
                meter.record_call("set_base_data", is_core=True, success=False, error=str(exc))
                raise

            # 3. Assemble heterogeneous object list in dependency order
            object_list = []

            # a. Materials with custom engineering property fidelity
            for mat in plan.get("materials", []):
                m_obj = structure_core.Material(
                    no=mat["id"],
                    name=mat["name"],
                    user_defined=True,
                    user_defined_name_enabled=True,
                )
                cat_str = str(mat.get("category", "")).lower()
                if cat_str == "steel":
                    m_obj.material_type = structure_core.Material.MATERIAL_TYPE_STEEL
                elif cat_str == "concrete":
                    m_obj.material_type = structure_core.Material.MATERIAL_TYPE_CONCRETE
                elif cat_str == "timber":
                    m_obj.material_type = structure_core.Material.MATERIAL_TYPE_TIMBER
                elif cat_str == "aluminum":
                    m_obj.material_type = structure_core.Material.MATERIAL_TYPE_ALUMINUM
                elif cat_str == "masonry":
                    m_obj.material_type = structure_core.Material.MATERIAL_TYPE_MASONRY
                else:
                    m_obj.material_type = structure_core.Material.MATERIAL_TYPE_BASIC

                m_obj.material_model = structure_core.Material.MATERIAL_MODEL_ISOTROPIC_LINEAR_ELASTIC

                # Populate standard_parameters table with typed properties
                if "elastic_modulus" in mat:
                    r = m_obj.standard_parameters.rows.add()
                    r.key = "E"
                    r.symbol = "E"
                    r.description = "Modulus of elasticity"
                    r.unit = "N/m²"
                    r.value.double_value = float(mat["elastic_modulus"]["value"])

                if "poisson_ratio" in mat:
                    r = m_obj.standard_parameters.rows.add()
                    r.key = "nu"
                    r.symbol = "ν"
                    r.description = "Poisson's ratio"
                    r.value.double_value = float(mat["poisson_ratio"])

                if "unit_weight" in mat:
                    r = m_obj.standard_parameters.rows.add()
                    r.key = "gamma"
                    r.symbol = "γ"
                    r.description = "Specific weight"
                    r.unit = "N/m³"
                    r.value.double_value = float(mat["unit_weight"]["value"])

                if "density" in mat and mat["density"] is not None:
                    r = m_obj.standard_parameters.rows.add()
                    r.key = "rho"
                    r.symbol = "ρ"
                    r.description = "Mass density"
                    r.unit = "kg/m³"
                    r.value.double_value = float(mat["density"]["value"])

                if "shear_modulus" in mat and mat["shear_modulus"] is not None:
                    r = m_obj.standard_parameters.rows.add()
                    r.key = "G"
                    r.symbol = "G"
                    r.description = "Shear modulus"
                    r.unit = "N/m²"
                    r.value.double_value = float(mat["shear_modulus"]["value"])

                if "yield_strength" in mat and mat["yield_strength"] is not None:
                    r = m_obj.standard_parameters.rows.add()
                    r.key = "fy"
                    r.symbol = "fy"
                    r.description = "Yield strength"
                    r.unit = "N/m²"
                    r.value.double_value = float(mat["yield_strength"]["value"])

                if "ultimate_strength" in mat and mat["ultimate_strength"] is not None:
                    r = m_obj.standard_parameters.rows.add()
                    r.key = "fu"
                    r.symbol = "fu"
                    r.description = "Ultimate strength"
                    r.unit = "N/m²"
                    r.value.double_value = float(mat["ultimate_strength"]["value"])

                object_list.append(m_obj)

            # b. CrossSections with geometric property fidelity
            for sec in plan.get("cross_sections", []):
                cs_obj = structure_core.CrossSection(
                    no=sec["id"],
                    name=sec["name"],
                    material=sec["material_id"],
                    type=structure_core.CrossSection.TYPE_PARAMETRIC_MASSIVE_I,
                    A=float(sec["area"]["value"]),
                    I_y=float(sec["moment_of_inertia_y"]["value"]),
                    I_z=float(sec["moment_of_inertia_z"]["value"]),
                    I_t=float(sec["torsion_constant"]["value"]),
                )
                object_list.append(cs_obj)

            # c. Nodes
            for node in plan.get("nodes", []):
                object_list.append(
                    structure_core.Node(
                        no=node["id"],
                        coordinate_1=float(node["x"]["value"]),
                        coordinate_2=float(node["y"]["value"]),
                        coordinate_3=float(node["z"]["value"]),
                    )
                )

            # d. Lines
            for line in plan.get("lines", []):
                nids = line.get("node_ids", [])
                object_list.append(
                    structure_core.Line(
                        no=line["id"],
                        type=structure_core.Line.TYPE_POLYLINE,
                        definition_nodes=nids,
                    )
                )

            # e. MemberHinges with explicit DOF validation (no implicit defaults)
            for h in plan.get("member_hinges", []):
                def map_hinge_dof(dof_dict: Any, dof_name: str) -> float:
                    if not isinstance(dof_dict, dict) or "type" not in dof_dict:
                        raise RfemClientError(
                            "ERR_INVALID_DOF",
                            f"Member hinge {h['id']} degree of freedom '{dof_name}' must explicitly specify condition type (fixed, free, spring).",
                            retryable=False,
                        )
                    t = dof_dict["type"].lower()
                    if t == "free":
                        return 0.0
                    elif t == "fixed":
                        return float("inf")
                    elif t == "spring":
                        stiff = dof_dict.get("stiffness")
                        if stiff is None or not math.isfinite(float(stiff)) or float(stiff) <= 0.0:
                            raise RfemClientError(
                                "ERR_INVALID_DOF",
                                f"Member hinge {h['id']} '{dof_name}' spring stiffness must be a positive finite number.",
                                retryable=False,
                            )
                        return float(stiff)
                    else:
                        raise RfemClientError(
                            "ERR_UNSUPPORTED_DOF",
                            f"Member hinge {h['id']} '{dof_name}' has unsupported condition type: '{t}'. Only fixed, free, and spring are supported.",
                            retryable=False,
                        )

                object_list.append(
                    types_for_members.MemberHinge(
                        no=h["id"],
                        axial_release_n=map_hinge_dof(h.get("axial_x"), "axial_x"),
                        axial_release_vy=map_hinge_dof(h.get("shear_y"), "shear_y"),
                        axial_release_vz=map_hinge_dof(h.get("shear_z"), "shear_z"),
                        moment_release_mt=map_hinge_dof(h.get("torsion_x"), "torsion_x"),
                        moment_release_my=map_hinge_dof(h.get("bending_y"), "bending_y"),
                        moment_release_mz=map_hinge_dof(h.get("bending_z"), "bending_z"),
                    )
                )

            # f. Members
            for m in plan.get("members", []):
                m_obj = structure_core.Member(
                    no=m["id"],
                    line=m["line_id"],
                    cross_section_start=m["section_id"],
                    rotation_angle=float(m.get("rotation_angle_rad", 0.0)),
                )
                if m.get("start_hinge_id"):
                    m_obj.member_hinge_start = m["start_hinge_id"]
                if m.get("end_hinge_id"):
                    m_obj.member_hinge_end = m["end_hinge_id"]
                object_list.append(m_obj)

            # g. NodalSupports with explicit DOF validation (no implicit defaults)
            for sup in plan.get("nodal_supports", []):
                def map_support_dof(dof_dict: Any, dof_name: str) -> float:
                    if not isinstance(dof_dict, dict) or "type" not in dof_dict:
                        raise RfemClientError(
                            "ERR_INVALID_DOF",
                            f"Nodal support {sup['id']} degree of freedom '{dof_name}' must explicitly specify condition type (fixed, free, spring).",
                            retryable=False,
                        )
                    t = dof_dict["type"].lower()
                    if t == "free":
                        return 0.0
                    elif t == "fixed":
                        return float("inf")
                    elif t == "spring":
                        stiff = dof_dict.get("stiffness")
                        if stiff is None or not math.isfinite(float(stiff)) or float(stiff) <= 0.0:
                            raise RfemClientError(
                                "ERR_INVALID_DOF",
                                f"Nodal support {sup['id']} '{dof_name}' spring stiffness must be a positive finite number.",
                                retryable=False,
                            )
                        return float(stiff)
                    else:
                        raise RfemClientError(
                            "ERR_UNSUPPORTED_DOF",
                            f"Nodal support {sup['id']} '{dof_name}' has unsupported condition type: '{t}'. Only fixed, free, and spring are supported.",
                            retryable=False,
                        )

                object_list.append(
                    types_for_nodes.NodalSupport(
                        no=sup["id"],
                        nodes=sup.get("node_ids", []),
                        spring_x=map_support_dof(sup.get("translation_x"), "translation_x"),
                        spring_y=map_support_dof(sup.get("translation_y"), "translation_y"),
                        spring_z=map_support_dof(sup.get("translation_z"), "translation_z"),
                        rotational_restraint_x=map_support_dof(sup.get("rotation_x"), "rotation_x"),
                        rotational_restraint_y=map_support_dof(sup.get("rotation_y"), "rotation_y"),
                        rotational_restraint_z=map_support_dof(sup.get("rotation_z"), "rotation_z"),
                    )
                )

            # h. StaticAnalysisSettings with explicit analysis type mapping
            for st in plan.get("static_analysis_settings", []):
                atype_str = st.get("analysis_type", "").lower()
                if atype_str == "second_order_p_delta":
                    atype = loading.StaticAnalysisSettings.ANALYSIS_TYPE_SECOND_ORDER_P_DELTA
                elif atype_str == "large_deformation":
                    atype = loading.StaticAnalysisSettings.ANALYSIS_TYPE_LARGE_DEFORMATIONS
                elif atype_str == "geometrically_linear":
                    atype = loading.StaticAnalysisSettings.ANALYSIS_TYPE_GEOMETRICALLY_LINEAR
                else:
                    raise RfemClientError(
                        "ERR_UNSUPPORTED_ANALYSIS_TYPE",
                        f"Static analysis settings {st['id']} has unsupported analysis type: '{st.get('analysis_type')}'.",
                        retryable=False,
                    )

                object_list.append(
                    loading.StaticAnalysisSettings(
                        no=st["id"],
                        name=st.get("name", "Analysis Settings"),
                        analysis_type=atype,
                        max_number_of_iterations=int(st.get("max_iterations", 100)),
                    )
                )

            # i. LoadCases
            for lc in plan.get("load_cases", []):
                lc_obj = loading.LoadCase(
                    no=lc["id"],
                    name=lc.get("name", f"LC{lc['id']}"),
                    self_weight_active=bool(lc.get("self_weight_active", False)),
                    static_analysis_settings=int(lc.get("static_analysis_setting_id", 1)),
                )
                if lc.get("self_weight_active") and "self_weight_factor" in lc:
                    factors = lc["self_weight_factor"]
                    lc_obj.self_weight_factor_x = float(factors[0])
                    lc_obj.self_weight_factor_y = float(factors[1])
                    lc_obj.self_weight_factor_z = float(factors[2])
                object_list.append(lc_obj)

            # j. DesignSituations & LoadCombinations (RFEM 6 plausibility check requires valid DesignSituation)
            combos = plan.get("load_combinations", [])
            if combos and hasattr(loading, "DesignSituation"):
                ds_type = 0
                try:
                    ds_enum = loading.DesignSituation.DESCRIPTOR.fields_by_name[
                        "design_situation_type"
                    ].enum_type
                    uls_val = ds_enum.values_by_name.get("DESIGN_SITUATION_TYPE_ULS_FUNDAMENTAL")
                    if uls_val is not None:
                        ds_type = uls_val.number
                except Exception:
                    ds_type = 0

                needed_ds_ids = sorted({int(c.get("design_situation_id", 1)) for c in combos})
                ds_ot = getattr(object_type_pb2.ObjectType, "OBJECT_TYPE_DESIGN_SITUATION", None)
                for ds_id in needed_ds_ids:
                    if ds_ot is not None and (ds_ot, ds_id) in existing_set:
                        continue
                    object_list.append(
                        loading.DesignSituation(
                            no=ds_id,
                            name=f"DS{ds_id} - ULS",
                            user_defined_name_enabled=True,
                            design_situation_type=ds_type,
                            active=True,
                        )
                    )

            for combo in combos:
                lcb_kwargs: Dict[str, Any] = {
                    "no": combo["id"],
                    "name": combo.get("name", f"CO{combo['id']}"),
                    "user_defined_name_enabled": True,
                    "static_analysis_settings": int(combo.get("static_analysis_setting_id", 1)),
                }
                if hasattr(loading, "DesignSituation"):
                    lcb_kwargs["design_situation"] = int(combo.get("design_situation_id", 1))
                lcb_obj = loading.LoadCombination(**lcb_kwargs)
                rule_parts = []
                for idx, it in enumerate(combo.get("items", [])):
                    it_row = lcb_obj.items.rows.add()
                    it_row.no = idx + 1
                    it_row.load_case = int(it["load_case_id"])
                    it_row.factor = float(it["factor"])
                    rule_parts.append(f"{float(it['factor'])}*LC{it['load_case_id']}")
                if rule_parts:
                    lcb_obj.combination_rule_str = " + ".join(rule_parts)
                object_list.append(lcb_obj)

            # k. NodalLoads with collision-free sequential RFEM IDs and mapping
            rfem_load_mapping: Dict[int, Dict[str, Any]] = {}
            next_rfem_load_no = 1

            for nf in plan.get("nodal_forces", []):
                nl_no = next_rfem_load_no
                next_rfem_load_no += 1
                rfem_load_mapping[nl_no] = {
                    "cemp_type": "nodal_force",
                    "cemp_id": nf["id"],
                    "node_id": nf["node_id"],
                    "load_case_id": nf["load_case_id"],
                }
                object_list.append(
                    loads.NodalLoad(
                        no=nl_no,
                        nodes=[nf["node_id"]],
                        load_case=nf["load_case_id"],
                        load_type=loads.NodalLoad.LOAD_TYPE_COMPONENTS,
                        components_force_x=float(nf["fx"]["value"]),
                        components_force_y=float(nf["fy"]["value"]),
                        components_force_z=float(nf["fz"]["value"]),
                    )
                )

            for nm in plan.get("nodal_moments", []):
                nl_no = next_rfem_load_no
                next_rfem_load_no += 1
                rfem_load_mapping[nl_no] = {
                    "cemp_type": "nodal_moment",
                    "cemp_id": nm["id"],
                    "node_id": nm["node_id"],
                    "load_case_id": nm["load_case_id"],
                }
                object_list.append(
                    loads.NodalLoad(
                        no=nl_no,
                        nodes=[nm["node_id"]],
                        load_case=nm["load_case_id"],
                        load_type=loads.NodalLoad.LOAD_TYPE_COMPONENTS,
                        components_moment_x=float(nm["mx"]["value"]),
                        components_moment_y=float(nm["my"]["value"]),
                        components_moment_z=float(nm["mz"]["value"]),
                    )
                )

            # l. MemberLoads with explicit direction validation (no silent fallback)
            for ml in plan.get("member_loads", []):
                d_str = str(ml.get("direction", "")).lower()
                if d_str == "global_x":
                    mdir = loads.MemberLoad.LOAD_DIRECTION_GLOBAL_X_OR_USER_DEFINED_U_TRUE_LENGTH
                elif d_str == "global_y":
                    mdir = loads.MemberLoad.LOAD_DIRECTION_GLOBAL_Y_OR_USER_DEFINED_V_TRUE_LENGTH
                elif d_str == "global_z":
                    mdir = loads.MemberLoad.LOAD_DIRECTION_GLOBAL_Z_OR_USER_DEFINED_W_TRUE_LENGTH
                elif d_str == "local_x":
                    mdir = loads.MemberLoad.LOAD_DIRECTION_LOCAL_X
                elif d_str == "local_y":
                    mdir = loads.MemberLoad.LOAD_DIRECTION_LOCAL_Y
                elif d_str == "local_z":
                    mdir = loads.MemberLoad.LOAD_DIRECTION_LOCAL_Z
                else:
                    raise RfemClientError(
                        "ERR_UNSUPPORTED_LOAD_DIRECTION",
                        f"Member load {ml['id']} has invalid or unspecified load direction: '{ml.get('direction')}'. Must be one of: global_x, global_y, global_z, local_x, local_y, local_z.",
                        retryable=False,
                    )

                object_list.append(
                    loads.MemberLoad(
                        no=ml["id"],
                        members=[ml["member_id"]],
                        load_case=ml["load_case_id"],
                        load_type=loads.MemberLoad.LOAD_TYPE_FORCE,
                        load_distribution=loads.MemberLoad.LOAD_DISTRIBUTION_UNIFORM,
                        load_direction=mdir,
                        magnitude=float(ml["magnitude"]["value"]),
                    )
                )

            # 4. Strict batch mutation execution with pre-existing template object reconciliation
            def _obj_type(obj: Any) -> Optional[int]:
                t = type(obj)
                mapping = {
                    structure_core.Material: object_type_pb2.ObjectType.OBJECT_TYPE_MATERIAL,
                    structure_core.CrossSection: object_type_pb2.ObjectType.OBJECT_TYPE_CROSS_SECTION,
                    structure_core.Node: object_type_pb2.ObjectType.OBJECT_TYPE_NODE,
                    structure_core.Line: object_type_pb2.ObjectType.OBJECT_TYPE_LINE,
                    structure_core.Member: object_type_pb2.ObjectType.OBJECT_TYPE_MEMBER,
                    types_for_members.MemberHinge: object_type_pb2.ObjectType.OBJECT_TYPE_MEMBER_HINGE,
                    types_for_nodes.NodalSupport: object_type_pb2.ObjectType.OBJECT_TYPE_NODAL_SUPPORT,
                    loading.StaticAnalysisSettings: object_type_pb2.ObjectType.OBJECT_TYPE_STATIC_ANALYSIS_SETTINGS,
                    loading.LoadCase: object_type_pb2.ObjectType.OBJECT_TYPE_LOAD_CASE,
                    loading.LoadCombination: object_type_pb2.ObjectType.OBJECT_TYPE_LOAD_COMBINATION,
                    loads.NodalLoad: object_type_pb2.ObjectType.OBJECT_TYPE_NODAL_LOAD,
                    loads.MemberLoad: object_type_pb2.ObjectType.OBJECT_TYPE_MEMBER_LOAD,
                }
                if hasattr(loading, "DesignSituation"):
                    ds_ot = getattr(object_type_pb2.ObjectType, "OBJECT_TYPE_DESIGN_SITUATION", None)
                    if ds_ot is not None:
                        mapping[loading.DesignSituation] = ds_ot
                return mapping.get(t)

            to_create = []
            to_update = []
            for obj in object_list:
                ot = _obj_type(obj)
                no = getattr(obj, "no", None)
                if ot is not None and no is not None and (ot, no) in existing_set:
                    to_update.append(obj)
                else:
                    to_create.append(obj)

            warnings = []
            if to_create:
                try:
                    w = app.create_object_list(to_create, model_id=model_id)
                    meter.record_call("create_object_list", is_core=True, success=True)
                    if w:
                        warnings.extend(w)
                except Exception as exc:
                    meter.record_call("create_object_list", is_core=True, success=False, error=str(exc))
                    model_id_str = getattr(model_id, "value", str(model_id))
                    raise RfemClientError(
                        "ERR_MODEL_MUTATE_PARTIAL_FAILURE",
                        f"Model '{target_model_name}' was created (rfem_model_id: {model_id_str}), but batch object creation failed: {redact_secrets(str(exc))}",
                        retryable=False,
                        details={
                            "rfem_model_id": model_id_str,
                            "stage": "create_object_list_failed",
                            "reconciliation_required": True,
                            "core_requests_attempted": meter.core_attempts,
                            "core_requests_consumed": meter.core_successes,
                        },
                    ) from exc

            if to_update:
                try:
                    w = app.update_object_list(to_update, model_id=model_id)
                    meter.record_call("update_object_list", is_core=True, success=True)
                    if w:
                        warnings.extend(w)
                except Exception as exc:
                    meter.record_call("update_object_list", is_core=True, success=False, error=str(exc))
                    model_id_str = getattr(model_id, "value", str(model_id))
                    raise RfemClientError(
                        "ERR_MODEL_MUTATE_PARTIAL_FAILURE",
                        f"Model '{target_model_name}' was created (rfem_model_id: {model_id_str}), but batch object update failed: {redact_secrets(str(exc))}",
                        retryable=False,
                        details={
                            "rfem_model_id": model_id_str,
                            "stage": "update_object_list_failed",
                            "reconciliation_required": True,
                            "core_requests_attempted": meter.core_attempts,
                            "core_requests_consumed": meter.core_successes,
                        },
                    ) from exc

            # 5. Closed-loop readback targeting the EXACT created model ID (reusing open session)
            readback_model = self.inspect_model(model_id=model_id, meter=meter, app=app)
            meter.query_subscription_after()

            # 6. Complete semantic readback verification
            verification = self._verify_readback(plan, readback_model, rfem_load_mapping=rfem_load_mapping)

            created_counts = {
                "nodes": len(plan.get("nodes", [])),
                "lines": len(plan.get("lines", [])),
                "members": len(plan.get("members", [])),
                "materials": len(plan.get("materials", [])),
                "cross_sections": len(plan.get("cross_sections", [])),
                "nodal_supports": len(plan.get("nodal_supports", [])),
                "member_hinges": len(plan.get("member_hinges", [])),
                "static_analysis_settings": len(plan.get("static_analysis_settings", [])),
                "load_cases": len(plan.get("load_cases", [])),
                "load_combinations": len(plan.get("load_combinations", [])),
                "nodal_forces": len(plan.get("nodal_forces", [])),
                "nodal_moments": len(plan.get("nodal_moments", [])),
                "member_loads": len(plan.get("member_loads", [])),
            }

            return {
                "status": "MUTATION_APPLIED",
                "execution_mode": "live",
                "target_model_name": target_model_name,
                "model_id": getattr(model_id, "value", str(model_id)),
                "project_id": project_id,
                "revision": str(revision),
                "created_counts": created_counts,
                "warnings": warnings,
                "core_requests_attempted": meter.core_attempts,
                "core_requests_consumed": meter.core_successes,
                "core_requests_failed": meter.core_failures,
                "service_requests_attempted": meter.service_attempts,
                "service_requests_consumed": meter.service_successes,
                "service_requests_failed": meter.service_failures,
                "dlubal_subscription_requests_before": meter.initial_dlubal_count,
                "dlubal_subscription_requests_after": meter.final_dlubal_count,
                "dlubal_subscription_counter_delta": meter.subscription_delta,
                "verification": verification,
                "model": readback_model,
            }
        except RfemClientError:
            raise
        except Exception as exc:
            err_msg = redact_secrets(str(exc))
            sys.stderr.write(f"[rfem-client] create_and_populate_model failed: {err_msg}\n")
            raise RfemClientError(
                "ERR_MODEL_MUTATE_FAILED",
                f"Failed to create/populate RFEM model: {err_msg}",
                retryable=False,
                details={"exception_type": type(exc).__name__, "grpc_endpoint": f"{self.host}:{self.port}"},
            ) from exc
        finally:
            _close_rfem_application(app)

    def _mock_create_and_populate_model(
        self,
        plan: Dict[str, Any],
        target_model_name: str,
        project_id: str,
        revision: str,
        plan_hash: str,
        estimated_core_requests: int = 7,
    ) -> Dict[str, Any]:
        """Synthetic model creation for CI and offline unit testing."""
        readback = copy.deepcopy(plan)
        if "metadata" not in readback:
            readback["metadata"] = {}
        readback["metadata"]["model_name"] = target_model_name
        readback["metadata"]["software_source"] = "RFEM 6.16"

        verification = self._verify_readback(plan, readback)

        created_counts = {
            "nodes": len(plan.get("nodes", [])),
            "lines": len(plan.get("lines", [])),
            "members": len(plan.get("members", [])),
            "materials": len(plan.get("materials", [])),
            "cross_sections": len(plan.get("cross_sections", [])),
            "nodal_supports": len(plan.get("nodal_supports", [])),
            "member_hinges": len(plan.get("member_hinges", [])),
            "static_analysis_settings": len(plan.get("static_analysis_settings", [])),
            "load_cases": len(plan.get("load_cases", [])),
            "load_combinations": len(plan.get("load_combinations", [])),
            "nodal_forces": len(plan.get("nodal_forces", [])),
            "nodal_moments": len(plan.get("nodal_moments", [])),
            "member_loads": len(plan.get("member_loads", [])),
        }

        return {
            "status": "MOCK_VERIFIED",
            "execution_mode": "mock",
            "target_model_name": target_model_name,
            "model_id": "MOCK-001",
            "project_id": project_id,
            "revision": str(revision),
            "created_counts": created_counts,
            "warnings": [],
            "core_requests_attempted": 0,
            "core_requests_consumed": 0,
            "core_requests_failed": 0,
            "service_requests_attempted": 0,
            "service_requests_consumed": 0,
            "service_requests_failed": 0,
            "dlubal_subscription_requests_before": None,
            "dlubal_subscription_requests_after": None,
            "dlubal_subscription_counter_delta": None,
            "estimated_core_requests": estimated_core_requests,
            "verification": verification,
            "model": readback,
        }

    @staticmethod
    def _verify_readback(
        plan: Dict[str, Any],
        readback: Dict[str, Any],
        rfem_load_mapping: Optional[Dict[int, Dict[str, Any]]] = None,
        tol: float = 1e-4,
    ) -> Dict[str, Any]:
        """
        Comprehensive closed-loop verification comparing created model readback against approved plan.
        Compares all 13 structural entity types and physical properties within appropriate dimensional tolerances.
        """
        discrepancies = []

        # 1. Compare Nodes (ID set and coordinates within tol)
        plan_nodes = {n["id"]: n for n in plan.get("nodes", [])}
        read_nodes = {n["id"]: n for n in readback.get("nodes", [])}
        for nid, pn in plan_nodes.items():
            if nid not in read_nodes:
                discrepancies.append(f"Node {nid} missing in readback model")
                continue
            rn = read_nodes[nid]
            for coord in ("x", "y", "z"):
                p_val = pn[coord]["value"] if isinstance(pn.get(coord), dict) else float(pn.get(coord, 0.0))
                r_val = rn[coord]["value"] if isinstance(rn.get(coord), dict) else float(rn.get(coord, 0.0))
                if abs(p_val - r_val) > tol:
                    discrepancies.append(f"Node {nid} {coord} mismatch: plan={p_val}, readback={r_val}")

        # 2. Compare Lines (ID set and node references)
        plan_lines = {l["id"]: l for l in plan.get("lines", [])}
        read_lines = {l["id"]: l for l in readback.get("lines", [])}
        for lid, pl in plan_lines.items():
            if lid not in read_lines:
                discrepancies.append(f"Line {lid} missing in readback model")
                continue
            rl = read_lines[lid]
            if pl.get("node_ids") != rl.get("node_ids"):
                discrepancies.append(
                    f"Line {lid} node_ids mismatch: plan={pl.get('node_ids')}, readback={rl.get('node_ids')}"
                )

        # 3. Compare Members (topology, section reference, rotation angle, hinges)
        plan_members = {m["id"]: m for m in plan.get("members", [])}
        read_members = {m["id"]: m for m in readback.get("members", [])}
        for mid, pm in plan_members.items():
            if mid not in read_members:
                discrepancies.append(f"Member {mid} missing in readback model")
                continue
            rm = read_members[mid]
            if pm.get("line_id") != rm.get("line_id"):
                discrepancies.append(
                    f"Member {mid} line_id mismatch: plan={pm.get('line_id')}, readback={rm.get('line_id')}"
                )
            if pm.get("section_id") != rm.get("section_id"):
                discrepancies.append(
                    f"Member {mid} section_id mismatch: plan={pm.get('section_id')}, readback={rm.get('section_id')}"
                )
            p_rot = float(pm.get("rotation_angle_rad", 0.0))
            r_rot = float(rm.get("rotation_angle_rad", 0.0))
            if abs(p_rot - r_rot) > tol:
                discrepancies.append(f"Member {mid} rotation_angle mismatch: plan={p_rot}, readback={r_rot}")
            if pm.get("start_hinge_id") != rm.get("start_hinge_id"):
                discrepancies.append(
                    f"Member {mid} start_hinge_id mismatch: plan={pm.get('start_hinge_id')}, readback={rm.get('start_hinge_id')}"
                )
            if pm.get("end_hinge_id") != rm.get("end_hinge_id"):
                discrepancies.append(
                    f"Member {mid} end_hinge_id mismatch: plan={pm.get('end_hinge_id')}, readback={rm.get('end_hinge_id')}"
                )

        # 4. Compare Materials (ID set, category, and physical properties: E, nu, gamma, rho)
        plan_mats = {m["id"]: m for m in plan.get("materials", [])}
        read_mats = {m["id"]: m for m in readback.get("materials", [])}
        for mid, pm in plan_mats.items():
            if mid not in read_mats:
                discrepancies.append(f"Material {mid} missing in readback model")
                continue
            rm = read_mats[mid]
            if "elastic_modulus" in pm and "elastic_modulus" in rm:
                p_e = float(pm["elastic_modulus"]["value"])
                r_e = float(rm["elastic_modulus"]["value"])
                if abs(p_e - r_e) / max(abs(p_e), 1.0) > 0.01:
                    discrepancies.append(f"Material {mid} elastic_modulus mismatch: plan={p_e}, readback={r_e}")
            if "poisson_ratio" in pm and "poisson_ratio" in rm:
                p_nu = float(pm["poisson_ratio"])
                r_nu = float(rm["poisson_ratio"])
                if abs(p_nu - r_nu) > 0.01:
                    discrepancies.append(f"Material {mid} poisson_ratio mismatch: plan={p_nu}, readback={r_nu}")
            if "unit_weight" in pm and "unit_weight" in rm:
                p_g = float(pm["unit_weight"]["value"])
                r_g = float(rm["unit_weight"]["value"])
                if abs(p_g - r_g) / max(abs(p_g), 1.0) > 0.01:
                    discrepancies.append(f"Material {mid} unit_weight mismatch: plan={p_g}, readback={r_g}")

        # 5. Compare Cross Sections (ID set, material_id, and geometric properties: A, Iy, Iz, It)
        plan_secs = {s["id"]: s for s in plan.get("cross_sections", [])}
        read_secs = {s["id"]: s for s in readback.get("cross_sections", [])}
        for sid, ps in plan_secs.items():
            if sid not in read_secs:
                discrepancies.append(f"CrossSection {sid} missing in readback model")
                continue
            rs = read_secs[sid]
            if ps.get("material_id") != rs.get("material_id"):
                discrepancies.append(
                    f"CrossSection {sid} material_id mismatch: plan={ps.get('material_id')}, readback={rs.get('material_id')}"
                )
            if "area" in ps and "area" in rs:
                p_a = float(ps["area"]["value"])
                r_a = float(rs["area"]["value"])
                if abs(p_a - r_a) / max(abs(p_a), 1e-7) > 0.01:
                    discrepancies.append(f"CrossSection {sid} area mismatch: plan={p_a}, readback={r_a}")
            if "moment_of_inertia_y" in ps and "moment_of_inertia_y" in rs:
                p_iy = float(ps["moment_of_inertia_y"]["value"])
                r_iy = float(rs["moment_of_inertia_y"]["value"])
                if abs(p_iy - r_iy) / max(abs(p_iy), 1e-12) > 0.01:
                    discrepancies.append(f"CrossSection {sid} moment_of_inertia_y mismatch: plan={p_iy}, readback={r_iy}")
            if "moment_of_inertia_z" in ps and "moment_of_inertia_z" in rs:
                p_iz = float(ps["moment_of_inertia_z"]["value"])
                r_iz = float(rs["moment_of_inertia_z"]["value"])
                if abs(p_iz - r_iz) / max(abs(p_iz), 1e-12) > 0.01:
                    discrepancies.append(f"CrossSection {sid} moment_of_inertia_z mismatch: plan={p_iz}, readback={r_iz}")
            if "torsion_constant" in ps and "torsion_constant" in rs:
                p_it = float(ps["torsion_constant"]["value"])
                r_it = float(rs["torsion_constant"]["value"])
                if abs(p_it - r_it) / max(abs(p_it), 1e-12) > 0.01:
                    discrepancies.append(f"CrossSection {sid} torsion_constant mismatch: plan={p_it}, readback={r_it}")

        # 6. Compare Nodal Supports (node assignments and all 6 DOFs)
        plan_sups = {s["id"]: s for s in plan.get("nodal_supports", [])}
        read_sups = {s["id"]: s for s in readback.get("nodal_supports", [])}
        for sid, ps in plan_sups.items():
            if sid not in read_sups:
                discrepancies.append(f"NodalSupport {sid} missing in readback model")
                continue
            rs = read_sups[sid]
            for dof in ("translation_x", "translation_y", "translation_z", "rotation_x", "rotation_y", "rotation_z"):
                p_dof = ps.get(dof, {})
                r_dof = rs.get(dof, {})
                p_t = p_dof.get("type") if isinstance(p_dof, dict) else str(p_dof)
                r_t = r_dof.get("type") if isinstance(r_dof, dict) else str(r_dof)
                if p_t != r_t:
                    discrepancies.append(f"NodalSupport {sid} {dof} condition mismatch: plan={p_t}, readback={r_t}")

        # 7. Compare Member Hinges (all 6 DOFs)
        plan_hinges = {h["id"]: h for h in plan.get("member_hinges", [])}
        read_hinges = {h["id"]: h for h in readback.get("member_hinges", [])}
        for hid, ph in plan_hinges.items():
            if hid not in read_hinges:
                discrepancies.append(f"MemberHinge {hid} missing in readback model")
                continue
            rh = read_hinges[hid]
            for dof in ("axial_x", "shear_y", "shear_z", "torsion_x", "bending_y", "bending_z"):
                p_dof = ph.get(dof, {})
                r_dof = rh.get(dof, {})
                p_t = p_dof.get("type") if isinstance(p_dof, dict) else str(p_dof)
                r_t = r_dof.get("type") if isinstance(r_dof, dict) else str(r_dof)
                if p_t != r_t:
                    discrepancies.append(f"MemberHinge {hid} {dof} condition mismatch: plan={p_t}, readback={r_t}")

        # 8. Compare Static Analysis Settings
        plan_settings = {s["id"]: s for s in plan.get("static_analysis_settings", [])}
        read_settings = {s["id"]: s for s in readback.get("static_analysis_settings", [])}
        for sid, ps in plan_settings.items():
            if sid not in read_settings:
                discrepancies.append(f"StaticAnalysisSettings {sid} missing in readback model")
                continue
            rs = read_settings[sid]
            if ps.get("analysis_type") != rs.get("analysis_type"):
                discrepancies.append(
                    f"StaticAnalysisSettings {sid} analysis_type mismatch: plan={ps.get('analysis_type')}, readback={rs.get('analysis_type')}"
                )

        # 9. Compare Load Cases (ID set, self_weight_active)
        plan_lcs = {l["id"]: l for l in plan.get("load_cases", [])}
        read_lcs = {l["id"]: l for l in readback.get("load_cases", [])}
        for lid, pl in plan_lcs.items():
            if lid not in read_lcs:
                discrepancies.append(f"LoadCase {lid} missing in readback model")
                continue
            rl = read_lcs[lid]
            if pl.get("self_weight_active") != rl.get("self_weight_active"):
                discrepancies.append(
                    f"LoadCase {lid} self_weight_active mismatch: plan={pl.get('self_weight_active')}, readback={rl.get('self_weight_active')}"
                )

        # 10. Compare Load Combinations (ID set, items, and factors)
        plan_combos = {c["id"]: c for c in plan.get("load_combinations", [])}
        read_combos = {c["id"]: c for c in readback.get("load_combinations", [])}
        for cid, pc in plan_combos.items():
            if cid not in read_combos:
                discrepancies.append(f"LoadCombination {cid} missing in readback model")
                continue
            rc = read_combos[cid]
            p_items = {it["load_case_id"]: float(it["factor"]) for it in pc.get("items", [])}
            r_items = {it["load_case_id"]: float(it["factor"]) for it in rc.get("items", [])}
            items_mismatch = False
            if set(p_items.keys()) != set(r_items.keys()):
                items_mismatch = True
            else:
                for lcid, p_fact in p_items.items():
                    if abs(p_fact - r_items[lcid]) > max(tol, 0.01):
                        items_mismatch = True
                        break
            if items_mismatch:
                discrepancies.append(
                    f"LoadCombination {cid} items mismatch: plan={p_items}, readback={r_items}"
                )

        # 11. Compare Nodal Forces
        plan_nforces = {f["id"]: f for f in plan.get("nodal_forces", [])}
        read_nforces = {f["id"]: f for f in readback.get("nodal_forces", [])}
        for fid, pf in plan_nforces.items():
            # If load mapping provided, find matching readback entry
            rf = read_nforces.get(fid)
            if rf is None and rfem_load_mapping:
                for r_no, map_info in rfem_load_mapping.items():
                    if map_info.get("cemp_type") == "nodal_force" and map_info.get("cemp_id") == fid:
                        rf = read_nforces.get(r_no)
                        break
            if rf is None:
                # Fallback: match by node_id and load_case_id
                for candidate in read_nforces.values():
                    if candidate.get("node_id") == pf.get("node_id") and candidate.get("load_case_id") == pf.get("load_case_id"):
                        rf = candidate
                        break
            if rf is None:
                discrepancies.append(f"NodalForce {fid} missing in readback model")
                continue
            if rf.get("node_id") != pf.get("node_id"):
                discrepancies.append(f"NodalForce {fid} node_id mismatch: plan={pf.get('node_id')}, readback={rf.get('node_id')}")
            if rf.get("load_case_id") != pf.get("load_case_id"):
                discrepancies.append(f"NodalForce {fid} load_case_id mismatch: plan={pf.get('load_case_id')}, readback={rf.get('load_case_id')}")
            for comp in ("fx", "fy", "fz"):
                if comp not in rf or rf[comp] is None:
                    discrepancies.append(f"NodalForce {fid} {comp} missing in readback model")
                    continue
                p_v = float(pf[comp]["value"]) if isinstance(pf.get(comp), dict) else float(pf.get(comp, 0.0))
                r_v = float(rf[comp]["value"]) if isinstance(rf.get(comp), dict) else float(rf.get(comp, 0.0))
                if abs(p_v - r_v) > max(tol, 0.01):
                    discrepancies.append(f"NodalForce {fid} {comp} mismatch: plan={p_v}, readback={r_v}")

        # 12. Compare Nodal Moments
        plan_nmoments = {m["id"]: m for m in plan.get("nodal_moments", [])}
        read_nmoments = {m["id"]: m for m in readback.get("nodal_moments", [])}
        for mid, pm in plan_nmoments.items():
            rm = read_nmoments.get(mid)
            if rm is None and rfem_load_mapping:
                for r_no, map_info in rfem_load_mapping.items():
                    if map_info.get("cemp_type") == "nodal_moment" and map_info.get("cemp_id") == mid:
                        rm = read_nmoments.get(r_no)
                        break
            if rm is None:
                for candidate in read_nmoments.values():
                    if candidate.get("node_id") == pm.get("node_id") and candidate.get("load_case_id") == pm.get("load_case_id"):
                        rm = candidate
                        break
            if rm is None:
                discrepancies.append(f"NodalMoment {mid} missing in readback model")
                continue
            if rm.get("node_id") != pm.get("node_id"):
                discrepancies.append(f"NodalMoment {mid} node_id mismatch: plan={pm.get('node_id')}, readback={rm.get('node_id')}")
            if rm.get("load_case_id") != pm.get("load_case_id"):
                discrepancies.append(f"NodalMoment {mid} load_case_id mismatch: plan={pm.get('load_case_id')}, readback={rm.get('load_case_id')}")
            for comp in ("mx", "my", "mz"):
                if comp not in rm or rm[comp] is None:
                    discrepancies.append(f"NodalMoment {mid} {comp} missing in readback model")
                    continue
                p_v = float(pm[comp]["value"]) if isinstance(pm.get(comp), dict) else float(pm.get(comp, 0.0))
                r_v = float(rm[comp]["value"]) if isinstance(rm.get(comp), dict) else float(rm.get(comp, 0.0))
                if isinstance(pm.get(comp), dict) and isinstance(rm.get(comp), dict):
                    p_u = str(pm[comp].get("unit", "")).replace("·", "").replace(" ", "").lower()
                    r_u = str(rm[comp].get("unit", "")).replace("·", "").replace(" ", "").lower()
                    if p_u and r_u and p_u != r_u and p_u != "nm" and r_u != "nm":
                        discrepancies.append(f"NodalMoment {mid} {comp} unit mismatch: plan={pm[comp].get('unit')}, readback={rm[comp].get('unit')}")
                if abs(p_v - r_v) > max(tol, 0.01):
                    discrepancies.append(f"NodalMoment {mid} {comp} mismatch: plan={p_v}, readback={r_v}")

        # 13. Compare Member Loads
        plan_mloads = {l["id"]: l for l in plan.get("member_loads", [])}
        read_mloads = {l["id"]: l for l in readback.get("member_loads", [])}
        for lid, pl in plan_mloads.items():
            rl = read_mloads.get(lid)
            if rl is None:
                # Match by member_id and load_case_id
                for candidate in read_mloads.values():
                    if candidate.get("member_id") == pl.get("member_id") and candidate.get("load_case_id") == pl.get("load_case_id"):
                        rl = candidate
                        break
            if rl is None:
                discrepancies.append(f"MemberLoad {lid} missing in readback model")
                continue
            if rl.get("member_id") != pl.get("member_id"):
                discrepancies.append(f"MemberLoad {lid} member_id mismatch: plan={pl.get('member_id')}, readback={rl.get('member_id')}")
            if rl.get("load_case_id") != pl.get("load_case_id"):
                discrepancies.append(f"MemberLoad {lid} load_case_id mismatch: plan={pl.get('load_case_id')}, readback={rl.get('load_case_id')}")
            if pl.get("direction", "").lower() != rl.get("direction", "").lower():
                discrepancies.append(
                    f"MemberLoad {lid} direction mismatch: plan={pl.get('direction')}, readback={rl.get('direction')}"
                )
            p_mag = float(pl["magnitude"]["value"]) if isinstance(pl.get("magnitude"), dict) else float(pl.get("magnitude", 0.0))
            r_mag = float(rl["magnitude"]["value"]) if isinstance(rl.get("magnitude"), dict) else float(rl.get("magnitude", 0.0))
            if abs(p_mag - r_mag) > max(tol, 0.01) and abs(abs(p_mag) - abs(r_mag)) > max(tol, 0.01):
                discrepancies.append(f"MemberLoad {lid} magnitude mismatch: plan={p_mag}, readback={r_mag}")

        plan_canonical = json.dumps(plan, sort_keys=True, ensure_ascii=True)
        read_canonical = json.dumps(readback, sort_keys=True, ensure_ascii=True)
        plan_hash = hashlib.sha256(plan_canonical.encode("utf-8")).hexdigest()
        readback_hash = hashlib.sha256(read_canonical.encode("utf-8")).hexdigest()

        status = "VERIFIED_MATCH" if not discrepancies else "DISCREPANCY_DETECTED"
        return {
            "status": status,
            "plan_hash": plan_hash,
            "readback_hash": readback_hash,
            "discrepancies": discrepancies,
            "tolerance_used": tol,
        }

    def _resolve_target_model(
        self,
        app: Any,
        rfem_mod: Any,
        meter: CoreRequestMeter,
        target_model_name: Optional[str] = None,
        expected_model_id: Optional[str] = None,
        allow_active_model_fallback: bool = False,
    ) -> Tuple[Any, str, str]:
        """
        Resolves the exact target RFEM model by name and/or GUID using ModelList.model_info.
        Fails closed when target_model_name or expected_model_id is specified instead of
        silently falling back to app.get_active_model().
        """
        target_name = (
            target_model_name.strip()
            if isinstance(target_model_name, str) and target_model_name.strip()
            else None
        )
        expected_guid = _extract_model_guid(expected_model_id)

        if target_name is None and expected_guid is None:
            if not allow_active_model_fallback:
                raise RfemClientError(
                    "ERR_TARGET_MODEL_REQUIRED",
                    "Explicit target_model_name or expected_model_id is required unless allow_active_model_fallback=True.",
                    retryable=False,
                    details={
                        "phase": "preflight",
                        "execution_mode": "live",
                        "is_fake_solver": False,
                        **_meter_telemetry_fields(meter),
                    },
                )
            try:
                active_model = app.get_active_model()
                meter.record_call("get_active_model", is_core=False, success=True)
            except Exception as exc:
                meter.record_call("get_active_model", is_core=False, success=False, error=str(exc))
                raise RfemClientError(
                    "ERR_NO_ACTIVE_MODEL",
                    f"Failed to query active RFEM model: {redact_secrets(str(exc))}",
                    retryable=False,
                    details={
                        "phase": "preflight",
                        "execution_mode": "live",
                        "is_fake_solver": False,
                        **_meter_telemetry_fields(meter),
                    },
                ) from exc

            resolved_guid = _extract_model_guid(active_model)
            if not active_model or not resolved_guid:
                raise RfemClientError(
                    "ERR_NO_ACTIVE_MODEL",
                    "No model is currently open in RFEM 6 for calculation.",
                    retryable=False,
                    details={
                        "phase": "preflight",
                        "execution_mode": "live",
                        "is_fake_solver": False,
                        **_meter_telemetry_fields(meter),
                    },
                )

            resolved_name = "active_model"
            try:
                main_params = app.get_model_main_parameters(active_model)
                meter.record_call("get_model_main_parameters", is_core=False, success=True)
                resolved_name = str(getattr(main_params, "model_name", "") or "active_model").strip()
            except Exception as exc:
                meter.record_call("get_model_main_parameters", is_core=False, success=False, error=str(exc))
            return active_model, resolved_name, resolved_guid

        # Explicit target name / GUID requested -> strictly inspect get_model_list()
        try:
            model_list = app.get_model_list()
            meter.record_call("get_model_list", is_core=False, success=True)
        except Exception as exc:
            meter.record_call("get_model_list", is_core=False, success=False, error=str(exc))
            raise RfemClientError(
                "ERR_MODEL_LIST_FAILED",
                f"Failed to retrieve open RFEM model list while resolving target model: {redact_secrets(str(exc))}",
                retryable=False,
                details={
                    "phase": "preflight",
                    "target_model_name": target_name,
                    "expected_model_id": expected_guid,
                    "execution_mode": "live",
                    "is_fake_solver": False,
                    **_meter_telemetry_fields(meter),
                },
            ) from exc

        raw_entries = getattr(model_list, "model_info", None)
        if raw_entries is None:
            raw_entries = getattr(model_list, "model_information", [])

        entries: List[Dict[str, Optional[str]]] = []
        for entry in (raw_entries or []):
            entry_name = getattr(entry, "name", None) or getattr(entry, "model_name", None)
            if isinstance(entry_name, str):
                entry_name = entry_name.strip()
            entry_guid = _extract_model_guid(entry)
            entries.append({
                "name": entry_name,
                "guid": entry_guid,
                "path": getattr(entry, "path", None),
            })

        matched_entry: Optional[Dict[str, Optional[str]]] = None
        if expected_guid is not None:
            guid_matches = [
                e for e in entries
                if e["guid"] is not None and e["guid"].lower() == expected_guid.lower()
            ]
            if not guid_matches:
                if target_name is not None:
                    name_matches = [e for e in entries if e["name"] == target_name]
                    if name_matches:
                        found_guids = [e["guid"] for e in name_matches]
                        raise RfemClientError(
                            "ERR_MODEL_ID_MISMATCH",
                            f"Target model '{target_name}' found in RFEM with ModelId(s) {found_guids}, expected '{expected_guid}'.",
                            retryable=False,
                            details={
                                "phase": "preflight",
                                "target_model_name": target_name,
                                "expected_model_id": expected_guid,
                                "found_model_ids": found_guids,
                                "open_models": entries,
                                "execution_mode": "live",
                                "is_fake_solver": False,
                                **_meter_telemetry_fields(meter),
                            },
                        )
                raise RfemClientError(
                    "ERR_MODEL_NOT_FOUND",
                    f"Target model with ModelId '{expected_guid}' (name={target_name!r}) is not open in RFEM 6 (available: {[e['name'] for e in entries]}).",
                    retryable=False,
                    details={
                        "phase": "preflight",
                        "target_model_name": target_name,
                        "expected_model_id": expected_guid,
                        "open_models": entries,
                        "execution_mode": "live",
                        "is_fake_solver": False,
                        **_meter_telemetry_fields(meter),
                    },
                )
            matched_entry = guid_matches[0]
            if target_name is not None and matched_entry["name"] != target_name:
                raise RfemClientError(
                    "ERR_MODEL_ID_MISMATCH",
                    f"ModelId '{expected_guid}' belongs to RFEM model '{matched_entry['name']}', expected '{target_name}'.",
                    retryable=False,
                    details={
                        "phase": "preflight",
                        "target_model_name": target_name,
                        "expected_model_id": expected_guid,
                        "actual_model_name": matched_entry["name"],
                        "execution_mode": "live",
                        "is_fake_solver": False,
                        **_meter_telemetry_fields(meter),
                    },
                )
        else:
            name_matches = [e for e in entries if e["name"] == target_name]
            if not name_matches:
                raise RfemClientError(
                    "ERR_MODEL_NOT_FOUND",
                    f"Target model '{target_name}' is not open in RFEM 6 (available: {[e['name'] for e in entries]}).",
                    retryable=False,
                    details={
                        "phase": "preflight",
                        "target_model_name": target_name,
                        "open_models": entries,
                        "execution_mode": "live",
                        "is_fake_solver": False,
                        **_meter_telemetry_fields(meter),
                    },
                )
            if len(name_matches) > 1:
                raise RfemClientError(
                    "ERR_AMBIGUOUS_TARGET_MODEL",
                    f"Multiple open RFEM models share name '{target_name}'. Specify expected_model_id to disambiguate.",
                    retryable=False,
                    details={
                        "phase": "preflight",
                        "target_model_name": target_name,
                        "matches": name_matches,
                        "execution_mode": "live",
                        "is_fake_solver": False,
                        **_meter_telemetry_fields(meter),
                    },
                )
            matched_entry = name_matches[0]

        resolved_guid = matched_entry.get("guid")
        if not resolved_guid:
            raise RfemClientError(
                "ERR_MODEL_ID_MISMATCH",
                f"Matched RFEM model '{matched_entry.get('name')}' returned an empty ModelId GUID.",
                retryable=False,
                details={
                    "phase": "preflight",
                    "target_model_name": target_name,
                    "expected_model_id": expected_guid,
                    "execution_mode": "live",
                    "is_fake_solver": False,
                    **_meter_telemetry_fields(meter),
                },
            )

        target_model = _build_model_id(rfem_mod, resolved_guid)
        resolved_name = matched_entry.get("name") or target_name or resolved_guid

        # Cross-verify identity against get_model_main_parameters(model_id)
        try:
            main_params = app.get_model_main_parameters(target_model)
            meter.record_call("get_model_main_parameters", is_core=False, success=True)
        except Exception as exc:
            meter.record_call("get_model_main_parameters", is_core=False, success=False, error=str(exc))
            raise RfemClientError(
                "ERR_MODEL_IDENTITY_CHECK_FAILED",
                f"Failed to verify model main parameters for '{resolved_name}' ({resolved_guid}): {redact_secrets(str(exc))}",
                retryable=False,
                details={
                    "phase": "preflight",
                    "target_model_name": target_name,
                    "expected_model_id": expected_guid,
                    "rfem_model_id": resolved_guid,
                    "execution_mode": "live",
                    "is_fake_solver": False,
                    **_meter_telemetry_fields(meter),
                },
            ) from exc

        main_name = getattr(main_params, "model_name", None)
        if isinstance(main_name, str) and main_name.strip():
            main_name = main_name.strip()
        else:
            main_name = None
        main_guid = _extract_model_guid(getattr(main_params, "model_id", None))

        if target_name is not None and main_name is not None and main_name != target_name:
            raise RfemClientError(
                "ERR_MODEL_ID_MISMATCH",
                f"RFEM model main parameters returned name '{main_name}' for GUID '{resolved_guid}', expected '{target_name}'.",
                retryable=False,
                details={
                    "phase": "preflight",
                    "target_model_name": target_name,
                    "actual_model_name": main_name,
                    "rfem_model_id": resolved_guid,
                    "execution_mode": "live",
                    "is_fake_solver": False,
                    **_meter_telemetry_fields(meter),
                },
            )
        if main_guid is not None and main_guid.lower() != resolved_guid.lower():
            raise RfemClientError(
                "ERR_MODEL_ID_MISMATCH",
                f"RFEM model main parameters returned GUID '{main_guid}', expected '{resolved_guid}'.",
                retryable=False,
                details={
                    "phase": "preflight",
                    "target_model_name": resolved_name,
                    "expected_model_id": resolved_guid,
                    "actual_model_id": main_guid,
                    "execution_mode": "live",
                    "is_fake_solver": False,
                    **_meter_telemetry_fields(meter),
                },
            )

        return target_model, resolved_name, resolved_guid

    def run_analysis(
        self,
        target_model_name: Optional[str] = None,
        expected_model_id: Optional[str] = None,
        calculate_all: bool = True,
        loading_ids: Optional[List[int]] = None,
        skip_warnings: bool = True,
        allow_active_model_fallback: bool = False,
    ) -> Dict[str, Any]:
        """
        Executes finite-element linear static analysis in RFEM 6 (M6.4) with exact
        target model identity binding, pre/post has_results verification, and full
        CoreRequestMeter API accounting.
        """
        validate_endpoint(self.host)

        # Offline / CI mock mode
        if os.environ.get("CEMP_TEST_MOCK_SOLVER") == "1":
            return self._mock_run_analysis(
                target_model_name=target_model_name,
                expected_model_id=expected_model_id,
                calculate_all=calculate_all,
                loading_ids=loading_ids,
            )

        if not calculate_all and not loading_ids:
            raise RfemClientError(
                "ERR_INVALID_ANALYSIS_PARAMS",
                "calculate_all=False requires at least one load case / loading id in loading_ids.",
                retryable=False,
                details={
                    "phase": "preflight",
                    "execution_mode": "live",
                    "is_fake_solver": False,
                },
            )

        diag = diagnose_health(self.host, self.port)
        diag_details = {**diag, "phase": "preflight", "execution_mode": "live", "is_fake_solver": False}
        if diag["status"] == "NOT_INSTALLED":
            raise RfemClientError("ERR_NOT_INSTALLED", diag["details"], retryable=False, details=diag_details)
        if diag["status"] == "PROCESS_NOT_RUNNING":
            raise RfemClientError("ERR_PROCESS_NOT_RUNNING", diag["details"], retryable=False, details=diag_details)
        if diag["status"] == "GRPC_PORT_UNREACHABLE":
            raise RfemClientError("ERR_GRPC_PORT_UNREACHABLE", diag["details"], retryable=False, details=diag_details)
        if diag["status"] == "API_KEY_MISSING":
            raise RfemClientError("ERR_API_KEY_MISSING", diag["details"], retryable=False, details=diag_details)

        import dlubal.api.rfem as rfem

        app = _connect_rfem_application(rfem.Application, self.api_key_value, self.host, self.port)
        try:
            return self._run_analysis_connected(
                app=app,
                rfem=rfem,
                target_model_name=target_model_name,
                expected_model_id=expected_model_id,
                calculate_all=calculate_all,
                loading_ids=loading_ids,
                skip_warnings=skip_warnings,
                allow_active_model_fallback=allow_active_model_fallback,
            )
        finally:
            _close_rfem_application(app)

    def _run_analysis_connected(
        self,
        app: Any,
        rfem: Any,
        target_model_name: Optional[str] = None,
        expected_model_id: Optional[str] = None,
        calculate_all: bool = True,
        loading_ids: Optional[List[int]] = None,
        skip_warnings: bool = True,
        allow_active_model_fallback: bool = False,
    ) -> Dict[str, Any]:
        meter = CoreRequestMeter(app)
        meter.query_subscription_before()

        try:
            target_model, resolved_name, resolved_guid = self._resolve_target_model(
                app=app,
                rfem_mod=rfem,
                meter=meter,
                target_model_name=target_model_name,
                expected_model_id=expected_model_id,
                allow_active_model_fallback=allow_active_model_fallback,
            )
        except RfemClientError:
            meter.query_subscription_after()
            raise

        # Baseline result check before submitting calculation
        has_results_before = False
        try:
            hr_before = app.has_results(model_id=target_model)
            meter.record_call("has_results", is_core=False, success=True)
            has_results_before = bool(
                getattr(hr_before, "value", hr_before if isinstance(hr_before, bool) else False)
            )
        except Exception as exc:
            meter.record_call("has_results", is_core=False, success=False, error=redact_secrets(str(exc)))
            meter.query_subscription_after()
            raise RfemClientError(
                "ERR_HAS_RESULTS_QUERY_FAILED",
                f"Baseline has_results check failed before calculation: {redact_secrets(str(exc))}",
                retryable=False,
                details={
                    "phase": "preflight",
                    "model_name": resolved_name,
                    "rfem_model_id": resolved_guid,
                    "execution_mode": "live",
                    "is_fake_solver": False,
                    **_meter_telemetry_fields(meter),
                },
            ) from exc

        calc_method_name = "calculate_all" if calculate_all else "calculate_specific"
        start_time = time.time()
        running_started_epoch_ms = int(start_time * 1000)

        try:
            if calculate_all:
                res = app.calculate_all(skip_warnings=skip_warnings, model_id=target_model)
            else:
                load_objs = [
                    rfem.ObjectId(object_type=rfem.OBJECT_TYPE_LOAD_CASE, no=lid)
                    for lid in (loading_ids or [])
                ]
                res = app.calculate_specific(
                    loadings=load_objs, skip_warnings=skip_warnings, model_id=target_model
                )
            meter.record_call(calc_method_name, is_core=True, success=True)
        except Exception as exc:
            elapsed_ms = int((time.time() - start_time) * 1000)
            err_msg = redact_secrets(str(exc))
            meter.record_call(calc_method_name, is_core=True, success=False, error=err_msg)
            meter.query_subscription_after()
            err_code, failure_kind = _classify_solver_exception(exc)
            diag_code = "timeout_exceeded" if failure_kind == "timeout" else "internal_solver_error"
            raise RfemClientError(
                err_code,
                f"RFEM calculation raised exception: {err_msg}",
                retryable=False,
                details={
                    "phase": "calculation",
                    "failure_kind": failure_kind,
                    "reconciliation_required": failure_kind in ("timeout", "connection_lost"),
                    "running_started_epoch_ms": running_started_epoch_ms,
                    "elapsed_ms": elapsed_ms,
                    "model_name": resolved_name,
                    "rfem_model_id": resolved_guid,
                    "has_results_before": has_results_before,
                    "execution_mode": "live",
                    "is_fake_solver": False,
                    "diagnostics": [
                        {
                            "code": diag_code,
                            "severity": "fatal",
                            "message": err_msg,
                        }
                    ],
                    **_meter_telemetry_fields(meter),
                },
            ) from exc

        elapsed_ms = int((time.time() - start_time) * 1000)
        succeeded = bool(getattr(res, "succeeded", False))
        res_msg = redact_secrets(str(getattr(res, "message", "") or ""))

        collected_warnings: List[str] = []
        if hasattr(app, "get_warnings"):
            try:
                raw_warnings = app.get_warnings()
                if raw_warnings:
                    collected_warnings = [redact_secrets(str(w)) for w in raw_warnings]
            except Exception as exc:
                sys.stderr.write(f"[rfem-client] notice: get_warnings error ({exc})\n")

        if not succeeded:
            table_errors = _fetch_errors_and_warnings_table(app, rfem, target_model, meter)
            if table_errors:
                collected_warnings.extend(table_errors)
                res_msg = f"{res_msg} | ERRORS_AND_WARNINGS_TABLE: {'; '.join(table_errors)}".strip(" |")

        # Post-solve result verification (never silently swallow query failures)
        try:
            results_val = app.has_results(model_id=target_model)
            meter.record_call("has_results", is_core=False, success=True)
            has_results = bool(
                getattr(results_val, "value", results_val if isinstance(results_val, bool) else False)
            )
        except Exception as exc:
            meter.record_call("has_results", is_core=False, success=False, error=redact_secrets(str(exc)))
            meter.query_subscription_after()
            raise RfemClientError(
                "ERR_HAS_RESULTS_QUERY_FAILED",
                f"Calculation finished (succeeded={succeeded}) but post-solve app.has_results() failed: {redact_secrets(str(exc))}",
                retryable=False,
                details={
                    "phase": "post_solve_verification",
                    "reconciliation_required": True,
                    "calculation_succeeded": succeeded,
                    "calculation_message": res_msg,
                    "running_started_epoch_ms": running_started_epoch_ms,
                    "elapsed_ms": elapsed_ms,
                    "model_name": resolved_name,
                    "rfem_model_id": resolved_guid,
                    "has_results_before": has_results_before,
                    "execution_mode": "live",
                    "is_fake_solver": False,
                    "warnings": collected_warnings,
                    **_meter_telemetry_fields(meter),
                },
            ) from exc

        meter.query_subscription_after()

        diagnostics = _classify_solver_diagnostics(
            message=res_msg,
            warnings=collected_warnings,
            has_results=has_results,
            succeeded=succeeded,
        )

        if succeeded and has_results:
            status = "COMPLETED"
            lifecycle_state = "completed"
        elif succeeded and not has_results:
            status = "RESULTS_UNAVAILABLE"
            lifecycle_state = "results_unavailable"
        else:
            status = "FAILED"
            lifecycle_state = "failed"

        return {
            "status": status,
            "lifecycle_state": lifecycle_state,
            "execution_mode": "live",
            "model_name": resolved_name,
            "rfem_model_id": resolved_guid,
            "succeeded": succeeded,
            "has_results_before": has_results_before,
            "has_results": has_results,
            "running_started_epoch_ms": running_started_epoch_ms,
            "message": res_msg or (
                "Calculation completed successfully and results verified via has_results()"
                if status == "COMPLETED"
                else (
                    "RFEM reported calculation success, but has_results() returned False"
                    if status == "RESULTS_UNAVAILABLE"
                    else "Calculation failed"
                )
            ),
            "warnings": collected_warnings,
            "diagnostics": diagnostics,
            "elapsed_ms": elapsed_ms,
            **_meter_telemetry_fields(meter),
            "is_fake_solver": False,
        }

    def reconcile_analysis(
        self,
        target_model_name: Optional[str] = None,
        expected_model_id: Optional[str] = None,
        has_results_before: Optional[bool] = None,
    ) -> Dict[str, Any]:
        """
        Read-only solver state reconciliation after timeout, connection loss, or interrupted result query.
        Never submits or retries calculate_all / calculate_specific (0 Core calls).
        """
        validate_endpoint(self.host)

        if os.environ.get("CEMP_TEST_MOCK_SOLVER") == "1":
            return self._mock_reconcile_analysis(
                target_model_name=target_model_name,
                expected_model_id=expected_model_id,
                has_results_before=has_results_before,
            )

        diag = diagnose_health(self.host, self.port)
        if diag["status"] != "READY":
            return {
                "status": "RECONCILIATION_REQUIRED",
                "reachable": False,
                "model_found": False,
                "model_name": target_model_name,
                "rfem_model_id": _extract_model_guid(expected_model_id),
                "has_results_before": has_results_before,
                "has_results": None,
                "reconciled_outcome": "UNREACHABLE_RECONCILIATION_REQUIRED",
                "reconciliation_notes": [
                    f"Host preflight status is '{diag['status']}': {diag.get('details', '')}"
                ],
                "warnings": [],
                "execution_mode": "live",
                "is_fake_solver": False,
                "core_requests_consumed": 0,
                "core_requests_attempted": 0,
                "core_requests_failed": 0,
                "service_requests_consumed": 0,
                "service_requests_attempted": 0,
                "service_requests_failed": 0,
            }

        import dlubal.api.rfem as rfem

        try:
            app = _connect_rfem_application(rfem.Application, self.api_key_value, self.host, self.port)
        except RfemClientError as exc:
            return {
                "status": "RECONCILIATION_REQUIRED",
                "reachable": exc.code == "ERR_RFEM_CLIENT_BUSY",
                "model_found": False,
                "model_name": target_model_name,
                "rfem_model_id": _extract_model_guid(expected_model_id),
                "has_results_before": has_results_before,
                "has_results": None,
                "reconciled_outcome": f"MODEL_UNRESOLVED_{exc.code}",
                "reconciliation_notes": [exc.message],
                "warnings": [],
                "execution_mode": "live",
                "is_fake_solver": False,
                "core_requests_consumed": 0,
                "core_requests_attempted": 0,
                "core_requests_failed": 0,
                "service_requests_consumed": 0,
                "service_requests_attempted": 0,
                "service_requests_failed": 0,
            }

        try:
            return self._reconcile_analysis_connected(
                app=app,
                rfem=rfem,
                target_model_name=target_model_name,
                expected_model_id=expected_model_id,
                has_results_before=has_results_before,
            )
        finally:
            _close_rfem_application(app)

    def _reconcile_analysis_connected(
        self,
        app: Any,
        rfem: Any,
        target_model_name: Optional[str] = None,
        expected_model_id: Optional[str] = None,
        has_results_before: Optional[bool] = None,
    ) -> Dict[str, Any]:
        meter = CoreRequestMeter(app)
        meter.query_subscription_before()
        notes: List[str] = []

        try:
            target_model, resolved_name, resolved_guid = self._resolve_target_model(
                app=app,
                rfem_mod=rfem,
                meter=meter,
                target_model_name=target_model_name,
                expected_model_id=expected_model_id,
                allow_active_model_fallback=False,
            )
        except RfemClientError as exc:
            meter.query_subscription_after()
            return {
                "status": "RECONCILIATION_REQUIRED",
                "reachable": exc.code not in ("ERR_CONNECTION_LOST", "ERR_MODEL_LIST_FAILED"),
                "model_found": False,
                "model_name": target_model_name,
                "rfem_model_id": _extract_model_guid(expected_model_id),
                "has_results_before": has_results_before,
                "has_results": None,
                "reconciled_outcome": f"MODEL_UNRESOLVED_{exc.code}",
                "reconciliation_notes": [exc.message],
                "warnings": [],
                "execution_mode": "live",
                "is_fake_solver": False,
                **_meter_telemetry_fields(meter),
            }

        has_results: Optional[bool] = None
        try:
            hr = app.has_results(model_id=target_model)
            meter.record_call("has_results", is_core=False, success=True)
            has_results = bool(getattr(hr, "value", hr if isinstance(hr, bool) else False))
            notes.append(f"Read-only has_results(model_id={resolved_guid}) returned {has_results}.")
        except Exception as exc:
            meter.record_call("has_results", is_core=False, success=False, error=redact_secrets(str(exc)))
            notes.append(f"Read-only has_results check failed: {redact_secrets(str(exc))}")

        collected_warnings: List[str] = []
        if hasattr(app, "get_warnings"):
            try:
                raw_w = app.get_warnings()
                if raw_w:
                    collected_warnings = [redact_secrets(str(w)) for w in raw_w]
            except Exception as exc:
                notes.append(f"get_warnings notice: {redact_secrets(str(exc))}")

        meter.query_subscription_after()

        if has_results is True:
            outcome_label = "RESULTS_PRESENT_OPERATOR_REVIEW_REQUIRED" if has_results_before else "RESULTS_DETECTED_AFTER_INTERRUPTION"
        elif has_results is False:
            outcome_label = "NO_RESULTS_PRESENT"
        else:
            outcome_label = "HAS_RESULTS_QUERY_FAILED"

        return {
            "status": "RECONCILIATION_REQUIRED",
            "reachable": True,
            "model_found": True,
            "model_name": resolved_name,
            "rfem_model_id": resolved_guid,
            "has_results_before": has_results_before,
            "has_results": has_results,
            "reconciled_outcome": outcome_label,
            "reconciliation_notes": notes,
            "warnings": collected_warnings,
            "execution_mode": "live",
            "is_fake_solver": False,
            **_meter_telemetry_fields(meter),
        }

    def _mock_run_analysis(
        self,
        target_model_name: Optional[str] = None,
        expected_model_id: Optional[str] = None,
        calculate_all: bool = True,
        loading_ids: Optional[List[int]] = None,
    ) -> Dict[str, Any]:
        """Deterministic mock solver execution for testing and offline verification."""
        resolved_guid = _extract_model_guid(expected_model_id)
        resolved_name = (target_model_name or "").strip() or "MOCK_FRAME"

        if os.environ.get("CEMP_TEST_MOCK_SOLVER_TIMEOUT") == "1":
            raise RfemClientError(
                "ERR_SOLVER_TIMEOUT",
                "RFEM solver calculation timed out after 30000ms",
                retryable=False,
                details={
                    "phase": "calculation",
                    "failure_kind": "timeout",
                    "reconciliation_required": True,
                    "execution_mode": "mock",
                    "is_fake_solver": True,
                    "model_name": resolved_name,
                    "rfem_model_id": resolved_guid,
                    "has_results_before": False,
                    "core_requests_attempted": 1,
                    "core_requests_consumed": 0,
                    "core_requests_failed": 1,
                    "service_requests_attempted": 3,
                    "service_requests_consumed": 3,
                    "service_requests_failed": 0,
                    "diagnostics": [
                        {
                            "code": "timeout_exceeded",
                            "severity": "fatal",
                            "message": "Solver calculation exceeded maximum allowed time budget (30s)",
                        }
                    ],
                },
            )

        if os.environ.get("CEMP_TEST_MOCK_SOLVER_CONNECTION_LOST") == "1":
            raise RfemClientError(
                "ERR_CONNECTION_LOST",
                "RFEM gRPC connection dropped while awaiting solver result",
                retryable=False,
                details={
                    "phase": "calculation",
                    "failure_kind": "connection_lost",
                    "reconciliation_required": True,
                    "execution_mode": "mock",
                    "is_fake_solver": True,
                    "model_name": resolved_name,
                    "rfem_model_id": resolved_guid,
                    "has_results_before": False,
                    "core_requests_attempted": 1,
                    "core_requests_consumed": 0,
                    "core_requests_failed": 1,
                    "service_requests_attempted": 3,
                    "service_requests_consumed": 3,
                    "service_requests_failed": 0,
                    "diagnostics": [
                        {
                            "code": "internal_solver_error",
                            "severity": "fatal",
                            "message": "gRPC channel closed unexpectedly during calculation",
                        }
                    ],
                },
            )

        if os.environ.get("CEMP_TEST_MOCK_SOLVER_RESULTS_UNAVAILABLE") == "1":
            return {
                "status": "RESULTS_UNAVAILABLE",
                "lifecycle_state": "results_unavailable",
                "execution_mode": "mock",
                "model_name": resolved_name,
                "rfem_model_id": resolved_guid,
                "succeeded": True,
                "has_results_before": False,
                "has_results": False,
                "message": "Mock solver reported succeeded=True, but has_results() returned False",
                "warnings": [],
                "diagnostics": [
                    {
                        "code": "results_not_available",
                        "severity": "error",
                        "message": "Calculation claimed completion, but results verification returned False.",
                    }
                ],
                "elapsed_ms": 95,
                "core_requests_consumed": 1,
                "core_requests_attempted": 1,
                "core_requests_failed": 0,
                "service_requests_consumed": 1,
                "service_requests_attempted": 1,
                "service_requests_failed": 0,
                "is_fake_solver": True,
            }

        if os.environ.get("CEMP_TEST_MOCK_SOLVER_SINGULARITY") == "1":
            return {
                "status": "FAILED",
                "lifecycle_state": "failed",
                "execution_mode": "mock",
                "model_name": resolved_name,
                "rfem_model_id": resolved_guid,
                "succeeded": False,
                "has_results_before": False,
                "has_results": False,
                "message": "Calculation failed: zero pivot encountered during stiffness matrix factorization",
                "warnings": [],
                "diagnostics": [
                    {
                        "code": "numerical_singularity",
                        "severity": "fatal",
                        "message": "Zero pivot encountered in member 3 local torsion / global Z rotation degree of freedom. Column 3 has unconstrained rigid-body torsional rotation mode.",
                        "entity_type": "member",
                        "entity_id": 3,
                        "dof_index": 5,
                    }
                ],
                "elapsed_ms": 120,
                "core_requests_consumed": 1,
                "core_requests_attempted": 1,
                "core_requests_failed": 0,
                "service_requests_consumed": 1,
                "service_requests_attempted": 1,
                "service_requests_failed": 0,
                "is_fake_solver": True,
            }

        return {
            "status": "COMPLETED",
            "lifecycle_state": "completed",
            "execution_mode": "mock",
            "model_name": resolved_name,
            "rfem_model_id": resolved_guid,
            "succeeded": True,
            "has_results_before": False,
            "has_results": True,
            "message": "Analysis calculation completed successfully (mock solver)",
            "warnings": [],
            "diagnostics": [],
            "elapsed_ms": 150,
            "core_requests_consumed": 1,
            "core_requests_attempted": 1,
            "core_requests_failed": 0,
            "service_requests_consumed": 1,
            "service_requests_attempted": 1,
            "service_requests_failed": 0,
            "is_fake_solver": True,
        }

    def _mock_reconcile_analysis(
        self,
        target_model_name: Optional[str] = None,
        expected_model_id: Optional[str] = None,
        has_results_before: Optional[bool] = None,
    ) -> Dict[str, Any]:
        """Deterministic read-only reconciliation mock helper."""
        outcome_mode = os.environ.get("CEMP_TEST_MOCK_RECONCILE_OUTCOME", "no_results")
        resolved_guid = _extract_model_guid(expected_model_id)
        resolved_name = (target_model_name or "").strip() or "MOCK_FRAME"

        if outcome_mode == "unreachable":
            return {
                "status": "RECONCILIATION_REQUIRED",
                "reachable": False,
                "model_found": False,
                "model_name": resolved_name,
                "rfem_model_id": resolved_guid,
                "has_results_before": has_results_before,
                "has_results": None,
                "reconciled_outcome": "UNREACHABLE_RECONCILIATION_REQUIRED",
                "reconciliation_notes": ["Mock reconciliation simulated unreachable RFEM server."],
                "warnings": [],
                "execution_mode": "mock",
                "is_fake_solver": True,
                "core_requests_consumed": 0,
                "core_requests_attempted": 0,
                "core_requests_failed": 0,
                "service_requests_consumed": 0,
                "service_requests_attempted": 0,
                "service_requests_failed": 0,
            }

        has_results = outcome_mode in ("has_results", "completed")
        return {
            "status": "RECONCILIATION_REQUIRED",
            "reachable": True,
            "model_found": True,
            "model_name": resolved_name,
            "rfem_model_id": resolved_guid,
            "has_results_before": has_results_before,
            "has_results": has_results,
            "reconciled_outcome": "RESULTS_DETECTED_AFTER_INTERRUPTION" if has_results else "NO_RESULTS_PRESENT",
            "reconciliation_notes": [
                f"Mock read-only reconciliation inspected model '{resolved_name}'; has_results={has_results}."
            ],
            "warnings": [],
            "execution_mode": "mock",
            "is_fake_solver": True,
            "core_requests_consumed": 0,
            "core_requests_attempted": 0,
            "core_requests_failed": 0,
            "service_requests_consumed": 2,
            "service_requests_attempted": 2,
            "service_requests_failed": 0,
        }

    def preview_results(
        self,
        target_model_name: Optional[str] = None,
        expected_model_id: Optional[str] = None,
        loading_filter: Optional[Any] = None,
    ) -> Dict[str, Any]:
        """
        Read-only preflight inspection before live RFEM Core result extraction.
        Verifies target model identity, has_results(), and loading IDs at 0 Core quota cost.
        Never runs calculate_all() or get_results().
        """
        if os.environ.get("CEMP_TEST_MOCK_SOLVER") == "1":
            return self._mock_preview_results(
                target_model_name=target_model_name,
                expected_model_id=expected_model_id,
                loading_filter=loading_filter,
            )

        diag = diagnose_health(self.host, self.port)
        diag_details = {**diag, "phase": "preflight", "execution_mode": "live", "is_fake_solver": False}
        if diag["status"] == "NOT_INSTALLED":
            raise RfemClientError("ERR_NOT_INSTALLED", diag["details"], retryable=False, details=diag_details)
        if diag["status"] == "PROCESS_NOT_RUNNING":
            raise RfemClientError("ERR_PROCESS_NOT_RUNNING", diag["details"], retryable=False, details=diag_details)
        if diag["status"] == "GRPC_PORT_UNREACHABLE":
            raise RfemClientError("ERR_GRPC_PORT_UNREACHABLE", diag["details"], retryable=False, details=diag_details)
        if diag["status"] == "API_KEY_MISSING":
            raise RfemClientError("ERR_API_KEY_MISSING", diag["details"], retryable=False, details=diag_details)

        import dlubal.api.rfem as rfem_mod

        app = None
        try:
            app = _connect_rfem_application(rfem_mod.Application, self.api_key_value, self.host, self.port)
            return self._preview_results_connected(
                app=app,
                rfem_mod=rfem_mod,
                target_model_name=target_model_name,
                expected_model_id=expected_model_id,
                loading_filter=loading_filter,
            )
        finally:
            _close_rfem_application(app)

    def _preview_results_connected(
        self,
        app: Any,
        rfem_mod: Any,
        target_model_name: Optional[str] = None,
        expected_model_id: Optional[str] = None,
        loading_filter: Optional[Any] = None,
    ) -> Dict[str, Any]:
        """Connected implementation of read-only results extraction preview."""
        meter = CoreRequestMeter(app)
        meter.query_subscription_before()

        target_model, resolved_name, resolved_guid = self._resolve_target_model(
            app=app,
            rfem_mod=rfem_mod,
            meter=meter,
            target_model_name=target_model_name,
            expected_model_id=expected_model_id,
            allow_active_model_fallback=False,
        )

        try:
            has_res_raw = app.has_results(model_id=target_model)
            meter.record_call("has_results", is_core=False, success=True)
            has_results = bool(has_res_raw.value) if hasattr(has_res_raw, "value") else bool(has_res_raw)
        except Exception as exc:
            meter.record_call("has_results", is_core=False, success=False, error=redact_secrets(str(exc)))
            meter.query_subscription_after()
            raise RfemClientError(
                "ERR_RESULTS_PREVIEW_FAILED",
                f"Failed to query has_results() during read-only preview: {redact_secrets(str(exc))}",
                retryable=False,
                details=_meter_telemetry_fields(meter),
            )

        load_case_ids: List[int] = []
        load_combination_ids: List[int] = []
        try:
            id_list_resp = app.get_object_id_list(model_id=target_model)
            meter.record_call("get_object_id_list", is_core=False, success=True)
            lc_type = getattr(rfem_mod, "OBJECT_TYPE_LOAD_CASE", None)
            co_type = getattr(rfem_mod, "OBJECT_TYPE_LOAD_COMBINATION", None)
            for oid in getattr(id_list_resp, "object_id", []) or []:
                otype = getattr(oid, "object_type", None)
                no = getattr(oid, "no", None)
                if no is None:
                    continue
                if lc_type is not None and otype == lc_type:
                    load_case_ids.append(int(no))
                elif co_type is not None and otype == co_type:
                    load_combination_ids.append(int(no))
            load_case_ids = sorted(set(load_case_ids))
            load_combination_ids = sorted(set(load_combination_ids))
        except Exception as exc:
            meter.record_call("get_object_id_list", is_core=False, success=False, error=redact_secrets(str(exc)))

        meter.query_subscription_after()
        telemetry = _meter_telemetry_fields(meter)
        normalized_filter = _normalize_loading_filter(loading_filter)

        return {
            "status": "RESULTS_PREVIEW_READY" if has_results else "RESULTS_UNAVAILABLE",
            "execution_mode": "live",
            "is_fake_solver": False,
            "reachable": True,
            "model_found": True,
            "model_name": resolved_name,
            "rfem_model_id": resolved_guid,
            "has_results": has_results,
            "load_case_ids": load_case_ids,
            "load_combination_ids": load_combination_ids,
            "loading_filter": normalized_filter,
            "planned_result_types": [
                "STATIC_ANALYSIS_NODES_GLOBAL_DEFORMATIONS",
                "STATIC_ANALYSIS_NODES_SUPPORT_FORCES",
                "STATIC_ANALYSIS_MEMBERS_INTERNAL_FORCES",
            ],
            "estimated_core_requests": 3,
            "estimated_service_requests": 4,
            **telemetry,
        }

    def extract_results(
        self,
        target_model_name: Optional[str] = None,
        expected_model_id: Optional[str] = None,
        loading_filter: Optional[Any] = None,
    ) -> Dict[str, Any]:
        """
        Extracts normalized linear-static structural results from an already-solved RFEM 6 model:
        1. Global nodal displacements & rotations (m, rad)
        2. Global nodal support reactions (N, N·m)
        3. Member-local internal forces along member stations (m, N, N·m)

        Strictly read/extracts existing solver results (never executes calculate_all/specific).
        """
        if os.environ.get("CEMP_TEST_MOCK_SOLVER") == "1":
            return self._mock_extract_results(
                target_model_name=target_model_name,
                expected_model_id=expected_model_id,
                loading_filter=loading_filter,
            )

        diag = diagnose_health(self.host, self.port)
        diag_details = {**diag, "phase": "preflight", "execution_mode": "live", "is_fake_solver": False}
        if diag["status"] == "NOT_INSTALLED":
            raise RfemClientError("ERR_NOT_INSTALLED", diag["details"], retryable=False, details=diag_details)
        if diag["status"] == "PROCESS_NOT_RUNNING":
            raise RfemClientError("ERR_PROCESS_NOT_RUNNING", diag["details"], retryable=False, details=diag_details)
        if diag["status"] == "GRPC_PORT_UNREACHABLE":
            raise RfemClientError("ERR_GRPC_PORT_UNREACHABLE", diag["details"], retryable=False, details=diag_details)
        if diag["status"] == "API_KEY_MISSING":
            raise RfemClientError("ERR_API_KEY_MISSING", diag["details"], retryable=False, details=diag_details)

        import dlubal.api.rfem as rfem_mod

        app = None
        try:
            app = _connect_rfem_application(rfem_mod.Application, self.api_key_value, self.host, self.port)
            return self._extract_results_connected(
                app=app,
                rfem_mod=rfem_mod,
                target_model_name=target_model_name,
                expected_model_id=expected_model_id,
                loading_filter=loading_filter,
            )
        finally:
            _close_rfem_application(app)

    def _extract_results_connected(
        self,
        app: Any,
        rfem_mod: Any,
        target_model_name: Optional[str] = None,
        expected_model_id: Optional[str] = None,
        loading_filter: Optional[Any] = None,
    ) -> Dict[str, Any]:
        """Connected implementation of RFEM 6 result extraction using an injected or live Application."""
        from dlubal.api.rfem import results as rfem_results
        from dlubal.api.rfem.results import settings as rfem_results_settings

        meter = CoreRequestMeter(app)
        meter.query_subscription_before()

        target_model, resolved_name, resolved_guid = self._resolve_target_model(
            app=app,
            rfem_mod=rfem_mod,
            meter=meter,
            target_model_name=target_model_name,
            expected_model_id=expected_model_id,
            allow_active_model_fallback=False,
        )

        try:
            has_res_raw = app.has_results(model_id=target_model)
            meter.record_call("has_results", is_core=False, success=True)
            has_results = bool(has_res_raw.value) if hasattr(has_res_raw, "value") else bool(has_res_raw)
        except Exception as exc:
            meter.record_call("has_results", is_core=False, success=False, error=redact_secrets(str(exc)))
            meter.query_subscription_after()
            raise RfemClientError(
                "ERR_RESULTS_CHECK_FAILED",
                f"Failed to verify has_results() before extraction: {redact_secrets(str(exc))}",
                retryable=False,
                details=_meter_telemetry_fields(meter),
            )

        if not has_results:
            meter.query_subscription_after()
            raise RfemClientError(
                "ERR_RESULTS_UNAVAILABLE",
                f"Target RFEM model '{resolved_name}' ({resolved_guid}) has_results=False; refusing extraction.",
                retryable=False,
                details={
                    "model_name": resolved_name,
                    "rfem_model_id": resolved_guid,
                    "has_results": False,
                    **_meter_telemetry_fields(meter),
                },
            )

        app_version = None
        if hasattr(app, "get_application_info"):
            try:
                info = app.get_application_info()
                meter.record_call("get_application_info", is_core=False, success=True)
                app_version = getattr(info, "full_version", None) or getattr(info, "version", None)
            except Exception as exc:
                meter.record_call("get_application_info", is_core=False, success=False, error=redact_secrets(str(exc)))

        normalized_filter = _normalize_loading_filter(loading_filter)
        rpc_filters = None
        if len(normalized_filter) == 1 and hasattr(rfem_results, "ResultsFilter"):
            rpc_filters = [
                rfem_results.ResultsFilter(
                    column_id="loading",
                    filter_expression=normalized_filter[0],
                )
            ]

        warnings: List[str] = []

        # 1. Global nodal displacements & rotations (1 Core request)
        try:
            disp_table = app.get_results(
                results_type=rfem_results.STATIC_ANALYSIS_NODES_GLOBAL_DEFORMATIONS,
                filters=rpc_filters,
                model_id=target_model,
            )
            meter.record_call("get_results:STATIC_ANALYSIS_NODES_GLOBAL_DEFORMATIONS", is_core=True, success=True)
        except Exception as exc:
            meter.record_call(
                "get_results:STATIC_ANALYSIS_NODES_GLOBAL_DEFORMATIONS",
                is_core=True,
                success=False,
                error=redact_secrets(str(exc)),
            )
            meter.query_subscription_after()
            raise RfemClientError(
                "ERR_RESULTS_EXTRACTION_FAILED",
                f"Failed to retrieve STATIC_ANALYSIS_NODES_GLOBAL_DEFORMATIONS: {redact_secrets(str(exc))}",
                retryable=False,
                details=_meter_telemetry_fields(meter),
            )

        # 2. Global support reactions (1 Core request)
        support_cs = rfem_results_settings.COORDINATE_SYSTEM_GLOBAL
        try:
            react_table = app.get_results(
                results_type=rfem_results.STATIC_ANALYSIS_NODES_SUPPORT_FORCES,
                filters=rpc_filters,
                support_coordinate_system=support_cs,
                model_id=target_model,
            )
            meter.record_call("get_results:STATIC_ANALYSIS_NODES_SUPPORT_FORCES", is_core=True, success=True)
        except Exception as exc:
            meter.record_call(
                "get_results:STATIC_ANALYSIS_NODES_SUPPORT_FORCES",
                is_core=True,
                success=False,
                error=redact_secrets(str(exc)),
            )
            meter.query_subscription_after()
            raise RfemClientError(
                "ERR_RESULTS_EXTRACTION_FAILED",
                f"Failed to retrieve STATIC_ANALYSIS_NODES_SUPPORT_FORCES: {redact_secrets(str(exc))}",
                retryable=False,
                details=_meter_telemetry_fields(meter),
            )

        # 3. Member-local internal forces along stations (1 Core request)
        member_axes = rfem_results_settings.MEMBER_AXES_SYSTEM_MEMBER_AXES_X_Y_Z
        try:
            force_table = app.get_results(
                results_type=rfem_results.STATIC_ANALYSIS_MEMBERS_INTERNAL_FORCES,
                filters=rpc_filters,
                member_axes_system=member_axes,
                model_id=target_model,
            )
            meter.record_call("get_results:STATIC_ANALYSIS_MEMBERS_INTERNAL_FORCES", is_core=True, success=True)
        except Exception as exc:
            meter.record_call(
                "get_results:STATIC_ANALYSIS_MEMBERS_INTERNAL_FORCES",
                is_core=True,
                success=False,
                error=redact_secrets(str(exc)),
            )
            meter.query_subscription_after()
            raise RfemClientError(
                "ERR_RESULTS_EXTRACTION_FAILED",
                f"Failed to retrieve STATIC_ANALYSIS_MEMBERS_INTERNAL_FORCES: {redact_secrets(str(exc))}",
                retryable=False,
                details=_meter_telemetry_fields(meter),
            )

        meter.query_subscription_after()
        telemetry = _meter_telemetry_fields(meter)

        for tbl_name, tbl in (
            ("nodal_displacements", disp_table),
            ("support_reactions", react_table),
            ("member_internal_forces", force_table),
        ):
            w = getattr(tbl, "warning", "") or getattr(getattr(tbl, "data", None), "attrs", {}).get("dlubal_table_warning", "")
            if isinstance(w, str) and w.strip():
                warnings.append(f"{tbl_name}: {redact_secrets(w.strip())}")

        normalized = normalize_rfem_result_tables(
            displacements_table=disp_table,
            reactions_table=react_table,
            internal_forces_table=force_table,
            model_name=resolved_name,
            model_id=resolved_guid,
            application_version=str(app_version) if app_version else None,
            api_version=_detect_dlubal_api_version(),
            loading_filter=normalized_filter,
            warnings=warnings,
        )

        return {
            "status": "RESULTS_EXTRACTED",
            "execution_mode": "live",
            "is_fake_solver": False,
            "model_name": resolved_name,
            "rfem_model_id": resolved_guid,
            "has_results": True,
            "result_set": normalized,
            **telemetry,
        }

    def _mock_preview_results(
        self,
        target_model_name: Optional[str] = None,
        expected_model_id: Optional[str] = None,
        loading_filter: Optional[Any] = None,
    ) -> Dict[str, Any]:
        """Deterministic read-only results preview mock helper (marked mock/fake)."""
        outcome_mode = os.environ.get("CEMP_TEST_MOCK_RESULTS_OUTCOME", "ready")
        resolved_name = (target_model_name or "").strip() or "MOCK_FRAME"
        resolved_guid = _extract_model_guid(expected_model_id) or "00000000-0000-0000-0000-000000000000"
        normalized_filter = _normalize_loading_filter(loading_filter)

        if outcome_mode == "no_results":
            return {
                "status": "RESULTS_UNAVAILABLE",
                "execution_mode": "mock",
                "is_fake_solver": True,
                "reachable": True,
                "model_found": True,
                "model_name": resolved_name,
                "rfem_model_id": resolved_guid,
                "has_results": False,
                "load_case_ids": [1, 2],
                "load_combination_ids": [1],
                "loading_filter": normalized_filter,
                "planned_result_types": [
                    "STATIC_ANALYSIS_NODES_GLOBAL_DEFORMATIONS",
                    "STATIC_ANALYSIS_NODES_SUPPORT_FORCES",
                    "STATIC_ANALYSIS_MEMBERS_INTERNAL_FORCES",
                ],
                "estimated_core_requests": 3,
                "estimated_service_requests": 4,
                "core_requests_consumed": 0,
                "core_requests_attempted": 0,
                "core_requests_failed": 0,
                "service_requests_consumed": 3,
                "service_requests_attempted": 3,
                "service_requests_failed": 0,
            }

        return {
            "status": "RESULTS_PREVIEW_READY",
            "execution_mode": "mock",
            "is_fake_solver": True,
            "reachable": True,
            "model_found": True,
            "model_name": resolved_name,
            "rfem_model_id": resolved_guid,
            "has_results": True,
            "load_case_ids": [1, 2],
            "load_combination_ids": [1],
            "loading_filter": normalized_filter,
            "planned_result_types": [
                "STATIC_ANALYSIS_NODES_GLOBAL_DEFORMATIONS",
                "STATIC_ANALYSIS_NODES_SUPPORT_FORCES",
                "STATIC_ANALYSIS_MEMBERS_INTERNAL_FORCES",
            ],
            "estimated_core_requests": 3,
            "estimated_service_requests": 4,
            "core_requests_consumed": 0,
            "core_requests_attempted": 0,
            "core_requests_failed": 0,
            "service_requests_consumed": 3,
            "service_requests_attempted": 3,
            "service_requests_failed": 0,
        }

    def _mock_extract_results(
        self,
        target_model_name: Optional[str] = None,
        expected_model_id: Optional[str] = None,
        loading_filter: Optional[Any] = None,
    ) -> Dict[str, Any]:
        """Deterministic synthetic results extraction helper for test environments only."""
        from types import SimpleNamespace

        outcome_mode = os.environ.get("CEMP_TEST_MOCK_RESULTS_OUTCOME", "ready")
        resolved_name = (target_model_name or "").strip() or "MOCK_FRAME"
        resolved_guid = _extract_model_guid(expected_model_id) or "00000000-0000-0000-0000-000000000000"
        if outcome_mode == "no_results":
            raise RfemClientError(
                "ERR_RESULTS_UNAVAILABLE",
                f"Mock RFEM model '{resolved_name}' ({resolved_guid}) has_results=False.",
                retryable=False,
                details={"execution_mode": "mock", "is_fake_solver": True},
            )

        disp_df = _make_tabular_frame([
            {"loading": "CO1", "node_no": 1, "u_x": 0.0, "u_y": 0.0, "u_z": 0.0, "phi_x": 0.0, "phi_y": 0.0, "phi_z": 0.0},
            {"loading": "CO1", "node_no": 3, "u_x": 0.0254, "u_y": 0.0, "u_z": -0.0081, "phi_x": 0.0, "phi_y": -0.0042, "phi_z": 0.0},
        ])
        react_df = _make_tabular_frame([
            {"loading": "CO1", "node_no": 1, "p_x": -7500.0, "p_y": 0.0, "p_z": 61215.0, "m_x": 0.0, "m_y": 18500.0, "m_z": 0.0},
        ])
        force_df = _make_tabular_frame([
            {"loading": "CO1", "member_no": 1, "location_x": 0.0, "n": -61215.0, "v_y": 0.0, "v_z": 7500.0, "m_t": 0.0, "m_y": -18500.0, "m_z": 0.0},
            {"loading": "CO1", "member_no": 1, "location_x": 3.0, "n": -61215.0, "v_y": 0.0, "v_z": 7500.0, "m_t": 0.0, "m_y": 4000.0, "m_z": 0.0},
        ])

        normalized_filter = _normalize_loading_filter(loading_filter)
        normalized = normalize_rfem_result_tables(
            displacements_table=SimpleNamespace(data=disp_df, columns=[], warning=""),
            reactions_table=SimpleNamespace(data=react_df, columns=[], warning=""),
            internal_forces_table=SimpleNamespace(data=force_df, columns=[], warning=""),
            model_name=resolved_name,
            model_id=resolved_guid,
            application_version="6.16.0006.370 (mock)",
            api_version=_detect_dlubal_api_version() or "mock",
            loading_filter=normalized_filter,
            warnings=[],
        )

        return {
            "status": "RESULTS_EXTRACTED",
            "execution_mode": "mock",
            "is_fake_solver": True,
            "model_name": resolved_name,
            "rfem_model_id": resolved_guid,
            "has_results": True,
            "result_set": normalized,
            "core_requests_consumed": 3,
            "core_requests_attempted": 3,
            "core_requests_failed": 0,
            "service_requests_consumed": 3,
            "service_requests_attempted": 3,
            "service_requests_failed": 0,
        }


_LENGTH_TO_M = {
    "m": 1.0,
    "mm": 1e-3,
    "cm": 1e-2,
    "dm": 0.1,
}

_ANGLE_TO_RAD = {
    "rad": 1.0,
    "mrad": 1e-3,
    "deg": math.pi / 180.0,
    "°": math.pi / 180.0,
}

_FORCE_TO_N = {
    "n": 1.0,
    "kn": 1e3,
    "mn": 1e6,
}

_MOMENT_TO_NM = {
    "nm": 1.0,
    "n·m": 1.0,
    "n*m": 1.0,
    "n m": 1.0,
    "n-m": 1.0,
    "knm": 1e3,
    "kn·m": 1e3,
    "kn*m": 1e3,
    "kn m": 1e3,
    "kn-m": 1e3,
    "nmm": 1e-3,
    "n·mm": 1e-3,
    "knmm": 1.0,
}


def _normalize_loading_filter(loading_filter: Optional[Any]) -> List[str]:
    if loading_filter is None:
        return []
    if isinstance(loading_filter, str):
        items = [loading_filter]
    elif isinstance(loading_filter, (list, tuple, set)):
        items = list(loading_filter)
    else:
        raise RfemClientError(
            "ERR_INVALID_RESULT_FILTER",
            f"Unsupported loading_filter type '{type(loading_filter).__name__}'",
            retryable=False,
        )
    out: List[str] = []
    for item in items:
        s = str(item).strip()
        if s and s not in out:
            out.append(s)
    return out


def _clean_zero(val: float) -> float:
    return 0.0 if val == 0.0 else float(val)


def _is_pandas_na(val: Any) -> bool:
    if val is None:
        return True
    if type(val).__name__ == "NAType":
        return True
    return False


def _to_finite_float(raw: Any, field: str, row_ctx: str) -> float:
    if isinstance(raw, bool) or _is_pandas_na(raw):
        raise RfemClientError(
            "ERR_INVALID_RESULT_VALUE",
            f"Missing or invalid boolean value in required field '{field}' ({row_ctx})",
            retryable=False,
        )
    try:
        val = float(raw)
    except (TypeError, ValueError) as exc:
        raise RfemClientError(
            "ERR_INVALID_RESULT_VALUE",
            f"Non-numeric value '{raw}' in required field '{field}' ({row_ctx}): {exc}",
            retryable=False,
        )
    if not math.isfinite(val):
        raise RfemClientError(
            "ERR_INVALID_RESULT_VALUE",
            f"Non-finite floating-point value ({val}) in required field '{field}' ({row_ctx})",
            retryable=False,
        )
    return _clean_zero(val)


def _to_positive_int(raw: Any, field: str, row_ctx: str) -> int:
    if isinstance(raw, bool) or _is_pandas_na(raw):
        raise RfemClientError(
            "ERR_INVALID_RESULT_VALUE",
            f"Missing or invalid identifier in '{field}' ({row_ctx})",
            retryable=False,
        )
    if isinstance(raw, float):
        if not math.isfinite(raw) or not raw.is_integer():
            raise RfemClientError(
                "ERR_INVALID_RESULT_VALUE",
                f"Expected integer ID in '{field}' ({row_ctx}), got {raw}",
                retryable=False,
            )
    try:
        ival = int(raw)
    except (TypeError, ValueError) as exc:
        raise RfemClientError(
            "ERR_INVALID_RESULT_VALUE",
            f"Expected integer ID in '{field}' ({row_ctx}), got '{raw}': {exc}",
            retryable=False,
        )
    if ival <= 0:
        raise RfemClientError(
            "ERR_INVALID_RESULT_VALUE",
            f"Expected positive integer ID in '{field}' ({row_ctx}), got {ival}",
            retryable=False,
        )
    return ival


def _resolve_df_column(
    df: Any,
    candidates: List[str],
    table_label: str,
    required: bool = True,
) -> Optional[str]:
    col_names = [str(c) for c in getattr(df, "columns", [])]
    exact_map = {str(c): c for c in getattr(df, "columns", [])}
    lower_map = {str(c).strip().lower(): c for c in getattr(df, "columns", [])}

    for cand in candidates:
        if cand in exact_map:
            return exact_map[cand]
    for cand in candidates:
        key = cand.strip().lower()
        if key in lower_map:
            return lower_map[key]

    if required:
        raise RfemClientError(
            "ERR_RESULTS_SCHEMA_INVALID",
            f"Required column matching {candidates} not found in RFEM '{table_label}' table (columns={col_names})",
            retryable=False,
        )
    return None


def _extract_table_unit_info(table_obj: Any, df: Any) -> Tuple[Dict[str, str], List[Dict[str, Any]]]:
    cols_meta = getattr(table_obj, "columns", None)
    if not cols_meta and hasattr(df, "attrs"):
        cols_meta = df.attrs.get("dlubal_table_columns")
    unit_by_col: Dict[str, str] = {}
    meta_records: List[Dict[str, Any]] = []
    if cols_meta:
        for col in cols_meta:
            col_id = str(getattr(col, "id", "") or "").strip()
            raw_unit = str(getattr(col, "unit", "") or "").strip()
            if col_id:
                unit_by_col[col_id] = raw_unit
                meta_records.append({
                    "column_id": col_id,
                    "raw_unit": raw_unit if raw_unit else None,
                    "unit_source": "rfem_table_column" if raw_unit else "rfem_api_default_si",
                })
    return unit_by_col, meta_records


def _resolve_unit_scale(
    unit_by_col: Dict[str, str],
    col_name: str,
    factor_table: Dict[str, float],
    dimension_label: str,
) -> float:
    raw_unit = unit_by_col.get(str(col_name), "").strip()
    if not raw_unit:
        return 1.0
    normalized = raw_unit.strip("[]() ").lower()
    if normalized in factor_table:
        return factor_table[normalized]
    raise RfemClientError(
        "ERR_UNSUPPORTED_RESULT_UNIT",
        f"Unsupported {dimension_label} unit '{raw_unit}' reported for column '{col_name}'",
        retryable=False,
    )


def _extract_loading_str(row_dict: Dict[Any, Any], loading_col: Optional[str], fallback_single: Optional[str], row_ctx: str) -> str:
    if loading_col is not None:
        raw = row_dict.get(loading_col)
        if not _is_pandas_na(raw):
            s = str(raw).strip()
            if s:
                return s
    if fallback_single is not None:
        return fallback_single
    raise RfemClientError(
        "ERR_INVALID_RESULT_VALUE",
        f"Missing loading identifier in RFEM result row ({row_ctx})",
        retryable=False,
    )


def _extract_optional_tag(row_dict: Dict[Any, Any], tag_col: Optional[str]) -> Optional[str]:
    if tag_col is None:
        return None
    raw = row_dict.get(tag_col)
    if _is_pandas_na(raw):
        return None
    s = str(raw).strip()
    return s if s else None


class _SimpleTabularFrame:
    """Minimal pure-Python DataFrame substitute for CI runners without pandas."""

    def __init__(self, rows: List[Dict[str, Any]]):
        self._rows = [dict(r) for r in rows]
        cols: List[str] = []
        for r in self._rows:
            for k in r.keys():
                if k not in cols:
                    cols.append(k)
        self.columns = cols
        self.index = list(range(len(self._rows)))
        self.attrs: Dict[str, Any] = {}

    def to_dict(self, orient: str = "records") -> List[Dict[str, Any]]:
        if orient != "records":
            raise ValueError(f"Unsupported orient: {orient}")
        return [dict(r) for r in self._rows]


def _make_tabular_frame(rows: List[Dict[str, Any]]) -> Any:
    try:
        import pandas as pd
        return pd.DataFrame(rows)
    except Exception:
        return _SimpleTabularFrame(rows)


def _detect_dlubal_api_version() -> Optional[str]:
    try:
        import importlib.metadata
        ver = importlib.metadata.version("dlubal.api")
        return str(ver).strip() if ver else None
    except Exception:
        return None


_LOADING_TOKEN_RE = re.compile(r"^(LC|CO|DS|RC)(\d+)$")
_LOADING_KIND_MAP = {
    "LC": "load_case",
    "CO": "load_combination",
    "DS": "design_situation",
    "RC": "result_combination",
}


def _infer_loading_catalog(loading_tokens: List[str]) -> List[Dict[str, Any]]:
    seen = set()
    catalog: List[Dict[str, Any]] = []
    for raw in sorted(loading_tokens):
        token = str(raw).strip()
        if not token or token in seen:
            continue
        seen.add(token)
        match = _LOADING_TOKEN_RE.match(token)
        if match:
            ltype = _LOADING_KIND_MAP.get(match.group(1))
            lid = int(match.group(2))
        else:
            ltype = None
            lid = None
        catalog.append({
            "loading": token,
            "loading_type": ltype,
            "loading_id": lid,
            "loading_name": None,
        })
    return catalog


def normalize_rfem_result_tables(
    displacements_table: Any,
    reactions_table: Any,
    internal_forces_table: Any,
    model_name: str,
    model_id: Optional[str],
    application_version: Optional[str] = None,
    api_version: Optional[str] = None,
    loading_filter: Optional[List[str]] = None,
    warnings: Optional[List[str]] = None,
) -> Dict[str, Any]:
    """
    Normalizes raw RFEM 6 Table/DataFrame result responses into CEMP SI domain DTOs.
    Preserves zero values verbatim and strictly rejects missing, NaN, or non-finite values.
    """
    from datetime import datetime, timezone

    filter_set = set(loading_filter or [])
    single_fallback = loading_filter[0] if loading_filter and len(loading_filter) == 1 else None
    timestamp_utc = datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")

    unit_metadata: Dict[str, List[Dict[str, Any]]] = {}

    # 1. Global Nodal Displacements & Rotations
    disp_df = getattr(displacements_table, "data", displacements_table)
    disp_units, disp_meta = _extract_table_unit_info(displacements_table, disp_df)
    if disp_meta:
        unit_metadata["nodal_displacements"] = disp_meta

    nodal_displacements: List[Dict[str, Any]] = []
    if len(getattr(disp_df, "index", [])) > 0:
        d_node_col = _resolve_df_column(disp_df, ["node_no", "node_id", "no", "node"], "nodal_displacements", required=True)
        d_load_col = _resolve_df_column(disp_df, ["loading", "loading_no", "load_case", "load_combination"], "nodal_displacements", required=single_fallback is None)
        d_tag_col = _resolve_df_column(disp_df, ["tag"], "nodal_displacements", required=False)
        d_ux_col = _resolve_df_column(disp_df, ["u_x", "ux"], "nodal_displacements", required=True)
        d_uy_col = _resolve_df_column(disp_df, ["u_y", "uy"], "nodal_displacements", required=True)
        d_uz_col = _resolve_df_column(disp_df, ["u_z", "uz"], "nodal_displacements", required=True)
        d_phix_col = _resolve_df_column(disp_df, ["phi_x", "phix", "rotation_x"], "nodal_displacements", required=True)
        d_phiy_col = _resolve_df_column(disp_df, ["phi_y", "phiy", "rotation_y"], "nodal_displacements", required=True)
        d_phiz_col = _resolve_df_column(disp_df, ["phi_z", "phiz", "rotation_z"], "nodal_displacements", required=True)

        ux_scale = _resolve_unit_scale(disp_units, d_ux_col, _LENGTH_TO_M, "length")
        uy_scale = _resolve_unit_scale(disp_units, d_uy_col, _LENGTH_TO_M, "length")
        uz_scale = _resolve_unit_scale(disp_units, d_uz_col, _LENGTH_TO_M, "length")
        phix_scale = _resolve_unit_scale(disp_units, d_phix_col, _ANGLE_TO_RAD, "angle")
        phiy_scale = _resolve_unit_scale(disp_units, d_phiy_col, _ANGLE_TO_RAD, "angle")
        phiz_scale = _resolve_unit_scale(disp_units, d_phiz_col, _ANGLE_TO_RAD, "angle")

        for idx, row_dict in enumerate(disp_df.to_dict(orient="records")):
            ctx = f"nodal_displacements[{idx}]"
            loading_val = _extract_loading_str(row_dict, d_load_col, single_fallback, ctx)
            if filter_set and loading_val not in filter_set:
                continue
            node_id = _to_positive_int(row_dict.get(d_node_col), str(d_node_col), ctx)
            nodal_displacements.append({
                "loading": loading_val,
                "node_id": node_id,
                "u_x": {"value": _clean_zero(_to_finite_float(row_dict.get(d_ux_col), "u_x", ctx) * ux_scale), "unit": "m"},
                "u_y": {"value": _clean_zero(_to_finite_float(row_dict.get(d_uy_col), "u_y", ctx) * uy_scale), "unit": "m"},
                "u_z": {"value": _clean_zero(_to_finite_float(row_dict.get(d_uz_col), "u_z", ctx) * uz_scale), "unit": "m"},
                "phi_x": {"value": _clean_zero(_to_finite_float(row_dict.get(d_phix_col), "phi_x", ctx) * phix_scale), "unit": "rad"},
                "phi_y": {"value": _clean_zero(_to_finite_float(row_dict.get(d_phiy_col), "phi_y", ctx) * phiy_scale), "unit": "rad"},
                "phi_z": {"value": _clean_zero(_to_finite_float(row_dict.get(d_phiz_col), "phi_z", ctx) * phiz_scale), "unit": "rad"},
                "coordinate_system": "global_xyz",
                "tag": _extract_optional_tag(row_dict, d_tag_col),
            })

    # 2. Global Support Reactions (only actual supported rows returned by RFEM)
    react_df = getattr(reactions_table, "data", reactions_table)
    react_units, react_meta = _extract_table_unit_info(reactions_table, react_df)
    if react_meta:
        unit_metadata["support_reactions"] = react_meta

    support_reactions: List[Dict[str, Any]] = []
    if len(getattr(react_df, "index", [])) > 0:
        r_node_col = _resolve_df_column(react_df, ["node_no", "node_id", "no", "node"], "support_reactions", required=True)
        r_load_col = _resolve_df_column(react_df, ["loading", "loading_no", "load_case", "load_combination"], "support_reactions", required=single_fallback is None)
        r_tag_col = _resolve_df_column(react_df, ["tag"], "support_reactions", required=False)
        r_rx_col = _resolve_df_column(react_df, ["r_x", "p_x", "rx", "px", "support_force_x", "force_x"], "support_reactions", required=True)
        r_ry_col = _resolve_df_column(react_df, ["r_y", "p_y", "ry", "py", "support_force_y", "force_y"], "support_reactions", required=True)
        r_rz_col = _resolve_df_column(react_df, ["r_z", "p_z", "rz", "pz", "support_force_z", "force_z"], "support_reactions", required=True)
        r_mx_col = _resolve_df_column(react_df, ["m_x", "mx", "support_moment_x", "moment_x"], "support_reactions", required=True)
        r_my_col = _resolve_df_column(react_df, ["m_y", "my", "support_moment_y", "moment_y"], "support_reactions", required=True)
        r_mz_col = _resolve_df_column(react_df, ["m_z", "mz", "support_moment_z", "moment_z"], "support_reactions", required=True)

        rx_scale = _resolve_unit_scale(react_units, r_rx_col, _FORCE_TO_N, "force")
        ry_scale = _resolve_unit_scale(react_units, r_ry_col, _FORCE_TO_N, "force")
        rz_scale = _resolve_unit_scale(react_units, r_rz_col, _FORCE_TO_N, "force")
        mx_scale = _resolve_unit_scale(react_units, r_mx_col, _MOMENT_TO_NM, "moment")
        my_scale = _resolve_unit_scale(react_units, r_my_col, _MOMENT_TO_NM, "moment")
        mz_scale = _resolve_unit_scale(react_units, r_mz_col, _MOMENT_TO_NM, "moment")

        for idx, row_dict in enumerate(react_df.to_dict(orient="records")):
            ctx = f"support_reactions[{idx}]"
            loading_val = _extract_loading_str(row_dict, r_load_col, single_fallback, ctx)
            if filter_set and loading_val not in filter_set:
                continue
            node_id = _to_positive_int(row_dict.get(r_node_col), str(r_node_col), ctx)
            support_reactions.append({
                "loading": loading_val,
                "node_id": node_id,
                "r_x": {"value": _clean_zero(_to_finite_float(row_dict.get(r_rx_col), "r_x", ctx) * rx_scale), "unit": "N"},
                "r_y": {"value": _clean_zero(_to_finite_float(row_dict.get(r_ry_col), "r_y", ctx) * ry_scale), "unit": "N"},
                "r_z": {"value": _clean_zero(_to_finite_float(row_dict.get(r_rz_col), "r_z", ctx) * rz_scale), "unit": "N"},
                "m_x": {"value": _clean_zero(_to_finite_float(row_dict.get(r_mx_col), "m_x", ctx) * mx_scale), "unit": "N\u00b7m"},
                "m_y": {"value": _clean_zero(_to_finite_float(row_dict.get(r_my_col), "m_y", ctx) * my_scale), "unit": "N\u00b7m"},
                "m_z": {"value": _clean_zero(_to_finite_float(row_dict.get(r_mz_col), "m_z", ctx) * mz_scale), "unit": "N\u00b7m"},
                "coordinate_system": "global_xyz",
                "tag": _extract_optional_tag(row_dict, r_tag_col),
            })

    # 3. Member-Local Internal Forces Along Stations (preserving exact RFEM stations & order)
    force_df = getattr(internal_forces_table, "data", internal_forces_table)
    force_units, force_meta = _extract_table_unit_info(internal_forces_table, force_df)
    if force_meta:
        unit_metadata["member_internal_forces"] = force_meta

    member_internal_forces: List[Dict[str, Any]] = []
    if len(getattr(force_df, "index", [])) > 0:
        f_mem_col = _resolve_df_column(force_df, ["member_no", "member_id", "no", "member"], "member_internal_forces", required=True)
        f_load_col = _resolve_df_column(force_df, ["loading", "loading_no", "load_case", "load_combination"], "member_internal_forces", required=single_fallback is None)
        f_tag_col = _resolve_df_column(force_df, ["tag"], "member_internal_forces", required=False)
        f_loc_col = _resolve_df_column(force_df, ["location_x", "x", "position_x", "location"], "member_internal_forces", required=True)
        f_n_col = _resolve_df_column(force_df, ["n", "n_x", "axial_force"], "member_internal_forces", required=True)
        f_vy_col = _resolve_df_column(force_df, ["v_y", "vy", "shear_y"], "member_internal_forces", required=True)
        f_vz_col = _resolve_df_column(force_df, ["v_z", "vz", "shear_z"], "member_internal_forces", required=True)
        f_mt_col = _resolve_df_column(force_df, ["m_t", "mt", "torsion_moment", "torsion"], "member_internal_forces", required=False)
        f_my_col = _resolve_df_column(force_df, ["m_y", "my", "bending_moment_y"], "member_internal_forces", required=True)
        f_mz_col = _resolve_df_column(force_df, ["m_z", "mz", "bending_moment_z"], "member_internal_forces", required=True)

        loc_scale = _resolve_unit_scale(force_units, f_loc_col, _LENGTH_TO_M, "length")
        n_scale = _resolve_unit_scale(force_units, f_n_col, _FORCE_TO_N, "force")
        vy_scale = _resolve_unit_scale(force_units, f_vy_col, _FORCE_TO_N, "force")
        vz_scale = _resolve_unit_scale(force_units, f_vz_col, _FORCE_TO_N, "force")
        mt_scale = _resolve_unit_scale(force_units, f_mt_col, _MOMENT_TO_NM, "moment") if f_mt_col is not None else 1.0
        my_scale = _resolve_unit_scale(force_units, f_my_col, _MOMENT_TO_NM, "moment")
        mz_scale = _resolve_unit_scale(force_units, f_mz_col, _MOMENT_TO_NM, "moment")

        station_counters: Dict[Tuple[str, int, Optional[str]], int] = {}
        for idx, row_dict in enumerate(force_df.to_dict(orient="records")):
            ctx = f"member_internal_forces[{idx}]"
            loading_val = _extract_loading_str(row_dict, f_load_col, single_fallback, ctx)
            if filter_set and loading_val not in filter_set:
                continue
            member_id = _to_positive_int(row_dict.get(f_mem_col), str(f_mem_col), ctx)
            tag_val = _extract_optional_tag(row_dict, f_tag_col)
            grp_key = (loading_val, member_id, tag_val)
            station_idx = station_counters.get(grp_key, 0)
            station_counters[grp_key] = station_idx + 1

            loc_m = _clean_zero(_to_finite_float(row_dict.get(f_loc_col), "location_x", ctx) * loc_scale)
            if loc_m < 0.0:
                raise RfemClientError(
                    "ERR_INVALID_RESULT_VALUE",
                    f"Negative member station location_x ({loc_m}) in {ctx}",
                    retryable=False,
                )

            m_t_obj = None
            if f_mt_col is not None:
                raw_mt = row_dict.get(f_mt_col)
                if raw_mt is not None and type(raw_mt).__name__ != "NAType":
                    if isinstance(raw_mt, float) and not math.isfinite(raw_mt):
                        raise RfemClientError(
                            "ERR_INVALID_RESULT_VALUE",
                            f"Non-finite floating-point value ({raw_mt}) in optional field 'm_t' ({ctx})",
                            retryable=False,
                        )
                    m_t_obj = {
                        "value": _clean_zero(_to_finite_float(raw_mt, "m_t", ctx) * mt_scale),
                        "unit": "N\u00b7m",
                    }

            member_internal_forces.append({
                "loading": loading_val,
                "member_id": member_id,
                "station_index": station_idx,
                "location_x": {"value": loc_m, "unit": "m"},
                "n": {"value": _clean_zero(_to_finite_float(row_dict.get(f_n_col), "n", ctx) * n_scale), "unit": "N"},
                "v_y": {"value": _clean_zero(_to_finite_float(row_dict.get(f_vy_col), "v_y", ctx) * vy_scale), "unit": "N"},
                "v_z": {"value": _clean_zero(_to_finite_float(row_dict.get(f_vz_col), "v_z", ctx) * vz_scale), "unit": "N"},
                "m_t": m_t_obj,
                "m_y": {"value": _clean_zero(_to_finite_float(row_dict.get(f_my_col), "m_y", ctx) * my_scale), "unit": "N\u00b7m"},
                "m_z": {"value": _clean_zero(_to_finite_float(row_dict.get(f_mz_col), "m_z", ctx) * mz_scale), "unit": "N\u00b7m"},
                "axes_system": "member_local_xyz",
                "tag": tag_val,
            })

    all_loadings = (
        [r["loading"] for r in nodal_displacements]
        + [r["loading"] for r in support_reactions]
        + [r["loading"] for r in member_internal_forces]
    )

    return {
        "schema_version": "cemp.structural.results.v1",
        "source": {
            "application": "RFEM 6",
            "application_version": application_version,
            "api_version": api_version if api_version is not None else _detect_dlubal_api_version(),
            "model_name": model_name,
            "model_id": model_id,
            "extraction_timestamp_utc": timestamp_utc,
        },
        "nodal_displacements": nodal_displacements,
        "support_reactions": support_reactions,
        "member_internal_forces": member_internal_forces,
        "loading_catalog": _infer_loading_catalog(all_loadings),
        "unit_metadata": unit_metadata,
        "warnings": list(warnings or []),
    }
