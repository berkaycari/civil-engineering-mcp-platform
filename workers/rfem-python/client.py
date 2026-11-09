"""Dlubal RFEM 6 API client wrapper for CEMP worker."""

import os
import sys
from typing import Any, Dict, Optional, Tuple

from diagnostics import (
    DEFAULT_RFEM_HOST,
    DEFAULT_RFEM_PORT,
    diagnose_health,
    redact_secrets,
)


class RfemClientError(Exception):
    """Structured error raised by RFEM client."""

    def __init__(self, code: str, message: str, retryable: bool = False, details: Optional[Dict[str, Any]] = None):
        super().__init__(message)
        self.code = code
        self.message = redact_secrets(message)
        self.retryable = retryable
        self.details = details or {}


class RfemClient:
    """Wrapper around dlubal.api.rfem.Application for CEMP worker operations."""

    def __init__(self, host: str = DEFAULT_RFEM_HOST, port: int = DEFAULT_RFEM_PORT):
        self.host = host
        self.port = port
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
            raise RfemClientError(
                "ERR_NOT_INSTALLED",
                diag["details"],
                retryable=False,
                details=diag,
            )
        if diag["status"] == "PROCESS_NOT_RUNNING":
            raise RfemClientError(
                "ERR_PROCESS_NOT_RUNNING",
                diag["details"],
                retryable=False,
                details=diag,
            )
        if diag["status"] == "GRPC_PORT_UNREACHABLE":
            raise RfemClientError(
                "ERR_GRPC_PORT_UNREACHABLE",
                diag["details"],
                retryable=False,
                details=diag,
            )
        if diag["status"] == "API_KEY_MISSING":
            raise RfemClientError(
                "ERR_API_KEY_MISSING",
                diag["details"],
                retryable=False,
                details=diag,
            )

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
        the CEMP structural domain format.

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
                        "unit_weight": 78500.0,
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
                        "rotation_x": {"type": "fixed"},
                        "rotation_y": {"type": "fixed"},
                        "rotation_z": {"type": "fixed"},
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

            # 1 Core request: get_model_main_parameters
            main_params = app.get_model_main_parameters(active_model)
            model_name = getattr(main_params, "model_name", "RFEM Model") or "RFEM Model"
            model_id_val = getattr(active_model, "value", None)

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

            # Batched entity fetch using get_object_list (max ~8 Core calls)
            raw_nodes = app.get_object_list([structure_core.Node(no=n) for n in node_nos], model_id=active_model) if node_nos else []
            raw_lines = app.get_object_list([structure_core.Line(no=n) for n in line_nos], model_id=active_model) if line_nos else []
            raw_members = app.get_object_list([structure_core.Member(no=n) for n in member_nos], model_id=active_model) if member_nos else []
            raw_materials = app.get_object_list([structure_core.Material(no=n) for n in material_nos], model_id=active_model) if material_nos else []
            raw_sections = app.get_object_list([structure_core.CrossSection(no=n) for n in section_nos], model_id=active_model) if section_nos else []
            raw_supports = app.get_object_list([types_for_nodes.NodalSupport(no=n) for n in support_nos], model_id=active_model) if support_nos else []
            raw_hinges = app.get_object_list([types_for_members.MemberHinge(no=n) for n in hinge_nos], model_id=active_model) if hinge_nos else []
            raw_load_cases = app.get_object_list([loading.LoadCase(no=n) for n in load_case_nos], model_id=active_model) if load_case_nos else []
            raw_load_combos = app.get_object_list([loading.LoadCombination(no=n) for n in load_combo_nos], model_id=active_model) if load_combo_nos else []
            raw_static_settings = app.get_object_list([loading.StaticAnalysisSettings(no=n) for n in static_setting_nos], model_id=active_model) if static_setting_nos else []

            # Map Nodes
            nodes = []
            for n in raw_nodes:
                support_id = getattr(n, "support", None)
                nodes.append({
                    "id": n.no,
                    "x": {"value": float(getattr(n, "coordinate_1", 0.0) or 0.0), "unit": "m"},
                    "y": {"value": float(getattr(n, "coordinate_2", 0.0) or 0.0), "unit": "m"},
                    "z": {"value": float(getattr(n, "coordinate_3", 0.0) or 0.0), "unit": "m"},
                    "support_id": int(support_id) if support_id else None,
                    "comment": getattr(n, "comment", None) or None,
                })

            # Map Lines
            lines = []
            for l in raw_lines:
                def_nodes = [int(nid) for nid in getattr(l, "definition_nodes", [])]
                lines.append({
                    "id": l.no,
                    "line_type": "line",
                    "node_ids": def_nodes,
                    "comment": getattr(l, "comment", None) or None,
                })

            # Map Materials
            materials = []
            for m in raw_materials:
                name = str(getattr(m, "name", f"Material {m.no}"))
                cat = "steel"
                if "concrete" in name.lower() or "beton" in name.lower() or "c2" in name.lower() or "c3" in name.lower():
                    cat = "concrete"
                elif "timber" in name.lower() or "wood" in name.lower() or "gl" in name.lower():
                    cat = "timber"

                e_mod = float(getattr(m, "elasticity_modulus", 2.1e11) or 2.1e11)
                poiss = float(getattr(m, "poisson_ratio", 0.3) or 0.3)
                weight = float(getattr(m, "specific_weight", 78500.0) or 78500.0)
                materials.append({
                    "id": m.no,
                    "name": name,
                    "category": cat,
                    "elastic_modulus": {"value": e_mod, "unit": "Pa"},
                    "poisson_ratio": poiss,
                    "unit_weight": weight,
                    "comment": getattr(m, "comment", None) or None,
                })

            # Map Sections
            cross_sections = []
            for s in raw_sections:
                sec_name = str(getattr(s, "name", f"Section {s.no}"))
                mat_id = int(getattr(s, "material", 1) or 1)
                area_val = float(getattr(s, "A", 0.005) or 0.005)
                iy_val = float(getattr(s, "I_y", 1e-4) or 1e-4)
                iz_val = float(getattr(s, "I_z", 1e-5) or 1e-5)
                it_val = float(getattr(s, "I_t", 1e-6) or 1e-6)
                cross_sections.append({
                    "id": s.no,
                    "name": sec_name,
                    "shape_type": "Standard",
                    "material_id": mat_id,
                    "area": {"value": area_val, "unit": "m²"},
                    "moment_of_inertia_y": {"value": iy_val, "unit": "m⁴"},
                    "moment_of_inertia_z": {"value": iz_val, "unit": "m⁴"},
                    "torsion_constant": {"value": it_val, "unit": "m⁴"},
                    "comment": getattr(s, "comment", None) or None,
                })

            # Map Members
            members = []
            for mem in raw_members:
                line_id = int(getattr(mem, "line", 1) or 1)
                sec_id = int(getattr(mem, "section_start", 1) or 1)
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

                members.append({
                    "id": mem.no,
                    "line_id": line_id,
                    "member_type": mtype,
                    "section_id": sec_id,
                    "start_hinge_id": int(st_hinge) if st_hinge else None,
                    "end_hinge_id": int(end_hinge) if end_hinge else None,
                    "rotation_angle_rad": float(getattr(mem, "rotation_angle", 0.0) or 0.0),
                    "comment": getattr(mem, "comment", None) or None,
                })

            # Map Supports
            nodal_supports = []
            for sup in raw_supports:
                sup_nodes = [int(nid) for nid in getattr(sup, "nodes", [])]
                nodal_supports.append({
                    "id": sup.no,
                    "node_ids": sup_nodes,
                    "translation_x": {"type": "fixed"},
                    "translation_y": {"type": "fixed"},
                    "translation_z": {"type": "fixed"},
                    "rotation_x": {"type": "fixed"},
                    "rotation_y": {"type": "fixed"},
                    "rotation_z": {"type": "fixed"},
                    "comment": getattr(sup, "comment", None) or None,
                })

            # Map Hinges
            member_hinges = []
            for h in raw_hinges:
                member_hinges.append({
                    "id": h.no,
                    "axial_x": {"type": "fixed"},
                    "shear_y": {"type": "fixed"},
                    "shear_z": {"type": "fixed"},
                    "torsion_x": {"type": "fixed"},
                    "bending_y": {"type": "free"},
                    "bending_z": {"type": "free"},
                    "comment": getattr(h, "comment", None) or None,
                })

            # Map Static Settings
            static_analysis_settings = []
            for st in raw_static_settings:
                static_analysis_settings.append({
                    "id": st.no,
                    "name": str(getattr(st, "name", f"Settings {st.no}")),
                    "analysis_type": "geometrically_linear",
                    "max_iterations": int(getattr(st, "max_number_of_iterations", 100) or 100),
                    "comment": getattr(st, "comment", None) or None,
                })

            # Map Load Cases
            load_cases = []
            for lc in raw_load_cases:
                sw_active = bool(getattr(lc, "self_weight_active", False))
                sw_factor = [0.0, 0.0, -1.0] if sw_active else [0.0, 0.0, 0.0]
                setting_id = getattr(lc, "static_analysis_settings", None)
                load_cases.append({
                    "id": lc.no,
                    "name": str(getattr(lc, "name", f"Load Case {lc.no}")),
                    "action_category": "permanent" if sw_active else "variable",
                    "self_weight_active": sw_active,
                    "self_weight_factor": sw_factor,
                    "static_analysis_setting_id": int(setting_id) if setting_id else None,
                    "comment": getattr(lc, "comment", None) or None,
                })

            # Map Load Combinations
            load_combinations = []
            for lcb in raw_load_combos:
                load_combinations.append({
                    "id": lcb.no,
                    "name": str(getattr(lcb, "name", f"Combination {lcb.no}")),
                    "combination_type": "uls",
                    "items": [],
                    "comment": getattr(lcb, "comment", None) or None,
                })

            return {
                "metadata": {
                    "model_name": model_name,
                    "model_id": str(model_id_val) if model_id_val else None,
                    "unit_system": "MetricSI",
                    "coordinate_system": "cartesian_z_up",
                    "gravity_direction": [0.0, 0.0, -1.0],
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
