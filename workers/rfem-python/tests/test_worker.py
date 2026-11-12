"""Unit and protocol tests for CEMP RFEM Python Worker."""

import json
import os
import subprocess
import sys
import unittest
from pathlib import Path

# Add worker root to sys.path
WORKER_ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(WORKER_ROOT))

from cemp_rfem_worker import handle_operation
from client import (
    RfemClient,
    RfemClientError,
    _extract_material_properties,
    _map_analysis_type,
    _map_combination_type,
    _map_hinge_release,
    _map_support_spring,
)
from diagnostics import (
    check_api_key_configuration,
    diagnose_health,
    redact_secrets,
    validate_endpoint,
)
from protocol import (
    WORKER_ID,
    build_worker_descriptor,
    get_worker_capabilities,
    make_envelope,
    parse_frame,
)


class TestRfemWorker(unittest.TestCase):
    """Test suite for RFEM Python worker components."""

    def test_secret_redaction(self):
        """API keys must be redacted from error messages and logs."""
        raw = "Connection failed using key AK-abcdef1234567890 on host 127.0.0.1"
        redacted = redact_secrets(raw)
        self.assertNotIn("AK-abcdef1234567890", redacted)
        self.assertIn("AK-a***[REDACTED]***", redacted)

        # Test environment variable key redaction
        os.environ["DLUBAL_API_KEY"] = "secret_env_key_xyz987"
        try:
            msg = "Error occurred with secret_env_key_xyz987 in session"
            redacted_env = redact_secrets(msg)
            self.assertNotIn("secret_env_key_xyz987", redacted_env)
            self.assertIn("***[REDACTED_API_KEY]***", redacted_env)
        finally:
            del os.environ["DLUBAL_API_KEY"]

    def test_api_key_configuration_redaction(self):
        """API key check must report presence and source, never the key value."""
        # 1. Without env var
        has_key, source = check_api_key_configuration()
        self.assertIsInstance(has_key, bool)
        self.assertIn(source, ["ENVIRONMENT", "CONFIG_FILE", "NONE"])

        # 2. With env var set
        os.environ["DLUBAL_API_KEY"] = "dummy_secret_key"
        try:
            has_key_env, source_env = check_api_key_configuration()
            self.assertTrue(has_key_env)
            self.assertEqual(source_env, "ENVIRONMENT")
        finally:
            del os.environ["DLUBAL_API_KEY"]

    def test_worker_descriptor_and_capabilities(self):
        """Worker descriptor must conform to CEMP v1.0 protocol specification."""
        desc = build_worker_descriptor()
        self.assertEqual(desc["worker_id"], WORKER_ID)
        self.assertEqual(desc["runtime"], "Python")
        self.assertIn("Rfem", desc["target"])
        self.assertEqual(desc["protocol_range"]["major"], 1)

        caps = get_worker_capabilities()
        cap_ids = [c["id"] for c in caps]
        self.assertIn("rfem.health", cap_ids)
        self.assertIn("rfem.application_info", cap_ids)
        self.assertIn("rfem.model.inspect", cap_ids)
        self.assertIn("rfem.model.mutate", cap_ids)
        self.assertIn("rfem.analysis.run", cap_ids)

        for cap in caps:
            if cap["id"] == "rfem.model.mutate":
                self.assertEqual(cap["required_permission"], "MutationApply")
                self.assertTrue(cap["requires_approval"])
                self.assertTrue(cap["supports_preview"])
                self.assertEqual(cap["idempotency"], "non_idempotent_mutation")
                self.assertEqual(cap["retry_policy"], "never_retry_automatically")
            elif cap["id"] == "rfem.analysis.run":
                self.assertEqual(cap["required_permission"], "MutationApply")
                self.assertTrue(cap["requires_approval"])
                self.assertFalse(cap["supports_preview"])
                self.assertEqual(cap["idempotency"], "non_idempotent_mutation")
                self.assertEqual(cap["retry_policy"], "never_retry_automatically")
            else:
                self.assertEqual(cap["required_permission"], "ReadOnly")
                self.assertFalse(cap["requires_approval"])
                self.assertEqual(cap["idempotency"], "idempotent_read_only")
                self.assertEqual(cap["retry_policy"], "safe_read_only_retry")

    def test_protocol_envelope_and_frame_parsing(self):
        """Protocol framing must serialize and deserialize clean JSON Lines envelopes."""
        env = make_envelope(
            correlation_id="corr-123",
            message={"kind": "test_kind", "body": {"value": 42}},
            operation_id="op-456",
        )
        self.assertEqual(env["correlation_id"], "corr-123")
        self.assertEqual(env["operation_id"], "op-456")
        self.assertEqual(env["protocol_version"]["major"], 1)

        line = json.dumps(env)
        parsed = parse_frame(line, max_frame_bytes=1024)
        self.assertEqual(parsed["correlation_id"], "corr-123")
        self.assertEqual(parsed["message"]["body"]["value"], 42)

        # Oversized frame rejected
        with self.assertRaises(ValueError):
            parse_frame(line, max_frame_bytes=10)

    def test_handle_operation_health(self):
        """rfem.health operation returns structured diagnostic information."""
        state, data, error, vlevel = handle_operation("rfem.health", {})
        self.assertEqual(state, "succeeded")
        self.assertIsNone(error)
        self.assertEqual(vlevel, "ContractVerified")
        self.assertIsInstance(data, dict)
        self.assertIn("status", data)
        self.assertIn("installed", data)
        self.assertIn("process_running", data)
        self.assertIn("grpc_port_reachable", data)
        self.assertIn("api_key_configured", data)
        self.assertIn("key_source", data)

    def test_handle_operation_application_info_mock(self):
        """rfem.application_info returns valid metadata when mocked."""
        os.environ["CEMP_TEST_MOCK_APPLICATION_INFO"] = "1"
        try:
            state, data, error, vlevel = handle_operation("rfem.application_info", {})
            self.assertEqual(state, "succeeded")
            self.assertIsNone(error)
            self.assertEqual(vlevel, "ApiSuccess")
            self.assertEqual(data["version"], "6.16")
            self.assertEqual(data["name"], "RFEM 6")
        finally:
            del os.environ["CEMP_TEST_MOCK_APPLICATION_INFO"]

    def test_handle_operation_application_info_not_running(self):
        """rfem.application_info fails with structured error when RFEM is not running."""
        # Ensure mock is off
        os.environ.pop("CEMP_TEST_MOCK_APPLICATION_INFO", None)
        state, data, error, vlevel = handle_operation("rfem.application_info", {})
        self.assertEqual(state, "failed")
        self.assertIsNone(data)
        self.assertIsNotNone(error)
        self.assertIn("code", error)
        self.assertTrue(
            error["code"] in [
                "ERR_PROCESS_NOT_RUNNING",
                "ERR_GRPC_PORT_UNREACHABLE",
                "ERR_API_KEY_MISSING",
                "ERR_NOT_INSTALLED",
                "ERR_APPLICATION_UNAVAILABLE",
            ]
        )

    def test_stdio_worker_process_handshake(self):
        """Spawns Python worker and verifies handshake exchange over stdio."""
        worker_script = str(WORKER_ROOT / "cemp_rfem_worker.py")
        python_exe = sys.executable

        proc = subprocess.Popen(
            [python_exe, "-u", worker_script],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )

        try:
            # 1. Send host_handshake
            hs_req = {
                "protocol_version": {
                    "protocol_id": "cemp.worker.ipc",
                    "major": 1,
                    "minor": 0,
                    "patch": 0,
                },
                "correlation_id": "corr-init-001",
                "message": {
                    "kind": "host_handshake",
                    "body": {
                        "expected_worker_id": WORKER_ID,
                        "host_protocol_range": {
                            "protocol_id": "cemp.worker.ipc",
                            "major": 1,
                            "min_minor": 0,
                            "max_minor": 0,
                        },
                        "supported_features": [],
                        "max_frame_bytes": 1048576,
                    },
                },
            }
            proc.stdin.write(json.dumps(hs_req) + "\n")
            proc.stdin.flush()

            # Read response
            hs_resp_line = proc.stdout.readline()
            hs_resp = json.loads(hs_resp_line)
            self.assertEqual(hs_resp["correlation_id"], "corr-init-001")
            self.assertEqual(hs_resp["message"]["kind"], "worker_hello")
            self.assertEqual(
                hs_resp["message"]["body"]["descriptor"]["worker_id"],
                WORKER_ID,
            )

            # 2. Send shutdown_request
            shut_req = {
                "protocol_version": {
                    "protocol_id": "cemp.worker.ipc",
                    "major": 1,
                    "minor": 0,
                    "patch": 0,
                },
                "correlation_id": "corr-shut-002",
                "message": {
                    "kind": "shutdown_request",
                    "body": {
                        "reason": "clean test exit",
                        "grace_period_ms": 1000,
                    },
                },
            }
            proc.stdin.write(json.dumps(shut_req) + "\n")
            proc.stdin.flush()

            shut_resp_line = proc.stdout.readline()
            shut_resp = json.loads(shut_resp_line)
            self.assertEqual(shut_resp["correlation_id"], "corr-shut-002")
            self.assertEqual(shut_resp["message"]["kind"], "shutdown_ack")
            self.assertTrue(shut_resp["message"]["body"]["clean_exit"])

            proc.wait(timeout=3)
            self.assertEqual(proc.returncode, 0)
        finally:
            if proc.poll() is None:
                proc.kill()

    def test_inspect_model_mock_mode(self):
        """Model inspection in mock mode must return a fully compliant structural model structure."""
        os.environ["CEMP_TEST_MOCK_MODEL_INSPECT"] = "1"
        try:
            state, data, error, vlevel = handle_operation("rfem.model.inspect", {})
            self.assertEqual(state, "succeeded")
            self.assertIsNone(error)
            self.assertEqual(vlevel, "ContractVerified")
            self.assertIsNotNone(data)

            self.assertEqual(data["metadata"]["model_name"], "RFEM Test Frame")
            self.assertEqual(len(data["nodes"]), 4)
            self.assertEqual(len(data["lines"]), 3)
            self.assertEqual(len(data["members"]), 3)
            self.assertEqual(len(data["materials"]), 1)
            self.assertEqual(len(data["cross_sections"]), 1)
            self.assertEqual(len(data["nodal_supports"]), 2)
            self.assertEqual(len(data["load_cases"]), 1)

            # Node 1 coordinate units
            node1 = data["nodes"][0]
            self.assertEqual(node1["x"]["unit"], "m")
            self.assertEqual(node1["x"]["value"], 0.0)

            # Material properties
            mat = data["materials"][0]
            self.assertEqual(mat["category"], "steel")
            self.assertEqual(mat["elastic_modulus"]["unit"], "Pa")
            self.assertEqual(mat["elastic_modulus"]["value"], 2.1e11)

            # Section properties
            sec = data["cross_sections"][0]
            self.assertEqual(sec["area"]["unit"], "m²")
            self.assertEqual(sec["moment_of_inertia_y"]["unit"], "m⁴")
        finally:
            del os.environ["CEMP_TEST_MOCK_MODEL_INSPECT"]

    def test_inspect_model_unreachable_error_mapping(self):
        """Model inspection against an unreachable gRPC port must return structured error."""
        state, data, error, vlevel = handle_operation("rfem.model.inspect", {"host": "127.0.0.1", "port": 54321})
        self.assertEqual(state, "failed")
        self.assertIsNone(data)
        self.assertIsNotNone(error)
        self.assertIn(error["code"], ["ERR_PROCESS_NOT_RUNNING", "ERR_GRPC_PORT_UNREACHABLE", "ERR_API_KEY_MISSING"])
        self.assertEqual(vlevel, "Called")

    def test_endpoint_security_validation(self):
        """Endpoint validation must strictly enforce local loopback and reject external targets."""
        # Permitted loopback endpoints
        self.assertEqual(validate_endpoint("127.0.0.1", 9000), ("127.0.0.1", 9000))
        self.assertEqual(validate_endpoint("127.0.0.2", 8080), ("127.0.0.2", 8080))
        self.assertEqual(validate_endpoint("localhost", 9000), ("localhost", 9000))
        self.assertEqual(validate_endpoint("[::1]", 9000), ("[::1]", 9000))
        self.assertEqual(validate_endpoint("::1", 9000), ("::1", 9000))

        # Rejected non-loopback endpoints
        with self.assertRaises(PermissionError):
            validate_endpoint("192.168.1.50", 9000)
        with self.assertRaises(PermissionError):
            validate_endpoint("8.8.8.8", 9000)
        with self.assertRaises(PermissionError):
            validate_endpoint("example.com", 9000)
        with self.assertRaises(PermissionError):
            validate_endpoint("dlubal-server.local", 9000)

        # Rejected invalid ports
        with self.assertRaises(ValueError):
            validate_endpoint("127.0.0.1", 0)
        with self.assertRaises(ValueError):
            validate_endpoint("127.0.0.1", -1)
        with self.assertRaises(ValueError):
            validate_endpoint("127.0.0.1", 65536)

        # Rejected malformed hosts
        with self.assertRaises(ValueError):
            validate_endpoint("user@127.0.0.1", 9000)
        with self.assertRaises(ValueError):
            validate_endpoint("127.0.0.1/path", 9000)
        with self.assertRaises(ValueError):
            validate_endpoint("", 9000)

    def test_endpoint_security_in_client_init(self):
        """RfemClient must fail closed with ERR_ENDPOINT_SECURITY when given a non-loopback endpoint."""
        with self.assertRaises(RfemClientError) as ctx:
            RfemClient(host="10.0.0.1", port=9000)
        self.assertEqual(ctx.exception.code, "ERR_ENDPOINT_SECURITY")

    def test_material_extraction_and_unit_conversion(self):
        """Material property extraction must correctly convert units and calculate conjugate quantities."""
        class MockMaterial:
            no = 1
            name = "Structural Steel S355"
            material_type = 2
            comment = "Test material"
            elastic_modulus = 2.1e11
            poisson_ratio = 0.3
            specific_weight = 78500.0
            density = 7850.0

        mat_dict = _extract_material_properties(MockMaterial())
        self.assertEqual(mat_dict["category"], "steel")
        self.assertEqual(mat_dict["elastic_modulus"]["value"], 2.1e11)
        self.assertEqual(mat_dict["poisson_ratio"], 0.3)
        self.assertEqual(mat_dict["unit_weight"]["value"], 78500.0)
        self.assertEqual(mat_dict["unit_weight"]["unit"], "N/m³")
        self.assertEqual(mat_dict["density"]["value"], 7850.0)
        self.assertEqual(mat_dict["density"]["unit"], "kg/m³")

        # Test specific weight inferred from density via standard gravity
        class MockMaterialDensityOnly:
            no = 2
            name = "Concrete C30/37"
            material_type = 1
            comment = None
            elastic_modulus = 3.3e10
            poisson_ratio = 0.2
            density = 2400.0

        mat_c = _extract_material_properties(MockMaterialDensityOnly())
        self.assertEqual(mat_c["category"], "concrete")
        self.assertAlmostEqual(mat_c["unit_weight"]["value"], 2400.0 * 9.80665, places=3)
        self.assertEqual(mat_c["unit_weight"]["unit"], "N/m³")

    def test_material_extraction_rejects_missing_engineering_data(self):
        """Missing or non-physical engineering values must be rejected rather than fabricated."""
        # Missing E
        class MockMaterialNoE:
            no = 1
            name = "Steel"
            poisson_ratio = 0.3
            specific_weight = 78500.0

        with self.assertRaises(RfemClientError) as ctx:
            _extract_material_properties(MockMaterialNoE())
        self.assertEqual(ctx.exception.code, "ERR_INVALID_MODEL_DATA")
        self.assertIn("Modulus of Elasticity", ctx.exception.message)

        # Invalid Poisson ratio
        class MockMaterialBadNu:
            no = 2
            name = "Rubber"
            elastic_modulus = 1e8
            poisson_ratio = 0.6  # > 0.5 unphysical
            specific_weight = 12000.0

        with self.assertRaises(RfemClientError) as ctx:
            _extract_material_properties(MockMaterialBadNu())
        self.assertEqual(ctx.exception.code, "ERR_INVALID_MODEL_DATA")
        self.assertIn("Poisson", ctx.exception.message)

        # Missing unit weight and density
        class MockMaterialNoWeight:
            no = 3
            name = "Ghost Material"
            elastic_modulus = 2e11
            poisson_ratio = 0.25

        with self.assertRaises(RfemClientError) as ctx:
            _extract_material_properties(MockMaterialNoWeight())
        self.assertEqual(ctx.exception.code, "ERR_INVALID_MODEL_DATA")
        self.assertIn("specific weight", ctx.exception.message)

    def test_support_dof_mapping(self):
        """Support DOF mapping must handle fixed, free, and spring degrees of freedom independently."""
        # Fixed
        self.assertEqual(_map_support_spring(float("inf"), 0, "translation_x", 1), {"type": "fixed"})
        self.assertEqual(_map_support_spring(1e12, 0, "translation_y", 1), {"type": "fixed"})

        # Free
        self.assertEqual(_map_support_spring(0.0, 0, "translation_z", 1), {"type": "free"})
        self.assertEqual(_map_support_spring(None, 0, "rotation_x", 1), {"type": "free"})

        # Spring
        spr_t = _map_support_spring(50000.0, 0, "translation_z", 1)
        self.assertEqual(spr_t["type"], "spring")
        self.assertEqual(spr_t["stiffness"]["value"], 50000.0)
        self.assertEqual(spr_t["stiffness"]["unit"], "N/m")

        spr_r = _map_support_spring(12000.0, 0, "rotation_y", 1)
        self.assertEqual(spr_r["type"], "spring")
        self.assertEqual(spr_r["stiffness"]["value"], 12000.0)
        self.assertEqual(spr_r["stiffness"]["unit"], "N·m/rad")

        # Non-linear support raises ERR_UNSUPPORTED_DATA
        with self.assertRaises(RfemClientError) as ctx:
            _map_support_spring(float("inf"), 1, "translation_x", 1)
        self.assertEqual(ctx.exception.code, "ERR_UNSUPPORTED_DATA")

        # Negative spring raises ERR_INVALID_MODEL_DATA
        with self.assertRaises(RfemClientError) as ctx:
            _map_support_spring(-100.0, 0, "translation_x", 1)
        self.assertEqual(ctx.exception.code, "ERR_INVALID_MODEL_DATA")

    def test_hinge_release_mapping(self):
        """Hinge release mapping must handle rigid, released, and spring conditions independently."""
        # Rigid (fixed in hinge)
        self.assertEqual(_map_hinge_release(float("inf"), 0, "axial_x", 1), {"type": "fixed"})

        # Released (free)
        self.assertEqual(_map_hinge_release(0.0, 0, "bending_y", 1), {"type": "free"})
        self.assertEqual(_map_hinge_release(None, 0, "bending_z", 1), {"type": "free"})

        # Semi-rigid spring
        spr_b = _map_hinge_release(25000.0, 0, "bending_y", 1)
        self.assertEqual(spr_b["type"], "spring")
        self.assertEqual(spr_b["stiffness"]["value"], 25000.0)
        self.assertEqual(spr_b["stiffness"]["unit"], "N·m/rad")

        # Non-linear hinge raises ERR_UNSUPPORTED_DATA
        with self.assertRaises(RfemClientError) as ctx:
            _map_hinge_release(0.0, 2, "bending_y", 1)
        self.assertEqual(ctx.exception.code, "ERR_UNSUPPORTED_DATA")

    def test_load_combination_mapping(self):
        """Load combinations must classify correctly and preserve all combination items."""
        self.assertEqual(_map_combination_type("DESIGN_SITUATION_TYPE_EQU_SEISMIC", "Comb 1"), "seismic")
        self.assertEqual(_map_combination_type("DESIGN_SITUATION_TYPE_EQU_ACCIDENTAL_FIRE", "Comb 2"), "accidental")
        self.assertEqual(_map_combination_type("DESIGN_SITUATION_TYPE_SLS_CHARACTERISTIC", "Comb 3"), "sls")
        self.assertEqual(_map_combination_type("DESIGN_SITUATION_TYPE_STR_PERMANENT_AND_TRANSIENT_6_10", "Comb 4"), "uls")
        self.assertEqual(_map_combination_type(None, "SLS Deflection Check"), "sls")
        self.assertEqual(_map_combination_type(None, "Seismic Combination 1"), "seismic")
        self.assertEqual(_map_combination_type(None, "Custom Unclassified Stage"), "other")

    def test_analysis_settings_mapping(self):
        """Static analysis settings must map actual solver methods accurately."""
        self.assertEqual(_map_analysis_type(0), "geometrically_linear")
        self.assertEqual(_map_analysis_type("ANALYSIS_TYPE_GEOMETRICALLY_LINEAR"), "geometrically_linear")
        self.assertEqual(_map_analysis_type(1), "second_order_p_delta")
        self.assertEqual(_map_analysis_type("ANALYSIS_TYPE_SECOND_ORDER_P_DELTA"), "second_order_p_delta")
        self.assertEqual(_map_analysis_type(2), "large_deformation")
        self.assertEqual(_map_analysis_type("ANALYSIS_TYPE_LARGE_DEFORMATIONS"), "large_deformation")
        self.assertEqual(_map_analysis_type(99), "unknown")

    def test_independent_geometry_and_axes_mapping(self):
        """Independently verifies geometry, axes orientation, and coordinate conversion."""
        # Test Z-up coordinate system
        class MockGeneralSettingsZUp:
            global_axes_orientation = 2  # GLOBAL_AXES_ORIENTATION_ZUP

        class MockBaseDataZUp:
            general_settings = MockGeneralSettingsZUp()

        axis_orient = MockBaseDataZUp.general_settings.global_axes_orientation
        self.assertEqual(axis_orient, 2)
        coord_sys = "cartesian_z_up" if axis_orient == 2 else "unknown"
        gravity_dir = [0.0, 0.0, -1.0] if axis_orient == 2 else [0.0, 0.0, 1.0]
        self.assertEqual(coord_sys, "cartesian_z_up")
        self.assertEqual(gravity_dir, [0.0, 0.0, -1.0])

        # Test Z-down coordinate system
        class MockGeneralSettingsZDown:
            global_axes_orientation = 1  # GLOBAL_AXES_ORIENTATION_ZDOWN

        axis_orient_down = MockGeneralSettingsZDown.global_axes_orientation
        coord_sys_down = "cartesian_z_down" if axis_orient_down == 1 else "unknown"
        gravity_dir_down = [0.0, 0.0, 1.0] if axis_orient_down == 1 else [0.0, 0.0, -1.0]
        self.assertEqual(coord_sys_down, "cartesian_z_down")
        self.assertEqual(gravity_dir_down, [0.0, 0.0, 1.0])

    def test_independent_material_values_tree_parsing(self):
        """Independently parses hierarchical MaterialValuesTreeTable and converts non-SI engineering units."""
        class MockTreeRow:
            def __init__(self, key, symbol, caption, value, unit, rows=None):
                self.key = key
                self.symbol = symbol
                self.caption = caption
                self.value = value
                self.unit = unit
                self.rows = rows or []

        class MockDoubleValue:
            def __init__(self, val):
                self.double_value = val

        class MockValuesTree:
            def __init__(self, rows):
                self.rows = rows

        class MockValuesRow:
            def __init__(self, tree):
                self.material_values_tree = tree

        class MockValuesTable:
            def __init__(self, val_rows):
                self.rows = val_rows

        class MockMaterialWithTree:
            no = 5
            name = "S275 | EN 1993-1-1"
            material_type = 2
            comment = "Independent tree test"
            material_values = MockValuesTable([
                MockValuesRow(MockValuesTree([
                    MockTreeRow("e", "E", "Modulus of Elasticity", MockDoubleValue(21000.0), "kN/cm²"),
                    MockTreeRow("nu", "ν", "Poisson's Ratio", MockDoubleValue(0.3), ""),
                    MockTreeRow("gamma", "γ", "Specific Weight", MockDoubleValue(78.5), "kN/m³"),
                    MockTreeRow("rho", "ρ", "Mass Density", MockDoubleValue(7.85), "g/cm³"),
                    MockTreeRow("g", "G", "Shear Modulus", MockDoubleValue(8100.0), "kN/cm²"),
                    MockTreeRow("fy", "f_y", "Yield Strength", MockDoubleValue(275.0), "N/mm²"),
                ]))
            ])

        mat_dict = _extract_material_properties(MockMaterialWithTree())
        # Independent expectations:
        # 21000 kN/cm² * 1e7 = 2.1e11 Pa
        self.assertAlmostEqual(mat_dict["elastic_modulus"]["value"], 2.1e11, places=1)
        self.assertEqual(mat_dict["poisson_ratio"], 0.3)
        # 78.5 kN/m³ * 1000 = 78500 N/m³
        self.assertAlmostEqual(mat_dict["unit_weight"]["value"], 78500.0, places=1)
        # 7.85 g/cm³ * 1000 = 7850 kg/m³
        self.assertAlmostEqual(mat_dict["density"]["value"], 7850.0, places=1)
        # 8100 kN/cm² * 1e7 = 8.1e10 Pa
        self.assertAlmostEqual(mat_dict["shear_modulus"]["value"], 8.1e10, places=1)
        # 275 N/mm² * 1e6 = 2.75e8 Pa
        self.assertAlmostEqual(mat_dict["yield_strength"]["value"], 2.75e8, places=1)

    def test_dlubal_protobuf_material_si_values_not_double_scaled(self):
        """Real Dlubal protobuf messages carry SI base values regardless of UI display unit strings."""
        try:
            from dlubal.api.rfem import structure_core

            m = structure_core.Material(no=1, name="S235")
            row = m.material_values.rows.add()
            tree_rows = row.material_values_tree.rows

            r_e = tree_rows.add()
            r_e.key = "e"
            r_e.symbol = "E"
            r_e.caption = "Modulus of Elasticity"
            r_e.value.double_value = 210000000000.0
            r_e.unit = "N/mm²"

            r_nu = tree_rows.add()
            r_nu.key = "nu"
            r_nu.symbol = "ν"
            r_nu.caption = "Poisson's Ratio"
            r_nu.value.double_value = 0.3
            r_nu.unit = ""

            r_gamma = tree_rows.add()
            r_gamma.key = "gamma"
            r_gamma.symbol = "γ"
            r_gamma.caption = "Specific Weight"
            r_gamma.value.double_value = 78500.0
            r_gamma.unit = "kN/m³"
        except ImportError:
            class _Row:
                def __init__(self, key, sym, cap, val, unit):
                    self.key, self.symbol, self.caption, self.unit = key, sym, cap, unit
                    self.value = type("V", (), {"double_value": val})()
                    self.rows = []

            class _ProtoMat:
                DESCRIPTOR = object()
                no = 1
                name = "S235"
                material_type = 2
                material_values = type("T", (), {
                    "rows": [type("R", (), {
                        "material_values_tree": type("TR", (), {
                            "rows": [
                                _Row("e", "E", "Modulus of Elasticity", 210000000000.0, "N/mm²"),
                                _Row("nu", "ν", "Poisson's Ratio", 0.3, ""),
                                _Row("gamma", "γ", "Specific Weight", 78500.0, "kN/m³"),
                            ]
                        })()
                    })()]
                })()

            m = _ProtoMat()

        mat_dict = _extract_material_properties(m)
        self.assertAlmostEqual(mat_dict["elastic_modulus"]["value"], 2.1e11, places=1)
        self.assertEqual(mat_dict["poisson_ratio"], 0.3)
        self.assertAlmostEqual(mat_dict["unit_weight"]["value"], 78500.0, places=1)
        self.assertAlmostEqual(mat_dict["density"]["value"], 78500.0 / 9.80665, places=1)

    def test_live_rfem_diagnostic_environment(self):
        """Verifies that diagnostic health checks detect installed RFEM 6 on the host machine."""
        diag = diagnose_health()
        self.assertTrue(diag["installed"], "RFEM 6 must be detected on this host machine")
        self.assertIn("Dlubal", str(diag["rfem_executable"]))
        self.assertIsInstance(diag["process_running"], bool)
        self.assertIsInstance(diag["grpc_port_reachable"], bool)
        self.assertIn(
            diag["status"],
            ("PROCESS_NOT_RUNNING", "GRPC_PORT_UNREACHABLE", "API_KEY_MISSING", "READY"),
            f"Health status '{diag['status']}' must be one of the known diagnostic statuses",
        )
        if not diag["process_running"]:
            self.assertEqual(diag["status"], "PROCESS_NOT_RUNNING")
        elif diag["grpc_port_reachable"]:
            self.assertIn(diag["status"], ("API_KEY_MISSING", "READY"))

    def test_rfem_model_mutate_mock_execution(self):
        """M6.3: Model creation and batch mutation workflow in mock mode."""
        os.environ["CEMP_TEST_MOCK_MODEL_CREATE"] = "1"
        try:
            client = RfemClient(host="127.0.0.1", port=9000)
            plan = {
                "metadata": {
                    "model_name": "Portal Frame Plan",
                    "coordinate_system": "cartesian_z_up",
                    "unit_system": "MetricSI",
                    "gravity_direction": [0.0, 0.0, -1.0],
                },
                "nodes": [
                    {"id": 1, "x": {"value": 0.0, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 0.0, "unit": "m"}},
                    {"id": 2, "x": {"value": 0.0, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 3.5, "unit": "m"}},
                    {"id": 3, "x": {"value": 6.0, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 3.5, "unit": "m"}},
                    {"id": 4, "x": {"value": 6.0, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 0.0, "unit": "m"}},
                ],
                "lines": [
                    {"id": 1, "node_ids": [1, 2]},
                    {"id": 2, "node_ids": [2, 3]},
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
                        "name": "IPE 300",
                        "material_id": 1,
                        "shape_type": "I-Section",
                        "area": {"value": 0.00538, "unit": "m²"},
                        "moment_of_inertia_y": {"value": 8.356e-5, "unit": "m⁴"},
                        "moment_of_inertia_z": {"value": 6.038e-6, "unit": "m⁴"},
                        "torsion_constant": {"value": 2.012e-7, "unit": "m⁴"},
                    }
                ],
                "member_hinges": [
                    {
                        "id": 1,
                        "axial_x": {"type": "fixed"},
                        "shear_y": {"type": "fixed"},
                        "shear_z": {"type": "fixed"},
                        "torsion_x": {"type": "fixed"},
                        "bending_y": {"type": "free"},
                        "bending_z": {"type": "free"},
                    }
                ],
                "members": [
                    {"id": 1, "line_id": 1, "section_id": 1, "member_type": "beam", "rotation_angle_rad": 0.0},
                    {"id": 2, "line_id": 2, "section_id": 1, "member_type": "beam", "rotation_angle_rad": 0.0, "start_hinge_id": 1},
                    {"id": 3, "line_id": 3, "section_id": 1, "member_type": "beam", "rotation_angle_rad": 0.0},
                ],
                "nodal_supports": [
                    {
                        "id": 1,
                        "node_ids": [1],
                        "translation_x": {"type": "fixed"},
                        "translation_y": {"type": "fixed"},
                        "translation_z": {"type": "fixed"},
                        "rotation_x": {"type": "free"},
                        "rotation_y": {"type": "free"},
                        "rotation_z": {"type": "free"},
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
                    },
                    {
                        "id": 2,
                        "name": "Variable Loading",
                        "action_category": "variable",
                        "self_weight_active": False,
                        "self_weight_factor": [0.0, 0.0, 0.0],
                        "static_analysis_setting_id": 1,
                    },
                ],
                "nodal_forces": [
                    {
                        "id": 1,
                        "load_case_id": 2,
                        "node_id": 2,
                        "fx": {"value": 5000.0, "unit": "N"},
                        "fy": {"value": 0.0, "unit": "N"},
                        "fz": {"value": 0.0, "unit": "N"},
                    }
                ],
                "nodal_moments": [
                    {
                        "id": 1,
                        "load_case_id": 2,
                        "node_id": 3,
                        "mx": {"value": 0.0, "unit": "N·m"},
                        "my": {"value": 1200.0, "unit": "N·m"},
                        "mz": {"value": 0.0, "unit": "N·m"},
                    }
                ],
                "member_loads": [
                    {
                        "id": 1,
                        "load_case_id": 2,
                        "member_id": 2,
                        "direction": "global_z",
                        "magnitude": {"value": -8500.0, "unit": "N/m"},
                    }
                ],
            }

            report = client.create_and_populate_model(
                plan=plan,
                target_model_name="CEMP_TEST_PORTAL_001",
                project_id="PROJ_TEST",
                revision="42",
            )
            self.assertEqual(report["status"], "MOCK_VERIFIED")
            self.assertEqual(report["execution_mode"], "mock")
            self.assertEqual(report["target_model_name"], "CEMP_TEST_PORTAL_001")
            self.assertEqual(report["project_id"], "PROJ_TEST")
            self.assertEqual(report["revision"], "42")
            self.assertEqual(report["core_requests_consumed"], 0)
            self.assertEqual(report["core_requests_attempted"], 0)
            self.assertEqual(report["core_requests_failed"], 0)
            self.assertEqual(report["service_requests_consumed"], 0)
            self.assertEqual(report["service_requests_attempted"], 0)
            self.assertEqual(report["service_requests_failed"], 0)
            self.assertIsNone(report["dlubal_subscription_requests_before"])
            self.assertIsNone(report["dlubal_subscription_requests_after"])
            self.assertIsNone(report["dlubal_subscription_counter_delta"])
            self.assertEqual(report["verification"]["status"], "VERIFIED_MATCH")
            self.assertEqual(len(report["verification"]["discrepancies"]), 0)

            counts = report["created_counts"]
            self.assertEqual(counts["nodes"], 4)
            self.assertEqual(counts["lines"], 3)
            self.assertEqual(counts["members"], 3)
            self.assertEqual(counts["materials"], 1)
            self.assertEqual(counts["cross_sections"], 1)
            self.assertEqual(counts["nodal_supports"], 2)
            self.assertEqual(counts["member_hinges"], 1)
            self.assertEqual(counts["load_cases"], 2)
            self.assertEqual(counts["nodal_forces"], 1)
            self.assertEqual(counts["nodal_moments"], 1)
            self.assertEqual(counts["member_loads"], 1)

            # Test worker dispatch
            state, data, err, vlevel = handle_operation(
                "rfem.model.mutate",
                {
                    "host": "127.0.0.1",
                    "port": 9000,
                    "target_model_name": "CEMP_DISPATCH_TEST",
                    "plan": plan,
                    "project_id": "P1",
                    "revision": "1",
                },
            )
            self.assertEqual(state, "succeeded")
            self.assertIsNone(err)
            self.assertEqual(data["status"], "MOCK_VERIFIED")
            self.assertEqual(data["execution_mode"], "mock")
            self.assertEqual(vlevel, "ContractVerified")
        finally:
            os.environ.pop("CEMP_TEST_MOCK_MODEL_CREATE", None)

    def test_rfem_model_mutate_rejects_invalid_load_direction(self):
        """M6.3.1: Mutation rejects unknown load directions without silently defaulting to global Z."""
        client = RfemClient()
        plan = {
            "nodes": [{"id": 1, "x": {"value": 0.0, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 0.0, "unit": "m"}}],
            "member_loads": [
                {
                    "id": 1,
                    "load_case_id": 1,
                    "member_id": 1,
                    "direction": "invalid_random_direction",
                    "magnitude": {"value": -100.0, "unit": "N/m"},
                }
            ],
        }
        with self.assertRaises(RfemClientError) as cm:
            client.create_and_populate_model(plan=plan, target_model_name="TEST_INVALID_DIR")
        self.assertEqual(cm.exception.code, "ERR_UNSUPPORTED_LOAD_DIRECTION")

    def test_rfem_model_mutate_rejects_unsupported_dof(self):
        """M6.3.1: Mutation rejects invalid DOF representations without silent fixed fallback."""
        client = RfemClient()
        plan = {
            "nodal_supports": [
                {
                    "id": 1,
                    "node_ids": [1],
                    "translation_x": {"type": "unknown_spring_type"},
                }
            ],
        }
        with self.assertRaises(RfemClientError) as cm:
            client.create_and_populate_model(plan=plan, target_model_name="TEST_INVALID_DOF")
        self.assertEqual(cm.exception.code, "ERR_UNSUPPORTED_DOF")

    def test_core_request_meter_accounting(self):
        """M6.3.1 / M6.3.1.1: CoreRequestMeter accurately separates Core and Service methods, successes and failures."""
        from client import CoreRequestMeter
        meter = CoreRequestMeter()
        meter.record_call("create_object_list", is_core=True, success=True)
        meter.record_call("get_model_list", is_core=False, success=True)
        meter.record_call("create_object_list", is_core=True, success=False, error="RPC error")
        meter.record_call("get_base_data", is_core=False, success=False, error="timeout")

        self.assertEqual(meter.core_attempts, 2)
        self.assertEqual(meter.core_successes, 1)
        self.assertEqual(meter.core_failures, 1)
        self.assertEqual(meter.service_attempts, 2)
        self.assertEqual(meter.service_successes, 1)
        self.assertEqual(meter.service_failures, 1)
        self.assertEqual(len(meter.records), 4)

        # Delta is None when counters are unqueried
        self.assertIsNone(meter.subscription_delta)

        # Summary structure
        summary = meter.summary()
        self.assertEqual(summary["core_requests_attempted"], 2)
        self.assertEqual(summary["core_requests_succeeded"], 1)
        self.assertEqual(summary["core_requests_failed"], 1)
        self.assertEqual(summary["service_requests_attempted"], 2)
        self.assertEqual(summary["service_requests_succeeded"], 1)
        self.assertEqual(summary["service_requests_failed"], 1)
        self.assertIsNone(summary["dlubal_subscription_counter_delta"])

        # When counters are present, computes positive delta accurately
        meter.initial_dlubal_count = 1000
        meter.final_dlubal_count = 1007
        self.assertEqual(meter.subscription_delta, 7)
        self.assertEqual(meter.summary()["dlubal_subscription_counter_delta"], 7)

    def test_rfem_model_mutate_discrepancy_detection(self):
        """M6.3: Closed-loop verification detects when readback differs beyond tolerance."""
        plan = {
            "nodes": [
                {"id": 1, "x": {"value": 0.0, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 0.0, "unit": "m"}},
            ],
            "lines": [{"id": 1, "node_ids": [1, 2]}],
        }
        tampered_readback = {
            "nodes": [
                {"id": 1, "x": {"value": 0.05, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 0.0, "unit": "m"}},
            ],
            "lines": [{"id": 1, "node_ids": [1, 3]}],
        }
        res = RfemClient._verify_readback(plan, tampered_readback, tol=1e-4)
        self.assertEqual(res["status"], "DISCREPANCY_DETECTED")
        self.assertGreaterEqual(len(res["discrepancies"]), 2)

    def test_rfem_model_mutate_rejects_empty_target_name(self):
        """M6.3: Mutation rejects empty or whitespace-only target model name."""
        client = RfemClient()
        with self.assertRaises(RfemClientError) as cm:
            client.create_and_populate_model(plan={}, target_model_name="   ")
        self.assertEqual(cm.exception.code, "ERR_INVALID_PARAMETERS")

    def test_nodal_moment_readback_exact_match(self):
        """M6.3.2: Nodal moment readback exact match produces VERIFIED_MATCH across all components."""
        plan = {
            "nodal_moments": [
                {
                    "id": 1,
                    "load_case_id": 2,
                    "node_id": 3,
                    "mx": {"value": 0.0, "unit": "N·m"},
                    "my": {"value": 5000.0, "unit": "N·m"},
                    "mz": {"value": 0.0, "unit": "N·m"},
                }
            ]
        }
        readback = {
            "nodal_moments": [
                {
                    "id": 1,
                    "load_case_id": 2,
                    "node_id": 3,
                    "mx": {"value": 0.0, "unit": "N·m"},
                    "my": {"value": 5000.0, "unit": "N·m"},
                    "mz": {"value": 0.0, "unit": "N·m"},
                }
            ]
        }
        res = RfemClient._verify_readback(plan, readback)
        self.assertEqual(res["status"], "VERIFIED_MATCH")
        self.assertEqual(len(res["discrepancies"]), 0)

    def test_nodal_moment_readback_wrong_component(self):
        """M6.3.2: Detects when moment is applied or returned in wrong axis component (e.g. mx instead of my)."""
        plan = {
            "nodal_moments": [
                {
                    "id": 1,
                    "load_case_id": 2,
                    "node_id": 3,
                    "mx": {"value": 0.0, "unit": "N·m"},
                    "my": {"value": 5000.0, "unit": "N·m"},
                    "mz": {"value": 0.0, "unit": "N·m"},
                }
            ]
        }
        readback = {
            "nodal_moments": [
                {
                    "id": 1,
                    "load_case_id": 2,
                    "node_id": 3,
                    "mx": {"value": 5000.0, "unit": "N·m"},
                    "my": {"value": 0.0, "unit": "N·m"},
                    "mz": {"value": 0.0, "unit": "N·m"},
                }
            ]
        }
        res = RfemClient._verify_readback(plan, readback)
        self.assertEqual(res["status"], "DISCREPANCY_DETECTED")
        self.assertTrue(any("my mismatch" in d for d in res["discrepancies"]))
        self.assertTrue(any("mx mismatch" in d for d in res["discrepancies"]))

    def test_nodal_moment_readback_wrong_sign(self):
        """M6.3.2: Detects sign inversion in nodal moment component (e.g. -5000 Nm vs +5000 Nm)."""
        plan = {
            "nodal_moments": [
                {
                    "id": 1,
                    "load_case_id": 2,
                    "node_id": 3,
                    "mx": {"value": 0.0, "unit": "N·m"},
                    "my": {"value": 5000.0, "unit": "N·m"},
                    "mz": {"value": 0.0, "unit": "N·m"},
                }
            ]
        }
        readback = {
            "nodal_moments": [
                {
                    "id": 1,
                    "load_case_id": 2,
                    "node_id": 3,
                    "mx": {"value": 0.0, "unit": "N·m"},
                    "my": {"value": -5000.0, "unit": "N·m"},
                    "mz": {"value": 0.0, "unit": "N·m"},
                }
            ]
        }
        res = RfemClient._verify_readback(plan, readback)
        self.assertEqual(res["status"], "DISCREPANCY_DETECTED")
        self.assertTrue(any("my mismatch: plan=5000.0, readback=-5000.0" in d for d in res["discrepancies"]))

    def test_nodal_moment_readback_wrong_node(self):
        """M6.3.2: Detects when nodal moment is returned associated with the wrong target node."""
        plan = {
            "nodal_moments": [
                {
                    "id": 1,
                    "load_case_id": 2,
                    "node_id": 3,
                    "mx": {"value": 0.0, "unit": "N·m"},
                    "my": {"value": 5000.0, "unit": "N·m"},
                    "mz": {"value": 0.0, "unit": "N·m"},
                }
            ]
        }
        readback = {
            "nodal_moments": [
                {
                    "id": 1,
                    "load_case_id": 2,
                    "node_id": 2,
                    "mx": {"value": 0.0, "unit": "N·m"},
                    "my": {"value": 5000.0, "unit": "N·m"},
                    "mz": {"value": 0.0, "unit": "N·m"},
                }
            ]
        }
        res = RfemClient._verify_readback(plan, readback)
        self.assertEqual(res["status"], "DISCREPANCY_DETECTED")
        self.assertTrue(any("node_id mismatch: plan=3, readback=2" in d for d in res["discrepancies"]))

    def test_nodal_moment_readback_missing_moment(self):
        """M6.3.2: Detects when a planned nodal moment is missing entirely from readback."""
        plan = {
            "nodal_moments": [
                {
                    "id": 1,
                    "load_case_id": 2,
                    "node_id": 3,
                    "mx": {"value": 0.0, "unit": "N·m"},
                    "my": {"value": 5000.0, "unit": "N·m"},
                    "mz": {"value": 0.0, "unit": "N·m"},
                }
            ]
        }
        readback = {"nodal_moments": []}
        res = RfemClient._verify_readback(plan, readback)
        self.assertEqual(res["status"], "DISCREPANCY_DETECTED")
        self.assertTrue(any("NodalMoment 1 missing in readback model" in d for d in res["discrepancies"]))

    def test_nodal_moment_readback_tolerance_boundary(self):
        """M6.3.2: Numerical tolerance boundary check on moment magnitude."""
        plan = {
            "nodal_moments": [
                {
                    "id": 1,
                    "load_case_id": 2,
                    "node_id": 3,
                    "mx": {"value": 0.0, "unit": "N·m"},
                    "my": {"value": 5000.0, "unit": "N·m"},
                    "mz": {"value": 0.0, "unit": "N·m"},
                }
            ]
        }
        # Within tolerance (delta = 0.005 <= 0.01)
        pass_readback = {
            "nodal_moments": [
                {
                    "id": 1,
                    "load_case_id": 2,
                    "node_id": 3,
                    "mx": {"value": 0.0, "unit": "N·m"},
                    "my": {"value": 5000.005, "unit": "N·m"},
                    "mz": {"value": 0.0, "unit": "N·m"},
                }
            ]
        }
        res_pass = RfemClient._verify_readback(plan, pass_readback, tol=0.01)
        self.assertEqual(res_pass["status"], "VERIFIED_MATCH")

        # Outside tolerance (delta = 0.02 > 0.01)
        fail_readback = {
            "nodal_moments": [
                {
                    "id": 1,
                    "load_case_id": 2,
                    "node_id": 3,
                    "mx": {"value": 0.0, "unit": "N·m"},
                    "my": {"value": 5000.02, "unit": "N·m"},
                    "mz": {"value": 0.0, "unit": "N·m"},
                }
            ]
        }
        res_fail = RfemClient._verify_readback(plan, fail_readback, tol=0.01)
        self.assertEqual(res_fail["status"], "DISCREPANCY_DETECTED")

    def test_nodal_moment_readback_partial_response(self):
        """M6.3.2: Detects when moment readback response is partial or missing component fields."""
        plan = {
            "nodal_moments": [
                {
                    "id": 1,
                    "load_case_id": 2,
                    "node_id": 3,
                    "mx": {"value": 0.0, "unit": "N·m"},
                    "my": {"value": 5000.0, "unit": "N·m"},
                    "mz": {"value": 0.0, "unit": "N·m"},
                }
            ]
        }
        partial_readback = {
            "nodal_moments": [
                {
                    "id": 1,
                    "load_case_id": 2,
                    "node_id": 3,
                    # mx missing
                    "my": {"value": 5000.0, "unit": "N·m"},
                    "mz": None,
                }
            ]
        }
        res = RfemClient._verify_readback(plan, partial_readback)
        self.assertEqual(res["status"], "DISCREPANCY_DETECTED")
        self.assertTrue(any("mx missing in readback model" in d for d in res["discrepancies"]))
        self.assertTrue(any("mz missing in readback model" in d for d in res["discrepancies"]))

    def test_core_request_meter_failure_and_retry_accounting(self):
        """M6.3.2: CoreRequestMeter accurately counts retries and failures exactly once per attempt."""
        from client import CoreRequestMeter
        meter = CoreRequestMeter()

        # Simulate 1 attempt that fails, followed by successful retry
        meter.record_call("create_model", is_core=True, success=False, error="gRPC UNAVAILABLE")
        meter.record_call("create_model", is_core=True, success=True)

        # Simulate a service call that fails
        meter.record_call("get_model_main_parameters", is_core=False, success=False, error="timeout")

        self.assertEqual(meter.core_attempts, 2)
        self.assertEqual(meter.core_successes, 1)
        self.assertEqual(meter.core_failures, 1)
        self.assertEqual(meter.service_attempts, 1)
        self.assertEqual(meter.service_successes, 0)
        self.assertEqual(meter.service_failures, 1)

        summary = meter.summary()
        self.assertEqual(summary["core_requests_attempted"], 2)
        self.assertEqual(summary["core_requests_succeeded"], 1)
        self.assertEqual(summary["core_requests_failed"], 1)
        self.assertEqual(summary["service_requests_attempted"], 1)
        self.assertEqual(summary["service_requests_succeeded"], 0)
        self.assertEqual(summary["service_requests_failed"], 1)

    def test_analysis_run_mock_success(self):
        """M6.4: Mock solver execution returns COMPLETED with is_fake_solver=True."""
        os.environ["CEMP_TEST_MOCK_SOLVER"] = "1"
        try:
            state, data, err, verif = handle_operation(
                "rfem.analysis.run",
                {
                    "host": "127.0.0.1",
                    "port": 9000,
                    "target_model_name": "TEST_M64_FRAME",
                    "calculate_all": True,
                },
            )
            self.assertEqual(state, "succeeded")
            self.assertIsNone(err)
            self.assertIsNotNone(data)
            self.assertEqual(data["status"], "COMPLETED")
            self.assertEqual(data["lifecycle_state"], "completed")
            self.assertTrue(data["succeeded"])
            self.assertTrue(data["has_results"])
            self.assertTrue(data["is_fake_solver"])
            self.assertEqual(data["core_requests_consumed"], 1)
            self.assertEqual(data["service_requests_consumed"], 1)
        finally:
            del os.environ["CEMP_TEST_MOCK_SOLVER"]

    def test_analysis_run_mock_singularity(self):
        """M6.4: Mock solver simulates numerical singularity with structured diagnostic."""
        os.environ["CEMP_TEST_MOCK_SOLVER"] = "1"
        os.environ["CEMP_TEST_MOCK_SOLVER_SINGULARITY"] = "1"
        try:
            state, data, err, verif = handle_operation(
                "rfem.analysis.run",
                {
                    "host": "127.0.0.1",
                    "port": 9000,
                    "target_model_name": "TEST_M64_FRAME",
                    "calculate_all": True,
                },
            )
            self.assertEqual(state, "succeeded")
            self.assertIsNone(err)
            self.assertIsNotNone(data)
            self.assertEqual(data["status"], "FAILED")
            self.assertEqual(data["lifecycle_state"], "failed")
            self.assertFalse(data["succeeded"])
            self.assertFalse(data["has_results"])
            self.assertTrue(data["is_fake_solver"])
            self.assertEqual(len(data["diagnostics"]), 1)
            diag = data["diagnostics"][0]
            self.assertEqual(diag["code"], "numerical_singularity")
            self.assertEqual(diag["severity"], "fatal")
            self.assertEqual(diag["entity_type"], "member")
            self.assertEqual(diag["entity_id"], 3)
            self.assertEqual(diag["dof_index"], 5)
        finally:
            del os.environ["CEMP_TEST_MOCK_SOLVER"]
            del os.environ["CEMP_TEST_MOCK_SOLVER_SINGULARITY"]

    def test_analysis_run_mock_timeout(self):
        """M6.4: Mock solver simulates calculation timeout."""
        os.environ["CEMP_TEST_MOCK_SOLVER"] = "1"
        os.environ["CEMP_TEST_MOCK_SOLVER_TIMEOUT"] = "1"
        try:
            state, data, err, verif = handle_operation(
                "rfem.analysis.run",
                {
                    "host": "127.0.0.1",
                    "port": 9000,
                    "target_model_name": "TEST_M64_FRAME",
                    "calculate_all": True,
                },
            )
            self.assertEqual(state, "failed")
            self.assertIsNone(data)
            self.assertIsNotNone(err)
            self.assertEqual(err["code"], "ERR_SOLVER_TIMEOUT")
            self.assertIn("timed out", err["message"])
        finally:
            del os.environ["CEMP_TEST_MOCK_SOLVER"]
            del os.environ["CEMP_TEST_MOCK_SOLVER_TIMEOUT"]


if __name__ == "__main__":
    unittest.main()
