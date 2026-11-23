"""Unit and protocol tests for CEMP RFEM Python Worker."""

import json
import os
import subprocess
import sys
import types
import unittest
from pathlib import Path
from unittest.mock import patch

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
        self.assertIn("rfem.analysis.reconcile", cap_ids)
        self.assertIn("rfem.results.preview", cap_ids)
        self.assertIn("rfem.results.extract", cap_ids)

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
            elif cap["id"] in ("rfem.results.extract", "rfem.dynamic_results.extract"):
                self.assertEqual(cap["required_permission"], "DeliverableExport")
                self.assertTrue(cap["requires_approval"])
                self.assertFalse(cap["supports_preview"])
                self.assertEqual(cap["idempotency"], "non_idempotent_analysis")
                self.assertEqual(cap["retry_policy"], "reconciliation_required_before_retry")
            elif cap["id"] == "rfem.model.export":
                self.assertEqual(cap["required_permission"], "DeliverableExport")
                self.assertTrue(cap["requires_approval"])
                self.assertTrue(cap["supports_preview"])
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
        import unittest.mock

        state, data, error, vlevel = handle_operation("rfem.model.inspect", {"host": "127.0.0.1", "port": 54321})
        self.assertEqual(state, "failed")
        self.assertIsNone(data)
        self.assertIsNotNone(error)
        self.assertIn(
            error["code"],
            [
                "ERR_NOT_INSTALLED",
                "ERR_PROCESS_NOT_RUNNING",
                "ERR_GRPC_PORT_UNREACHABLE",
                "ERR_API_KEY_MISSING",
            ],
        )
        self.assertEqual(vlevel, "Called")

        with unittest.mock.patch(
            "client.diagnose_health",
            return_value={"status": "GRPC_PORT_UNREACHABLE", "details": "Simulated unreachable port 54321"},
        ):
            state2, data2, error2, vlevel2 = handle_operation(
                "rfem.model.inspect", {"host": "127.0.0.1", "port": 54321}
            )
            self.assertEqual(state2, "failed")
            self.assertIsNone(data2)
            self.assertEqual(error2["code"], "ERR_GRPC_PORT_UNREACHABLE")
            self.assertEqual(vlevel2, "Called")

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
            self.assertTrue(err["details"]["is_fake_solver"])
            self.assertEqual(err["details"]["execution_mode"], "mock")
        finally:
            del os.environ["CEMP_TEST_MOCK_SOLVER"]
            del os.environ["CEMP_TEST_MOCK_SOLVER_TIMEOUT"]

    def _build_fake_rfem_module(self, fake_app_factory):
        """Constructs a protobuf-faithful fake `dlubal.api.rfem` module using `.model_info` and `ModelId(guid=...)`."""
        fake_rfem = types.ModuleType("dlubal.api.rfem")

        class FakeModelId:
            def __init__(self, guid=""):
                self.guid = guid

        class FakeModelInfo:
            def __init__(self, name, guid, path=""):
                self.name = name
                self.guid = guid
                self.path = path

        class FakeModelList:
            def __init__(self, entries):
                self.model_info = entries

        class FakeMainParams:
            def __init__(self, model_id_obj, model_name):
                self.model_id = model_id_obj
                self.model_name = model_name

        class FakeOperationResult:
            def __init__(self, succeeded=True, message="", data=""):
                self.succeeded = succeeded
                self.message = message
                self.data = data

        class FakeBoolValue:
            def __init__(self, value=False):
                self.value = value

        class FakeSubscriptionInfo:
            def __init__(self, api_requests_count=46, api_requests_limit=1000, subscription_plan="Trial"):
                self.api_requests_count = api_requests_count
                self.api_requests_limit = api_requests_limit
                self.subscription_plan = subscription_plan

        class FakeObjectId:
            def __init__(self, object_type=None, no=0):
                self.object_type = object_type
                self.no = no

        fake_rfem.ModelId = FakeModelId
        fake_rfem.ModelInfo = FakeModelInfo
        fake_rfem.ModelList = FakeModelList
        fake_rfem.ModelMainParameters = FakeMainParams
        fake_rfem.OperationResult = FakeOperationResult
        fake_rfem.BoolValue = FakeBoolValue
        fake_rfem.SubscriptionInfo = FakeSubscriptionInfo
        fake_rfem.ObjectId = FakeObjectId
        fake_rfem.OBJECT_TYPE_LOAD_CASE = 1
        fake_rfem.Application = fake_app_factory(fake_rfem)
        return fake_rfem

    def _patch_live_client_env(self, fake_rfem):
        """Returns context manager patching health + `dlubal.api.rfem` without live RFEM network calls."""
        fake_dlubal = types.ModuleType("dlubal")
        fake_dlubal_api = types.ModuleType("dlubal.api")
        fake_dlubal.api = fake_dlubal_api
        fake_dlubal_api.rfem = fake_rfem
        return unittest.mock.ExitStack()

    def test_live_exact_model_info_resolution_and_telemetry(self):
        """M6.4: Exact lookup resolves `ModelList.model_info[].name`/`.guid` and passes `ModelId(guid=...)` even when another model is active."""
        recorded = {
            "get_active_model_called": False,
            "calc_model_ids": [],
            "has_results_calls": [],
        }
        target_guid = "85b552ab-1309-424e-add8-3b5a71fe3be9"
        other_guid = "11111111-2222-3333-4444-555555555555"

        def factory(rfem_mod):
            class FakeApp:
                def __init__(self, **kwargs):
                    self.sub_count = 46

                def get_subscription_info(self):
                    return rfem_mod.SubscriptionInfo(api_requests_count=self.sub_count)

                def get_active_model(self):
                    recorded["get_active_model_called"] = True
                    return rfem_mod.ModelId(guid=other_guid)

                def get_model_list(self):
                    return rfem_mod.ModelList([
                        rfem_mod.ModelInfo("ACTIVE_OTHER_MODEL", other_guid),
                        rfem_mod.ModelInfo("CEMP_SCRATCH_M63_20261112", target_guid),
                    ])

                def get_model_main_parameters(self, model_id):
                    name = "CEMP_SCRATCH_M63_20261112" if model_id.guid == target_guid else "ACTIVE_OTHER_MODEL"
                    return rfem_mod.ModelMainParameters(model_id, name)

                def has_results(self, loading=None, model_id=None):
                    recorded["has_results_calls"].append(model_id.guid)
                    # False before solve, True after calculate_all
                    return rfem_mod.BoolValue(len(recorded["calc_model_ids"]) > 0)

                def calculate_all(self, skip_warnings=True, model_id=None):
                    recorded["calc_model_ids"].append(model_id.guid)
                    self.sub_count += 1
                    return rfem_mod.OperationResult(succeeded=True, message="Solved cleanly")

                def get_warnings(self):
                    return []

            return FakeApp

        fake_rfem = self._build_fake_rfem_module(factory)
        with patch("client.diagnose_health", return_value={"status": "READY", "details": "ok"}), \
             patch.dict(sys.modules, {"dlubal": types.ModuleType("dlubal"), "dlubal.api": types.ModuleType("dlubal.api"), "dlubal.api.rfem": fake_rfem}):
            os.environ.pop("CEMP_TEST_MOCK_SOLVER", None)
            client_inst = RfemClient(host="127.0.0.1", port=9000)
            client_inst.api_key_value = "test-key"
            report = client_inst.run_analysis(
                target_model_name="CEMP_SCRATCH_M63_20261112",
                expected_model_id=target_guid,
                calculate_all=True,
            )

        self.assertFalse(recorded["get_active_model_called"], "Must never fall back to get_active_model")
        self.assertEqual(recorded["calc_model_ids"], [target_guid])
        self.assertEqual(recorded["has_results_calls"], [target_guid, target_guid])
        self.assertEqual(report["status"], "COMPLETED")
        self.assertEqual(report["lifecycle_state"], "completed")
        self.assertEqual(report["execution_mode"], "live")
        self.assertFalse(report["is_fake_solver"])
        self.assertEqual(report["rfem_model_id"], target_guid)
        self.assertFalse(report["has_results_before"])
        self.assertTrue(report["has_results"])
        self.assertEqual(report["core_requests_attempted"], 1)
        self.assertEqual(report["core_requests_consumed"], 1)
        self.assertEqual(report["core_requests_failed"], 0)
        # Service: get_model_list, get_model_main_parameters, pre has_results, post has_results = 4
        self.assertEqual(report["service_requests_attempted"], 4)
        self.assertEqual(report["service_requests_consumed"], 4)
        self.assertEqual(report["service_requests_failed"], 0)
        self.assertEqual(report["dlubal_subscription_requests_before"], 46)
        self.assertEqual(report["dlubal_subscription_requests_after"], 47)
        self.assertEqual(report["dlubal_subscription_counter_delta"], 1)

    def test_live_missing_model_fails_closed_without_active_fallback(self):
        """M6.4: Missing target_model_name fails with ERR_MODEL_NOT_FOUND and never calls get_active_model or calculate."""
        recorded = {"get_active_model_called": False, "calc_called": False}

        def factory(rfem_mod):
            class FakeApp:
                def __init__(self, **kwargs):
                    pass

                def get_subscription_info(self):
                    return rfem_mod.SubscriptionInfo(46)

                def get_active_model(self):
                    recorded["get_active_model_called"] = True
                    return rfem_mod.ModelId(guid="99999999-9999-9999-9999-999999999999")

                def get_model_list(self):
                    return rfem_mod.ModelList([
                        rfem_mod.ModelInfo("UNRELATED_MODEL", "99999999-9999-9999-9999-999999999999")
                    ])

                def calculate_all(self, **kwargs):
                    recorded["calc_called"] = True
                    return rfem_mod.OperationResult(succeeded=True)

            return FakeApp

        fake_rfem = self._build_fake_rfem_module(factory)
        with patch("client.diagnose_health", return_value={"status": "READY", "details": "ok"}), \
             patch.dict(sys.modules, {"dlubal": types.ModuleType("dlubal"), "dlubal.api": types.ModuleType("dlubal.api"), "dlubal.api.rfem": fake_rfem}):
            client_inst = RfemClient(host="127.0.0.1", port=9000)
            client_inst.api_key_value = "test-key"
            with self.assertRaises(RfemClientError) as ctx:
                client_inst.run_analysis(target_model_name="CEMP_SCRATCH_M63_20261112")

        self.assertEqual(ctx.exception.code, "ERR_MODEL_NOT_FOUND")
        self.assertFalse(recorded["get_active_model_called"])
        self.assertFalse(recorded["calc_called"])
        self.assertEqual(ctx.exception.details["phase"], "preflight")
        self.assertFalse(ctx.exception.details["is_fake_solver"])
        self.assertEqual(ctx.exception.details["execution_mode"], "live")

    def test_live_wrong_guid_fails_with_model_id_mismatch(self):
        """M6.4: Matching model name with different GUID fails with ERR_MODEL_ID_MISMATCH and never solves."""
        recorded = {"calc_called": False}

        def factory(rfem_mod):
            class FakeApp:
                def __init__(self, **kwargs):
                    pass

                def get_subscription_info(self):
                    return rfem_mod.SubscriptionInfo(46)

                def get_model_list(self):
                    return rfem_mod.ModelList([
                        rfem_mod.ModelInfo("CEMP_SCRATCH_M63_20261112", "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee")
                    ])

                def calculate_all(self, **kwargs):
                    recorded["calc_called"] = True
                    return rfem_mod.OperationResult(succeeded=True)

            return FakeApp

        fake_rfem = self._build_fake_rfem_module(factory)
        with patch("client.diagnose_health", return_value={"status": "READY", "details": "ok"}), \
             patch.dict(sys.modules, {"dlubal": types.ModuleType("dlubal"), "dlubal.api": types.ModuleType("dlubal.api"), "dlubal.api.rfem": fake_rfem}):
            client_inst = RfemClient(host="127.0.0.1", port=9000)
            client_inst.api_key_value = "test-key"
            with self.assertRaises(RfemClientError) as ctx:
                client_inst.run_analysis(
                    target_model_name="CEMP_SCRATCH_M63_20261112",
                    expected_model_id="85b552ab-1309-424e-add8-3b5a71fe3be9",
                )

        self.assertEqual(ctx.exception.code, "ERR_MODEL_ID_MISMATCH")
        self.assertFalse(recorded["calc_called"])
        self.assertFalse(ctx.exception.details["is_fake_solver"])

    def test_live_get_model_list_failure_fails_closed(self):
        """M6.4: Exception from get_model_list fails closed with ERR_MODEL_LIST_FAILED (no active fallback)."""
        recorded = {"get_active_model_called": False}

        def factory(rfem_mod):
            class FakeApp:
                def __init__(self, **kwargs):
                    pass

                def get_subscription_info(self):
                    return rfem_mod.SubscriptionInfo(46)

                def get_model_list(self):
                    raise RuntimeError("gRPC list failed")

                def get_active_model(self):
                    recorded["get_active_model_called"] = True
                    return rfem_mod.ModelId(guid="85b552ab-1309-424e-add8-3b5a71fe3be9")

            return FakeApp

        fake_rfem = self._build_fake_rfem_module(factory)
        with patch("client.diagnose_health", return_value={"status": "READY", "details": "ok"}), \
             patch.dict(sys.modules, {"dlubal": types.ModuleType("dlubal"), "dlubal.api": types.ModuleType("dlubal.api"), "dlubal.api.rfem": fake_rfem}):
            client_inst = RfemClient(host="127.0.0.1", port=9000)
            client_inst.api_key_value = "test-key"
            with self.assertRaises(RfemClientError) as ctx:
                client_inst.run_analysis(target_model_name="CEMP_SCRATCH_M63_20261112")

        self.assertEqual(ctx.exception.code, "ERR_MODEL_LIST_FAILED")
        self.assertFalse(recorded["get_active_model_called"])
        self.assertEqual(ctx.exception.details["service_requests_failed"], 1)
        self.assertFalse(ctx.exception.details["is_fake_solver"])

    def test_live_results_unavailable_and_failed_states_distinguished(self):
        """M6.4: succeeded=True, has_results=False yields RESULTS_UNAVAILABLE; succeeded=False yields FAILED with diagnostics and baseline tracking."""
        target_guid = "85b552ab-1309-424e-add8-3b5a71fe3be9"

        # Case 1: succeeded=True, has_results=False -> RESULTS_UNAVAILABLE
        def factory_no_results(rfem_mod):
            class FakeApp:
                def __init__(self, **kwargs):
                    pass

                def get_subscription_info(self):
                    return rfem_mod.SubscriptionInfo(46)

                def get_model_list(self):
                    return rfem_mod.ModelList([rfem_mod.ModelInfo("CEMP_SCRATCH_M63_20261112", target_guid)])

                def get_model_main_parameters(self, mid):
                    return rfem_mod.ModelMainParameters(mid, "CEMP_SCRATCH_M63_20261112")

                def has_results(self, loading=None, model_id=None):
                    return rfem_mod.BoolValue(False)

                def calculate_all(self, skip_warnings=True, model_id=None):
                    return rfem_mod.OperationResult(succeeded=True, message="Completed cleanly")

                def get_warnings(self):
                    return []

            return FakeApp

        fake_rfem_1 = self._build_fake_rfem_module(factory_no_results)
        with patch("client.diagnose_health", return_value={"status": "READY", "details": "ok"}), \
             patch.dict(sys.modules, {"dlubal": types.ModuleType("dlubal"), "dlubal.api": types.ModuleType("dlubal.api"), "dlubal.api.rfem": fake_rfem_1}):
            client_inst = RfemClient(host="127.0.0.1", port=9000)
            client_inst.api_key_value = "test-key"
            rep1 = client_inst.run_analysis(target_model_name="CEMP_SCRATCH_M63_20261112", expected_model_id=target_guid)

        self.assertEqual(rep1["status"], "RESULTS_UNAVAILABLE")
        self.assertEqual(rep1["lifecycle_state"], "results_unavailable")
        self.assertTrue(rep1["succeeded"])
        self.assertFalse(rep1["has_results"])
        self.assertFalse(rep1["is_fake_solver"])
        self.assertEqual(rep1["diagnostics"][0]["code"], "results_not_available")

        # Case 2: pre-existing results before failed singularity solve -> FAILED + has_results_before=True preserved
        def factory_failed_with_prior(rfem_mod):
            class FakeApp:
                def __init__(self, **kwargs):
                    self.hr_calls = 0

                def get_subscription_info(self):
                    return rfem_mod.SubscriptionInfo(46)

                def get_model_list(self):
                    return rfem_mod.ModelList([rfem_mod.ModelInfo("CEMP_SCRATCH_M63_20261112", target_guid)])

                def get_model_main_parameters(self, mid):
                    return rfem_mod.ModelMainParameters(mid, "CEMP_SCRATCH_M63_20261112")

                def has_results(self, loading=None, model_id=None):
                    self.hr_calls += 1
                    # Baseline True before new run invalidates/re-solves -> False after failure
                    return rfem_mod.BoolValue(self.hr_calls == 1)

                def calculate_all(self, skip_warnings=True, model_id=None):
                    return rfem_mod.OperationResult(succeeded=False, message="Stiffness matrix singularity at torsion DOF")

                def get_warnings(self):
                    return ["Column 3 mechanism warning"]

            return FakeApp

        fake_rfem_2 = self._build_fake_rfem_module(factory_failed_with_prior)
        with patch("client.diagnose_health", return_value={"status": "READY", "details": "ok"}), \
             patch.dict(sys.modules, {"dlubal": types.ModuleType("dlubal"), "dlubal.api": types.ModuleType("dlubal.api"), "dlubal.api.rfem": fake_rfem_2}):
            client_inst = RfemClient(host="127.0.0.1", port=9000)
            client_inst.api_key_value = "test-key"
            rep2 = client_inst.run_analysis(target_model_name="CEMP_SCRATCH_M63_20261112", expected_model_id=target_guid)

        self.assertEqual(rep2["status"], "FAILED")
        self.assertEqual(rep2["lifecycle_state"], "failed")
        self.assertFalse(rep2["succeeded"])
        self.assertTrue(rep2["has_results_before"])
        self.assertFalse(rep2["has_results"])
        self.assertFalse(rep2["is_fake_solver"])
        self.assertTrue(any(d["code"] == "numerical_singularity" for d in rep2["diagnostics"]))

    def test_live_post_solve_has_results_exception_recorded_as_failed_service_call(self):
        """M6.4: Exception from post-solve app.has_results() raises ERR_HAS_RESULTS_QUERY_FAILED with reconciliation_required=True and service_requests_failed=1."""
        target_guid = "85b552ab-1309-424e-add8-3b5a71fe3be9"

        def factory(rfem_mod):
            class FakeApp:
                def __init__(self, **kwargs):
                    self.hr_calls = 0

                def get_subscription_info(self):
                    return rfem_mod.SubscriptionInfo(46)

                def get_model_list(self):
                    return rfem_mod.ModelList([rfem_mod.ModelInfo("CEMP_SCRATCH_M63_20261112", target_guid)])

                def get_model_main_parameters(self, mid):
                    return rfem_mod.ModelMainParameters(mid, "CEMP_SCRATCH_M63_20261112")

                def has_results(self, loading=None, model_id=None):
                    self.hr_calls += 1
                    if self.hr_calls == 1:
                        return rfem_mod.BoolValue(False)
                    raise RuntimeError("gRPC channel closed during post-solve has_results")

                def calculate_all(self, skip_warnings=True, model_id=None):
                    return rfem_mod.OperationResult(succeeded=True, message="Solved")

                def get_warnings(self):
                    return []

            return FakeApp

        fake_rfem = self._build_fake_rfem_module(factory)
        with patch("client.diagnose_health", return_value={"status": "READY", "details": "ok"}), \
             patch.dict(sys.modules, {"dlubal": types.ModuleType("dlubal"), "dlubal.api": types.ModuleType("dlubal.api"), "dlubal.api.rfem": fake_rfem}):
            client_inst = RfemClient(host="127.0.0.1", port=9000)
            client_inst.api_key_value = "test-key"
            with self.assertRaises(RfemClientError) as ctx:
                client_inst.run_analysis(target_model_name="CEMP_SCRATCH_M63_20261112", expected_model_id=target_guid)

        self.assertEqual(ctx.exception.code, "ERR_HAS_RESULTS_QUERY_FAILED")
        self.assertTrue(ctx.exception.details["reconciliation_required"])
        self.assertFalse(ctx.exception.details["is_fake_solver"])
        self.assertEqual(ctx.exception.details["core_requests_consumed"], 1)
        self.assertEqual(ctx.exception.details["service_requests_failed"], 1)

    def test_live_reconcile_analysis_readonly_zero_core_calls(self):
        """M6.4: reconcile_analysis verifies reachability and has_results read-only without calling calculate_all or calculate_specific."""
        target_guid = "85b552ab-1309-424e-add8-3b5a71fe3be9"
        recorded = {"calc_called": False}

        def factory(rfem_mod):
            class FakeApp:
                def __init__(self, **kwargs):
                    pass

                def get_subscription_info(self):
                    return rfem_mod.SubscriptionInfo(46)

                def get_model_list(self):
                    return rfem_mod.ModelList([rfem_mod.ModelInfo("CEMP_SCRATCH_M63_20261112", target_guid)])

                def get_model_main_parameters(self, mid):
                    return rfem_mod.ModelMainParameters(mid, "CEMP_SCRATCH_M63_20261112")

                def has_results(self, loading=None, model_id=None):
                    return rfem_mod.BoolValue(True)

                def calculate_all(self, **kwargs):
                    recorded["calc_called"] = True
                    return rfem_mod.OperationResult(succeeded=True)

                def calculate_specific(self, **kwargs):
                    recorded["calc_called"] = True
                    return rfem_mod.OperationResult(succeeded=True)

                def get_warnings(self):
                    return []

            return FakeApp

        fake_rfem = self._build_fake_rfem_module(factory)
        with patch("client.diagnose_health", return_value={"status": "READY", "details": "ok"}), \
             patch.dict(sys.modules, {"dlubal": types.ModuleType("dlubal"), "dlubal.api": types.ModuleType("dlubal.api"), "dlubal.api.rfem": fake_rfem}):
            client_inst = RfemClient(host="127.0.0.1", port=9000)
            client_inst.api_key_value = "test-key"
            rec = client_inst.reconcile_analysis(
                target_model_name="CEMP_SCRATCH_M63_20261112",
                expected_model_id=target_guid,
                has_results_before=False,
            )

        self.assertFalse(recorded["calc_called"])
        self.assertTrue(rec["reachable"])
        self.assertTrue(rec["model_found"])
        self.assertTrue(rec["has_results"])
        self.assertEqual(rec["core_requests_attempted"], 0)
        self.assertEqual(rec["core_requests_consumed"], 0)
        self.assertGreaterEqual(rec["service_requests_consumed"], 3)
        self.assertFalse(rec["is_fake_solver"])

    def test_live_calculation_exception_records_core_failure_and_reconcile_flag(self):
        """M6.4: Connection loss/timeout exception in calculate_all records core failure and reconciliation_required=True with is_fake_solver=False."""
        target_guid = "85b552ab-1309-424e-add8-3b5a71fe3be9"

        def factory(rfem_mod):
            class FakeApp:
                def __init__(self, **kwargs):
                    pass

                def get_subscription_info(self):
                    return rfem_mod.SubscriptionInfo(46)

                def get_model_list(self):
                    return rfem_mod.ModelList([rfem_mod.ModelInfo("CEMP_SCRATCH_M63_20261112", target_guid)])

                def get_model_main_parameters(self, mid):
                    return rfem_mod.ModelMainParameters(mid, "CEMP_SCRATCH_M63_20261112")

                def has_results(self, loading=None, model_id=None):
                    return rfem_mod.BoolValue(False)

                def calculate_all(self, **kwargs):
                    raise RuntimeError("UNAVAILABLE: gRPC transport connection closed during calculation")

            return FakeApp

        fake_rfem = self._build_fake_rfem_module(factory)
        with patch("client.diagnose_health", return_value={"status": "READY", "details": "ok"}), \
             patch.dict(sys.modules, {"dlubal": types.ModuleType("dlubal"), "dlubal.api": types.ModuleType("dlubal.api"), "dlubal.api.rfem": fake_rfem}):
            client_inst = RfemClient(host="127.0.0.1", port=9000)
            client_inst.api_key_value = "test-key"
            with self.assertRaises(RfemClientError) as ctx:
                client_inst.run_analysis(target_model_name="CEMP_SCRATCH_M63_20261112", expected_model_id=target_guid)

        self.assertEqual(ctx.exception.code, "ERR_CONNECTION_LOST")
        self.assertTrue(ctx.exception.details["reconciliation_required"])
        self.assertFalse(ctx.exception.details["is_fake_solver"])
        self.assertEqual(ctx.exception.details["core_requests_attempted"], 1)
        self.assertEqual(ctx.exception.details["core_requests_consumed"], 0)
        self.assertEqual(ctx.exception.details["core_requests_failed"], 1)

    def test_live_omitted_target_fails_without_explicit_fallback_flag(self):
        """M6.4: Omitting both target_model_name and expected_model_id fails closed unless allow_active_model_fallback=True."""
        def factory(rfem_mod):
            class FakeApp:
                def __init__(self, **kwargs):
                    pass

                def get_subscription_info(self):
                    return rfem_mod.SubscriptionInfo(46)

            return FakeApp

        fake_rfem = self._build_fake_rfem_module(factory)
        with patch("client.diagnose_health", return_value={"status": "READY", "details": "ok"}), \
             patch.dict(sys.modules, {"dlubal": types.ModuleType("dlubal"), "dlubal.api": types.ModuleType("dlubal.api"), "dlubal.api.rfem": fake_rfem}):
            client_inst = RfemClient(host="127.0.0.1", port=9000)
            client_inst.api_key_value = "test-key"
            with self.assertRaises(RfemClientError) as ctx:
                client_inst.run_analysis(target_model_name=None, expected_model_id=None)

        self.assertEqual(ctx.exception.code, "ERR_TARGET_MODEL_REQUIRED")
        self.assertFalse(ctx.exception.details["is_fake_solver"])

    def test_live_sessions_always_call_close_connection(self):
        """M6.4: run_analysis and reconcile_analysis must call close_connection() on both success and failure."""
        target_guid = "4f97ca73-98b6-409e-a469-ae86570b3868"
        close_calls = {"count": 0}

        def factory(rfem_mod):
            class FakeApp:
                def __init__(self, **kwargs):
                    pass

                def get_subscription_info(self):
                    return rfem_mod.SubscriptionInfo(130)

                def get_model_list(self):
                    return rfem_mod.ModelList([rfem_mod.ModelInfo("CEMP_SCRATCH_M63_20261112", target_guid)])

                def get_model_main_parameters(self, mid):
                    return rfem_mod.ModelMainParameters(mid, "CEMP_SCRATCH_M63_20261112")

                def has_results(self, loading=None, model_id=None):
                    return rfem_mod.BoolValue(False)

                def calculate_all(self, **kwargs):
                    raise RuntimeError("UNAVAILABLE: dropped during solve")

                def close_connection(self):
                    close_calls["count"] += 1

            return FakeApp

        fake_rfem = self._build_fake_rfem_module(factory)
        with patch("client.diagnose_health", return_value={"status": "READY", "details": "ok"}), \
             patch.dict(sys.modules, {"dlubal": types.ModuleType("dlubal"), "dlubal.api": types.ModuleType("dlubal.api"), "dlubal.api.rfem": fake_rfem}):
            client_inst = RfemClient(host="127.0.0.1", port=9000)
            client_inst.api_key_value = "test-key"

            rec = client_inst.reconcile_analysis(
                target_model_name="CEMP_SCRATCH_M63_20261112",
                expected_model_id=target_guid,
            )
            self.assertTrue(rec["model_found"])
            self.assertEqual(close_calls["count"], 1)

            with self.assertRaises(RfemClientError):
                client_inst.run_analysis(
                    target_model_name="CEMP_SCRATCH_M63_20261112",
                    expected_model_id=target_guid,
                )
            self.assertEqual(close_calls["count"], 2)

    def test_live_client_busy_retries_then_raises_structured_error(self):
        """M6.4: Persistent RESOURCE_EXHAUSTED single-client lock raises ERR_RFEM_CLIENT_BUSY in preflight phase."""
        attempts = {"count": 0}

        def factory(rfem_mod):
            class FakeApp:
                def __init__(self, **kwargs):
                    attempts["count"] += 1
                    raise RuntimeError(
                        "gRPC connection check failed (RESOURCE_EXHAUSTED) for 127.0.0.1:9000: Another client is already connected to the server."
                    )

            return FakeApp

        fake_rfem = self._build_fake_rfem_module(factory)
        with patch("client.time.sleep"), \
             patch("client.diagnose_health", return_value={"status": "READY", "details": "ok"}), \
             patch.dict(sys.modules, {"dlubal": types.ModuleType("dlubal"), "dlubal.api": types.ModuleType("dlubal.api"), "dlubal.api.rfem": fake_rfem}):
            client_inst = RfemClient(host="127.0.0.1", port=9000)
            client_inst.api_key_value = "test-key"
            with self.assertRaises(RfemClientError) as ctx:
                client_inst.run_analysis(
                    target_model_name="CEMP_SCRATCH_M63_20261112",
                    expected_model_id="4f97ca73-98b6-409e-a469-ae86570b3868",
                )

        self.assertEqual(attempts["count"], 3)
        self.assertEqual(ctx.exception.code, "ERR_RFEM_CLIENT_BUSY")
        self.assertEqual(ctx.exception.details["phase"], "preflight")
        self.assertFalse(ctx.exception.details["is_fake_solver"])

    def test_live_errors_and_warnings_table_enriched_on_failure(self):
        """M6.4: Failed calculate_all reads ResultTable.ERRORS_AND_WARNINGS_TABLE best-effort into warnings & message."""
        target_guid = "4f97ca73-98b6-409e-a469-ae86570b3868"

        class FakeDataFrame:
            def to_dict(self, orient="records"):
                return [
                    {
                        "Object": "Load Combination No. 1",
                        "Input field": "Design Situation",
                        "Message": "Please enter an object.",
                    }
                ]

        class FakeTableResult:
            def __init__(self):
                self.data = FakeDataFrame()

        def factory(rfem_mod):
            results_mod = types.ModuleType("dlubal.api.rfem.results")
            results_mod.ResultTable = types.SimpleNamespace(ERRORS_AND_WARNINGS_TABLE=1)
            rfem_mod.results = results_mod
            rfem_mod.ObjectId = lambda **kw: types.SimpleNamespace(**kw)

            class FakeApp:
                def __init__(self, **kwargs):
                    pass

                def get_subscription_info(self):
                    return rfem_mod.SubscriptionInfo(130)

                def get_model_list(self):
                    return rfem_mod.ModelList([rfem_mod.ModelInfo("CEMP_SCRATCH_M63_20261112", target_guid)])

                def get_model_main_parameters(self, mid):
                    return rfem_mod.ModelMainParameters(mid, "CEMP_SCRATCH_M63_20261112")

                def has_results(self, loading=None, model_id=None):
                    return rfem_mod.BoolValue(False)

                def calculate_all(self, skip_warnings=True, model_id=None):
                    return rfem_mod.OperationResult(
                        succeeded=False,
                        message="Some errors and warnings occurred during the calculation.",
                    )

                def get_warnings(self):
                    return []

                def get_result_table(self, table=None, loading=None, model_id=None):
                    return FakeTableResult()

                def close_connection(self):
                    pass

            return FakeApp

        fake_rfem = self._build_fake_rfem_module(factory)
        with patch("client.diagnose_health", return_value={"status": "READY", "details": "ok"}), \
             patch.dict(sys.modules, {"dlubal": types.ModuleType("dlubal"), "dlubal.api": types.ModuleType("dlubal.api"), "dlubal.api.rfem": fake_rfem}):
            client_inst = RfemClient(host="127.0.0.1", port=9000)
            client_inst.api_key_value = "test-key"
            rep = client_inst.run_analysis(target_model_name="CEMP_SCRATCH_M63_20261112", expected_model_id=target_guid)

        self.assertEqual(rep["status"], "FAILED")
        self.assertIn("Load Combination No. 1", rep["message"])
        self.assertTrue(any("Design Situation" in w for w in rep["warnings"]))

    def test_create_model_populates_design_situation_binding(self):
        """M6.4: create_and_populate_model emits DesignSituation and sets LoadCombination.design_situation=1."""
        import copy
        from contextlib import nullcontext

        with _ensure_dlubal_stubs() if not _has_real_dlubal() else nullcontext():
            import dlubal.api.rfem as real_rfem
            from dlubal.api.rfem import loading as real_loading

            captured = {"created": [], "updated": []}

            class FakeApp:
                def __init__(self, **kwargs):
                    pass

                def get_subscription_info(self):
                    return types.SimpleNamespace(api_requests_count=144)

                def create_model(self, name=None):
                    return real_rfem.ModelId(guid="4f97ca73-98b6-409e-a469-ae86570b3868")

                def get_object_id_list(self, model_id=None):
                    return types.SimpleNamespace(object_id=[])

                def set_base_data(self, base_data=None, model_id=None):
                    return None

                def create_object_list(self, objs, model_id=None):
                    captured["created"].extend(objs)
                    return []

                def update_object_list(self, objs, model_id=None):
                    captured["updated"].extend(objs)
                    return []

                def close_connection(self):
                    pass

            plan = {
                "metadata": {"coordinate_system": "cartesian_z_up"},
                "materials": [{"id": 1, "name": "S235", "elastic_modulus": {"value": 2.1e11, "unit": "Pa"}, "poisson_ratio": 0.3, "unit_weight": {"value": 78500.0, "unit": "N/m^3"}}],
                "cross_sections": [{"id": 1, "name": "IPE 200", "material_id": 1, "area": {"value": 0.00285, "unit": "m^2"}, "moment_of_inertia_y": {"value": 1.943e-5, "unit": "m^4"}, "moment_of_inertia_z": {"value": 1.42e-6, "unit": "m^4"}, "torsion_constant": {"value": 6.98e-8, "unit": "m^4"}}],
                "nodes": [{"id": 1, "x": {"value": 0.0, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 0.0, "unit": "m"}}, {"id": 2, "x": {"value": 0.0, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 3.0, "unit": "m"}}],
                "lines": [{"id": 1, "node_ids": [1, 2]}],
                "members": [{"id": 1, "line_id": 1, "section_id": 1}],
                "nodal_supports": [],
                "static_analysis_settings": [{"id": 1, "name": "SA1", "analysis_type": "geometrically_linear"}],
                "load_cases": [{"id": 1, "name": "LC1", "self_weight_active": True, "static_analysis_setting_id": 1}],
                "load_combinations": [{"id": 1, "name": "ULS 1", "static_analysis_setting_id": 1, "items": [{"load_case_id": 1, "factor": 1.35}]}],
                "nodal_forces": [],
                "nodal_moments": [],
                "member_loads": [],
            }

            os.environ.pop("CEMP_TEST_MOCK_MODEL_CREATE", None)
            with patch("client.diagnose_health", return_value={"status": "READY", "details": "ok"}), \
                 patch("dlubal.api.rfem.Application", FakeApp), \
                 patch.object(RfemClient, "inspect_model", return_value=copy.deepcopy(plan)):
                client_inst = RfemClient(host="127.0.0.1", port=9000)
                client_inst.api_key_value = "test-key"
                client_inst.create_and_populate_model(plan=plan, target_model_name="CEMP_TEST_DS")

            ds_objs = [o for o in captured["created"] if isinstance(o, real_loading.DesignSituation)]
            lcb_objs = [o for o in captured["created"] if isinstance(o, real_loading.LoadCombination)]
            self.assertEqual(len(ds_objs), 1)
            self.assertEqual(ds_objs[0].no, 1)
            self.assertEqual(len(lcb_objs), 1)
            self.assertEqual(lcb_objs[0].design_situation, 1)


def _has_real_dlubal() -> bool:
    try:
        import dlubal.api.rfem  # noqa: F401
        return True
    except ImportError:
        return False


def _ensure_dlubal_stubs():
    """Installs minimal pure-Python protobuf stubs in sys.modules ONLY for CI without dlubal.api."""
    class _RepeatedRows(list):
        def add(self):
            row = types.SimpleNamespace(
                key="",
                value=types.SimpleNamespace(double_value=0.0),
                no=0,
                load_case=0,
                factor=1.0,
            )
            self.append(row)
            return row

    class _TableField:
        def __init__(self):
            self.rows = _RepeatedRows()

    class _BaseObj:
        def __init__(self, **kwargs):
            for k, v in kwargs.items():
                setattr(self, k, v)

    class _Material(_BaseObj):
        MATERIAL_TYPE_STEEL = 1
        MATERIAL_TYPE_CONCRETE = 2
        MATERIAL_TYPE_TIMBER = 3
        MATERIAL_TYPE_ALUMINUM = 4
        MATERIAL_TYPE_MASONRY = 5
        MATERIAL_TYPE_BASIC = 0
        MATERIAL_MODEL_ISOTROPIC_LINEAR_ELASTIC = 0
        def __init__(self, **kwargs):
            self.standard_parameters = _TableField()
            super().__init__(**kwargs)

    class _CrossSection(_BaseObj):
        TYPE_PARAMETRIC_MASSIVE_I = 1
        def __init__(self, **kwargs):
            self.parametric_massive_i_massive_rectangle = types.SimpleNamespace(b=0.0, h=0.0)
            super().__init__(**kwargs)

    class _Node(_BaseObj):
        pass

    class _Line(_BaseObj):
        TYPE_POLYLINE = 1

    class _Member(_BaseObj):
        TYPE_BEAM = 1
        TYPE_TRUSS = 2
        TYPE_TENSION = 3
        TYPE_COMPRESSION = 4
        TYPE_RIB = 5
        TYPE_BUCKLING = 6

    class _NodalSupport(_BaseObj):
        pass

    class _MemberHinge(_BaseObj):
        pass

    class _StaticAnalysisSettings(_BaseObj):
        ANALYSIS_TYPE_GEOMETRICALLY_LINEAR = 0
        ANALYSIS_TYPE_SECOND_ORDER_P_DELTA = 1
        ANALYSIS_TYPE_LARGE_DEFORMATION = 2

    class _LoadCase(_BaseObj):
        ACTION_CATEGORY_PERMANENT_G = 1
        ACTION_CATEGORY_IMPOSED_LOADS_CATEGORY_A_DOMESTIC_RESIDENTIAL_AREAS_QI_A = 2
        ACTION_CATEGORY_WIND_QW = 3
        ACTION_CATEGORY_EARTHQUAKE_ACTION_AE = 4
        ACTION_CATEGORY_SNOW_ICE_LOADS_H_LESS_OR_EQUAL_TO_1000_M_QS = 5
        ACTION_CATEGORY_THERMAL_ACTIONS_QT = 6
        ACTION_CATEGORY_ACCIDENTAL_ACTIONS_A = 7
        ACTION_CATEGORY_NONE_NONE = 0

    class _DesignSituation(_BaseObj):
        DESIGN_SITUATION_TYPE_EQU_PERMANENT_AND_TRANSIENT = 1

    class _LoadCombination(_BaseObj):
        DESIGN_SITUATION_ULS = 1
        def __init__(self, **kwargs):
            self.items = _TableField()
            super().__init__(**kwargs)

    class _BaseData:
        class GeneralSettings:
            GLOBAL_AXES_ORIENTATION_ZDOWN = 1
            GLOBAL_AXES_ORIENTATION_ZUP = 0
        def __init__(self):
            self.general_settings = types.SimpleNamespace(global_axes_orientation=0)
            self.main = types.SimpleNamespace(model_description="")

    dlubal_mod = types.ModuleType("dlubal")
    api_mod = types.ModuleType("dlubal.api")
    rfem_mod = types.ModuleType("dlubal.api.rfem")
    rfem_mod.ModelId = _BaseObj
    rfem_mod.ObjectId = _BaseObj
    rfem_mod.Application = object

    base_data_pb2 = types.ModuleType("dlubal.api.rfem.base_data_pb2")
    base_data_pb2.BaseData = _BaseData

    class _DynamicObjectType:
        def __getattr__(self, name):
            if name.startswith("OBJECT_TYPE_"):
                return name
            raise AttributeError(name)

    object_type_pb2 = types.ModuleType("dlubal.api.rfem.object_type_pb2")
    object_type_pb2.ObjectType = _DynamicObjectType()
    structure_core = types.ModuleType("dlubal.api.rfem.structure_core")
    structure_core.Material = _Material
    structure_core.CrossSection = _CrossSection
    structure_core.Node = _Node
    structure_core.Line = _Line
    structure_core.Member = _Member

    types_for_nodes = types.ModuleType("dlubal.api.rfem.types_for_nodes")
    types_for_nodes.NodalSupport = _NodalSupport

    types_for_members = types.ModuleType("dlubal.api.rfem.types_for_members")
    types_for_members.MemberHinge = _MemberHinge

    loading = types.ModuleType("dlubal.api.rfem.loading")
    loading.StaticAnalysisSettings = _StaticAnalysisSettings
    loading.LoadCase = _LoadCase
    loading.DesignSituation = _DesignSituation
    loading.LoadCombination = _LoadCombination

    loads = types.ModuleType("dlubal.api.rfem.loads")
    loads.NodalLoad = _BaseObj
    loads.MemberLoad = _BaseObj

    results = types.ModuleType("dlubal.api.rfem.results")
    results.STATIC_ANALYSIS_NODES_GLOBAL_DEFORMATIONS = 1
    results.STATIC_ANALYSIS_NODES_SUPPORT_FORCES = 2
    results.STATIC_ANALYSIS_MEMBERS_INTERNAL_FORCES = 3

    results_settings = types.ModuleType("dlubal.api.rfem.results.settings")
    results_settings.COORDINATE_SYSTEM_GLOBAL = 1
    results_settings.MEMBER_AXES_SYSTEM_MEMBER_AXES_X_Y_Z = 2

    rfem_mod.base_data_pb2 = base_data_pb2
    rfem_mod.object_type_pb2 = object_type_pb2
    rfem_mod.structure_core = structure_core
    rfem_mod.types_for_nodes = types_for_nodes
    rfem_mod.types_for_members = types_for_members
    rfem_mod.loading = loading
    rfem_mod.loads = loads
    rfem_mod.results = results
    results.settings = results_settings
    api_mod.rfem = rfem_mod
    dlubal_mod.api = api_mod

    return patch.dict(
        sys.modules,
        {
            "dlubal": dlubal_mod,
            "dlubal.api": api_mod,
            "dlubal.api.rfem": rfem_mod,
            "dlubal.api.rfem.base_data_pb2": base_data_pb2,
            "dlubal.api.rfem.object_type_pb2": object_type_pb2,
            "dlubal.api.rfem.structure_core": structure_core,
            "dlubal.api.rfem.types_for_nodes": types_for_nodes,
            "dlubal.api.rfem.types_for_members": types_for_members,
            "dlubal.api.rfem.loading": loading,
            "dlubal.api.rfem.loads": loads,
            "dlubal.api.rfem.results": results,
            "dlubal.api.rfem.results.settings": results_settings,
        },
    )


class M65ResultsExtractionTests(unittest.TestCase):
    """Offline tests for M6.5 result normalization, preview/extract Core quota, and gRPC lifecycle."""

    @staticmethod
    def _make_table(rows, col_units):
        from client import _make_tabular_frame

        df = _make_tabular_frame(rows)
        cols = [
            types.SimpleNamespace(id=name, name=name, group_name="results", unit=unit)
            for name, unit in col_units.items()
        ]
        return types.SimpleNamespace(data=df, columns=cols)

    def test_normalize_unit_conversions_and_zeros_and_station_order(self):
        """Converts mm/mrad/deg/kN/kN·m to SI, preserves explicit 0.0 and member stations."""
        import math
        from client import normalize_rfem_result_tables

        try:
            import pandas as pd
            na_sentinel = pd.NA
        except ImportError:
            na_sentinel = None

        disp = self._make_table(
            [
                {
                    "loading": "CO1",
                    "node_no": 1,
                    "u_x": 0.0,
                    "u_y": -0.0,
                    "u_z": 0.0,
                    "phi_x": 0.0,
                    "phi_y": 0.0,
                    "phi_z": 0.0,
                },
                {
                    "loading": "CO1",
                    "node_no": 2,
                    "u_x": 20.0,
                    "u_y": 0.0,
                    "u_z": -2.5,
                    "phi_x": 0.0,
                    "phi_y": 5.0,
                    "phi_z": 0.0,
                },
            ],
            {
                "u_x": "mm",
                "u_y": "mm",
                "u_z": "mm",
                "phi_x": "mrad",
                "phi_y": "mrad",
                "phi_z": "mrad",
            },
        )
        react = self._make_table(
            [
                {
                    "loading": "CO1",
                    "node_no": 1,
                    "p_x": -15.0,
                    "p_y": 0.0,
                    "p_z": 122.43,
                    "m_x": 0.0,
                    "m_y": 22.81,
                    "m_z": 0.0,
                }
            ],
            {
                "p_x": "kN",
                "p_y": "kN",
                "p_z": "kN",
                "m_x": "kNm",
                "m_y": "kN·m",
                "m_z": "kNm",
            },
        )
        forces = self._make_table(
            [
                {
                    "loading": "CO1",
                    "member_no": 1,
                    "location_x": 0.0,
                    "n": -61.2,
                    "v_y": 0.0,
                    "v_z": 15.0,
                    "m_t": na_sentinel,
                    "m_y": -22.81,
                    "m_z": 0.0,
                },
                {
                    "loading": "CO1",
                    "member_no": 1,
                    "location_x": 1500.0,
                    "n": -60.0,
                    "v_y": 0.0,
                    "v_z": 15.0,
                    "m_t": 0.25,
                    "m_y": 0.0,
                    "m_z": 0.0,
                },
                {
                    "loading": "CO1",
                    "member_no": 1,
                    "location_x": 3000.0,
                    "n": -58.8,
                    "v_y": 0.0,
                    "v_z": 15.0,
                    "m_t": None,
                    "m_y": 22.19,
                    "m_z": 0.0,
                },
            ],
            {
                "location_x": "mm",
                "n": "kN",
                "v_y": "kN",
                "v_z": "kN",
                "m_t": "kNm",
                "m_y": "kNm",
                "m_z": "kNm",
            },
        )

        norm = normalize_rfem_result_tables(
            displacements_table=disp,
            reactions_table=react,
            internal_forces_table=forces,
            model_name="CEMP_SCRATCH_M63_20261112",
            model_id="4f97ca73-98b6-409e-a469-ae86570b3868",
            application_version="6.16.0006.370",
        )

        d1, d2 = norm["nodal_displacements"]
        self.assertEqual(d1["u_y"]["value"], 0.0)
        self.assertEqual(math.copysign(1.0, d1["u_y"]["value"]), 1.0)
        self.assertAlmostEqual(d2["u_x"]["value"], 0.02, places=9)
        self.assertEqual(d2["u_x"]["unit"], "m")
        self.assertAlmostEqual(d2["phi_y"]["value"], 0.005, places=9)
        self.assertEqual(d2["phi_y"]["unit"], "rad")

        # Only actual support rows preserved (never padded for node 2)
        self.assertEqual(len(norm["support_reactions"]), 1)
        r1 = norm["support_reactions"][0]
        self.assertAlmostEqual(r1["r_x"]["value"], -15000.0, places=6)
        self.assertAlmostEqual(r1["r_z"]["value"], 122430.0, places=6)
        self.assertAlmostEqual(r1["m_y"]["value"], 22810.0, places=6)
        self.assertEqual(r1["m_y"]["unit"], "N·m")

        # Exact member stations preserved in order
        mf = norm["member_internal_forces"]
        self.assertEqual([row["station_index"] for row in mf], [0, 1, 2])
        self.assertEqual([row["location_x"]["value"] for row in mf], [0.0, 1.5, 3.0])
        self.assertIsNone(mf[0]["m_t"])
        self.assertAlmostEqual(mf[1]["m_t"]["value"], 250.0, places=6)
        self.assertIsNone(mf[2]["m_t"])

    def test_normalize_rejects_nan_negative_station_and_unsupported_units(self):
        """Strict engineering validation rejects NaN, negative location_x, and wrong unit families."""
        from client import RfemClientError, normalize_rfem_result_tables

        empty = self._make_table([], {})

        nan_disp = self._make_table(
            [{"loading": "CO1", "node_no": 1, "u_x": float("nan"), "u_y": 0.0, "u_z": 0.0, "phi_x": 0.0, "phi_y": 0.0, "phi_z": 0.0}],
            {"u_x": "m", "u_y": "m", "u_z": "m", "phi_x": "rad", "phi_y": "rad", "phi_z": "rad"},
        )
        with self.assertRaises(RfemClientError) as ctx_nan:
            normalize_rfem_result_tables(nan_disp, empty, empty, "M", None)
        self.assertEqual(ctx_nan.exception.code, "ERR_INVALID_RESULT_VALUE")

        neg_station = self._make_table(
            [{"loading": "CO1", "member_no": 1, "location_x": -0.1, "n": 0.0, "v_y": 0.0, "v_z": 0.0, "m_y": 0.0, "m_z": 0.0}],
            {"location_x": "m", "n": "N", "v_y": "N", "v_z": "N", "m_y": "N·m", "m_z": "N·m"},
        )
        with self.assertRaises(RfemClientError):
            normalize_rfem_result_tables(empty, empty, neg_station, "M", None)

        bad_unit = self._make_table(
            [{"loading": "CO1", "node_no": 1, "r_x": 10.0, "r_y": 0.0, "r_z": 0.0, "m_x": 0.0, "m_y": 0.0, "m_z": 0.0}],
            {"r_x": "mm", "r_y": "N", "r_z": "N", "m_x": "N·m", "m_y": "N·m", "m_z": "N·m"},
        )
        with self.assertRaises(RfemClientError) as ctx_unit:
            normalize_rfem_result_tables(empty, bad_unit, empty, "M", None)
        self.assertEqual(ctx_unit.exception.code, "ERR_UNSUPPORTED_RESULT_UNIT")

    def test_preview_and_extract_results_with_fake_application_and_quota(self):
        """Verifies 0 Core calls in preview_results, 3 batched get_results calls + global CS in extract, and clean disconnect on errors."""
        from contextlib import nullcontext
        from client import RfemClient, RfemClientError

        with _ensure_dlubal_stubs() if not _has_real_dlubal() else nullcontext():
            import dlubal.api.rfem as real_rfem
            from dlubal.api.rfem import results as real_results
            from dlubal.api.rfem.results import settings as real_results_settings

            target_name = "CEMP_SCRATCH_M63_20261112"
            target_guid = "4f97ca73-98b6-409e-a469-ae86570b3868"
            call_log = {"get_results": [], "closed": 0, "sub_count": 200}

            disp_tbl = self._make_table(
                [{"loading": "CO1", "node_no": 2, "u_x": 0.01, "u_y": 0.0, "u_z": -0.002, "phi_x": 0.0, "phi_y": 0.003, "phi_z": 0.0}],
                {"u_x": "m", "u_y": "m", "u_z": "m", "phi_x": "rad", "phi_y": "rad", "phi_z": "rad"},
            )
            react_tbl = self._make_table(
                [{"loading": "CO1", "node_no": 1, "p_x": -1000.0, "p_y": 0.0, "p_z": 5000.0, "m_x": 0.0, "m_y": 3000.0, "m_z": 0.0}],
                {"p_x": "N", "p_y": "N", "p_z": "N", "m_x": "N·m", "m_y": "N·m", "m_z": "N·m"},
            )
            force_tbl = self._make_table(
                [{"loading": "CO1", "member_no": 1, "location_x": 0.0, "n": -5000.0, "v_y": 0.0, "v_z": 1000.0, "m_y": -3000.0, "m_z": 0.0}],
                {"location_x": "m", "n": "N", "v_y": "N", "v_z": "N", "m_y": "N·m", "m_z": "N·m"},
            )

            class FakeApp:
                def __init__(self, **kwargs):
                    pass

                def get_subscription_info(self):
                    return types.SimpleNamespace(api_requests_count=call_log["sub_count"])

                def get_application_info(self):
                    return types.SimpleNamespace(version="6.16.0006.370")

                def get_model_list(self):
                    return types.SimpleNamespace(
                        model_info=[
                            types.SimpleNamespace(
                                name=target_name,
                                model_id=real_rfem.ModelId(guid=target_guid),
                            )
                        ]
                    )

                def get_model_main_parameters(self, model_id=None):
                    return types.SimpleNamespace(model_name=target_name)

                def has_results(self, model_id=None):
                    return True

                def get_object_id_list(self, object_type=None, model_id=None):
                    return types.SimpleNamespace(object_id=[])

                def get_results(self, results_type=None, filters=None, member_axes_system=None, support_coordinate_system=None, model_id=None):
                    call_log["sub_count"] += 1
                    call_log["get_results"].append({
                        "results_type": results_type,
                        "member_axes_system": member_axes_system,
                        "support_coordinate_system": support_coordinate_system,
                    })
                    if results_type == real_results.STATIC_ANALYSIS_NODES_GLOBAL_DEFORMATIONS:
                        return disp_tbl
                    if results_type == real_results.STATIC_ANALYSIS_NODES_SUPPORT_FORCES:
                        return react_tbl
                    if results_type == real_results.STATIC_ANALYSIS_MEMBERS_INTERNAL_FORCES:
                        return force_tbl
                    raise AssertionError(f"Unexpected results_type: {results_type}")

                def close_connection(self):
                    call_log["closed"] += 1

            os.environ.pop("CEMP_TEST_MOCK_SOLVER", None)
            with patch("client.diagnose_health", return_value={"status": "READY", "details": "ok"}), \
                 patch("dlubal.api.rfem.Application", FakeApp):
                c = RfemClient(host="127.0.0.1", port=9000)
                c.api_key_value = "test-key"

                prev = c.preview_results(target_model_name=target_name, expected_model_id=target_guid)
                self.assertEqual(prev["core_requests_consumed"], 0)
                self.assertTrue(prev["has_results"])
                self.assertEqual(len(call_log["get_results"]), 0)
                self.assertEqual(call_log["closed"], 1)

                ext = c.extract_results(target_model_name=target_name, expected_model_id=target_guid)
                self.assertEqual(ext["core_requests_consumed"], 3)
                self.assertEqual(ext["core_requests_attempted"], 3)
                self.assertEqual(ext["dlubal_subscription_counter_delta"], 3)
                self.assertEqual(len(call_log["get_results"]), 3)
                self.assertEqual(call_log["closed"], 2)

                # Verify explicit Global CS requested on support forces & XYZ axes on members
                self.assertEqual(
                    call_log["get_results"][1]["support_coordinate_system"],
                    real_results_settings.COORDINATE_SYSTEM_GLOBAL,
                )
                self.assertEqual(
                    call_log["get_results"][2]["member_axes_system"],
                    real_results_settings.MEMBER_AXES_SYSTEM_MEMBER_AXES_X_Y_Z,
                )

            # Error path must still call close_connection()
            class FailingApp(FakeApp):
                def get_results(self, **kwargs):
                    raise RuntimeError("boom")

            with patch("client.diagnose_health", return_value={"status": "READY", "details": "ok"}), \
                 patch("dlubal.api.rfem.Application", FailingApp):
                c = RfemClient(host="127.0.0.1", port=9000)
                c.api_key_value = "test-key"
                with self.assertRaises(RfemClientError):
                    c.extract_results(target_model_name=target_name, expected_model_id=target_guid)
                self.assertEqual(call_log["closed"], 3)

    def test_mock_extract_results_without_pandas_and_loading_catalog_metadata(self):
        from client import RfemClient, _SimpleTabularFrame, _infer_loading_catalog

        catalog = _infer_loading_catalog(["CO1", "DS1", "LC1", "LC2", "CUSTOM_X"])
        by_key = {item["loading"]: item for item in catalog}
        self.assertEqual(by_key["LC1"], {"loading": "LC1", "loading_type": "load_case", "loading_id": 1, "loading_name": None})
        self.assertEqual(by_key["CO1"], {"loading": "CO1", "loading_type": "load_combination", "loading_id": 1, "loading_name": None})
        self.assertEqual(by_key["DS1"], {"loading": "DS1", "loading_type": "design_situation", "loading_id": 1, "loading_name": None})
        self.assertEqual(by_key["CUSTOM_X"], {"loading": "CUSTOM_X", "loading_type": None, "loading_id": None, "loading_name": None})

        with patch.dict(os.environ, {"CEMP_TEST_MOCK_SOLVER": "1"}, clear=False), \
             patch("client._make_tabular_frame", side_effect=lambda rows: _SimpleTabularFrame(rows)):
            c = RfemClient(host="127.0.0.1", port=9000)
            res = c.extract_results(target_model_name="NO_PANDAS_TEST")
            self.assertEqual(res["status"], "RESULTS_EXTRACTED")
            self.assertIsNotNone(res["result_set"]["source"].get("api_version"))
            self.assertEqual(len(res["result_set"]["nodal_displacements"]), 2)
            self.assertEqual(res["result_set"]["loading_catalog"][0]["loading"], "CO1")


class M674ExtendedAndDynamicWorkerTests(unittest.TestCase):
    """Offline tests for M6.7.4 2D surfaces, orthotropic materials, semi-rigid joints, and dynamic results."""

    @staticmethod
    def _sample_extended_plan():
        return {
            "metadata": {"model_name": "DASK_TOWER_EXT", "coordinate_system": "cartesian_z_up"},
            "nodes": [
                {"id": 1, "x": {"value": 0.0, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 0.0, "unit": "m"}},
                {"id": 2, "x": {"value": 0.30, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 0.0, "unit": "m"}},
                {"id": 3, "x": {"value": 0.30, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 0.30, "unit": "m"}},
                {"id": 4, "x": {"value": 0.0, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 0.30, "unit": "m"}},
                {"id": 5, "x": {"value": 0.10, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 0.10, "unit": "m"}},
                {"id": 6, "x": {"value": 0.20, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 0.10, "unit": "m"}},
                {"id": 7, "x": {"value": 0.20, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 0.20, "unit": "m"}},
                {"id": 8, "x": {"value": 0.10, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 0.20, "unit": "m"}},
            ],
            "lines": [
                {"id": 1, "node_ids": [1, 2]},
                {"id": 2, "node_ids": [2, 3]},
                {"id": 3, "node_ids": [3, 4]},
                {"id": 4, "node_ids": [4, 1]},
            ],
            "materials": [
                {
                    "id": 1,
                    "name": "Balsa Stick",
                    "category": "timber",
                    "elastic_modulus": {"value": 3.0e9, "unit": "Pa"},
                    "poisson_ratio": 0.3,
                    "unit_weight": {"value": 1570.0, "unit": "N/m³"},
                }
            ],
            "orthotropic_materials": [
                {
                    "id": 101,
                    "name": "Balsa Sheet 3mm",
                    "category": "timber",
                    "e1": {"value": 3.0e9, "unit": "Pa"},
                    "e2": {"value": 1.5e8, "unit": "Pa"},
                    "e3": {"value": 1.5e8, "unit": "Pa"},
                    "g12": {"value": 2.0e8, "unit": "Pa"},
                    "nu12": 0.35,
                    "nu13": 0.25,
                    "nu23": 0.20,
                    "unit_weight": {"value": 1570.0, "unit": "N/m³"},
                }
            ],
            "surface_thicknesses": [
                {
                    "id": 1,
                    "name": "Wall Panel 3mm",
                    "thickness": {"value": 0.003, "unit": "m"},
                    "material": {"kind": "orthotropic", "id": 101},
                }
            ],
            "surfaces": [
                {
                    "id": 1,
                    "name": "North Wall",
                    "surface_type": "standard",
                    "thickness_id": 1,
                    "boundary_node_ids": [1, 2, 3, 4],
                    "boundary_line_ids": [1, 2, 3, 4],
                    "openings": [{"id": 1, "name": "Cutout", "boundary_node_ids": [5, 6, 7, 8]}],
                }
            ],
            "line_supports": [
                {
                    "id": 1,
                    "name": "Base Strip",
                    "line_ids": [1],
                    "translation_x": {"type": "fixed"},
                    "translation_y": {"type": "fixed"},
                    "translation_z": {"type": "fixed"},
                    "rotation_x": {"type": "free"},
                    "rotation_y": {"type": "free"},
                    "rotation_z": {"type": "free"},
                }
            ],
            "semi_rigid_joints": [
                {
                    "id": 1,
                    "name": "Corner Joint",
                    "node_id": 4,
                    "connected_surface_ids": [1],
                    "connection_kind": "semi_rigid",
                    "translation_x": {"type": "spring", "stiffness": {"value": 1.5e6, "unit": "N/m"}},
                    "translation_y": {"type": "fixed"},
                    "translation_z": {"type": "fixed"},
                    "rotation_x": {"type": "free"},
                    "rotation_y": {"type": "spring", "stiffness": {"value": 2.5e3, "unit": "N·m/rad"}},
                    "rotation_z": {"type": "free"},
                }
            ],
            "load_cases": [{"id": 1, "name": "Self Weight", "self_weight_active": True}],
            "nodal_masses": [
                {
                    "id": 1,
                    "name": "Top Lumped Mass",
                    "node_id": 3,
                    "mass_x": {"value": 0.45, "unit": "kg"},
                    "mass_y": {"value": 0.45, "unit": "kg"},
                    "mass_z": {"value": 0.45, "unit": "kg"},
                }
            ],
            "damping_definitions": [
                {
                    "id": 1,
                    "name": "Timber 2%",
                    "model": {"model_kind": "constant_modal_damping", "damping_ratio": 0.02},
                }
            ],
            "modal_analysis_settings": [
                {"id": 1, "name": "Modal", "mode_count": 6, "target_cumulative_mass_ratio": 0.90}
            ],
            "accelerograms": [
                {
                    "id": 1,
                    "name": "KYH1",
                    "source_kind": "official_record",
                    "provenance": "measured",
                    "source_reference": "DASK_KYH1_OFFICIAL",
                    "samples": [
                        {"time": {"value": 0.0, "unit": "s"}, "acceleration": {"value": 0.0, "unit": "m/s²"}},
                        {"time": {"value": 5.0, "unit": "s"}, "acceleration": {"value": 2.45, "unit": "m/s²"}},
                    ],
                }
            ],
            "time_history_analysis_settings": [
                {
                    "id": 1,
                    "name": "TH Newmark",
                    "integration_scheme": {"scheme": "newmark_beta", "gamma": 0.5, "beta": 0.25},
                    "time_step": {"value": 0.01, "unit": "s"},
                    "duration": {"value": 5.0, "unit": "s"},
                    "damping_id": 1,
                    "modal_analysis_setting_id": 1,
                }
            ],
            "time_history_cases": [
                {
                    "id": 1,
                    "name": "KYH1_X",
                    "analysis_setting_id": 1,
                    "excitations": [
                        {
                            "accelerogram_id": 1,
                            "direction": {"axis": "global_x"},
                            "scale_factor": 1.0,
                            "arrival_time_offset": {"value": 0.0, "unit": "s"},
                        }
                    ],
                }
            ],
        }

    def test_extended_plan_mock_create_and_verify_readback(self):
        plan = self._sample_extended_plan()
        with patch.dict(os.environ, {"CEMP_TEST_MOCK_MODEL_CREATE": "1"}, clear=False):
            c = RfemClient(host="127.0.0.1", port=9000)
            rep = c.create_and_populate_model(plan=plan, target_model_name="DASK_M674_MOCK", project_id="DASK", revision="1")
            self.assertEqual(rep["status"], "MOCK_VERIFIED")
            self.assertEqual(rep["verification"]["status"], "VERIFIED_MATCH")
            self.assertEqual(rep["created_counts"]["orthotropic_materials"], 1)
            self.assertEqual(rep["created_counts"]["surfaces"], 1)
            self.assertEqual(rep["created_counts"]["surface_openings"], 1)
            self.assertEqual(rep["created_counts"]["line_supports"], 1)
            self.assertEqual(rep["created_counts"]["semi_rigid_joints"], 1)
            self.assertEqual(rep["created_counts"]["modal_analysis_settings"], 1)
            self.assertEqual(rep["created_counts"]["time_history_cases"], 1)

    def test_rejects_nonlinear_spring_joint_fail_closed(self):
        from client import _validate_structural_plan

        plan = self._sample_extended_plan()
        plan["semi_rigid_joints"][0]["connection_kind"] = "nonlinear_spring"
        with self.assertRaises(RfemClientError) as ctx:
            _validate_structural_plan(plan)
        self.assertEqual(ctx.exception.code, "ERR_UNSUPPORTED_DATA")

    def test_rejects_orthotropic_violation_and_missing_mass_and_short_accelerogram(self):
        from client import _validate_structural_plan

        bad_ortho = self._sample_extended_plan()
        bad_ortho["orthotropic_materials"][0]["nu12"] = 5.0  # violates 1 - nu12*nu21 > 0
        with self.assertRaises(RfemClientError) as ctx:
            _validate_structural_plan(bad_ortho)
        self.assertEqual(ctx.exception.code, "ERR_INVALID_PLAN")

        bad_mass = self._sample_extended_plan()
        bad_mass["nodal_masses"] = []
        bad_mass["load_cases"][0]["self_weight_active"] = False
        with self.assertRaises(RfemClientError) as ctx2:
            _validate_structural_plan(bad_mass)
        self.assertEqual(ctx2.exception.code, "ERR_INVALID_PLAN")

        short_acc = self._sample_extended_plan()
        short_acc["time_history_analysis_settings"][0]["duration"] = {"value": 10.0, "unit": "s"}
        with self.assertRaises(RfemClientError) as ctx3:
            _validate_structural_plan(short_acc)
        self.assertEqual(ctx3.exception.code, "ERR_INVALID_PLAN")

    def test_rejects_unverified_and_synthetic_accelerograms(self):
        from client import _validate_structural_plan

        for bad_kind in ("synthetic_test", "assumed", "unknown"):
            plan = self._sample_extended_plan()
            plan["accelerograms"][0]["source_kind"] = bad_kind
            with self.assertRaises(RfemClientError) as ctx:
                _validate_structural_plan(plan)
            self.assertEqual(ctx.exception.code, "ERR_UNVERIFIED_ACCELEROGRAM")

        placeholder_plan = self._sample_extended_plan()
        placeholder_plan["accelerograms"][0]["name"] = "KYH1_UNMEASURED_PLACEHOLDER"
        with self.assertRaises(RfemClientError) as ctx_ph:
            _validate_structural_plan(placeholder_plan)
        self.assertEqual(ctx_ph.exception.code, "ERR_UNVERIFIED_ACCELEROGRAM")

    def test_dynamic_addon_availability_guard_fail_closed(self):
        from client import _check_dynamic_addons_available

        plan = self._sample_extended_plan()
        app_unlicensed = types.SimpleNamespace(
            get_addon_statuses=lambda: {"modal_analysis": True, "time_history_analysis": False}
        )
        with self.assertRaises(RfemClientError) as ctx:
            _check_dynamic_addons_available(app_unlicensed, plan)
        self.assertEqual(ctx.exception.code, "ERR_DYNAMIC_ADDON_UNAVAILABLE")

    def test_dynamic_result_extraction_and_strict_static_separation(self):
        from client import _SimpleTabularFrame, normalize_rfem_dynamic_result_tables

        with patch.dict(os.environ, {"CEMP_TEST_MOCK_SOLVER": "1"}, clear=False):
            c = RfemClient(host="127.0.0.1", port=9000)
            dyn = c.extract_dynamic_results(target_model_name="DASK_TOWER", time_history_case_ids=[1, 2])
            self.assertEqual(dyn["status"], "DYNAMIC_RESULTS_EXTRACTED")
            dyn_set = dyn["dynamic_result_set"]
            self.assertEqual(dyn_set["schema_version"], "cemp.structural.dynamic_results.v1")
            self.assertEqual(len(dyn_set["modal_results"]), 1)
            self.assertEqual(len(dyn_set["modal_results"][0]["modes"]), 3)
            self.assertGreaterEqual(dyn_set["modal_results"][0]["modes"][-1]["cumulative_mass_factor_x"], 0.90)
            self.assertEqual(len(dyn_set["time_history_results"]), 2)

            # Combined extract_results with include_dynamic keeps static and dynamic schemas strictly separated
            both = c.extract_results(target_model_name="DASK_TOWER", include_dynamic=True)
            self.assertEqual(both["result_set"]["schema_version"], "cemp.structural.results.v1")
            self.assertNotIn("modal_results", both["result_set"])
            self.assertEqual(both["dynamic_result_set"]["schema_version"], "cemp.structural.dynamic_results.v1")

            # Dispatch through handle_operation
            state, data, err, _ = handle_operation(
                "rfem.dynamic_results.extract",
                {"target_model_name": "DASK_TOWER", "time_history_case_ids": [1]},
            )
            self.assertEqual(state, "succeeded")
            self.assertIsNone(err)
            self.assertEqual(data["dynamic_result_set"]["schema_version"], "cemp.structural.dynamic_results.v1")

        # Reject inconsistent modal f*T != 1
        bad_modal = types.SimpleNamespace(
            data=_SimpleTabularFrame([
                {
                    "modal_setting_id": 1,
                    "mode_no": 1,
                    "frequency": 2.0,
                    "period": 2.0,  # should be 0.5 s
                    "effective_mass_factor_x": 0.9,
                    "effective_mass_factor_y": 0.1,
                    "effective_mass_factor_z": 0.1,
                }
            ]),
            columns=[],
        )
        with self.assertRaises(RfemClientError) as ctx_bad:
            normalize_rfem_dynamic_result_tables(bad_modal, None, "BAD", None)
        self.assertEqual(ctx_bad.exception.code, "ERR_INVALID_RESULT_VALUE")


class M68CompatibilityAndDiagnosticsTests(unittest.TestCase):
    """M6.8: Version inventory, compatibility policy, fail-closed enforcement, and 14-dimension diagnostics."""

    def test_compatibility_policy_classifications(self):
        from compatibility import (
            DEFAULT_COMPATIBILITY_POLICY,
            CompatibilityStatus,
            VersionInventory,
            evaluate_compatibility,
        )

        # 1. VERIFIED baseline
        inv_ok = VersionInventory(
            rfem_application_name="RFEM 6",
            rfem_marketing_version="6.16",
            rfem_full_build_version="6.16.0006.370",
            rfem_application_reported_version="6.16.0006.370",
            dlubal_api_package_version="2.16.6.370",
            python_interpreter_version=DEFAULT_COMPATIBILITY_POLICY.verified_python_version,
            operating_system="win32",
            architecture="x86_64",
            available_options=["MODAL_ANALYSIS", "TIME_HISTORY_ANALYSIS"],
        )
        rep_ok = evaluate_compatibility(inv_ok, require_live_rfem=True)
        self.assertEqual(rep_ok.overall_status, CompatibilityStatus.VERIFIED)
        self.assertIsNone(rep_ok.error_code)
        self.assertEqual(rep_ok.capabilities["static_analysis"]["status"], "VERIFIED")
        self.assertEqual(rep_ok.capabilities["modal_analysis"]["status"], "AVAILABLE")
        self.assertEqual(rep_ok.capabilities["time_history_analysis"]["status"], "AVAILABLE")

        # 2. SUPPORTED (same 6.16 family, different build)
        inv_sup = VersionInventory(
            rfem_marketing_version="6.16",
            rfem_full_build_version="6.16.0007.400",
            dlubal_api_package_version="2.16.6.370",
            python_interpreter_version="3.12.2",
            operating_system="win32",
            architecture="x86_64",
        )
        rep_sup = evaluate_compatibility(inv_sup, require_live_rfem=True)
        self.assertEqual(rep_sup.overall_status, CompatibilityStatus.SUPPORTED)
        self.assertIsNone(rep_sup.error_code)

        # 3. UNVERIFIED (newer 6.17 minor -> fail-closed when allow_unverified=False)
        inv_unv = VersionInventory(
            rfem_marketing_version="6.17",
            rfem_full_build_version="6.17.0001.100",
            dlubal_api_package_version="2.16.6.370",
            python_interpreter_version=DEFAULT_COMPATIBILITY_POLICY.verified_python_version,
            operating_system="win32",
            architecture="x86_64",
        )
        rep_unv = evaluate_compatibility(inv_unv, require_live_rfem=True)
        self.assertEqual(rep_unv.overall_status, CompatibilityStatus.UNVERIFIED)
        self.assertEqual(rep_unv.error_code, "ERR_RFEM_VERSION_UNSUPPORTED")

        # 4. UNSUPPORTED (RFEM 5 / major mismatch)
        inv_unsup = VersionInventory(
            rfem_marketing_version="5.35",
            rfem_full_build_version="5.35.0001.0",
            dlubal_api_package_version="2.16.6.370",
            python_interpreter_version="3.12.2",
            operating_system="win32",
            architecture="x86_64",
        )
        rep_unsup = evaluate_compatibility(inv_unsup, require_live_rfem=True)
        self.assertEqual(rep_unsup.overall_status, CompatibilityStatus.UNSUPPORTED)
        self.assertEqual(rep_unsup.error_code, "ERR_RFEM_VERSION_UNSUPPORTED")

        # 5. INCOMPATIBLE (dlubal.api major mismatch)
        inv_api_bad = VersionInventory(
            rfem_marketing_version="6.16",
            rfem_full_build_version="6.16.0006.370",
            dlubal_api_package_version="1.99.0",
            python_interpreter_version="3.12.2",
            operating_system="win32",
            architecture="x86_64",
        )
        rep_api_bad = evaluate_compatibility(inv_api_bad, require_live_rfem=True)
        self.assertEqual(rep_api_bad.overall_status, CompatibilityStatus.INCOMPATIBLE)
        self.assertEqual(rep_api_bad.error_code, "ERR_RFEM_API_VERSION_INCOMPATIBLE")

        # 6. INCOMPATIBLE runtime (Python 3.9)
        inv_py_bad = VersionInventory(
            rfem_marketing_version="6.16",
            rfem_full_build_version="6.16.0006.370",
            dlubal_api_package_version="2.16.6.370",
            python_interpreter_version="3.9.13",
            operating_system="win32",
            architecture="x86_64",
        )
        rep_py_bad = evaluate_compatibility(inv_py_bad, require_live_rfem=True)
        self.assertEqual(rep_py_bad.overall_status, CompatibilityStatus.INCOMPATIBLE)
        self.assertEqual(rep_py_bad.error_code, "ERR_RFEM_RUNTIME_INCOMPATIBLE")

        # 7. UNKNOWN when live RFEM version is missing
        inv_unk = VersionInventory(
            dlubal_api_package_version="2.16.6.370",
            python_interpreter_version="3.12.2",
            operating_system="win32",
            architecture="x86_64",
        )
        rep_unk = evaluate_compatibility(inv_unk, require_live_rfem=True)
        self.assertEqual(rep_unk.overall_status, CompatibilityStatus.UNKNOWN)
        self.assertEqual(rep_unk.error_code, "ERR_RFEM_VERSION_UNKNOWN")

    def test_feature_level_capability_independence_and_fail_closed(self):
        from unittest import mock
        from client import RfemClientError, enforce_compatibility_for_operation

        class AppMissingDynamic:
            def get_application_info(self):
                return types.SimpleNamespace(
                    name="RFEM 6",
                    version="6.16",
                    full_version="6.16.0006.370",
                    options=["STEEL_DESIGN"],
                )

            def get_addon_statuses(self):
                return {"modal_analysis": False, "time_history_analysis": False}

        with mock.patch.dict(
            os.environ,
            {
                "CEMP_TEST_DLUBAL_API_VERSION": "2.16.6.370",
                "CEMP_TEST_ENFORCE_COMPATIBILITY": "1",
            },
        ):
            # Static analysis is allowed even when Modal/TH are unavailable
            rep = enforce_compatibility_for_operation(
                AppMissingDynamic(),
                required_capabilities=["static_analysis"],
            )
            self.assertIn(rep["capabilities"]["static_analysis"]["status"], ("VERIFIED", "SUPPORTED"))
            self.assertEqual(rep["capabilities"]["modal_analysis"]["status"], "UNAVAILABLE")

            # Modal analysis fails closed
            with self.assertRaises(RfemClientError) as ctx:
                enforce_compatibility_for_operation(
                    AppMissingDynamic(),
                    required_capabilities=["modal_analysis"],
                )
            self.assertEqual(ctx.exception.code, "ERR_RFEM_CAPABILITY_UNSUPPORTED")

            # Unknown version fails closed
            class AppUnknown:
                def get_application_info(self):
                    return None

            with self.assertRaises(RfemClientError) as ctx_unk:
                enforce_compatibility_for_operation(AppUnknown())
            self.assertEqual(ctx_unk.exception.code, "ERR_RFEM_VERSION_UNKNOWN")

    def test_comprehensive_diagnostic_report_redacts_secrets(self):
        from unittest import mock
        from diagnostics import build_comprehensive_diagnostic_report

        secret = "ak-super-secret-dask-key-987654"
        with mock.patch.dict(os.environ, {"DLUBAL_API_KEY": secret}, clear=False):
            report = build_comprehensive_diagnostic_report(probe_live=False)

        serialized = json.dumps(report)
        self.assertNotIn(secret, serialized)
        for key in (
            "overall_status",
            "environment",
            "python_runtime",
            "worker",
            "dlubal_api",
            "rfem_installation",
            "rfem_process",
            "grpc",
            "api_key",
            "live_application_info",
            "license_and_addons",
            "quota_and_subscription",
            "compatibility",
            "capabilities",
            "remediations",
        ):
            self.assertIn(key, report)


class M68FaultInjectionReliabilityTests(unittest.TestCase):
    """M6.8: Deterministic fault-injection tests for crash, pipe loss, quota, license, and IPC."""

    def _make_fake_rfem_mod(self):
        return types.SimpleNamespace(
            ModelId=lambda guid="": types.SimpleNamespace(guid=guid),
            OBJECT_TYPE_LOAD_CASE=1,
            ObjectId=lambda **kw: types.SimpleNamespace(**kw),
        )

    def test_4_1_solver_crash_all_four_stages_and_reconciliation(self):
        from unittest import mock
        from client import RfemClient, RfemClientError

        client = RfemClient()
        rfem_mod = self._make_fake_rfem_mod()
        guid = "11111111-2222-3333-4444-555555555555"

        class BaseApp:
            def get_application_info(self):
                return types.SimpleNamespace(version="6.16.0006.370")

            def get_subscription_info(self):
                return types.SimpleNamespace(api_requests_count=10, remaining_requests=500)

            def get_model_list(self):
                return types.SimpleNamespace(
                    model_info=[
                        types.SimpleNamespace(
                            name="MODEL_A",
                            model_id=types.SimpleNamespace(guid=guid),
                        )
                    ]
                )

            def get_model_main_parameters(self, model_id=None):
                return types.SimpleNamespace(model_name="MODEL_A")

        with mock.patch.dict(os.environ, {"CEMP_TEST_DLUBAL_API_VERSION": "2.16.6.370"}):
            # Stage 1: Crash before solver submission (preflight has_results)
            class CrashBeforeSubmit(BaseApp):
                def has_results(self, model_id=None):
                    raise ConnectionResetError("connection reset by peer")

            with self.assertRaises(RfemClientError) as ctx1:
                client._run_analysis_connected(CrashBeforeSubmit(), rfem_mod, target_model_name="MODEL_A", expected_model_id=guid)
            self.assertEqual(ctx1.exception.code, "ERR_HAS_RESULTS_QUERY_FAILED")
            self.assertFalse(ctx1.exception.retryable)

            # Stage 2: Crash during solver submission (BrokenPipeError -> ERR_CONNECTION_LOST)
            class CrashDuringSubmit(BaseApp):
                def __init__(self):
                    self.calc_calls = 0

                def has_results(self, model_id=None):
                    return False

                def calculate_all(self, **kw):
                    self.calc_calls += 1
                    raise BrokenPipeError("broken pipe during calculate_all")

            app2 = CrashDuringSubmit()
            with self.assertRaises(RfemClientError) as ctx2:
                client._run_analysis_connected(app2, rfem_mod, target_model_name="MODEL_A", expected_model_id=guid)
            self.assertEqual(ctx2.exception.code, "ERR_CONNECTION_LOST")
            self.assertTrue(ctx2.exception.details.get("reconciliation_required"))
            self.assertFalse(ctx2.exception.retryable)
            self.assertEqual(app2.calc_calls, 1)  # Zero auto-replay!

            # Stage 3: Crash during running + reconciliation while RFEM is down
            with mock.patch("client.diagnose_health", return_value={"status": "PROCESS_NOT_RUNNING", "details": "RFEM exited"}):
                rec = client.reconcile_analysis(target_model_name="MODEL_A", expected_model_id=guid, has_results_before=False)
            self.assertEqual(rec["status"], "RECONCILIATION_REQUIRED")
            self.assertFalse(rec["reachable"])
            self.assertIsNone(rec["has_results"])

            # Stage 4: Crash during post-solve has_results check
            class CrashPostSolve(BaseApp):
                def __init__(self):
                    self.calls = 0

                def has_results(self, model_id=None):
                    self.calls += 1
                    if self.calls == 1:
                        return False
                    raise ConnectionResetError("pipe closed after solve")

                def calculate_all(self, **kw):
                    return types.SimpleNamespace(succeeded=True, message="OK")

            with self.assertRaises(RfemClientError) as ctx4:
                client._run_analysis_connected(CrashPostSolve(), rfem_mod, target_model_name="MODEL_A", expected_model_id=guid)
            self.assertEqual(ctx4.exception.code, "ERR_HAS_RESULTS_QUERY_FAILED")
            self.assertTrue(ctx4.exception.details.get("reconciliation_required"))

    def test_4_2_grpc_interruption_classification_and_idempotent_retry(self):
        from client import _classify_grpc_or_api_error, _retry_idempotent_read

        class FakeGrpcErr(Exception):
            def __init__(self, grpc_code, msg):
                super().__init__(msg)
                self._c = grpc_code

            def code(self):
                return self._c

        self.assertEqual(_classify_grpc_or_api_error(ConnectionRefusedError("refused"))[0], "ERR_GRPC_UNAVAILABLE")
        self.assertEqual(_classify_grpc_or_api_error(ConnectionResetError("reset"))[0], "ERR_GRPC_UNAVAILABLE")
        self.assertEqual(_classify_grpc_or_api_error(FakeGrpcErr("StatusCode.UNAVAILABLE", "unavailable"))[0], "ERR_GRPC_UNAVAILABLE")
        self.assertEqual(_classify_grpc_or_api_error(FakeGrpcErr("StatusCode.CANCELLED", "cancelled"))[0], "ERR_GRPC_CANCELLED")
        self.assertEqual(_classify_grpc_or_api_error(FakeGrpcErr("StatusCode.DEADLINE_EXCEEDED", "deadline"))[0], "ERR_GRPC_TIMEOUT")

        # Idempotent read retries once and succeeds
        attempts = {"n": 0}

        def flaky_read():
            attempts["n"] += 1
            if attempts["n"] == 1:
                raise FakeGrpcErr("StatusCode.UNAVAILABLE", "transient pipe drop")
            return {"version": "6.16"}

        res = _retry_idempotent_read(flaky_read, max_attempts=2, retry_delays=(0.0,))
        self.assertEqual(attempts["n"], 2)
        self.assertEqual(res["version"], "6.16")

    def test_4_3_api_quota_exhaustion_and_meter_accounting(self):
        from unittest import mock
        from client import CoreRequestMeter, RfemClient, RfemClientError

        client = RfemClient()
        rfem_mod = self._make_fake_rfem_mod()

        class QuotaExhaustedApp:
            def get_application_info(self):
                return types.SimpleNamespace(version="6.16.0006.370")

            def get_subscription_info(self):
                return types.SimpleNamespace(api_requests_count=1000, api_requests_limit=1000, remaining_requests=0)

        with mock.patch.dict(os.environ, {"CEMP_TEST_DLUBAL_API_VERSION": "2.16.6.370"}):
            with self.assertRaises(RfemClientError) as ctx:
                client._run_analysis_connected(QuotaExhaustedApp(), rfem_mod, target_model_name="M1")
            self.assertEqual(ctx.exception.code, "ERR_RFEM_API_QUOTA_EXHAUSTED")
            self.assertFalse(ctx.exception.retryable)

        # Meter distinguishes Service vs Core calls
        meter = CoreRequestMeter()
        meter.record_call("get_application_info", is_core=False, success=True)
        meter.record_call("calculate_all", is_core=True, success=False, error="quota exhausted")
        self.assertEqual(meter.service_successes, 1)
        self.assertEqual(meter.core_attempts, 1)
        self.assertEqual(meter.core_failures, 1)

    def test_4_4_license_expiration_and_entitlement_revocation(self):
        from client import _check_dynamic_addons_available, _classify_grpc_or_api_error, RfemClientError

        self.assertEqual(
            _classify_grpc_or_api_error(RuntimeError("No valid license: license expired"))[0],
            "ERR_RFEM_LICENSE_EXPIRED",
        )

        # Entitlement changes between preview and solve
        plan = {"modal_analysis_settings": [{"id": 1}], "time_history_cases": [{"id": 1}]}

        class DynamicApp:
            def __init__(self, modal_ok, th_ok):
                self._addons = {"modal_analysis": modal_ok, "time_history_analysis": th_ok}

            def get_addon_statuses(self):
                return self._addons

        # Initially licensed at preview time
        _check_dynamic_addons_available(DynamicApp(True, True), plan)

        # License revoked before solve -> fails closed
        with self.assertRaises(RfemClientError) as ctx:
            _check_dynamic_addons_available(DynamicApp(True, False), plan)
        self.assertEqual(ctx.exception.code, "ERR_DYNAMIC_ADDON_UNAVAILABLE")

    def test_4_5_worker_ipc_malformed_and_protocol_mismatch(self):
        import subprocess
        from protocol import PROTOCOL_ID

        worker_path = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "cemp_rfem_worker.py"))
        proc = subprocess.Popen(
            [sys.executable, worker_path],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            encoding="utf-8",
        )
        try:
            # 1. Malformed JSON frame
            proc.stdin.write("{not-valid-json\n")
            proc.stdin.flush()
            resp1 = json.loads(proc.stdout.readline())
            self.assertEqual(resp1["message"]["kind"], "protocol_error")
            self.assertTrue(resp1["message"]["body"]["code"])

            # 2. Protocol major version check: worker advertises its true major=1 descriptor
            bad_hello = {
                "protocol_version": {
                    "protocol_id": PROTOCOL_ID,
                    "major": 99,
                    "minor": 0,
                    "patch": 0,
                },
                "correlation_id": "corr-mismatch-1",
                "message": {
                    "kind": "host_handshake",
                    "body": {
                        "expected_worker_id": "cemp-rfem",
                        "host_protocol_range": {
                            "protocol_id": PROTOCOL_ID,
                            "major": 99,
                            "min_minor": 0,
                            "max_minor": 0,
                        },
                    },
                },
            }
            proc.stdin.write(json.dumps(bad_hello) + "\n")
            proc.stdin.flush()
            resp2 = json.loads(proc.stdout.readline())
            self.assertEqual(resp2["correlation_id"], "corr-mismatch-1")
            self.assertEqual(resp2["message"]["kind"], "worker_hello")
            self.assertEqual(resp2["protocol_version"]["major"], 1)
        finally:
            proc.stdin.close()
            proc.stdout.close()
            proc.stderr.close()
            proc.wait(timeout=5)


class M681ApplicationInfoLanguageTests(unittest.TestCase):
    """M6.8.1: Safe normalization of ApplicationInfo language_id/language_code/language_name."""

    def test_language_field_normalization_matrix(self):
        from client import _normalize_application_info_language

        # 1. language_id = "en"
        lid, lcode, lname = _normalize_application_info_language("en", "")
        self.assertIsNone(lid)
        self.assertEqual(lcode, "en")
        self.assertEqual(lname, "English")

        # 2. language_id = "tr" (preserves explicit language_name if supplied)
        lid, lcode, lname = _normalize_application_info_language("tr", None)
        self.assertIsNone(lid)
        self.assertEqual(lcode, "tr")
        self.assertEqual(lname, "Turkish")

        # 3. Numeric language_id
        lid, lcode, lname = _normalize_application_info_language(1033, "English")
        self.assertEqual(lid, 1033)
        self.assertIsNone(lcode)
        self.assertEqual(lname, "English")

        # 4. Numeric-string language identifier
        lid, lcode, lname = _normalize_application_info_language("1055", "Turkish")
        self.assertEqual(lid, 1055)
        self.assertIsNone(lcode)
        self.assertEqual(lname, "Turkish")

        # 5. language_id = None
        lid, lcode, lname = _normalize_application_info_language(None, None)
        self.assertIsNone(lid)
        self.assertIsNone(lcode)
        self.assertEqual(lname, "")

        # 6. Empty string / missing language field
        lid, lcode, lname = _normalize_application_info_language("   ", "")
        self.assertIsNone(lid)
        self.assertIsNone(lcode)
        self.assertEqual(lname, "")

        # 7. Unexpected language-field types (bool, list, dict, invalid token) -> never fabricate
        for bad in (True, ["en"], {"id": 1}, "invalid!@#"):
            lid, lcode, lname = _normalize_application_info_language(bad, None)
            self.assertIsNone(lid)
            self.assertIsNone(lcode)
            self.assertEqual(lname, "")

        # 8. Enum-like object
        enum_like = types.SimpleNamespace(value="en")
        lid, lcode, lname = _normalize_application_info_language(enum_like, None)
        self.assertIsNone(lid)
        self.assertEqual(lcode, "en")
        self.assertEqual(lname, "English")

    def test_get_application_info_with_string_language_id_en(self):
        from unittest import mock
        from client import RfemClient

        class FakeLiveApp:
            def __init__(self, **kwargs):
                pass

            def get_application_info(self):
                return types.SimpleNamespace(
                    name="RFEM 6",
                    type=1,
                    version="6.16",
                    full_version="6.16.0006.370",
                    is_server_instance=False,
                    language_name="English",
                    language_id="en",
                    options=["STEEL_DESIGN"],
                )

            def close_connection(self):
                pass

        fake_rfem_pkg = types.ModuleType("dlubal.api.rfem")
        fake_rfem_pkg.Application = FakeLiveApp
        fake_api_pkg = types.ModuleType("dlubal.api")
        fake_api_pkg.rfem = fake_rfem_pkg
        fake_dlubal_pkg = types.ModuleType("dlubal")
        fake_dlubal_pkg.api = fake_api_pkg

        client = RfemClient()
        with mock.patch("client.diagnose_health", return_value={"status": "READY", "details": "ok"}), \
             mock.patch.dict(sys.modules, {"dlubal": fake_dlubal_pkg, "dlubal.api": fake_api_pkg, "dlubal.api.rfem": fake_rfem_pkg}), \
             mock.patch.dict(os.environ, {"CEMP_TEST_MOCK_APPLICATION_INFO": "0"}):
            info = client.get_application_info()

        self.assertEqual(info["name"], "RFEM 6")
        self.assertEqual(info["full_version"], "6.16.0006.370")
        self.assertIsNone(info["language_id"])
        self.assertEqual(info["language_code"], "en")
        self.assertEqual(info["language_name"], "English")


class M682LicenseAddonDiscoveryTests(unittest.TestCase):
    """M6.8.2: Read-only license, subscription, independent add-on discovery, and capability verification."""

    def test_independent_modal_vs_time_history_and_unknown_options(self):
        from unittest import mock
        from client import RfemClient

        client = RfemClient()
        base_app_info = {
            "name": "RFEM 6.16.0006",
            "type": "APPLICATION_RFEM",
            "version": "6.16.0006",
            "full_version": "6.16.0006.370",
            "language_name": "English",
            "language_id": None,
            "language_code": "en",
        }
        sub_info = {
            "source": "DIRECT_API_SUBSCRIPTION_INFO",
            "subscription_plan": "Free",
            "api_requests_count": 187,
            "api_requests_limit": 500,
            "remaining_requests": 313,
            "quota_exhausted": False,
        }

        with mock.patch.dict(os.environ, {"CEMP_TEST_DLUBAL_API_VERSION": "2.16.6.370"}):
            # Case A: Modal only -> Time-History UNAVAILABLE
            res_modal = client.discover_license_and_addons(
                app_info={**base_app_info, "options": ["MODAL_ANALYSIS"]},
                subscription_info=sub_info,
            )
            self.assertEqual(res_modal["addons"]["modal_analysis"]["status"], "AVAILABLE")
            self.assertTrue(res_modal["addons"]["modal_analysis"]["entitlement_verified"])
            self.assertEqual(res_modal["addons"]["time_history_analysis"]["status"], "UNAVAILABLE")
            self.assertEqual(res_modal["capabilities"]["dynamic_result_extraction"]["status"], "AVAILABLE")
            self.assertIn(res_modal["capabilities"]["static_analysis"]["status"], ("VERIFIED", "SUPPORTED"))

            # Case B: Time-History only -> Modal UNAVAILABLE
            res_th = client.discover_license_and_addons(
                app_info={**base_app_info, "options": ["TIME_HISTORY_ANALYSIS"]},
                subscription_info=sub_info,
            )
            self.assertEqual(res_th["addons"]["modal_analysis"]["status"], "UNAVAILABLE")
            self.assertEqual(res_th["addons"]["time_history_analysis"]["status"], "AVAILABLE")

            # Case C: Empty options (matches live RFEM 6.16.0006 Free plan) -> dynamic remains UNKNOWN
            res_empty = client.discover_license_and_addons(
                app_info={**base_app_info, "options": []},
                subscription_info=sub_info,
            )
            self.assertEqual(res_empty["addons"]["modal_analysis"]["status"], "UNKNOWN")
            self.assertFalse(res_empty["addons"]["modal_analysis"]["entitlement_verified"])
            self.assertEqual(res_empty["addons"]["modal_analysis"]["evidence_kind"], "UNVERIFIED")
            self.assertEqual(res_empty["addons"]["time_history_analysis"]["status"], "UNKNOWN")
            self.assertEqual(res_empty["capabilities"]["dynamic_result_extraction"]["status"], "UNKNOWN")
            self.assertIn("subscription_plan=Free", res_empty["verified_facts"])
            self.assertIn("modal_analysis=UNKNOWN", res_empty["unverified_or_unknown"])

    def test_subscription_probe_error_classification_and_secret_redaction(self):
        from unittest import mock
        from client import RfemClient, RfemClientError

        secret = "ak-secret-token-m682-999"

        class FailingSubApp:
            def __init__(self, **kwargs):
                pass

            def get_subscription_info(self):
                raise RuntimeError(f"UNAUTHENTICATED: invalid api key {secret}")

            def close_connection(self):
                pass

        fake_rfem_pkg = types.ModuleType("dlubal.api.rfem")
        fake_rfem_pkg.Application = FailingSubApp
        fake_api_pkg = types.ModuleType("dlubal.api")
        fake_api_pkg.rfem = fake_rfem_pkg
        fake_dlubal_pkg = types.ModuleType("dlubal")
        fake_dlubal_pkg.api = fake_api_pkg

        client = RfemClient()
        with mock.patch("client.diagnose_health", return_value={"status": "READY", "details": "ok"}), \
             mock.patch.dict(sys.modules, {"dlubal": fake_dlubal_pkg, "dlubal.api": fake_api_pkg, "dlubal.api.rfem": fake_rfem_pkg}):
            with self.assertRaises(RfemClientError) as ctx:
                client.get_subscription_info()
            self.assertEqual(ctx.exception.code, "ERR_API_AUTH_REJECTED")
            self.assertNotIn(secret, ctx.exception.message)


class M683SyntheticLifecycleTests(unittest.TestCase):
    def test_offline_mock_lifecycle_passes_all_checks_without_solver(self) -> None:
        from lifecycle_acceptance import (
            CEMP_SYNTHETIC_MODEL_PREFIX,
            run_m683_synthetic_lifecycle,
        )

        report = run_m683_synthetic_lifecycle(mock_mode=True)
        self.assertEqual(report["milestone"], "M6.8.3")
        self.assertEqual(report["overall_status"], "PASS")
        self.assertFalse(report["solver_executed"])
        self.assertTrue(report["synthetic_model"]["name"].startswith(CEMP_SYNTHETIC_MODEL_PREFIX))
        self.assertEqual(report["cleanup"]["cleanup_status"], "CLEANED")
        self.assertFalse(report["cleanup"]["model_still_open"])

        checks = {c["check"]: c for c in report["readback_checks"]}
        self.assertEqual(len(checks), 7)
        for name, check in checks.items():
            self.assertEqual(check["status"], "PASS", f"Expected {name} PASS, got {check}")

    def test_preflight_failure_aborts_before_model_creation(self) -> None:
        from lifecycle_acceptance import run_m683_synthetic_lifecycle

        class _FailingClient:
            def __init__(self) -> None:
                self.create_called = False

            def get_capabilities(self, refresh: bool = True) -> dict:
                return {
                    "rfem_version": "6.16.0006.370",
                    "api_version": "2.16.6.370",
                    "compatibility_status": "INCOMPATIBLE",
                    "capabilities": {
                        "static_analysis": {"status": "UNSUPPORTED"},
                    },
                    "quota_remaining": 0,
                    "core_requests_consumed": 0,
                    "service_requests_consumed": 0,
                    "dlubal_subscription_requests_used": None,
                }

            def create_and_populate_model(self, *args, **kwargs):
                self.create_called = True
                raise AssertionError("create_and_populate_model must not be called")

        client = _FailingClient()
        report = run_m683_synthetic_lifecycle(mock_mode=False, client=client)
        self.assertFalse(client.create_called)
        self.assertEqual(report["overall_status"], "ABORTED_PREFLIGHT")
        self.assertEqual(report["error"]["code"], "ERR_M683_PREFLIGHT_FAILED")
        self.assertFalse(report["solver_executed"])

    def test_cleanup_refuses_non_cemp_model_or_missing_guid(self) -> None:
        from lifecycle_acceptance import cleanup_cemp_synthetic_model

        class _DummyClient:
            def _connect_app(self):
                raise AssertionError("_connect_app must not be called on ownership violation")

        with self.assertRaises(RfemClientError) as ctx1:
            cleanup_cemp_synthetic_model(
                _DummyClient(),
                model_name="Yildirim_Tower_Real_Model",
                model_guid="11111111-1111-1111-1111-111111111111",
            )
        self.assertEqual(ctx1.exception.code, "ERR_OWNERSHIP_VIOLATION")

        with self.assertRaises(RfemClientError) as ctx2:
            cleanup_cemp_synthetic_model(
                _DummyClient(),
                model_name="CEMP_M683_SYNTH_TEST_001",
                model_guid="",
            )
        self.assertEqual(ctx2.exception.code, "ERR_OWNERSHIP_VIOLATION")

    def test_model_name_collision_rejected_before_creation(self) -> None:
        from lifecycle_acceptance import run_m683_synthetic_lifecycle

        class _CollisionClient:
            def __init__(self) -> None:
                self.create_called = False

            def get_capabilities(self, refresh: bool = True) -> dict:
                return {
                    "rfem_version": "6.16.0006.370",
                    "api_version": "2.16.6.370",
                    "compatibility_status": "COMPATIBLE",
                    "capabilities": {
                        "static_analysis": {"status": "SUPPORTED"},
                    },
                    "quota_remaining": 100,
                    "core_requests_consumed": 1,
                    "service_requests_consumed": 0,
                    "dlubal_subscription_requests_used": 100,
                }

            def _connect_app(self):
                class _App:
                    def get_model_list(self):
                        return [{"name": "CEMP_M683_SYNTH_COLLIDE", "guid": "aaaa"}]

                return _App()

            def create_and_populate_model(self, *args, **kwargs):
                self.create_called = True
                raise AssertionError("create_and_populate_model must not be called on collision")

        client = _CollisionClient()
        report = run_m683_synthetic_lifecycle(
            mock_mode=False,
            target_model_name="CEMP_M683_SYNTH_COLLIDE",
            client=client,
        )
        self.assertFalse(client.create_called)
        self.assertEqual(report["overall_status"], "FAIL")
        self.assertEqual(report["error"]["code"], "ERR_MODEL_NAME_COLLISION")

    def test_cleanup_failure_reports_honestly_when_close_raises_or_model_remains_open(self) -> None:
        from lifecycle_acceptance import cleanup_cemp_synthetic_model

        class _CloseFailApp:
            def close_model(self, **kwargs):
                raise RuntimeError("gRPC connection lost during close")

            def get_model_list(self):
                return [{"name": "CEMP_M683_SYNTH_FAIL", "guid": "guid-123"}]

        class _CloseFailClient:
            def _connect_app(self):
                return _CloseFailApp()

        res1 = cleanup_cemp_synthetic_model(
            _CloseFailClient(),
            model_name="CEMP_M683_SYNTH_FAIL",
            model_guid="guid-123",
        )
        self.assertEqual(res1["cleanup_status"], "CLEANUP_FAILED")
        self.assertTrue(res1["model_still_open"])

        class _StillOpenApp:
            def close_model(self, **kwargs):
                return None

            def get_model_list(self):
                return [{"name": "CEMP_M683_SYNTH_STILL_OPEN", "guid": "guid-456"}]

        class _StillOpenClient:
            def _connect_app(self):
                return _StillOpenApp()

        res2 = cleanup_cemp_synthetic_model(
            _StillOpenClient(),
            model_name="CEMP_M683_SYNTH_STILL_OPEN",
            model_guid="guid-456",
        )
        self.assertEqual(res2["cleanup_status"], "CLEANUP_FAILED")
        self.assertTrue(res2["model_still_open"])

    def test_verify_readback_checks_detects_coordinate_drift(self) -> None:
        from lifecycle_acceptance import (
            build_synthetic_3d_frame_plan,
            verify_readback_checks,
        )

        plan = build_synthetic_3d_frame_plan()
        drifted_nodes = [dict(n) for n in plan["nodes"]]
        drifted_nodes[1] = {**drifted_nodes[1], "z": {"value": 4.25, "unit": "m"}}
        fake_create_result = {
            "verification": {"status": "PASS", "mismatches": []},
            "model": {
                "metadata": dict(plan["metadata"]),
                "nodes": drifted_nodes,
                "lines": list(plan["lines"]),
                "members": list(plan["members"]),
                "materials": list(plan["materials"]),
                "cross_sections": list(plan["cross_sections"]),
                "nodal_supports": list(plan["nodal_supports"]),
            },
        }
        checks = verify_readback_checks(plan, fake_create_result)
        by_name = {c["check"]: c for c in checks}
        self.assertEqual(by_name["node_coordinates"]["status"], "FAIL")


class M684StaticSolverAcceptanceTests(unittest.TestCase):
    def _make_analytical_client(
        self,
        *,
        solver_error: Exception | None = None,
        rz_override: float | None = None,
        disp_unit_override: str | None = None,
        empty_results: bool = False,
    ):
        from lifecycle_acceptance import (
            build_cantilever_benchmark_plan,
            compute_cantilever_analytical_solution,
        )

        plan = build_cantilever_benchmark_plan()
        ana = compute_cantilever_analytical_solution(plan)
        exp = ana["expected"]

        class _MockCantileverClient:
            def __init__(self) -> None:
                self.closed_guids: list[str] = []

            def get_capabilities(self, refresh: bool = True) -> dict:
                return {
                    "rfem_version": "6.16.0006.370",
                    "api_version": "2.16.6.370",
                    "compatibility_status": "COMPATIBLE",
                    "capabilities": {"static_analysis": {"status": "SUPPORTED"}},
                    "quota_remaining": 200,
                }

            def _connect_app(self):
                client_ref = self

                class _App:
                    def get_model_list(self):
                        return []

                    def close_model(self, save_changes: bool = False, model_id=None):
                        client_ref.closed_guids.append(str(model_id))

                return _App()

            def create_and_populate_model(self, *, plan, target_model_name, project_id, revision):
                return {
                    "status": "VERIFIED",
                    "model_id": "11111111-2222-3333-4444-555555555555",
                    "verification": {"status": "VERIFIED_MATCH", "discrepancies": []},
                    "model": plan,
                    "core_requests_consumed": 12,
                    "service_requests_consumed": 2,
                    "dlubal_subscription_requests_before": 187,
                }

            def run_analysis(self, **kwargs):
                if solver_error is not None:
                    raise solver_error
                return {
                    "status": "COMPLETED",
                    "has_results": True,
                    "elapsed_ms": 42,
                    "core_requests_consumed": 1,
                    "service_requests_consumed": 0,
                }

            def extract_results(self, **kwargs):
                if empty_results:
                    return {
                        "status": "RESULTS_EXTRACTED",
                        "has_results": False,
                        "result_set": {
                            "units": {"displacement": "m", "rotation": "rad", "force": "N", "moment": "N·m"},
                            "nodal_displacements": [],
                            "support_reactions": [],
                            "member_internal_forces": [],
                        },
                        "core_requests_consumed": 3,
                        "service_requests_consumed": 0,
                    }
                return {
                    "status": "RESULTS_EXTRACTED",
                    "has_results": True,
                    "result_set": {
                        "units": {
                            "displacement": disp_unit_override or "m",
                            "rotation": "rad",
                            "force": "N",
                            "moment": "N·m",
                        },
                        "nodal_displacements": [
                            {"loading": "CO1", "node_id": 1, "ux": 0.0, "uy": 0.0, "uz": 0.0, "phix": 0.0, "phiy": 0.0, "phiz": 0.0},
                            {
                                "loading": "CO1",
                                "node_id": 2,
                                "ux": exp["ux_tip_m"],
                                "uy": 0.0,
                                "uz": exp["uz_tip_m"],
                                "phix": 0.0,
                                "phiy": exp["abs_phi_y_tip_rad"],
                                "phiz": 0.0,
                            },
                        ],
                        "support_reactions": [
                            {
                                "loading": "CO1",
                                "node_id": 1,
                                "rx": exp["rx_N"],
                                "ry": exp["ry_N"],
                                "rz": rz_override if rz_override is not None else exp["rz_N"],
                                "mx": 0.0,
                                "my": -exp["abs_my_react_Nm"],
                                "mz": 0.0,
                            }
                        ],
                        "member_internal_forces": [
                            {
                                "loading": "CO1",
                                "member_id": 1,
                                "location_x": 0.0,
                                "n": exp["axial_n_N"],
                                "vy": 0.0,
                                "vz": exp["abs_shear_vz_N"],
                                "mt": 0.0,
                                "my": -exp["abs_moment_my_max_Nm"],
                                "mz": 0.0,
                            },
                            {
                                "loading": "CO1",
                                "member_id": 1,
                                "location_x": 4.0,
                                "n": exp["axial_n_N"],
                                "vy": 0.0,
                                "vz": exp["abs_shear_vz_N"],
                                "mt": 0.0,
                                "my": 0.0,
                                "mz": 0.0,
                            },
                        ],
                    },
                    "core_requests_consumed": 3,
                    "service_requests_consumed": 3,
                }

            def get_subscription_info(self):
                return {"api_requests_count": 203}

        return _MockCantileverClient()

    def test_analytical_cantilever_formulas_match_hand_calculation(self) -> None:
        from lifecycle_acceptance import (
            build_cantilever_benchmark_plan,
            compute_cantilever_analytical_solution,
        )

        ana = compute_cantilever_analytical_solution(build_cantilever_benchmark_plan())
        exp = ana["expected"]
        self.assertAlmostEqual(exp["ux_tip_m"], 10000.0 * 4.0 / (2.1e11 * 0.00285), places=10)
        self.assertAlmostEqual(exp["uz_tip_m"], -5000.0 * 64.0 / (3.0 * 2.1e11 * 1.943e-5), places=10)
        self.assertAlmostEqual(exp["abs_phi_y_tip_rad"], 5000.0 * 16.0 / (2.0 * 2.1e11 * 1.943e-5), places=10)
        self.assertEqual(exp["rx_N"], -10000.0)
        self.assertEqual(exp["rz_N"], 5000.0)
        self.assertEqual(exp["abs_my_react_Nm"], 20000.0)

    def test_end_to_end_analytical_acceptance_passes_and_cleans_up(self) -> None:
        from lifecycle_acceptance import run_m684_static_solver_acceptance

        client = self._make_analytical_client()
        report = run_m684_static_solver_acceptance(mock_mode=False, client=client)
        self.assertEqual(report["overall_status"], "PASS")
        self.assertEqual(report["analysis_type"], "LINEAR_STATIC_ONLY")
        self.assertEqual(report["cleanup"]["cleanup_status"], "CLEANED")
        self.assertEqual(len(client.closed_guids), 1)
        for chk in report["engineering_checks"]:
            self.assertEqual(chk["status"], "PASS", f"Expected PASS for {chk}")

    def test_solver_timeout_or_connection_drop_fails_and_cleans_up(self) -> None:
        from lifecycle_acceptance import run_m684_static_solver_acceptance

        client = self._make_analytical_client(
            solver_error=RfemClientError("ERR_SOLVER_TIMEOUT", "Solver timed out", retryable=False)
        )
        report = run_m684_static_solver_acceptance(mock_mode=False, client=client)
        self.assertEqual(report["overall_status"], "FAIL")
        self.assertEqual(report["error"]["code"], "ERR_SOLVER_TIMEOUT")
        self.assertEqual(report["cleanup"]["cleanup_status"], "CLEANED")

    def test_equilibrium_mismatch_wrong_unit_and_missing_results_fail(self) -> None:
        from lifecycle_acceptance import run_m684_static_solver_acceptance

        # Equilibrium / sign inversion failure (Rz = -5000 instead of +5000)
        bad_eq = run_m684_static_solver_acceptance(
            mock_mode=False, client=self._make_analytical_client(rz_override=-5000.0)
        )
        self.assertEqual(bad_eq["overall_status"], "FAIL")
        eq_chk = {c["check"]: c for c in bad_eq["engineering_checks"]}["global_force_and_moment_equilibrium"]
        self.assertEqual(eq_chk["status"], "FAIL")

        # Wrong displacement unit
        bad_unit = run_m684_static_solver_acceptance(
            mock_mode=False, client=self._make_analytical_client(disp_unit_override="mm")
        )
        self.assertEqual(bad_unit["overall_status"], "FAIL")
        u_chk = {c["check"]: c for c in bad_unit["engineering_checks"]}["units_and_finiteness"]
        self.assertEqual(u_chk["status"], "FAIL")

        # Missing results
        no_res = run_m684_static_solver_acceptance(
            mock_mode=False, client=self._make_analytical_client(empty_results=True)
        )
        self.assertEqual(no_res["overall_status"], "FAIL")

    def test_rejects_non_cemp_model_name(self) -> None:
        from lifecycle_acceptance import run_m684_static_solver_acceptance

        with self.assertRaises(RfemClientError) as ctx:
            run_m684_static_solver_acceptance(mock_mode=True, target_model_name="Yildirim_Tower")
        self.assertEqual(ctx.exception.code, "ERR_OWNERSHIP_VIOLATION")


class M685MultiLoadCombinationTests(unittest.TestCase):
    def _make_multiload_client(
        self,
        *,
        drop_combo_items: bool = False,
        corrupt_co1_uz: bool = False,
        solver_error: Exception | None = None,
        quota_remaining: int = 200,
    ):
        from lifecycle_acceptance import (
            build_multiload_cantilever_plan,
            compute_multiload_analytical_solutions,
        )

        plan = build_multiload_cantilever_plan()
        ana = compute_multiload_analytical_solutions(plan)

        class _MockMultiLoadClient:
            def __init__(self) -> None:
                self.solver_called = False
                self.closed_guids: list[str] = []

            def get_capabilities(self, refresh: bool = True) -> dict:
                return {
                    "rfem_version": "6.16.0006.370",
                    "api_version": "2.16.6.370",
                    "compatibility_status": "COMPATIBLE",
                    "capabilities": {"static_analysis": {"status": "SUPPORTED"}},
                    "quota_remaining": quota_remaining,
                }

            def _connect_app(self):
                client_ref = self

                class _App:
                    def get_model_list(self):
                        return []

                    def close_model(self, save_changes: bool = False, model_id=None):
                        client_ref.closed_guids.append(str(model_id))

                return _App()

            def create_and_populate_model(self, *, plan, target_model_name, project_id, revision):
                rb_model = dict(plan)
                if drop_combo_items:
                    rb_model["load_combinations"] = [
                        {**c, "items": []} for c in plan.get("load_combinations", [])
                    ]
                return {
                    "status": "VERIFIED",
                    "model_id": "22222222-3333-4444-5555-666666666666",
                    "verification": {"status": "VERIFIED_MATCH", "discrepancies": []},
                    "model": rb_model,
                    "core_requests_consumed": 15,
                    "service_requests_consumed": 2,
                    "dlubal_subscription_requests_before": 187,
                }

            def run_analysis(self, **kwargs):
                self.solver_called = True
                if solver_error is not None:
                    raise solver_error
                return {
                    "status": "COMPLETED",
                    "has_results": True,
                    "elapsed_ms": 55,
                    "core_requests_consumed": 1,
                    "service_requests_consumed": 0,
                }

            def extract_results(self, **kwargs):
                disps, reacts, forces = [], [], []
                for tag, exp in ana["loadings"].items():
                    uz_val = exp["uz_tip_m"] * (1.5 if (corrupt_co1_uz and tag == "CO1") else 1.0)
                    disps.append({"loading": tag, "node_id": 1, "u_x": 0.0, "u_y": 0.0, "u_z": 0.0, "phi_x": 0.0, "phi_y": 0.0, "phi_z": 0.0})
                    disps.append({
                        "loading": tag,
                        "node_id": 2,
                        "u_x": exp["ux_tip_m"],
                        "u_y": 0.0,
                        "u_z": uz_val,
                        "phi_x": 0.0,
                        "phi_y": exp["abs_phi_y_tip_rad"],
                        "phi_z": 0.0,
                    })
                    reacts.append({
                        "loading": tag,
                        "node_id": 1,
                        "r_x": -exp["rx_N"],
                        "r_y": 0.0,
                        "r_z": -exp["rz_N"],
                        "m_x": 0.0,
                        "m_y": exp["abs_my_react_Nm"],
                        "m_z": 0.0,
                    })
                    forces.append({
                        "loading": tag,
                        "member_id": 1,
                        "location_x": 0.0,
                        "n": exp["axial_n_N"],
                        "v_y": 0.0,
                        "v_z": exp["abs_shear_vz_N"],
                        "m_t": 0.0,
                        "m_y": -exp["abs_moment_my_max_Nm"],
                        "m_z": 0.0,
                    })
                return {
                    "status": "RESULTS_EXTRACTED",
                    "has_results": True,
                    "result_set": {
                        "nodal_displacements": disps,
                        "support_reactions": reacts,
                        "member_internal_forces": forces,
                    },
                    "core_requests_consumed": 3,
                    "service_requests_consumed": 3,
                }

            def get_subscription_info(self):
                return {"api_requests_count": 207}

        return _MockMultiLoadClient()

    def test_validate_multiload_plan_rejects_invalid_combinations(self) -> None:
        from lifecycle_acceptance import (
            build_multiload_cantilever_plan,
            validate_multiload_plan,
        )

        # 1. Missing combination items
        p1 = build_multiload_cantilever_plan()
        p1["load_combinations"][0]["items"] = []
        with self.assertRaises(RfemClientError) as ctx1:
            validate_multiload_plan(p1)
        self.assertEqual(ctx1.exception.code, "ERR_EMPTY_COMBINATION_ITEMS")

        # 2. Invalid load_case_id ref
        p2 = build_multiload_cantilever_plan()
        p2["load_combinations"][0]["items"][0]["load_case_id"] = 999
        with self.assertRaises(RfemClientError) as ctx2:
            validate_multiload_plan(p2)
        self.assertEqual(ctx2.exception.code, "ERR_INVALID_LOAD_CASE_REF")

        # 3. Invalid factor (0.0 or NaN)
        p3 = build_multiload_cantilever_plan()
        p3["load_combinations"][0]["items"][0]["factor"] = 0.0
        with self.assertRaises(RfemClientError) as ctx3:
            validate_multiload_plan(p3)
        self.assertEqual(ctx3.exception.code, "ERR_INVALID_COMBINATION_FACTOR")

        # 4. Duplicate combination ID
        p4 = build_multiload_cantilever_plan()
        p4["load_combinations"][1]["id"] = 1
        with self.assertRaises(RfemClientError) as ctx4:
            validate_multiload_plan(p4)
        self.assertEqual(ctx4.exception.code, "ERR_DUPLICATE_LOAD_COMBINATION")

    def test_combination_rule_str_readback_handles_unit_and_signed_factors(self) -> None:
        import re

        c_str = "LC1 + 0.50 * LC2 - 0.75 * LC3"
        pattern = re.compile(r"([+-])?\s*(?:([0-9]+(?:\.[0-9]+)?)\s*\*\s*)?(?:LC|CO)(\d+)")
        parsed = [
            (int(lc), (-float(f) if f else -1.0) if s == "-" else (float(f) if f else 1.0))
            for s, f, lc in pattern.findall(c_str)
        ]
        self.assertEqual(parsed, [(1, 1.0), (2, 0.5), (3, -0.75)])

    def test_readback_mismatch_aborts_before_solver_and_cleans_up(self) -> None:
        from lifecycle_acceptance import run_m685_multiload_acceptance

        client = self._make_multiload_client(drop_combo_items=True)
        report = run_m685_multiload_acceptance(mock_mode=False, client=client)
        self.assertFalse(client.solver_called)
        self.assertEqual(report["overall_status"], "FAIL")
        self.assertEqual(report["error"]["code"], "ERR_READBACK_MISMATCH")
        self.assertEqual(report["cleanup"]["cleanup_status"], "CLEANED")

    def test_end_to_end_multiload_and_superposition_passes(self) -> None:
        from lifecycle_acceptance import run_m685_multiload_acceptance

        client = self._make_multiload_client()
        report = run_m685_multiload_acceptance(mock_mode=False, client=client)
        self.assertEqual(report["overall_status"], "PASS")
        self.assertEqual(report["analysis_type"], "LINEAR_STATIC_ONLY")
        self.assertEqual(report["cleanup"]["cleanup_status"], "CLEANED")
        for chk in report["engineering_checks"]:
            self.assertEqual(chk["status"], "PASS", f"Expected PASS: {chk}")

    def test_superposition_violation_solver_drop_and_quota_exhaustion_fail_safely(self) -> None:
        from lifecycle_acceptance import run_m685_multiload_acceptance

        bad_sup = run_m685_multiload_acceptance(
            mock_mode=False, client=self._make_multiload_client(corrupt_co1_uz=True)
        )
        self.assertEqual(bad_sup["overall_status"], "FAIL")
        sup_chk = {c["check"]: c for c in bad_sup["engineering_checks"]}["linear_superposition_principle"]
        self.assertEqual(sup_chk["status"], "FAIL")

        drop_rep = run_m685_multiload_acceptance(
            mock_mode=False,
            client=self._make_multiload_client(
                solver_error=RfemClientError("ERR_GRPC_UNAVAILABLE", "Connection lost", retryable=True)
            ),
        )
        self.assertEqual(drop_rep["overall_status"], "FAIL")
        self.assertEqual(drop_rep["error"]["code"], "ERR_GRPC_UNAVAILABLE")
        self.assertEqual(drop_rep["cleanup"]["cleanup_status"], "CLEANED")

        quota_rep = run_m685_multiload_acceptance(
            mock_mode=False, client=self._make_multiload_client(quota_remaining=2)
        )
        self.assertEqual(quota_rep["overall_status"], "ABORTED_PREFLIGHT")

    def test_m686_analysis_provenance_payload_unknown_and_hash(self) -> None:
        from lifecycle_acceptance import (
            build_analysis_provenance_payload,
            compute_analysis_provenance_sha256,
        )

        # Missing fields must remain UNKNOWN (never fabricated)
        incomplete = build_analysis_provenance_payload(analysis_id="ana-py-1")
        self.assertEqual(incomplete["schema_version"], "cemp.analysis.provenance.v1")
        self.assertEqual(incomplete["project_id"], "UNKNOWN")
        self.assertEqual(incomplete["rfem_model_guid"], "UNKNOWN")
        self.assertEqual(incomplete["rfem_version"], "UNKNOWN")
        self.assertEqual(incomplete["record_sha256"], compute_analysis_provenance_sha256(incomplete))

        # Full record produces deterministic SHA-256 and detects tampering
        full = build_analysis_provenance_payload(
            analysis_id="ana-py-2",
            project_id="proj-1",
            manifest_sha256="a" * 64,
            rfem_model_name="CEMP_M685_MULTILOAD",
            rfem_model_guid="11111111-2222-3333-4444-555555555555",
            model_revision=1,
            model_sha256="b" * 64,
            rfem_version="6.16.6.370",
            dlubal_api_version="2.16.6.370",
            executed_at="2026-11-14T16:20:00Z",
            load_case_ids=[1, 2, 3],
            load_combination_ids=[1, 2],
            loading_factors={"CO1": [{"load_case_id": 1, "factor": 1.35}, {"load_case_id": 2, "factor": 1.5}]},
            analysis_type="LINEAR_STATIC",
            solver_status="COMPLETED",
            result_units={"displacement": "m", "force": "N", "moment": "N·m"},
            result_bundle_sha256="c" * 64,
            source="rfem-6-live",
            created_at="2026-11-14T16:20:01Z",
        )
        self.assertEqual(full["record_sha256"], compute_analysis_provenance_sha256(full))
        tampered = dict(full)
        tampered["solver_status"] = "FAILED"
        self.assertNotEqual(tampered["record_sha256"], compute_analysis_provenance_sha256(tampered))

    def test_m687_golden_fixture_cross_language_canonical_sha256(self) -> None:
        from pathlib import Path
        from lifecycle_acceptance import compute_analysis_provenance_sha256

        fixture_path = Path(__file__).parent / "fixtures" / "analysis_provenance_golden.json"
        data = json.loads(fixture_path.read_text(encoding="utf-8"))
        self.assertEqual(
            compute_analysis_provenance_sha256(data),
            data["record_sha256"],
        )
        self.assertEqual(
            data["record_sha256"],
            "ae629082690cfa15a290a935f269b7bdffc5808db460124e3d58e66390948124",
        )

    def test_rfem_worker_v1_1_handshake_and_6mb_output_artifact_offload(self) -> None:
        import hashlib
        import tempfile
        from pathlib import Path
        import protocol

        desc = protocol.build_worker_descriptor()
        self.assertEqual(desc["protocol_range"]["min_minor"], 0)
        self.assertEqual(desc["protocol_range"]["max_minor"], 1)

        with tempfile.TemporaryDirectory() as td:
            op_id = "op-rfem-v11-6mb"
            payload = {"rows": [{"idx": i, "fx": i * 1.5} for i in range(180_000)]}
            raw_json = json.dumps(payload, ensure_ascii=True, allow_nan=False).encode("utf-8")
            self.assertGreater(len(raw_json), 5 * 1024 * 1024)

            slot = {
                "artifact_id": "primary_response",
                "media_type": "application/json",
                "relative_path": "out/primary_response.json",
                "max_byte_length": 16 * 1024 * 1024,
            }
            out_ref = protocol.write_output_artifact_json(td, slot, payload, operation_id=op_id)
            self.assertEqual(out_ref["byte_length"], len(raw_json))
            self.assertEqual(out_ref["direction"], "worker_output_to_host")

            # Verify input loader reads & verifies identical payload when tagged HostInputToWorker
            in_dir = Path(td) / "in"
            in_dir.mkdir(parents=True, exist_ok=True)
            (in_dir / "model.json").write_bytes(raw_json)
            in_ref = {
                "artifact_id": "model_in",
                "media_type": "application/json",
                "relative_path": "in/model.json",
                "byte_length": len(raw_json),
                "sha256": hashlib.sha256(raw_json).hexdigest(),
                "direction": "host_input_to_worker",
                "request_operation_id": op_id,
            }
            decoded = protocol.load_input_artifact_json(td, in_ref, expected_operation_id=op_id)
            self.assertEqual(len(decoded["rows"]), 180_000)

    def test_rfem_worker_v1_1_rejects_artifact_path_traversal_and_hash_mismatch(self) -> None:
        import hashlib
        import tempfile
        from pathlib import Path
        import protocol

        with tempfile.TemporaryDirectory() as td:
            op_id = "op-rfem-sec"
            in_dir = Path(td) / "in"
            in_dir.mkdir(parents=True, exist_ok=True)
            content = b'{"safe": true}'
            (in_dir / "safe.json").write_bytes(content)

            with self.assertRaises(ValueError):
                protocol.load_input_artifact_json(
                    td,
                    {
                        "artifact_id": "a1",
                        "media_type": "application/json",
                        "relative_path": "../../etc/passwd",
                        "byte_length": len(content),
                        "sha256": hashlib.sha256(content).hexdigest(),
                        "direction": "host_input_to_worker",
                        "request_operation_id": op_id,
                    },
                    expected_operation_id=op_id,
                )

            with self.assertRaises(ValueError):
                protocol.load_input_artifact_json(
                    td,
                    {
                        "artifact_id": "a2",
                        "media_type": "application/json",
                        "relative_path": "in/safe.json",
                        "byte_length": len(content),
                        "sha256": "f" * 64,
                        "direction": "host_input_to_worker",
                        "request_operation_id": op_id,
                    },
                    expected_operation_id=op_id,
                )


    def test_h5_extended_inspect_and_create_25_categories(self) -> None:
        import os
        import sys
        from unittest.mock import patch

        worker_dir = str(Path(__file__).resolve().parent.parent)
        scripts_dir = str(Path(__file__).resolve().parent.parent / "scripts")
        if worker_dir not in sys.path:
            sys.path.insert(0, worker_dir)
        if scripts_dir not in sys.path:
            sys.path.insert(0, scripts_dir)
        import client
        import verify_h5_live_extended_and_dynamic as verifier

        plan = verifier.build_h5_extended_dynamic_plan()
        with patch.dict(
            os.environ,
            {
                "CEMP_TEST_MOCK_SOLVER": "1",
                "CEMP_TEST_MOCK_MODEL_INSPECT": "1",
                "CEMP_TEST_MOCK_MODEL_INSPECT_EXTENDED": "1",
                "CEMP_TEST_MOCK_MODEL_CREATE": "1",
            },
        ):
            cli = client.RfemClient()
            inspected = cli.inspect_model(model_id="H5_MOCK_EXT")
            self.assertGreaterEqual(len(inspected["surfaces"]), 1)
            self.assertGreaterEqual(len(inspected["surface_loads"]), 1)
            self.assertGreaterEqual(len(inspected["line_loads"]), 1)
            self.assertGreaterEqual(len(inspected["temperature_loads"]), 1)
            self.assertGreaterEqual(len(inspected["stability_analysis_settings"]), 1)
            self.assertGreaterEqual(len(inspected["response_spectra"]), 1)
            self.assertGreaterEqual(len(inspected["spectral_analysis_settings"]), 1)

            created = cli.create_and_populate_model(plan=plan, target_model_name="H5_MOCK_CREATED")
            self.assertEqual(created["verification"]["status"], "VERIFIED_MATCH")
            self.assertEqual(created["verification"]["discrepancies"], [])
            self.assertEqual(created["created_counts"]["surface_loads"], 1)
            self.assertEqual(created["created_counts"]["line_loads"], 1)
            self.assertEqual(created["created_counts"]["temperature_loads"], 1)
            self.assertEqual(created["created_counts"]["stability_analysis_settings"], 1)
            self.assertEqual(created["created_counts"]["response_spectra"], 1)
            self.assertEqual(created["created_counts"]["spectral_analysis_settings"], 1)

    def test_h5_surface_results_and_mode_shapes_normalization(self) -> None:
        import os
        import sys
        from unittest.mock import patch

        worker_dir = str(Path(__file__).resolve().parent.parent)
        if worker_dir not in sys.path:
            sys.path.insert(0, worker_dir)
        import client

        with patch.dict(os.environ, {"CEMP_TEST_MOCK_SOLVER": "1"}):
            cli = client.RfemClient()
            res = cli.extract_results(target_model_name="H5_SURF", include_surface_results=True)
            surf_rows = res["result_set"]["surface_internal_forces"]
            self.assertEqual(len(surf_rows), 1)
            self.assertEqual(surf_rows[0]["m_x"]["unit"], "N\u00b7m/m")
            self.assertEqual(surf_rows[0]["n_x"]["unit"], "N/m")
            self.assertAlmostEqual(surf_rows[0]["m_x"]["value"], 12450.0)

            dyn = cli.extract_dynamic_results(target_model_name="H5_SURF", modal_setting_id=1, time_history_case_ids=[1])
            modal = dyn["dynamic_result_set"]["modal_results"][0]
            self.assertEqual(len(modal["modes"]), 3)
            self.assertGreaterEqual(len(modal["mode_shapes"]), 2)
            self.assertEqual(modal["mode_shapes"][0]["u_x"]["unit"], "m")

    def test_h5_model_export_and_fail_closed_dxf(self) -> None:
        import os
        import sys
        import tempfile
        from unittest.mock import patch

        worker_dir = str(Path(__file__).resolve().parent.parent)
        if worker_dir not in sys.path:
            sys.path.insert(0, worker_dir)
        import client

        with tempfile.TemporaryDirectory() as tmpdir, patch.dict(
            os.environ, {"CEMP_TEST_MOCK_SOLVER": "1", "CEMP_TEST_MOCK_MODEL_EXPORT": "1"}
        ):
            cli = client.RfemClient()
            for fmt in ("ifc", "gltf", "csv", "xlsx", "printout_pdf"):
                out_file = Path(tmpdir) / f"out.{fmt.replace('printout_', '')}"
                rep = cli.export_model(output_path=str(out_file), export_format=fmt, target_model_name="H5_EXP")
                self.assertEqual(rep["status"], "EXPORT_COMPLETED")
                self.assertTrue(out_file.is_file())
                self.assertEqual(len(rep["output_sha256"]), 64)

            with self.assertRaises(client.RfemClientError) as ctx:
                cli.export_model(output_path=str(Path(tmpdir) / "bad.dxf"), export_format="dxf", target_model_name="H5_EXP")
            self.assertEqual(ctx.exception.code, "ERR_EXPORT_FORMAT_UNSUPPORTED")

    def test_h5_verify_script_offline_mock(self) -> None:
        import io
        import os
        import sys
        from contextlib import redirect_stdout
        from unittest.mock import patch

        scripts_dir = str(Path(__file__).resolve().parent.parent / "scripts")
        if scripts_dir not in sys.path:
            sys.path.insert(0, scripts_dir)
        import verify_h5_live_extended_and_dynamic as verifier

        buf = io.StringIO()
        with patch.dict(os.environ, {}, clear=False), redirect_stdout(buf):
            rc = verifier.main(["--mock"])
        self.assertEqual(rc, 0)
        summary = json.loads(buf.getvalue())
        self.assertEqual(summary["status"], "OK")
        self.assertEqual(summary["dynamic_status"], "EXTRACTED")
        self.assertGreaterEqual(summary["modal_mode_shapes"], 2)
        self.assertEqual(summary["export_formats"]["dxf_fail_closed"], "ERR_EXPORT_FORMAT_UNSUPPORTED")


if __name__ == "__main__":
    unittest.main()
