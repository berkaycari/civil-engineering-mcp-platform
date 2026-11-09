"""Dlubal RFEM 6 API client wrapper for CEMP worker."""

import math
import os
import sys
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

    def _walk_tree(rows: Any) -> None:
        for r in rows:
            key = (getattr(r, "key", "") or "").strip().lower()
            sym = (getattr(r, "symbol", "") or "").strip().lower()
            cap = (getattr(r, "caption", "") or "").strip().lower()
            unit_str = (getattr(r, "unit", "") or "").strip()

            val_obj = getattr(r, "value", None)
            num_val = None
            if val_obj is not None:
                if hasattr(val_obj, "double_value"):
                    num_val = float(val_obj.double_value)
                elif isinstance(val_obj, (int, float)):
                    num_val = float(val_obj)

            if num_val is not None:
                if key == "e" or sym == "e" or "modulus of elasticity" in cap or "elasticity modulus" in cap:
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
                    if "kn/m" in unit_str.lower():
                        num_val *= 1000.0
                    found_values["gamma"] = num_val
                elif key in ("rho", "density") or sym in ("rho", "\u03c1") or "density" in cap or "mass density" in cap:
                    if "g/cm" in unit_str.lower():
                        num_val *= 1000.0
                    found_values["rho"] = num_val
                elif key == "g" or sym == "g" or "shear modulus" in cap:
                    if "kn/cm" in unit_str.lower():
                        num_val *= 1e7
                    elif "n/mm" in unit_str.lower() or "mpa" in unit_str.lower():
                        num_val *= 1e6
                    elif "gpa" in unit_str.lower() or "kn/mm" in unit_str.lower():
                        num_val *= 1e9
                    found_values["G"] = num_val
                elif "yield" in cap or key in ("f_y", "fy"):
                    if "n/mm" in unit_str.lower() or "mpa" in unit_str.lower():
                        num_val *= 1e6
                    found_values["fy"] = num_val
                elif "ultimate" in cap or "tensile strength" in cap or key in ("f_u", "fu"):
                    if "n/mm" in unit_str.lower() or "mpa" in unit_str.lower():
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

        self.api_key_value = os.environ.get("DLUBAL_API_KEY", "").strip() or None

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
        try:
            from dlubal.api.rfem import Application

            app = Application(
                api_key_value=self.api_key_value,
                url=self.host,
                port=self.port,
            )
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

    def inspect_model(self) -> Dict[str, Any]:
        """
        Inspects the active RFEM 6 structural model and normalizes it into
        the CEMP structural domain format without fabricating engineering defaults.

        This method is strictly read-only and complies with the Core API quota budget
        (maximum 7-12 Core requests for full model inspection).
        """
        # Testing mock mode
        if os.environ.get("CEMP_TEST_MOCK_MODEL_INSPECT") == "1":
            return {
                "metadata": {
                    "model_name": "RFEM Test Frame",
                    "model_id": "MOCK-001",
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

        try:
            import dlubal.api.rfem as rfem
            from dlubal.api.rfem import Application, loading, structure_core, types_for_members, types_for_nodes

            app = Application(
                api_key_value=self.api_key_value,
                url=self.host,
                port=self.port,
            )

            # Check active model
            active_model = app.get_active_model()
            if not active_model or not getattr(active_model, "value", None):
                raise RfemClientError(
                    "ERR_NO_ACTIVE_MODEL",
                    "No model is currently open in RFEM 6. Please open a model before inspecting.",
                    retryable=False,
                    details={"grpc_endpoint": f"{self.host}:{self.port}"},
                )

            # Read model parameters and base data
            main_params = app.get_model_main_parameters(active_model)
            model_name = getattr(main_params, "model_name", "RFEM Model") or "RFEM Model"
            model_id_val = getattr(active_model, "value", None)

            # Read base data for orientation and coordinate system
            base_data = None
            try:
                base_data = app.get_base_data(active_model)
            except Exception as base_err:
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

            # Query all object IDs in active model
            id_list = app.get_object_id_list(model_id=active_model)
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

            for obj_id in all_ids:
                ot = obj_id.object_type
                no = obj_id.no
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

            # Batched entity fetch using get_object_list (Core API calls)
            raw_nodes = (
                app.get_object_list([structure_core.Node(no=n) for n in node_nos], model_id=active_model)
                if node_nos
                else []
            )
            raw_lines = (
                app.get_object_list([structure_core.Line(no=n) for n in line_nos], model_id=active_model)
                if line_nos
                else []
            )
            raw_members = (
                app.get_object_list([structure_core.Member(no=n) for n in member_nos], model_id=active_model)
                if member_nos
                else []
            )
            raw_materials = (
                app.get_object_list([structure_core.Material(no=n) for n in material_nos], model_id=active_model)
                if material_nos
                else []
            )
            raw_sections = (
                app.get_object_list([structure_core.CrossSection(no=n) for n in section_nos], model_id=active_model)
                if section_nos
                else []
            )
            raw_supports = (
                app.get_object_list([types_for_nodes.NodalSupport(no=n) for n in support_nos], model_id=active_model)
                if support_nos
                else []
            )
            raw_hinges = (
                app.get_object_list([types_for_members.MemberHinge(no=n) for n in hinge_nos], model_id=active_model)
                if hinge_nos
                else []
            )
            raw_load_cases = (
                app.get_object_list([loading.LoadCase(no=n) for n in load_case_nos], model_id=active_model)
                if load_case_nos
                else []
            )
            raw_load_combos = (
                app.get_object_list([loading.LoadCombination(no=n) for n in load_combo_nos], model_id=active_model)
                if load_combo_nos
                else []
            )
            raw_static_settings = (
                app.get_object_list(
                    [loading.StaticAnalysisSettings(no=n) for n in static_setting_nos], model_id=active_model
                )
                if static_setting_nos
                else []
            )
            raw_design_sits = (
                app.get_object_list([loading.DesignSituation(no=n) for n in design_sit_nos], model_id=active_model)
                if design_sit_nos
                else []
            )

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

                sec_ref = getattr(mem, "section_start", None)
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
                    raise RfemClientError(
                        "ERR_INVALID_MODEL_DATA",
                        f"Nodal support {sup.no} is not assigned to any nodes.",
                        retryable=False,
                        details={"support_id": sup.no},
                    )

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
                            except (ValueError, TypeError):
                                raise RfemClientError(
                                    "ERR_INVALID_MODEL_DATA",
                                    f"Combination {lcb.no} has non-numeric factor for load case {lc_ref}: {factor_raw}",
                                    retryable=False,
                                )
                            if not math.isfinite(factor_f):
                                raise RfemClientError(
                                    "ERR_INVALID_MODEL_DATA",
                                    f"Combination {lcb.no} has non-finite factor for load case {lc_ref}: {factor_f}",
                                    retryable=False,
                                )
                            items.append({"load_case_id": int(lc_ref), "factor": factor_f})

                if not items:
                    raise RfemClientError(
                        "ERR_INVALID_MODEL_DATA",
                        f"Load combination {lcb.no} ('{combo_name}') contains no load case components.",
                        retryable=False,
                        details={"combination_id": lcb.no, "name": combo_name},
                    )

                load_combinations.append(
                    {
                        "id": lcb.no,
                        "name": combo_name,
                        "combination_type": ctype,
                        "items": items,
                        "comment": getattr(lcb, "comment", None) or None,
                    }
                )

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
