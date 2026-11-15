"""Optional scientific computing operations (NumPy / SciPy) with strict numerical semantics."""

from __future__ import annotations

import importlib.metadata
import math
from typing import Any, Dict, List, Optional, Tuple

from .protocol import (
    PYTHON_WORKER_PROTOCOL_VERSION,
    canonical_json_sha256,
    is_env_var_blocked_test_override,
    make_diagnostic,
    utc_now_iso,
)

OP_LINEAR_SYSTEM_SOLVE = "cemp.scientific.linear_system.solve.v1"
ALGORITHM_VERSION_LINEAR_SYSTEM = "1.0.0"

MAX_MATRIX_DIMENSION = 256
DEFAULT_CONDITION_THRESHOLD = 1e12
DEFAULT_RESIDUAL_TOLERANCE = 1e-9

_ALLOWED_LINEAR_KEYS = frozenset(
    {
        "matrix_a",
        "vector_b",
        "matrix_unit",
        "rhs_unit",
        "solution_unit",
        "condition_threshold",
        "residual_tolerance",
    }
)


def probe_scientific_backend() -> Dict[str, Any]:
    """Checks availability and versions of optional scientific packages without failing runtime startup."""
    numpy_version: Optional[str] = None
    scipy_version: Optional[str] = None
    missing: List[str] = []

    if is_env_var_blocked_test_override("numpy"):
        missing.append("numpy")
    else:
        try:
            import numpy as np  # type: ignore

            numpy_version = getattr(np, "__version__", None) or importlib.metadata.version("numpy")
        except Exception:
            missing.append("numpy")

    if is_env_var_blocked_test_override("scipy"):
        missing.append("scipy")
    else:
        try:
            import scipy  # type: ignore

            scipy_version = getattr(scipy, "__version__", None) or importlib.metadata.version("scipy")
        except Exception:
            missing.append("scipy")

    return {
        "numpy_available": numpy_version is not None,
        "numpy_version": numpy_version,
        "scipy_available": scipy_version is not None,
        "scipy_version": scipy_version,
        "linear_system_available": numpy_version is not None,
        "missing_required": ["numpy"] if numpy_version is None else [],
        "missing_optional": ["scipy"] if scipy_version is None else [],
    }


def _validate_finite_float(val: Any, context: str) -> float:
    if isinstance(val, bool) or not isinstance(val, (int, float)):
        raise ValueError(f"{context} must be a finite real number")
    f = float(val)
    if not math.isfinite(f):
        raise ValueError(f"{context} contains non-finite value (NaN or Infinity)")
    if abs(f) > 1e100:
        raise ValueError(f"{context} exceeds bounded magnitude ceiling (1e100)")
    return f


def _validate_unit_label(raw: Any, field: str) -> str:
    if not isinstance(raw, str) or not raw.strip():
        raise ValueError(
            f"Missing explicit '{field}'; unit metadata is mandatory (use 'dimensionless' if unitless)"
        )
    cleaned = raw.strip()
    if len(cleaned) > 64:
        raise ValueError(f"Unit label '{field}' exceeds 64 characters")
    return cleaned


def solve_linear_system(payload: Dict[str, Any]) -> Tuple[Dict[str, Any], List[Dict[str, Any]], Dict[str, Any], str]:
    """Solves bounded A * x = b using NumPy (and SciPy when available) with explicit diagnostics."""
    backend = probe_scientific_backend()
    if not backend["numpy_available"]:
        raise RuntimeError(
            "DEPENDENCY_MISSING: Optional scientific package 'numpy' is not installed in this Python environment."
        )

    unknown = set(payload.keys()) - _ALLOWED_LINEAR_KEYS
    if unknown:
        raise ValueError(f"Unknown input field(s) rejected: {sorted(unknown)}")

    matrix_raw = payload.get("matrix_a")
    vector_raw = payload.get("vector_b")
    if not isinstance(matrix_raw, list) or not matrix_raw:
        raise ValueError("'matrix_a' must be a non-empty 2D square numeric array")
    if not isinstance(vector_raw, list) or not vector_raw:
        raise ValueError("'vector_b' must be a non-empty 1D numeric array")

    n = len(matrix_raw)
    if n > MAX_MATRIX_DIMENSION:
        raise ValueError(
            f"Matrix dimension {n} exceeds bounded maximum ({MAX_MATRIX_DIMENSION})"
        )
    if len(vector_raw) != n:
        raise ValueError(
            f"Dimension mismatch: matrix_a has {n} rows, vector_b has {len(vector_raw)} entries"
        )

    matrix_clean: List[List[float]] = []
    for r_idx, row in enumerate(matrix_raw):
        if not isinstance(row, list) or len(row) != n:
            raise ValueError(
                f"Matrix row {r_idx} must have length {n} (square matrix required)"
            )
        matrix_clean.append(
            [_validate_finite_float(cell, f"matrix_a[{r_idx}][{c_idx}]") for c_idx, cell in enumerate(row)]
        )

    vector_clean = [
        _validate_finite_float(cell, f"vector_b[{idx}]") for idx, cell in enumerate(vector_raw)
    ]

    matrix_unit = _validate_unit_label(payload.get("matrix_unit"), "matrix_unit")
    rhs_unit = _validate_unit_label(payload.get("rhs_unit"), "rhs_unit")
    solution_unit = _validate_unit_label(payload.get("solution_unit"), "solution_unit")

    cond_threshold = DEFAULT_CONDITION_THRESHOLD
    if "condition_threshold" in payload and payload["condition_threshold"] is not None:
        cond_threshold = _validate_finite_float(payload["condition_threshold"], "condition_threshold")
        if cond_threshold <= 0.0:
            raise ValueError("'condition_threshold' must be strictly positive")

    residual_tol = DEFAULT_RESIDUAL_TOLERANCE
    if "residual_tolerance" in payload and payload["residual_tolerance"] is not None:
        residual_tol = _validate_finite_float(payload["residual_tolerance"], "residual_tolerance")
        if residual_tol <= 0.0:
            raise ValueError("'residual_tolerance' must be strictly positive")

    import numpy as np  # type: ignore

    a = np.array(matrix_clean, dtype=np.float64)
    b = np.array(vector_clean, dtype=np.float64)

    cond_val = float(np.linalg.cond(a))
    if not math.isfinite(cond_val):
        raise ValueError("ERR_SINGULAR_SYSTEM: Matrix A is singular (infinite condition number).")

    scipy_used = False
    solver_identity = "numpy.linalg.solve"
    solver_version = str(backend["numpy_version"])
    method_name = "LAPACK LU factorization (IEEE-754 float64)"

    try:
        if backend["scipy_available"]:
            import scipy.linalg  # type: ignore

            x = scipy.linalg.solve(a, b, assume_a="gen")
            scipy_used = True
            solver_identity = "scipy.linalg.solve"
            solver_version = str(backend["scipy_version"])
        else:
            x = np.linalg.solve(a, b)
    except Exception as exc:
        raise ValueError(f"ERR_SINGULAR_SYSTEM: Linear solver failed: {exc}") from exc

    if not np.all(np.isfinite(x)):
        raise ValueError("ERR_SOLVER_NONFINITE: Linear solver produced non-finite solution entries.")

    residual_vec = a @ x - b
    residual_norm_l2 = float(np.linalg.norm(residual_vec, ord=2))
    b_norm_l2 = float(np.linalg.norm(b, ord=2))
    relative_residual = residual_norm_l2 / b_norm_l2 if b_norm_l2 > 0.0 else residual_norm_l2

    if not (math.isfinite(residual_norm_l2) and math.isfinite(relative_residual)):
        raise ValueError("ERR_RESIDUAL_NONFINITE: Computed residual is non-finite.")

    if relative_residual > residual_tol:
        raise ValueError(
            f"ERR_RESIDUAL_TOLERANCE_EXCEEDED: Relative residual {relative_residual:.3e} exceeds tolerance {residual_tol:.3e}"
        )

    diagnostics: List[Dict[str, Any]] = []
    verification_state = "NumericallyChecked"
    if cond_val > cond_threshold:
        diagnostics.append(
            make_diagnostic(
                "ILL_CONDITIONED_SYSTEM",
                "warning",
                f"Matrix condition number {cond_val:.3e} exceeds threshold {cond_threshold:.3e}; solution may lose floating-point precision.",
                field="matrix_a",
                recovery_hint="Check scaling/units or perform independent engineering review.",
            )
        )
        verification_state = "RequiresEngineeringReview"

    if not scipy_used:
        diagnostics.append(
            make_diagnostic(
                "OPTIONAL_SCIPY_UNAVAILABLE",
                "info",
                "SciPy not installed; solved using NumPy LAPACK backend.",
            )
        )

    solution_list = [float(v) for v in x.tolist()]
    canonical_inputs = {
        "operation_id": OP_LINEAR_SYSTEM_SOLVE,
        "algorithm_version": ALGORITHM_VERSION_LINEAR_SYSTEM,
        "matrix_a": matrix_clean,
        "vector_b": vector_clean,
        "matrix_unit": matrix_unit,
        "rhs_unit": rhs_unit,
        "solution_unit": solution_unit,
        "condition_threshold": cond_threshold,
        "residual_tolerance": residual_tol,
    }
    input_sha256 = canonical_json_sha256(canonical_inputs)

    result_body: Dict[str, Any] = {
        "operation_id": OP_LINEAR_SYSTEM_SOLVE,
        "dimension": n,
        "solution": solution_list,
        "solution_unit": solution_unit,
        "matrix_unit": matrix_unit,
        "rhs_unit": rhs_unit,
        "numerical_semantics": {
            "mode": "FloatingPointApproximate",
            "dtype": "float64",
            "algorithm": "LU partial pivoting",
            "method": method_name,
            "solver_identity": solver_identity,
            "solver_version": solver_version,
            "numpy_version": backend["numpy_version"],
            "scipy_version": backend["scipy_version"],
            "residual_tolerance": residual_tol,
            "condition_threshold": cond_threshold,
            "exact_mathematical_claim": False,
        },
        "metrics": {
            "condition_estimate": cond_val,
            "residual_norm_l2": residual_norm_l2,
            "relative_residual": relative_residual,
            "finiteness_verified": True,
        },
    }
    output_sha256 = canonical_json_sha256(result_body)

    provenance = {
        "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
        "operation_id": OP_LINEAR_SYSTEM_SOLVE,
        "algorithm_version": ALGORITHM_VERSION_LINEAR_SYSTEM,
        "input_sha256": input_sha256,
        "output_sha256": output_sha256,
        "engineering_certified": False,
        "executed_at_utc": utc_now_iso(),
    }

    return result_body, diagnostics, provenance, verification_state
