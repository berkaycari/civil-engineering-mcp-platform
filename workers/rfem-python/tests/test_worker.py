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
from client import RfemClient, RfemClientError
from diagnostics import (
    check_api_key_configuration,
    diagnose_health,
    redact_secrets,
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


if __name__ == "__main__":
    unittest.main()
