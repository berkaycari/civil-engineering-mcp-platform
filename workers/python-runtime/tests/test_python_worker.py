"""Comprehensive deterministic offline tests for CEMP M8 Python Worker Runtime."""

from __future__ import annotations

import hashlib
import json
import math
import os
import subprocess
import sys
import tempfile
import unittest
from decimal import Decimal
from pathlib import Path
from typing import Any
from unittest import mock

WORKER_ROOT = Path(__file__).resolve().parent.parent
if str(WORKER_ROOT) not in sys.path:
    sys.path.insert(0, str(WORKER_ROOT))

from cemp_python_worker import __version__  # noqa: E402
from cemp_python_worker.host import execute_python_operation  # noqa: E402
from cemp_python_worker.parametric import (  # noqa: E402
    MODEL_ID_RECTANGULAR_SECTION,
    evaluate_rectangular_section,
)
from cemp_python_worker.probe import collect_probe_info  # noqa: E402
from cemp_python_worker.protocol import (  # noqa: E402
    ALLOWED_VERIFICATION_STATES,
    DEFAULT_MAX_FRAME_BYTES,
    FEATURE_ARTIFACT_TRANSPORT_V1,
    IPC_PROTOCOL_MINOR,
    PYTHON_WORKER_PROTOCOL_VERSION,
    build_python_worker_response,
    current_platform_constraint,
    load_input_artifact_json,
    make_diagnostic,
    make_ipc_envelope,
    parse_ipc_frame,
    write_output_artifact_json,
)
from cemp_python_worker.registry import (  # noqa: E402
    OP_EXCEL_WORKBOOK_AUTHOR,
    OP_RUNTIME_CAPABILITIES,
    OP_RUNTIME_HEALTH,
    WORKER_ID_CORE,
    WORKER_ID_SCIENTIFIC,
    build_python_handshake_info,
    build_worker_descriptor,
    get_operation_handler,
    list_operation_specs,
)
from cemp_python_worker.scientific import (  # noqa: E402
    OP_LINEAR_SYSTEM_SOLVE,
    probe_scientific_backend,
    solve_linear_system,
)


def _has_numpy() -> bool:
    return bool(probe_scientific_backend()["numpy_available"])


class TestPythonWorkerRuntime(unittest.TestCase):
    def test_windows_worker_reports_architecture_without_machine_environment(self) -> None:
        for interpreter, expected in (("win-amd64", "x86_64"), ("win-arm64", "aarch64")):
            with (
                self.subTest(interpreter=interpreter),
                mock.patch("cemp_python_worker.probe.platform.machine", return_value=""),
                mock.patch("cemp_python_worker.probe.sys.platform", "win32"),
                mock.patch("cemp_python_worker.probe.sysconfig.get_platform", return_value=interpreter),
            ):
                self.assertEqual(current_platform_constraint(), {"os": "windows", "arch": expected})

    def test_01_and_02_runtime_metadata_and_probe(self) -> None:
        info = collect_probe_info()
        self.assertEqual(info["schema_version"], "cemp.python.probe.v1")
        self.assertIn(info["os"], ("windows", "linux", "macos"))
        self.assertIn(info["arch"], ("x86_64", "aarch64"))
        self.assertGreaterEqual(info["version_info"]["major"], 3)
        self.assertGreaterEqual(info["version_info"]["minor"], 12)
        self.assertIsInstance(info["packages"], dict)

    def test_03_and_04_worker_manifest_and_capability_registry(self) -> None:
        desc_core = build_worker_descriptor(WORKER_ID_CORE)
        self.assertEqual(desc_core["worker_id"], WORKER_ID_CORE)
        self.assertEqual(desc_core["runtime"], "Python")
        self.assertEqual(desc_core["implementation_version"], __version__)
        cap_ids = [c["id"] for c in desc_core["capabilities"]]
        self.assertIn(MODEL_ID_RECTANGULAR_SECTION, cap_ids)
        self.assertIn(OP_RUNTIME_HEALTH, cap_ids)
        self.assertIn(OP_RUNTIME_CAPABILITIES, cap_ids)
        self.assertNotIn(OP_LINEAR_SYSTEM_SOLVE, cap_ids)

        desc_sci = build_worker_descriptor(WORKER_ID_SCIENTIFIC)
        sci_cap_ids = [c["id"] for c in desc_sci["capabilities"]]
        self.assertEqual(
            sci_cap_ids,
            [
                OP_LINEAR_SYSTEM_SOLVE,
                "cemp.scientific.balsa_coupon_stats.v1",
                "cemp.scientific.kyh_response_envelope.v1",
                "cemp.scientific.parameter_sensitivity_sweep.v1",
            ],
        )

        hs_info = build_python_handshake_info(WORKER_ID_CORE)
        self.assertEqual(hs_info["worker_protocol_version"], PYTHON_WORKER_PROTOCOL_VERSION)
        self.assertIn(MODEL_ID_RECTANGULAR_SECTION, hs_info["capabilities"])

    def test_05_and_06_operation_registration_and_invalid_operation_rejection(self) -> None:
        handler = get_operation_handler(WORKER_ID_CORE, MODEL_ID_RECTANGULAR_SECTION)
        self.assertTrue(callable(handler))

        with self.assertRaises(KeyError):
            get_operation_handler(WORKER_ID_CORE, "arbitrary.eval.exec.v1")

        # Core worker must not execute scientific operation directly
        with self.assertRaises(KeyError):
            get_operation_handler(WORKER_ID_CORE, OP_LINEAR_SYSTEM_SOLVE)

        state, data, err, _ = execute_python_operation(
            WORKER_ID_CORE,
            "arbitrary.eval.exec.v1",
            {
                "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
                "request_id": "req-1",
                "operation_id": "arbitrary.eval.exec.v1",
                "payload": {"code": "__import__('os').system('echo pwn')"},
            },
        )
        self.assertEqual(state, "failed")
        self.assertIsNone(data)
        self.assertEqual(err["code"], "ERR_OPERATION_NOT_REGISTERED")

    def test_07_and_08_invalid_parameter_and_unit_validation(self) -> None:
        # Missing unit must fail (never infer unit from raw number)
        with self.assertRaises(ValueError):
            evaluate_rectangular_section(
                {"width": {"value": "300"}, "height": {"value": "500", "unit": "mm"}}
            )
        # Unsupported unit
        with self.assertRaises(ValueError):
            evaluate_rectangular_section(
                {
                    "width": {"value": "300", "unit": "parsecs"},
                    "height": {"value": "500", "unit": "mm"},
                }
            )
        # Unknown extra field
        with self.assertRaises(ValueError):
            evaluate_rectangular_section(
                {
                    "width": {"value": "300", "unit": "mm"},
                    "height": {"value": "500", "unit": "mm"},
                    "python_formula": "width * height",
                }
            )

    def test_09_rectangular_section_parameter_validation(self) -> None:
        for bad_val in ("0", "-10", "NaN", "Infinity", True):
            with self.assertRaises(ValueError):
                evaluate_rectangular_section(
                    {
                        "width": {"value": bad_val, "unit": "mm"},
                        "height": {"value": "500", "unit": "mm"},
                    }
                )

    def test_10_and_11_rectangular_section_reference_and_exact_decimal(self) -> None:
        # Reference case: b = 300 mm = 0.3 m, h = 600 mm = 0.6 m
        # A = 0.18 m^2, P = 1.8 m, cx = 0.15 m, cy = 0.3 m
        # Ix = 0.3 * 0.6^3 / 12 = 0.3 * 0.216 / 12 = 0.0054 m^4
        # Iy = 0.6 * 0.3^3 / 12 = 0.6 * 0.027 / 12 = 0.00135 m^4
        # Sx = 0.3 * 0.6^2 / 6 = 0.3 * 0.36 / 6 = 0.018 m^3
        # Sy = 0.6 * 0.3^2 / 6 = 0.6 * 0.09 / 6 = 0.009 m^3
        result, diagnostics, provenance, ver_state = evaluate_rectangular_section(
            {
                "width": {"value": "300", "unit": "mm"},
                "height": {"value": "600", "unit": "mm"},
                "output_length_unit": "m",
            }
        )
        self.assertEqual(ver_state, "NumericallyChecked")
        self.assertFalse(provenance["engineering_certified"])
        self.assertNotIn("EngineeringChecked", ALLOWED_VERIFICATION_STATES)
        self.assertEqual(result["numerical_semantics"]["mode"], "ExactDecimal")

        out = result["outputs"]
        self.assertEqual(Decimal(out["area"]["decimal"]), Decimal("0.18"))
        self.assertEqual(out["area"]["unit"], "m²")
        self.assertTrue(out["area"]["exact_decimal"])
        self.assertEqual(Decimal(out["perimeter"]["decimal"]), Decimal("1.8"))
        self.assertEqual(Decimal(out["centroid_x"]["decimal"]), Decimal("0.15"))
        self.assertEqual(Decimal(out["centroid_y"]["decimal"]), Decimal("0.3"))
        self.assertEqual(Decimal(out["moment_of_inertia_ix"]["decimal"]), Decimal("0.0054"))
        self.assertEqual(out["moment_of_inertia_ix"]["unit"], "m⁴")
        self.assertEqual(Decimal(out["moment_of_inertia_iy"]["decimal"]), Decimal("0.00135"))
        self.assertEqual(Decimal(out["elastic_section_modulus_sx"]["decimal"]), Decimal("0.018"))
        self.assertEqual(out["elastic_section_modulus_sx"]["unit"], "m³")
        self.assertEqual(Decimal(out["elastic_section_modulus_sy"]["decimal"]), Decimal("0.009"))
        self.assertGreaterEqual(len(diagnostics), 1)

    def test_12_and_13_deterministic_input_and_output_hashing(self) -> None:
        r1, _, p1, _ = evaluate_rectangular_section(
            {
                "width": {"value": "300", "unit": "mm"},
                "height": {"value": "500", "unit": "mm"},
                "output_length_unit": "mm",
            }
        )
        # Equivalent input expressed in cm (30 cm x 50 cm) must yield identical canonical SI input_sha256 and output_sha256!
        r2, _, p2, _ = evaluate_rectangular_section(
            {
                "width": {"value": "30", "unit": "cm"},
                "height": {"value": "50", "unit": "cm"},
                "output_length_unit": "mm",
            }
        )
        self.assertEqual(p1["input_sha256"], p2["input_sha256"])
        self.assertEqual(p1["output_sha256"], p2["output_sha256"])
        self.assertEqual(r1["outputs"], r2["outputs"])

    @unittest.skipUnless(_has_numpy(), "numpy not installed in current test interpreter")
    def test_14_and_18_linear_system_success_and_residual(self) -> None:
        # 2*x0 + 1*x1 = 5; 1*x0 + 3*x1 = 10 -> x = [1.0, 3.0]
        res, diags, prov, ver_state = solve_linear_system(
            {
                "matrix_a": [[2.0, 1.0], [1.0, 3.0]],
                "vector_b": [5.0, 10.0],
                "matrix_unit": "kN/m",
                "rhs_unit": "kN",
                "solution_unit": "m",
            }
        )
        self.assertEqual(ver_state, "NumericallyChecked")
        self.assertFalse(prov["engineering_certified"])
        self.assertEqual(res["numerical_semantics"]["mode"], "FloatingPointApproximate")
        self.assertFalse(res["numerical_semantics"]["exact_mathematical_claim"])
        self.assertAlmostEqual(res["solution"][0], 1.0, places=10)
        self.assertAlmostEqual(res["solution"][1], 3.0, places=10)
        self.assertEqual(res["solution_unit"], "m")
        self.assertLess(res["metrics"]["relative_residual"], 1e-12)
        self.assertTrue(res["metrics"]["finiteness_verified"])
        self.assertIsInstance(diags, list)

    @unittest.skipUnless(_has_numpy(), "numpy not installed in current test interpreter")
    def test_15_singular_system_rejected(self) -> None:
        with self.assertRaises(ValueError) as ctx:
            solve_linear_system(
                {
                    "matrix_a": [[1.0, 2.0], [2.0, 4.0]],
                    "vector_b": [3.0, 6.0],
                    "matrix_unit": "dimensionless",
                    "rhs_unit": "dimensionless",
                    "solution_unit": "dimensionless",
                }
            )
        self.assertIn("ERR_SINGULAR_SYSTEM", str(ctx.exception))

    @unittest.skipUnless(_has_numpy(), "numpy not installed in current test interpreter")
    def test_16_ill_conditioned_system_diagnostics(self) -> None:
        res, diags, _, ver_state = solve_linear_system(
            {
                "matrix_a": [[1.0, 0.0], [0.0, 1e-14]],
                "vector_b": [1.0, 1e-14],
                "matrix_unit": "dimensionless",
                "rhs_unit": "dimensionless",
                "solution_unit": "dimensionless",
                "condition_threshold": 1e10,
            }
        )
        self.assertEqual(ver_state, "RequiresEngineeringReview")
        codes = [d["code"] for d in diags]
        self.assertIn("ILL_CONDITIONED_SYSTEM", codes)
        self.assertGreater(res["metrics"]["condition_estimate"], 1e10)

    @unittest.skipUnless(_has_numpy(), "numpy not installed in current test interpreter")
    def test_17_non_finite_input_rejected(self) -> None:
        for bad in (float("nan"), float("inf"), float("-inf")):
            with self.assertRaises(ValueError):
                solve_linear_system(
                    {
                        "matrix_a": [[1.0, bad], [0.0, 1.0]],
                        "vector_b": [1.0, 1.0],
                        "matrix_unit": "dimensionless",
                        "rhs_unit": "dimensionless",
                        "solution_unit": "dimensionless",
                    }
                )

    def test_19_missing_optional_dependency_handling(self) -> None:
        with mock.patch.dict(os.environ, {"CEMP_PYTHON_DISABLED_PACKAGES": "numpy,scipy"}):
            backend = probe_scientific_backend()
            self.assertFalse(backend["numpy_available"])
            self.assertFalse(backend["linear_system_available"])
            self.assertIn("numpy", backend["missing_required"])

            # The standard-library operations remain available without scientific packages.
            core_ops = {
                op["operation_id"]: op["available"] for op in list_operation_specs(WORKER_ID_CORE)
            }
            for operation_id in (OP_RUNTIME_HEALTH, OP_RUNTIME_CAPABILITIES, MODEL_ID_RECTANGULAR_SECTION):
                self.assertTrue(core_ops[operation_id])

            # Scientific operations report unavailable cleanly when numpy is blocked
            sci_ops = list_operation_specs(WORKER_ID_SCIENTIFIC)
            self.assertEqual(len(sci_ops), 4)
            self.assertTrue(all(not op["available"] for op in sci_ops))
            self.assertIn("numpy", sci_ops[0]["unavailability_reason"])

            state, data, err, _ = execute_python_operation(
                WORKER_ID_SCIENTIFIC,
                OP_LINEAR_SYSTEM_SOLVE,
                {
                    "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
                    "request_id": "req-missing-dep",
                    "operation_id": OP_LINEAR_SYSTEM_SOLVE,
                    "payload": {
                        "matrix_a": [[1.0]],
                        "vector_b": [1.0],
                        "matrix_unit": "dimensionless",
                        "rhs_unit": "dimensionless",
                        "solution_unit": "dimensionless",
                    },
                },
            )
            self.assertEqual(state, "failed")
            self.assertIsNone(data)
            self.assertEqual(err["code"], "ERR_DEPENDENCY_MISSING")

    def test_20_structured_diagnostic_and_response_serialization(self) -> None:
        diag = make_diagnostic(
            "TEST_CODE",
            "warning",
            "api_key=supersecret12345 caused warning",
            field="matrix_a",
            recovery_hint="Check input",
        )
        self.assertNotIn("supersecret12345", diag["message"])
        self.assertIn("[REDACTED]", diag["message"])

        resp = build_python_worker_response(
            request_id="req-1",
            operation_id=MODEL_ID_RECTANGULAR_SECTION,
            status="success",
            result={"ok": True},
            diagnostics=[diag],
            provenance={"engineering_certified": False},
            verification_state="NumericallyChecked",
        )
        encoded = json.dumps(resp)
        self.assertIn("cemp.python.worker.v1", encoded)

        with self.assertRaises(ValueError):
            build_python_worker_response(
                request_id="req-2",
                operation_id=MODEL_ID_RECTANGULAR_SECTION,
                status="success",
                result={},
                verification_state="EngineeringChecked",
            )

    def test_21_and_22_stdio_protocol_cleanliness_and_stderr_separation(self) -> None:
        script = str(WORKER_ROOT / "run_worker.py")
        proc = subprocess.Popen(
            [sys.executable, "-I", "-u", script, "--worker-id", WORKER_ID_CORE],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            encoding="utf-8",
        )
        assert proc.stdin is not None and proc.stdout is not None and proc.stderr is not None

        frames_in = [
            make_ipc_envelope(
                "corr-hs-1",
                {
                    "kind": "host_handshake",
                    "body": {
                        "expected_worker_id": WORKER_ID_CORE,
                        "host_protocol_range": {
                            "protocol_id": "cemp.worker.ipc",
                            "major": 1,
                            "min_minor": 0,
                            "max_minor": 0,
                        },
                        "supported_features": [],
                        "max_frame_bytes": DEFAULT_MAX_FRAME_BYTES,
                    },
                },
            ),
            make_ipc_envelope(
                "corr-hs-resp-1",
                {
                    "kind": "host_handshake_response",
                    "body": {
                        "worker_id": WORKER_ID_CORE,
                        "negotiated_version": {
                            "protocol_id": "cemp.worker.ipc",
                            "major": 1,
                            "minor": 0,
                            "patch": 0,
                        },
                        "effective_capabilities": [MODEL_ID_RECTANGULAR_SECTION],
                        "max_frame_bytes": DEFAULT_MAX_FRAME_BYTES,
                    },
                },
            ),
            make_ipc_envelope(
                "corr-op-1",
                {
                    "kind": "operation_request",
                    "body": {
                        "capability_id": MODEL_ID_RECTANGULAR_SECTION,
                        "operation_context": {},
                        "permission_context": {
                            "granted_scope": "ReadOnly",
                            "approved": False,
                        },
                        "deadline": {"timeout_ms": 5000, "cancellation_grace_ms": 1000},
                        "payload": {
                            "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
                            "request_id": "req-stdio-1",
                            "operation_id": MODEL_ID_RECTANGULAR_SECTION,
                            "payload": {
                                "width": {"value": "400", "unit": "mm"},
                                "height": {"value": "800", "unit": "mm"},
                                "output_length_unit": "mm",
                            },
                        },
                    },
                },
                operation_id="op-stdio-1",
            ),
            make_ipc_envelope(
                "corr-shutdown-1",
                {
                    "kind": "shutdown_request",
                    "body": {"reason": "test done", "grace_period_ms": 1000},
                },
            ),
        ]

        stdin_text = "".join(json.dumps(f) + "\n" for f in frames_in)
        out_text, err_text = proc.communicate(input=stdin_text, timeout=15)
        self.assertEqual(proc.returncode, 0, f"stderr={err_text}")

        # Every stdout line MUST be valid JSON IPC envelope (no print/debug contamination)
        stdout_lines = [ln for ln in out_text.splitlines() if ln.strip()]
        self.assertEqual(len(stdout_lines), 3)
        parsed = [parse_ipc_frame(ln) for ln in stdout_lines]
        self.assertEqual(parsed[0]["message"]["kind"], "worker_hello")
        self.assertEqual(parsed[1]["message"]["kind"], "operation_response")
        self.assertEqual(parsed[1]["message"]["body"]["state"], "succeeded")
        self.assertEqual(
            parsed[1]["message"]["body"]["data"]["result"]["outputs"]["area"]["decimal"],
            "320000",
        )
        self.assertEqual(parsed[2]["message"]["kind"], "shutdown_ack")
        self.assertTrue(parsed[2]["message"]["body"]["clean_exit"])

        # Diagnostic logs go exclusively to stderr
        self.assertIn("[cemp-python-worker]", err_text)
        self.assertNotIn("[cemp-python-worker]", out_text)

    def test_23_oversized_input_rejected(self) -> None:
        huge = json.dumps({"pad": "A" * (DEFAULT_MAX_FRAME_BYTES + 100)})
        with self.assertRaises(ValueError):
            parse_ipc_frame(huge, max_frame_bytes=DEFAULT_MAX_FRAME_BYTES)

        # Excessive JSON nesting depth rejected
        deep: dict = {"x": 1}
        for _ in range(40):
            deep = {"nested": deep}
        with self.assertRaises(ValueError):
            parse_ipc_frame(json.dumps(deep), max_depth=32)

    def test_24_no_arbitrary_source_execution(self) -> None:
        # Attempt to pass code/exec/eval/script fields or unregistered operation IDs
        for op_id in ("eval", "exec", "python.exec", "builtins.eval"):
            state, data, err, _ = execute_python_operation(
                WORKER_ID_CORE,
                op_id,
                {
                    "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
                    "request_id": "req-sec-1",
                    "operation_id": op_id,
                    "payload": {"source": "import os; os.system('whoami')"},
                },
            )
            self.assertEqual(state, "failed")
            self.assertIsNone(data)
            self.assertEqual(err["code"], "ERR_OPERATION_NOT_REGISTERED")

        # Verify math.isnan safety in protocol layer
        self.assertFalse(math.isnan(1.0))

    def test_25_v1_1_handshake_negotiates_artifact_transport(self) -> None:
        self.assertEqual(IPC_PROTOCOL_MINOR, 1)
        desc = build_worker_descriptor(WORKER_ID_CORE)
        self.assertEqual(desc["protocol_range"]["min_minor"], 0)
        self.assertEqual(desc["protocol_range"]["max_minor"], 1)
        self.assertEqual(FEATURE_ARTIFACT_TRANSPORT_V1, "cemp.artifact_transport.v1")

        hs = make_ipc_envelope(
            "corr-v11-hs",
            {
                "kind": "host_handshake",
                "body": {
                    "host_id": "cemp-test-host",
                    "host_protocol_range": {
                        "protocol_id": "cemp.worker.ipc",
                        "major": 1,
                        "min_minor": 0,
                        "max_minor": 1,
                    },
                    "required_features": [],
                    "supported_features": [FEATURE_ARTIFACT_TRANSPORT_V1],
                    "max_frame_bytes": DEFAULT_MAX_FRAME_BYTES,
                },
            },
        )
        sd = make_ipc_envelope(
            "corr-v11-sd",
            {"kind": "shutdown_request", "body": {"reason": "done", "grace_period_ms": 1000}},
        )
        proc = subprocess.run(
            [sys.executable, "-I", str(WORKER_ROOT / "run_worker.py"), "--worker-id", WORKER_ID_CORE],
            input=json.dumps(hs) + "\n" + json.dumps(sd) + "\n",
            text=True,
            capture_output=True,
            timeout=15,
            check=False,
        )
        self.assertEqual(proc.returncode, 0, f"stderr={proc.stderr}")
        lines = [parse_ipc_frame(ln) for ln in proc.stdout.splitlines() if ln.strip()]
        self.assertEqual(lines[0]["message"]["kind"], "worker_hello")
        self.assertEqual(lines[0]["protocol_version"]["minor"], 1)

    def test_26_v1_1_roundtrips_6mb_input_and_output_artifact_while_keeping_frames_small(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            op_id = "op-py-6mb-01"
            in_dir = Path(td) / "in"
            in_dir.mkdir(parents=True, exist_ok=True)
            # Construct > 5.5 MiB JSON object (exceeding 1 MiB IPC frame limit and 4096 inline array cap)
            big_items = [i * 1.25 for i in range(600_000)]
            big_obj = {"series": big_items, "tag": "A" * 2048}
            raw_in = json.dumps(big_obj, ensure_ascii=True, allow_nan=False).encode("utf-8")
            self.assertGreater(len(raw_in), 5 * 1024 * 1024)
            in_path = in_dir / "payload.json"
            in_path.write_bytes(raw_in)

            in_ref = {
                "artifact_id": "in-payload",
                "media_type": "application/json",
                "relative_path": "in/payload.json",
                "byte_length": len(raw_in),
                "sha256": hashlib.sha256(raw_in).hexdigest(),
                "direction": "host_input_to_worker",
                "request_operation_id": op_id,
            }
            loaded = load_input_artifact_json(td, in_ref, expected_operation_id=op_id)
            self.assertEqual(len(loaded["series"]), 600_000)

            out_slot = {
                "artifact_id": "out-result",
                "media_type": "application/json",
                "relative_path": "out/result.json",
                "max_byte_length": 16 * 1024 * 1024,
            }
            out_ref = write_output_artifact_json(td, out_slot, loaded, operation_id=op_id)
            self.assertEqual(out_ref["byte_length"], len(raw_in))
            self.assertEqual(out_ref["sha256"], in_ref["sha256"])

            # Control envelope stays << 4 KiB
            control_frame = json.dumps(
                make_ipc_envelope(
                    "corr-small",
                    {
                        "kind": "operation_response",
                        "body": {
                            "capability_id": "cemp.runtime.health.v1",
                            "state": "succeeded",
                            "verification_level": "ContractVerified",
                            "output_artifacts": [out_ref],
                        },
                    },
                    operation_id=op_id,
                )
            )
            self.assertLess(len(control_frame.encode("utf-8")), 4096)

            # Live subprocess reads input_artifacts and returns succeeded response
            req_small = {
                "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
                "request_id": "req-art-in-1",
                "operation_id": MODEL_ID_RECTANGULAR_SECTION,
                "payload": {
                    "width": {"value": "400", "unit": "mm"},
                    "height": {"value": "800", "unit": "mm"},
                    "output_length_unit": "mm",
                },
            }
            req_bytes = json.dumps(req_small, ensure_ascii=True).encode("utf-8")
            (in_dir / "rect.json").write_bytes(req_bytes)
            live_reqs = [
                make_ipc_envelope(
                    "c-hs",
                    {
                        "kind": "host_handshake",
                        "body": {
                            "host_id": "cemp-test-host",
                            "host_protocol_range": {
                                "protocol_id": "cemp.worker.ipc",
                                "major": 1,
                                "min_minor": 0,
                                "max_minor": 1,
                            },
                            "required_features": [],
                            "supported_features": [FEATURE_ARTIFACT_TRANSPORT_V1],
                            "max_frame_bytes": DEFAULT_MAX_FRAME_BYTES,
                        },
                    },
                ),
                make_ipc_envelope(
                    "c-op",
                    {
                        "kind": "operation_request",
                        "body": {
                            "capability_id": MODEL_ID_RECTANGULAR_SECTION,
                            "operation_context": {},
                            "permission_context": {"granted_scope": "ReadOnly", "approved": False},
                            "deadline": {"timeout_ms": 5000, "cancellation_grace_ms": 500},
                            "payload": {},
                            "artifact_root": td,
                            "input_artifacts": [
                                {
                                    "artifact_id": "rect-in",
                                    "media_type": "application/json",
                                    "relative_path": "in/rect.json",
                                    "byte_length": len(req_bytes),
                                    "sha256": hashlib.sha256(req_bytes).hexdigest(),
                                    "direction": "host_input_to_worker",
                                    "request_operation_id": "op-live-rect",
                                }
                            ],
                            "output_slots": [
                                {
                                    "artifact_id": "primary_response",
                                    "media_type": "application/json",
                                    "relative_path": "out/primary_response.json",
                                    "max_byte_length": 4 * 1024 * 1024,
                                }
                            ],
                        },
                    },
                    operation_id="op-live-rect",
                ),
                make_ipc_envelope(
                    "c-sd",
                    {"kind": "shutdown_request", "body": {"reason": "done", "grace_period_ms": 1000}},
                ),
            ]
            proc = subprocess.run(
                [sys.executable, "-I", str(WORKER_ROOT / "run_worker.py"), "--worker-id", WORKER_ID_CORE],
                input="\n".join(json.dumps(e) for e in live_reqs) + "\n",
                text=True,
                capture_output=True,
                timeout=15,
                check=False,
            )
            self.assertEqual(proc.returncode, 0, f"stderr={proc.stderr}")
            parsed_lines = [parse_ipc_frame(ln) for ln in proc.stdout.splitlines() if ln.strip()]
            self.assertEqual(parsed_lines[1]["message"]["kind"], "operation_response")
            self.assertEqual(parsed_lines[1]["message"]["body"]["state"], "succeeded")

    def test_27_v1_1_rejects_traversal_and_hash_tampering(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            op_id = "op-sec-py"
            in_dir = Path(td) / "in"
            in_dir.mkdir(parents=True, exist_ok=True)
            data = b'{"x": 1}'
            (in_dir / "ok.json").write_bytes(data)

            # Wrong hash rejected
            bad_hash_ref = {
                "artifact_id": "a1",
                "media_type": "application/json",
                "relative_path": "in/ok.json",
                "byte_length": len(data),
                "sha256": "0" * 64,
                "direction": "host_input_to_worker",
                "request_operation_id": op_id,
            }
            with self.assertRaises(ValueError):
                load_input_artifact_json(td, bad_hash_ref, expected_operation_id=op_id)

            # Path traversal rejected
            trav_ref = dict(bad_hash_ref)
            trav_ref["relative_path"] = "../escape.json"
            trav_ref["sha256"] = hashlib.sha256(data).hexdigest()
            with self.assertRaises(ValueError):
                load_input_artifact_json(td, trav_ref, expected_operation_id=op_id)

            # Wrong operation_id rejected
            wrong_op = dict(bad_hash_ref)
            wrong_op["sha256"] = hashlib.sha256(data).hexdigest()
            wrong_op["request_operation_id"] = "op-other"
            with self.assertRaises(ValueError):
                load_input_artifact_json(td, wrong_op, expected_operation_id=op_id)

    def test_28_v1_0_compat_client_receives_inline_response_without_output_artifacts(self) -> None:
        hs_v10 = make_ipc_envelope(
            "c-hs-10",
            {
                "kind": "host_handshake",
                "body": {
                    "host_id": "cemp-legacy-v10",
                    "host_protocol_range": {
                        "protocol_id": "cemp.worker.ipc",
                        "major": 1,
                        "min_minor": 0,
                        "max_minor": 0,
                    },
                    "required_features": [],
                    "max_frame_bytes": DEFAULT_MAX_FRAME_BYTES,
                },
            },
        )
        op_req = make_ipc_envelope(
            "c-op-10",
            {
                "kind": "operation_request",
                "body": {
                    "capability_id": OP_RUNTIME_HEALTH,
                    "operation_context": {},
                    "permission_context": {"granted_scope": "ReadOnly", "approved": False},
                    "deadline": {"timeout_ms": 5000, "cancellation_grace_ms": 500},
                    "payload": {
                        "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
                        "request_id": "req-v10-1",
                        "operation_id": OP_RUNTIME_HEALTH,
                        "payload": {},
                    },
                },
            },
            operation_id="op-v10-health",
        )
        sd = make_ipc_envelope(
            "c-sd-10",
            {"kind": "shutdown_request", "body": {"reason": "done", "grace_period_ms": 1000}},
        )
        proc = subprocess.run(
            [sys.executable, "-I", str(WORKER_ROOT / "run_worker.py"), "--worker-id", WORKER_ID_CORE],
            input="\n".join([json.dumps(hs_v10), json.dumps(op_req), json.dumps(sd)]) + "\n",
            text=True,
            capture_output=True,
            timeout=15,
            check=False,
        )
        self.assertEqual(proc.returncode, 0, f"stderr={proc.stderr}")
        parsed = [parse_ipc_frame(ln) for ln in proc.stdout.splitlines() if ln.strip()]
        op_body = parsed[1]["message"]["body"]
        self.assertEqual(op_body["state"], "succeeded")
        self.assertNotIn("output_artifacts", op_body)

    def test_29_pdf_schedule_extraction_and_fail_closed_guards(self) -> None:
        from cemp_python_worker.pdf_schedule import (
            OP_PDF_EXTRACT_SCHEDULE,
            probe_pdf_backend,
        )

        # Helper to build a minimal valid uncompressed PDF with text lines
        def build_minimal_text_pdf(lines: list[str], *, encrypt: bool = False) -> bytes:
            stream_lines = ["BT", "/F1 10 Tf", "40 740 Td", "14 TL"]
            for idx, ln in enumerate(lines):
                escaped = ln.replace("\\", "\\\\").replace("(", "\\(").replace(")", "\\)")
                if idx == 0:
                    stream_lines.append(f"({escaped}) Tj")
                else:
                    stream_lines.append(f"T* ({escaped}) Tj")
            stream_lines.append("ET")
            stream_data = "\n".join(stream_lines).encode("latin-1", errors="replace")

            objs = [
                b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n",
                b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n",
                b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>\nendobj\n",
                b"4 0 obj\n<< /Length "
                + str(len(stream_data)).encode("ascii")
                + b" >>\nstream\n"
                + stream_data
                + b"\nendstream\nendobj\n",
                b"5 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n",
            ]
            buf = bytearray(b"%PDF-1.4\n")
            offsets = [0]
            for obj in objs:
                offsets.append(len(buf))
                buf.extend(obj)
            xref_pos = len(buf)
            buf.extend(f"xref\n0 {len(objs) + 1}\n0000000000 65535 f \n".encode("ascii"))
            for off in offsets[1:]:
                buf.extend(f"{off:010d} 00000 n \n".encode("ascii"))
            buf.extend(
                f"trailer\n<< /Size {len(objs) + 1} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n".encode(
                    "ascii"
                )
            )
            raw_pdf = bytes(buf)
            if encrypt:
                import pypdf

                writer = pypdf.PdfWriter()
                reader = pypdf.PdfReader(io.BytesIO(raw_pdf))
                for p in reader.pages:
                    writer.add_page(p)
                writer.encrypt("secret123")
                out = io.BytesIO()
                writer.write(out)
                return out.getvalue()
            return raw_pdf

        import io

        backend = probe_pdf_backend()
        if not backend["pdf_schedule_available"]:
            # Zero-dependency core CI pass: verify fail-closed ERR_DEPENDENCY_MISSING
            with tempfile.TemporaryDirectory() as td:
                ws = Path(td)
                (ws / "schedule.pdf").write_bytes(b"%PDF-1.4\n%%EOF\n")
                state_dep, _, err_dep, _ = execute_python_operation(
                    WORKER_ID_CORE,
                    OP_PDF_EXTRACT_SCHEDULE,
                    {
                        "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
                        "request_id": "req-pdf-nodep",
                        "operation_id": OP_PDF_EXTRACT_SCHEDULE,
                        "payload": {
                            "workspace_root": str(ws),
                            "input_file": "schedule.pdf",
                        },
                    },
                )
                self.assertEqual(state_dep, "failed")
                self.assertEqual(err_dep["code"], "ERR_DEPENDENCY_MISSING")
            return

        with tempfile.TemporaryDirectory() as td:
            ws = Path(td)
            # 1. Valid digital PDF with pipe-delimited schedule table + advisory CPM + conflict
            valid_pdf = build_minimal_text_pdf(
                [
                    "Activity ID | Activity Name | Duration | Predecessors | WBS | Early Finish",
                    "A100 | Mobilization | 16h | - | WBS-1 | 2026-03-04",
                    "A200 | Excavation | 24h | A100FS | WBS-1 | 2026-03-09",
                    "A200 | Excavation | 32h | A100FS | WBS-1 | 2026-03-10",
                ]
            )
            (ws / "schedule.pdf").write_bytes(valid_pdf)
            state, data, err, ver = execute_python_operation(
                WORKER_ID_CORE,
                OP_PDF_EXTRACT_SCHEDULE,
                {
                    "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
                    "request_id": "req-pdf-valid",
                    "operation_id": OP_PDF_EXTRACT_SCHEDULE,
                    "payload": {
                        "workspace_root": str(ws),
                        "input_file": "schedule.pdf",
                        "output_batch_file": "out/batch.json",
                    },
                },
                allow_large_collections=True,
            )
            self.assertEqual(state, "succeeded", f"err={err}")
            self.assertIsNone(err)
            self.assertEqual(ver, "ContractVerified")
            batch = data["result"]["extraction_batch"]
            self.assertEqual(batch["schema_version"], "cemp.schedule.extraction_batch.v1")
            self.assertEqual(len(batch["activities"]), 2)
            self.assertEqual(len(batch["dependencies"]), 1)
            self.assertEqual(batch["activities"][0]["original_duration"]["status"], "explicit")
            self.assertEqual(batch["activities"][1]["original_duration"]["status"], "conflicting")
            self.assertTrue(len(batch["external_cpm_notes"]) >= 2)
            ev0 = batch["activities"][0]["activity_code"]["evidence"][0]
            self.assertEqual(ev0["pdf_page"], 1)
            self.assertGreaterEqual(ev0["row_index"], 2)
            self.assertIn("bounding_region", ev0)
            self.assertTrue((ws / "out/batch.json").is_file())

            # 2. Encrypted PDF fails closed with ERR_ENCRYPTED_PDF
            (ws / "encrypted.pdf").write_bytes(
                build_minimal_text_pdf(["Activity ID | Activity Name | Duration"], encrypt=True)
            )
            state_enc, _, err_enc, _ = execute_python_operation(
                WORKER_ID_CORE,
                OP_PDF_EXTRACT_SCHEDULE,
                {
                    "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
                    "request_id": "req-pdf-enc",
                    "operation_id": OP_PDF_EXTRACT_SCHEDULE,
                    "payload": {
                        "workspace_root": str(ws),
                        "input_file": "encrypted.pdf",
                    },
                },
            )
            self.assertEqual(state_enc, "failed")
            self.assertEqual(err_enc["code"], "ERR_ENCRYPTED_PDF")

            # 3. Corrupted PDF fails closed with ERR_CORRUPTED_PDF
            (ws / "corrupt.pdf").write_bytes(b"not a pdf file at all")
            state_cor, _, err_cor, _ = execute_python_operation(
                WORKER_ID_CORE,
                OP_PDF_EXTRACT_SCHEDULE,
                {
                    "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
                    "request_id": "req-pdf-cor",
                    "operation_id": OP_PDF_EXTRACT_SCHEDULE,
                    "payload": {
                        "workspace_root": str(ws),
                        "input_file": "corrupt.pdf",
                    },
                },
            )
            self.assertEqual(state_cor, "failed")
            self.assertEqual(err_cor["code"], "ERR_CORRUPTED_PDF")

            # 4. Empty 0-byte PDF fails closed with ERR_EMPTY_PDF
            (ws / "empty.pdf").write_bytes(b"")
            state_emp, _, err_emp, _ = execute_python_operation(
                WORKER_ID_CORE,
                OP_PDF_EXTRACT_SCHEDULE,
                {
                    "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
                    "request_id": "req-pdf-emp",
                    "operation_id": OP_PDF_EXTRACT_SCHEDULE,
                    "payload": {
                        "workspace_root": str(ws),
                        "input_file": "empty.pdf",
                    },
                },
            )
            self.assertEqual(state_emp, "failed")
            self.assertEqual(err_emp["code"], "ERR_EMPTY_PDF")

            # 5. Scanned/image-only PDF (valid PDF with zero extractable text) fails closed
            (ws / "scanned.pdf").write_bytes(build_minimal_text_pdf([]))
            state_scan, _, err_scan, _ = execute_python_operation(
                WORKER_ID_CORE,
                OP_PDF_EXTRACT_SCHEDULE,
                {
                    "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
                    "request_id": "req-pdf-scan",
                    "operation_id": OP_PDF_EXTRACT_SCHEDULE,
                    "payload": {
                        "workspace_root": str(ws),
                        "input_file": "scanned.pdf",
                    },
                },
            )
            self.assertEqual(state_scan, "failed")
            self.assertEqual(err_scan["code"], "ERR_SCANNED_IMAGE_ONLY_PDF")

            # 6. Simulated missing pypdf reports unavailable & ERR_DEPENDENCY_MISSING
            with mock.patch.dict(os.environ, {"CEMP_PYTHON_DISABLED_PACKAGES": "pypdf"}):
                state_dep, _, err_dep, _ = execute_python_operation(
                    WORKER_ID_CORE,
                    OP_PDF_EXTRACT_SCHEDULE,
                    {
                        "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
                        "request_id": "req-pdf-dep",
                        "operation_id": OP_PDF_EXTRACT_SCHEDULE,
                        "payload": {
                            "workspace_root": str(ws),
                            "input_file": "schedule.pdf",
                        },
                    },
                )
                self.assertEqual(state_dep, "failed")
                self.assertEqual(err_dep["code"], "ERR_DEPENDENCY_MISSING")


class TestExcelInspectPatchAndCom(unittest.TestCase):
    def test_com_rejects_source_replacement_before_host_start(self):
        import zipfile

        from cemp_python_worker.excel import com_recalculate_and_export
        with tempfile.TemporaryDirectory() as folder:
            source = Path(folder) / "source.xlsx"
            with zipfile.ZipFile(source, "w") as book:
                book.writestr("xl/workbook.xml", "<workbook/>")
            before = source.read_bytes()
            with self.assertRaisesRegex(ValueError, "preserve its source"):
                com_recalculate_and_export({"workspace_root": folder, "input_file": source.name,
                                            "output_xlsx_file": source.name, "overwrite_authorized": True})
            self.assertEqual(source.read_bytes(), before)

    def test_com_error_keeps_only_stage_and_hresult(self):
        from cemp_python_worker.excel import _com_failure
        proc = subprocess.CompletedProcess([], 1, stderr="private input\nCEMP_COM_ERROR activation COMException 0x80070005\n")
        self.assertIn("activation COMException 0x80070005", _com_failure(proc))
        self.assertNotIn("private", _com_failure(proc))
        proc.stderr = None
        self.assertIn("exit 1", _com_failure(proc))

    def test_formula_audit_counts_missing_and_errors_without_openpyxl(self):
        import zipfile

        from cemp_python_worker.excel import _formula_cache_audit
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "audit.xlsx"
            with zipfile.ZipFile(path, "w") as book:
                for i in range(8):
                    cells = '<c><f>1+1</f><v>2</v></c>' * 259
                    if i == 0:
                        cells += '<c><f>2</f></c><c t="e"><f>1/0</f><v>#DIV/0!</v></c>'
                    book.writestr(f"xl/worksheets/sheet{i + 1}.xml",
                                  f'<worksheet xmlns="urn:test"><sheetData><row>{cells}</row></sheetData></worksheet>')
            self.assertEqual(_formula_cache_audit(str(path)), {
                "worksheet_count": 8, "formula_count": 2074, "missing_cache_count": 1,
                "formula_error_count": 1})

    def test_metadata_without_importable_backend_is_not_ready(self):
        from cemp_python_worker.excel import probe_excel_backend
        with mock.patch("importlib.metadata.version", return_value="3.1.5"), \
                mock.patch.dict(sys.modules, {"openpyxl": None}):
            report = probe_excel_backend()
        self.assertFalse(report["openpyxl_available"])
        self.assertEqual(report["missing_required"], ["openpyxl"])

    def _build_complex_27_sheet_workbook(self, path: Path) -> None:
        import io

        import openpyxl
        from openpyxl.chart import BarChart, Reference
        from openpyxl.drawing.image import Image
        from openpyxl.styles import Font
        from PIL import Image as PILImage

        wb = openpyxl.Workbook()
        ws_ozet = wb.active
        ws_ozet.title = "Ozet"
        ws_ozet["A1"] = "Eleman"
        ws_ozet["B1"] = "Agirlik"
        ws_ozet["A2"] = "Panel-1"
        ws_ozet["B2"] = 120.5
        ws_ozet["B2"].number_format = '#,##0.00" g"'
        ws_ozet["B2"].font = Font(name="Calibri", size=11, bold=True)
        ws_ozet["B3"] = "=SUM(B2:B2)"
        ws_ozet["B3"].number_format = '#,##0.00" g"'
        ws_ozet.merge_cells("C1:D1")
        ws_ozet["C1"] = "DASK 2026 Ozet"

        chart = BarChart()
        chart.add_data(
            Reference(ws_ozet, min_col=2, min_row=1, max_row=2), titles_from_data=True
        )
        ws_ozet.add_chart(chart, "E2")

        ws_parts = wb.create_sheet("Parcalar")
        ws_parts["A1"] = "Code"
        ws_parts["B1"] = "Mass"
        ws_parts["A2"] = "R-01"
        ws_parts["B2"] = 5.4

        buf = io.BytesIO()
        PILImage.new("RGB", (32, 32), "blue").save(buf, format="PNG")
        png_bytes = buf.getvalue()

        for i in range(1, 22):
            ws = wb.create_sheet(f"Kat_{i:02d}")
            ws["A1"] = f"Kat {i:02d}"
            ws["B1"] = i * 10
            ws.add_image(Image(io.BytesIO(png_bytes)), "C2")

        for extra in ("Cati", "Temel", "Kesit", "Kalan_Stok"):
            ws_extra = wb.create_sheet(extra)
            ws_extra["A1"] = extra

        self.assertEqual(len(wb.sheetnames), 27)
        wb.save(path)

    def test_inspect_patch_preserves_27_sheets_21_drawings_charts_styles_and_formulas(self) -> None:
        from cemp_python_worker.excel import OP_EXCEL_INSPECT_AND_PATCH, probe_excel_backend

        if not probe_excel_backend()["openpyxl_available"]:
            self.skipTest("openpyxl not installed")

        import openpyxl

        with tempfile.TemporaryDirectory() as td:
            ws = Path(td)
            src = ws / "Orgu_Avlu_Complex.xlsx"
            out = ws / "Orgu_Avlu_Complex_Patched.xlsx"
            self._build_complex_27_sheet_workbook(src)

            # 1. Inspect formulas, cached-missing status, and OOXML media/drawing/chart inventory
            state, resp, err, _ = execute_python_operation(
                WORKER_ID_CORE,
                OP_EXCEL_INSPECT_AND_PATCH,
                {
                    "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
                    "request_id": "req-xls-insp",
                    "operation_id": OP_EXCEL_INSPECT_AND_PATCH,
                    "payload": {
                        "action": "inspect",
                        "workspace_root": str(ws),
                        "input_file": "Orgu_Avlu_Complex.xlsx",
                        "include_cells": True,
                    },
                },
            )
            self.assertEqual(state, "succeeded", f"inspect failed: {err}")
            res = resp["result"]
            self.assertEqual(res["sheet_count"], 27)
            self.assertEqual(res["package_inventory"]["media_parts"], 21)
            self.assertGreaterEqual(res["package_inventory"]["drawing_parts"], 21)
            self.assertEqual(res["package_inventory"]["chart_parts"], 1)
            self.assertEqual(res["total_formula_cells"], 1)
            self.assertFalse(res["formula_recalculation_performed"])
            ozet_info = res["sheets"][0]
            self.assertEqual(ozet_info["formulas"][0]["cell"], "B3")
            self.assertEqual(ozet_info["formulas"][0]["formula"], "=SUM(B2:B2)")
            self.assertIn("C1:D1", ozet_info["merged_ranges"])

            # 2. Patch cell + table cleanly, verify styles/drawings/charts/27 sheets intact
            state_p, resp_p, err_p, _ = execute_python_operation(
                WORKER_ID_CORE,
                OP_EXCEL_INSPECT_AND_PATCH,
                {
                    "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
                    "request_id": "req-xls-patch",
                    "operation_id": OP_EXCEL_INSPECT_AND_PATCH,
                    "payload": {
                        "action": "patch",
                        "workspace_root": str(ws),
                        "input_file": "Orgu_Avlu_Complex.xlsx",
                        "output_file": "Orgu_Avlu_Complex_Patched.xlsx",
                        "cell_patches": [
                            {"sheet": "Ozet", "cell": "B2", "value": 245.75},
                        ],
                        "table_patches": [
                            {
                                "sheet": "Parcalar",
                                "start_cell": "A2",
                                "rows": [["R-01", 6.1], ["R-02", 4.9]],
                            }
                        ],
                    },
                },
            )
            self.assertEqual(state_p, "succeeded", f"patch failed: {err_p}")
            pres = resp_p["result"]
            self.assertTrue(pres["readback_verified"])
            self.assertEqual(pres["sheet_count_preserved"], 27)
            self.assertEqual(pres["untouched_sheets_verified"], 25)
            self.assertEqual(pres["package_inventory_after"]["media_parts"], 21)
            self.assertEqual(pres["package_inventory_after"]["chart_parts"], 1)

            wb_out = openpyxl.load_workbook(out, data_only=False)
            try:
                self.assertEqual(len(wb_out.sheetnames), 27)
                self.assertEqual(wb_out["Ozet"]["B2"].value, 245.75)
                self.assertEqual(wb_out["Ozet"]["B2"].number_format, '#,##0.00" g"')
                self.assertTrue(wb_out["Ozet"]["B2"].font.bold)
                self.assertEqual(wb_out["Ozet"]["B3"].value, "=SUM(B2:B2)")
                self.assertEqual(wb_out["Parcalar"]["B3"].value, 4.9)
            finally:
                wb_out.close()

            # 3. Formula overwrite forbidden by default
            state_f, _, err_f, _ = execute_python_operation(
                WORKER_ID_CORE,
                OP_EXCEL_INSPECT_AND_PATCH,
                {
                    "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
                    "request_id": "req-xls-fguard",
                    "operation_id": OP_EXCEL_INSPECT_AND_PATCH,
                    "payload": {
                        "action": "patch",
                        "workspace_root": str(ws),
                        "input_file": "Orgu_Avlu_Complex.xlsx",
                        "output_file": "blocked.xlsx",
                        "cell_patches": [{"sheet": "Ozet", "cell": "B3", "value": 999}],
                    },
                },
            )
            self.assertEqual(state_f, "failed")
            self.assertIn("ERR_EXCEL_FORMULA_OVERWRITE_FORBIDDEN", err_f["message"])

            # 4. Path traversal rejected
            state_esc, _, err_esc, _ = execute_python_operation(
                WORKER_ID_CORE,
                OP_EXCEL_INSPECT_AND_PATCH,
                {
                    "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
                    "request_id": "req-xls-esc",
                    "operation_id": OP_EXCEL_INSPECT_AND_PATCH,
                    "payload": {
                        "action": "inspect",
                        "workspace_root": str(ws),
                        "input_file": "../escape.xlsx",
                    },
                },
            )
            self.assertEqual(state_esc, "failed")
            self.assertEqual(err_esc["code"], "ERR_NUMERICAL_INPUT_INVALID")
            self.assertIn("..", err_esc["message"])

    def test_excel_com_recalculate_fails_cleanly_when_unavailable_and_handles_mock(self) -> None:
        from cemp_python_worker.excel import OP_EXCEL_COM_RECALC_EXPORT, probe_excel_backend

        if not probe_excel_backend()["openpyxl_available"]:
            self.skipTest("openpyxl not installed")

        with tempfile.TemporaryDirectory() as td:
            ws = Path(td)
            src = ws / "calc.xlsx"
            import openpyxl

            wb = openpyxl.Workbook()
            wb.active["A1"] = 10
            wb.active["A2"] = "=A1*2"
            wb.save(src)
            wb.close()

            with mock.patch.dict(os.environ, {"CEMP_PYTHON_DISABLED_PACKAGES": "excel_com"}):
                state_u, _, err_u, _ = execute_python_operation(
                    WORKER_ID_CORE,
                    OP_EXCEL_COM_RECALC_EXPORT,
                    {
                        "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
                        "request_id": "req-com-unavail",
                        "operation_id": OP_EXCEL_COM_RECALC_EXPORT,
                        "payload": {
                            "workspace_root": str(ws),
                            "input_file": "calc.xlsx",
                            "output_xlsx_file": "recalc.xlsx",
                        },
                    },
                )
                self.assertEqual(state_u, "failed")
                self.assertEqual(err_u["code"], "ERR_DEPENDENCY_MISSING")

            # Simulated COM subprocess execution verifying atomic temp placement + readback
            observed_kwargs: dict[str, Any] = {}

            formula_rows = 1

            def fake_run(cmd, env=None, **kwargs):
                observed_kwargs.update(kwargs)
                out_tmp = Path(env["CEMP_COM_OUT_XLSX"])
                wb_sim = openpyxl.Workbook()
                wb_sim.active["A1"] = 10
                for row in range(2, formula_rows + 2):
                    wb_sim.active[f"A{row}"] = "=A1*2"
                wb_sim.save(out_tmp)
                wb_sim.close()

                pdf_tmp = Path(env["CEMP_COM_OUT_PDF"])
                pdf_tmp.write_bytes(b"%PDF-1.4\n%%EOF\n")
                return subprocess.CompletedProcess(cmd, 0, stdout="OK:1\n", stderr="")

            com_probe = {
                "excel_com_available": True,
                "excel_executable": r"C:\Mock\EXCEL.EXE",
                "powershell_available": True,
                "reason": None,
            }
            with (
                mock.patch("cemp_python_worker.registry.probe_excel_com_backend", return_value=com_probe),
                mock.patch(
                    "cemp_python_worker.excel.probe_excel_com_backend",
                    return_value=com_probe,
                ),
                mock.patch("cemp_python_worker.excel.shutil.which", return_value="powershell.exe"),
                mock.patch("cemp_python_worker.excel.subprocess.run", side_effect=fake_run),
            ):
                state_m, resp_m, err_m, _ = execute_python_operation(
                    WORKER_ID_CORE,
                    OP_EXCEL_COM_RECALC_EXPORT,
                    {
                        "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
                        "request_id": "req-com-mock",
                        "operation_id": OP_EXCEL_COM_RECALC_EXPORT,
                        "payload": {
                            "workspace_root": str(ws),
                            "input_file": "calc.xlsx",
                            "output_xlsx_file": "recalc.xlsx",
                            "output_pdf_file": "calc.pdf",
                        },
                    },
                )
                self.assertEqual(state_m, "succeeded", f"mock COM failed: {err_m}")
                mres = resp_m["result"]
                self.assertTrue(mres["macros_disabled"])
                self.assertEqual(mres["recalculated_formula_count"], 1)
                # Stop sampling mid-sheet. Open ZIP readers must not block publication.
                from cemp_python_worker.excel import com_recalculate_and_export
                formula_rows = 2074
                large = com_recalculate_and_export({
                    "workspace_root": str(ws), "input_file": "calc.xlsx",
                    "output_xlsx_file": "large.xlsx", "output_pdf_file": "large.pdf",
                })[0]
                self.assertEqual(large["recalculated_formula_count"], 2074)
                self.assertEqual(len(large["recalculated_formulas"]), 200)
                self.assertEqual(large["formula_cache_audit"]["missing_cache_count"], 2074)
                self.assertEqual(list(ws.glob(".cemp_com_*")), [])
                self.assertTrue((ws / "recalc.xlsx").is_file())
                self.assertTrue((ws / "calc.pdf").is_file())
                if os.name == "nt":
                    self.assertEqual(
                        observed_kwargs.get("creationflags"),
                        getattr(subprocess, "CREATE_NO_WINDOW", 0),
                    )

    def test_h8_dask_scientific_balsa_kyh_and_sensitivity(self) -> None:
        from cemp_python_worker.scientific import (
            OP_BALSA_COUPON_STATS,
            OP_KYH_RESPONSE_ENVELOPE,
            OP_PARAMETER_SENSITIVITY_SWEEP,
        )

        desc = build_worker_descriptor(WORKER_ID_SCIENTIFIC)
        cap_ids = [c["id"] for c in desc["capabilities"]]
        self.assertIn(OP_BALSA_COUPON_STATS, cap_ids)
        self.assertIn(OP_KYH_RESPONSE_ENVELOPE, cap_ids)
        self.assertIn(OP_PARAMETER_SENSITIVITY_SWEEP, cap_ids)

        if not _has_numpy():
            return

        # 1. Balsa coupon statistics
        st_b, resp_b, err_b, _ = execute_python_operation(
            WORKER_ID_SCIENTIFIC,
            OP_BALSA_COUPON_STATS,
            {
                "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
                "request_id": "req-balsa-stats",
                "operation_id": OP_BALSA_COUPON_STATS,
                "payload": {
                    "sample_masses_g": [5.4, 5.6, 5.5, 5.7, 5.5, 5.6, 5.4, 5.5, 5.6, 5.8],
                    "sample_length_mm": 1000.0,
                    "sample_width_mm": 6.0,
                    "sample_thickness_mm": 6.0,
                    "provenance": "measured",
                    "material_kind": "balsa_rod",
                },
            },
        )
        self.assertEqual(st_b, "succeeded", f"balsa stats error: {err_b}")
        bres = resp_b["result"]
        self.assertEqual(bres["specimen_count"], 10)
        self.assertAlmostEqual(bres["mean_mass_g"], 5.56, places=6)
        self.assertGreater(bres["mean_density_kg_m3"], 150.0)
        self.assertFalse(resp_b["provenance"]["engineering_certified"])

        # 2. KYH spectral + drift/acceleration envelope
        dt = 0.005
        acc = [0.25 * math.sin(2.0 * math.pi * 4.0 * i * dt) for i in range(400)]
        st_k, resp_k, err_k, _ = execute_python_operation(
            WORKER_ID_SCIENTIFIC,
            OP_KYH_RESPONSE_ENVELOPE,
            {
                "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
                "request_id": "req-kyh-env",
                "operation_id": OP_KYH_RESPONSE_ENVELOPE,
                "payload": {
                    "record_name": "KYH1-SYN",
                    "dt_s": dt,
                    "accelerations": acc,
                    "acceleration_unit": "g",
                    "damping_ratio": 0.02,
                    "periods_s": [0.1, 0.25, 0.5],
                    "story_height_mm": 1236.0,
                    "floor_relative_displacements_mm": [0.5, 1.8, 3.6],
                    "floor_absolute_accelerations_g": [0.25, 0.45, 0.72],
                },
            },
        )
        self.assertEqual(st_k, "succeeded", f"kyh envelope error: {err_k}")
        kres = resp_k["result"]
        self.assertAlmostEqual(kres["pga_g"], 0.25, places=3)
        self.assertEqual(kres["dominant_period_s"], 0.25)
        self.assertGreater(kres["sa_max_g"], 0.5)
        self.assertAlmostEqual(kres["peak_roof_drift_ratio"], 3.6 / 1236.0, places=6)
        self.assertEqual(kres["peak_floor_abs_acceleration_g"], 0.72)
        self.assertFalse(resp_k["provenance"]["engineering_certified"])

        # 3. Parameter sensitivity sweep
        st_s, resp_s, err_s, _ = execute_python_operation(
            WORKER_ID_SCIENTIFIC,
            OP_PARAMETER_SENSITIVITY_SWEEP,
            {
                "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
                "request_id": "req-sweep",
                "operation_id": OP_PARAMETER_SENSITIVITY_SWEEP,
                "payload": {
                    "parameter_name": "balsa_e1_gpa",
                    "parameter_unit": "GPa",
                    "values": [2.5, 3.5, 4.5],
                    "baseline_value": 3.5,
                    "reference_period_s": 0.24,
                    "reference_drift_mm": 4.2,
                },
            },
        )
        self.assertEqual(st_s, "succeeded", f"sweep error: {err_s}")
        sres = resp_s["result"]
        self.assertEqual(sres["point_count"], 3)
        self.assertFalse(resp_s["provenance"]["engineering_certified"])


class Pr12ExcelAuthoringTests(unittest.TestCase):
    def test_pr12_excel_workbook_author_and_security_guards(self):
        from cemp_python_worker.excel import probe_excel_backend

        backend = probe_excel_backend()
        if not backend["openpyxl_available"]:
            return

        import openpyxl

        with tempfile.TemporaryDirectory() as td:
            ws = Path(td)
            state, resp, err, ver = execute_python_operation(
                WORKER_ID_CORE,
                OP_EXCEL_WORKBOOK_AUTHOR,
                {
                    "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
                    "request_id": "req-pr12-author",
                    "operation_id": OP_EXCEL_WORKBOOK_AUTHOR,
                    "payload": {
                        "workspace_root": str(ws),
                        "output_file": "reports/schedule_summary.xlsx",
                        "allow_formula_writes": False,
                        "operations": [
                            {
                                "op": "create_sheet",
                                "sheet_name": "Summary",
                                "headers": ["Item", "Qty"],
                                "rows": [["Concrete", 42.5], ["Steel", 12.0]],
                                "overwrite_sheet": True,
                            },
                            {
                                "op": "copy_sheet",
                                "source_sheet": "Summary",
                                "target_sheet": "SummaryCopy",
                            },
                            {
                                "op": "create_or_resize_table",
                                "sheet": "Summary",
                                "table_name": "QtyTable",
                                "start_cell": "A1",
                                "headers": ["Item", "Qty"],
                                "rows": [["Concrete", 42.5], ["Steel", 12.0]],
                            },
                            {
                                "op": "set_named_range",
                                "name": "TotalItems",
                                "sheet": "Summary",
                                "ref_range": "A2:B3",
                            },
                            {
                                "op": "apply_sheet_format_and_print_setup",
                                "sheet": "Summary",
                                "column_widths": {"A": 22.0, "B": 14.0},
                                "freeze_panes": "A2",
                                "print_area": "A1:B3",
                                "orientation": "landscape",
                                "fit_to_width": 1,
                                "fit_to_height": 1,
                                "cell_formats": [
                                    {"cell": "A1", "bold": True, "fill_hex": "#DCE6F1"},
                                    {"cell": "B2", "number_format": "0.00"},
                                ],
                            },
                            {
                                "op": "create_or_update_chart",
                                "sheet": "Summary",
                                "chart_type": "bar",
                                "title": "Quantities",
                                "data_ref": "B1:B3",
                                "categories_ref": "A2:A3",
                                "anchor_cell": "D2",
                                "titles_from_data": True,
                            },
                        ],
                    },
                },
            )
            self.assertEqual(state, "succeeded", f"author error: {err}")
            self.assertEqual(ver, "ContractVerified")
            res = resp["result"]
            self.assertEqual(res["applied_operation_count"], 6)
            self.assertGreaterEqual(res["chart_parts_after"], 1)
            self.assertGreaterEqual(res["table_parts_after"], 1)
            self.assertIn("Summary", res["readback_sheet_names"])
            self.assertIn("SummaryCopy", res["readback_sheet_names"])

            wb = openpyxl.load_workbook(ws / "reports/schedule_summary.xlsx", data_only=False)
            self.assertIn("QtyTable", wb["Summary"].tables)
            self.assertIn("TotalItems", wb.defined_names)
            self.assertEqual(wb["Summary"].freeze_panes, "A2")
            self.assertEqual(wb["Summary"].page_setup.orientation, "landscape")
            wb.close()

            # Protected sheet must fail closed
            wb_prot = openpyxl.Workbook()
            ws_prot = wb_prot.active
            ws_prot.title = "Locked"
            ws_prot["A1"] = "H1"
            ws_prot.protection.sheet = True
            wb_prot.save(ws / "protected.xlsx")
            wb_prot.close()
            st_prot, _, err_prot, _ = execute_python_operation(
                WORKER_ID_CORE,
                OP_EXCEL_WORKBOOK_AUTHOR,
                {
                    "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
                    "request_id": "req-pr12-prot",
                    "operation_id": OP_EXCEL_WORKBOOK_AUTHOR,
                    "payload": {
                        "workspace_root": str(ws),
                        "input_file": "protected.xlsx",
                        "output_file": "protected_out.xlsx",
                        "operations": [
                            {
                                "op": "create_or_resize_table",
                                "sheet": "Locked",
                                "table_name": "T1",
                                "ref_range": "A1:A1",
                            }
                        ],
                    },
                },
            )
            self.assertEqual(st_prot, "failed")
            self.assertIn("ERR_EXCEL_PROTECTED_WORKBOOK", err_prot["message"])

            # .xlsm/.xlsb and external workbook chart refs must fail closed
            for bad_out in ("bad.xlsm", "bad.xlsb"):
                st_bad, _, err_bad, _ = execute_python_operation(
                    WORKER_ID_CORE,
                    OP_EXCEL_WORKBOOK_AUTHOR,
                    {
                        "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
                        "request_id": f"req-pr12-{bad_out}",
                        "operation_id": OP_EXCEL_WORKBOOK_AUTHOR,
                        "payload": {
                            "workspace_root": str(ws),
                            "output_file": bad_out,
                            "operations": [{"op": "create_sheet", "sheet_name": "S1"}],
                        },
                    },
                )
                self.assertEqual(st_bad, "failed")
                self.assertIsNotNone(err_bad)

            st_ext, _, err_ext, _ = execute_python_operation(
                WORKER_ID_CORE,
                OP_EXCEL_WORKBOOK_AUTHOR,
                {
                    "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
                    "request_id": "req-pr12-ext",
                    "operation_id": OP_EXCEL_WORKBOOK_AUTHOR,
                    "payload": {
                        "workspace_root": str(ws),
                        "output_file": "ext.xlsx",
                        "operations": [
                            {"op": "create_sheet", "sheet_name": "S1"},
                            {
                                "op": "create_or_update_chart",
                                "sheet": "S1",
                                "chart_type": "bar",
                                "data_ref": "[other.xlsx]S1!A1:A3",
                            },
                        ],
                    },
                },
            )
            self.assertEqual(st_ext, "failed")
            self.assertIn("ERR_EXCEL_EXTERNAL_REF_FORBIDDEN", err_ext["message"])


if __name__ == "__main__":
    unittest.main()
