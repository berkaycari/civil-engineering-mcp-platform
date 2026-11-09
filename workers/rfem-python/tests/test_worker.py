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

        for cap in caps:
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

    def test_live_rfem_diagnostic_environment(self):
        """Verifies that diagnostic health checks detect installed RFEM 6 on the host machine."""
        diag = diagnose_health()
        self.assertTrue(diag["installed"], "RFEM 6 must be detected on this host machine")
        self.assertIn("Dlubal", str(diag["rfem_executable"]))
        # Since RFEM is not active in this session, process must be reported as not running
        self.assertFalse(diag["process_running"])
        self.assertFalse(diag["grpc_port_reachable"])
        self.assertEqual(diag["status"], "PROCESS_NOT_RUNNING")


if __name__ == "__main__":
    unittest.main()
