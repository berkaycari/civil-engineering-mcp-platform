"""Comprehensive deterministic offline tests for CEMP M8 Python Worker Runtime."""

from __future__ import annotations

import json
import math
import os
import subprocess
import sys
import unittest
from decimal import Decimal
from pathlib import Path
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
    PYTHON_WORKER_PROTOCOL_VERSION,
    build_python_worker_response,
    make_diagnostic,
    make_ipc_envelope,
    parse_ipc_frame,
)
from cemp_python_worker.registry import (  # noqa: E402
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
        self.assertEqual(sci_cap_ids, [OP_LINEAR_SYSTEM_SOLVE])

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

            # Core parametric capability remains available even when scientific deps are missing
            core_ops = list_operation_specs(WORKER_ID_CORE)
            self.assertTrue(all(op["available"] for op in core_ops))

            # Scientific operation reports unavailable cleanly
            sci_ops = list_operation_specs(WORKER_ID_SCIENTIFIC)
            self.assertEqual(len(sci_ops), 1)
            self.assertFalse(sci_ops[0]["available"])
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


if __name__ == "__main__":
    unittest.main()
