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

OP_BALSA_COUPON_STATS = "cemp.scientific.balsa_coupon_stats.v1"
ALGORITHM_VERSION_BALSA_STATS = "1.0.0"

OP_KYH_RESPONSE_ENVELOPE = "cemp.scientific.kyh_response_envelope.v1"
ALGORITHM_VERSION_KYH_ENVELOPE = "1.0.0"

OP_PARAMETER_SENSITIVITY_SWEEP = "cemp.scientific.parameter_sensitivity_sweep.v1"
ALGORITHM_VERSION_SWEEP = "1.0.0"

STANDARD_GRAVITY_MPS2 = 9.80665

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


_ALLOWED_BALSA_KEYS = frozenset(
    {
        "sample_masses_g",
        "sample_length_mm",
        "sample_width_mm",
        "sample_thickness_mm",
        "provenance",
        "material_kind",
        "reference_id",
        "outlier_z_threshold",
    }
)


def compute_balsa_coupon_stats(
    payload: Dict[str, Any],
) -> Tuple[Dict[str, Any], List[Dict[str, Any]], Dict[str, Any], str]:
    """Computes descriptive statistics, density bounds, and outlier indices for balsa specimens."""
    backend = probe_scientific_backend()
    if not backend["numpy_available"]:
        raise RuntimeError(
            "DEPENDENCY_MISSING: Optional scientific package 'numpy' is required for balsa statistics."
        )

    unknown = set(payload.keys()) - _ALLOWED_BALSA_KEYS
    if unknown:
        raise ValueError(f"Unknown input field(s) rejected: {sorted(unknown)}")

    masses_raw = payload.get("sample_masses_g")
    if not isinstance(masses_raw, list) or not masses_raw:
        raise ValueError("'sample_masses_g' must be a non-empty list of positive numbers")
    if len(masses_raw) > 4096:
        raise ValueError("'sample_masses_g' exceeds 4096 specimens bound")

    masses = []
    for idx, val in enumerate(masses_raw):
        m = _validate_finite_float(val, f"sample_masses_g[{idx}]")
        if m <= 0.0:
            raise ValueError(f"sample_masses_g[{idx}] must be strictly positive")
        masses.append(m)

    length_mm = _validate_finite_float(payload.get("sample_length_mm"), "sample_length_mm")
    width_mm = _validate_finite_float(payload.get("sample_width_mm"), "sample_width_mm")
    thickness_mm = _validate_finite_float(
        payload.get("sample_thickness_mm"), "sample_thickness_mm"
    )
    if length_mm <= 0.0 or width_mm <= 0.0 or thickness_mm <= 0.0:
        raise ValueError("Specimen dimensions must be strictly positive (mm)")

    provenance_raw = str(payload.get("provenance") or "estimated").strip().lower()
    if provenance_raw not in ("measured", "estimated"):
        raise ValueError("'provenance' must be 'measured' or 'estimated'")

    z_thresh = _validate_finite_float(payload.get("outlier_z_threshold", 2.5), "outlier_z_threshold")
    if z_thresh <= 0.0:
        raise ValueError("'outlier_z_threshold' must be > 0")

    import numpy as np  # type: ignore

    arr = np.asarray(masses, dtype=np.float64)
    mean_g = float(np.mean(arr))
    std_g = float(np.std(arr, ddof=1)) if len(masses) > 1 else 0.0
    cov_pct = (std_g / mean_g * 100.0) if mean_g > 0.0 else 0.0
    min_g = float(np.min(arr))
    max_g = float(np.max(arr))
    p05_g = float(np.percentile(arr, 5.0))
    p95_g = float(np.percentile(arr, 95.0))

    volume_mm3 = length_mm * width_mm * thickness_mm
    # 1 g / mm^3 = 1e6 kg / m^3
    factor = 1.0e6 / volume_mm3
    mean_rho = mean_g * factor
    low_rho = min_g * factor
    high_rho = max_g * factor

    outlier_indices = []
    if std_g > 1e-12:
        for idx, m in enumerate(masses):
            if abs(m - mean_g) / std_g > z_thresh:
                outlier_indices.append(idx)

    diagnostics: List[Dict[str, Any]] = []
    verification_state = "Computed"
    if outlier_indices:
        diagnostics.append(
            make_diagnostic(
                "COUPON_OUTLIERS_DETECTED",
                "warning",
                f"Detected {len(outlier_indices)} specimen outlier(s) exceeding z={z_thresh:.2f}.",
                field="sample_masses_g",
            )
        )
        verification_state = "RequiresEngineeringReview"
    if provenance_raw != "measured":
        diagnostics.append(
            make_diagnostic(
                "ESTIMATED_BALSA_SPECIMENS",
                "info",
                "Coupon weights marked 'estimated'; cannot satisfy Level 7 measured gate.",
                field="provenance",
            )
        )

    result_body: Dict[str, Any] = {
        "operation_id": OP_BALSA_COUPON_STATS,
        "material_kind": str(payload.get("material_kind") or "balsa_rod"),
        "provenance": provenance_raw,
        "specimen_count": len(masses),
        "specimen_volume_mm3": volume_mm3,
        "mass_unit": "g",
        "density_unit": "kg/m^3",
        "mean_mass_g": mean_g,
        "std_dev_g": std_g,
        "cov_percent": cov_pct,
        "min_mass_g": min_g,
        "max_mass_g": max_g,
        "p05_mass_g": p05_g,
        "p95_mass_g": p95_g,
        "mean_density_kg_m3": mean_rho,
        "low_density_kg_m3": low_rho,
        "high_density_kg_m3": high_rho,
        "outlier_indices": outlier_indices,
    }
    provenance = {
        "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
        "operation_id": OP_BALSA_COUPON_STATS,
        "algorithm_version": ALGORITHM_VERSION_BALSA_STATS,
        "input_sha256": canonical_json_sha256(payload),
        "output_sha256": canonical_json_sha256(result_body),
        "engineering_certified": False,
        "executed_at_utc": utc_now_iso(),
    }
    return result_body, diagnostics, provenance, verification_state


_ALLOWED_KYH_KEYS = frozenset(
    {
        "record_name",
        "dt_s",
        "accelerations",
        "acceleration_unit",
        "damping_ratio",
        "periods_s",
        "story_height_mm",
        "floor_relative_displacements_mm",
        "floor_absolute_accelerations_g",
    }
)


def compute_kyh_response_envelope(
    payload: Dict[str, Any],
) -> Tuple[Dict[str, Any], List[Dict[str, Any]], Dict[str, Any], str]:
    """Computes Newmark SDOF pseudo-spectral acceleration/displacement & drift envelopes."""
    backend = probe_scientific_backend()
    if not backend["numpy_available"]:
        raise RuntimeError(
            "DEPENDENCY_MISSING: Optional scientific package 'numpy' is required for KYH spectral analysis."
        )

    unknown = set(payload.keys()) - _ALLOWED_KYH_KEYS
    if unknown:
        raise ValueError(f"Unknown input field(s) rejected: {sorted(unknown)}")

    dt_s = _validate_finite_float(payload.get("dt_s"), "dt_s")
    if dt_s <= 0.0 or dt_s > 1.0:
        raise ValueError("'dt_s' must be in (0.0, 1.0] seconds")

    acc_unit = _validate_unit_label(payload.get("acceleration_unit"), "acceleration_unit")
    acc_unit_lower = acc_unit.lower()
    if acc_unit_lower in ("g", "gravity"):
        scale_to_mps2 = STANDARD_GRAVITY_MPS2
    elif acc_unit_lower in ("m/s2", "m/s^2", "mps2"):
        scale_to_mps2 = 1.0
    else:
        raise ValueError("'acceleration_unit' must be 'g' or 'm/s2'")

    acc_raw = payload.get("accelerations")
    if not isinstance(acc_raw, list) or len(acc_raw) < 2:
        raise ValueError("'accelerations' must contain at least 2 samples")
    if len(acc_raw) > 200_000:
        raise ValueError("'accelerations' exceeds 200,000 samples bound")

    acc_vals = [_validate_finite_float(v, f"accelerations[{i}]") for i, v in enumerate(acc_raw)]

    zeta = _validate_finite_float(payload.get("damping_ratio", 0.02), "damping_ratio")
    if zeta <= 0.0 or zeta >= 0.5:
        raise ValueError("'damping_ratio' must be in (0.0, 0.5)")

    periods_raw = payload.get("periods_s") or [
        0.05,
        0.10,
        0.15,
        0.20,
        0.25,
        0.30,
        0.40,
        0.50,
        0.75,
        1.0,
        1.5,
        2.0,
    ]
    if not isinstance(periods_raw, list) or not periods_raw or len(periods_raw) > 256:
        raise ValueError("'periods_s' must have 1..256 periods")
    periods = []
    for i, t_raw in enumerate(periods_raw):
        t = _validate_finite_float(t_raw, f"periods_s[{i}]")
        if t <= 0.0 or t > 20.0:
            raise ValueError(f"periods_s[{i}] must be in (0.0, 20.0] s")
        periods.append(t)

    import numpy as np  # type: ignore

    ag = np.asarray(acc_vals, dtype=np.float64) * scale_to_mps2
    pga_mps2 = float(np.max(np.abs(ag)))
    pga_g = pga_mps2 / STANDARD_GRAVITY_MPS2

    # Trapezoidal velocity integration (zero-meaned to avoid artificial baseline drift)
    ag_zm = ag - float(np.mean(ag))
    vel = np.zeros_like(ag)
    if len(ag) > 1:
        vel[1:] = np.cumsum(0.5 * (ag_zm[:-1] + ag_zm[1:]) * dt_s)
    pgv_mps = float(np.max(np.abs(vel)))
    arias_intensity_mps = float((math.pi / (2.0 * STANDARD_GRAVITY_MPS2)) * np.sum(ag * ag) * dt_s)

    # Newmark average acceleration (beta=0.25, gamma=0.5) per SDOF period
    beta = 0.25
    gamma = 0.5
    spectrum = []
    sa_max_g = 0.0
    dominant_period_s = periods[0]

    for period in periods:
        omega = 2.0 * math.pi / period
        c = 2.0 * zeta * omega
        k = omega * omega
        k_eff = k + (gamma / (beta * dt_s)) * c + 1.0 / (beta * dt_s * dt_s)
        a1 = 1.0 / (beta * dt_s) + (gamma / beta) * c
        a2 = 1.0 / (2.0 * beta) + dt_s * (gamma / (2.0 * beta) - 1.0) * c

        u = 0.0
        v = 0.0
        acc_rel = -float(ag[0])
        max_u = 0.0
        max_abs_a = abs(float(ag[0]))
        for i in range(1, len(ag)):
            dp = -(float(ag[i]) - float(ag[i - 1]))
            dp_eff = dp + a1 * v + a2 * acc_rel
            du = dp_eff / k_eff
            dv = (gamma / (beta * dt_s)) * du - (gamma / beta) * v + dt_s * (1.0 - gamma / (2.0 * beta)) * acc_rel
            da = (1.0 / (beta * dt_s * dt_s)) * du - (1.0 / (beta * dt_s)) * v - (1.0 / (2.0 * beta)) * acc_rel
            u += du
            v += dv
            acc_rel += da
            abs_a = abs(acc_rel + float(ag[i]))
            if abs(u) > max_u:
                max_u = abs(u)
            if abs_a > max_abs_a:
                max_abs_a = abs_a

        sa_g = max_abs_a / STANDARD_GRAVITY_MPS2
        if sa_g > sa_max_g:
            sa_max_g = sa_g
            dominant_period_s = period
        spectrum.append(
            {
                "period_s": period,
                "sd_m": max_u,
                "sv_mps": omega * max_u,
                "sa_mps2": max_abs_a,
                "sa_g": sa_g,
            }
        )

    story_height_mm = _validate_finite_float(payload.get("story_height_mm", 1236.0), "story_height_mm")
    if story_height_mm <= 0.0:
        raise ValueError("'story_height_mm' must be > 0")

    disp_raw = payload.get("floor_relative_displacements_mm")
    peak_roof_disp_mm: Optional[float] = None
    peak_roof_drift_ratio: Optional[float] = None
    if disp_raw is not None:
        if not isinstance(disp_raw, list) or not disp_raw:
            raise ValueError("'floor_relative_displacements_mm' must be a non-empty list when set")
        vals = [abs(_validate_finite_float(v, f"floor_relative_displacements_mm[{i}]")) for i, v in enumerate(disp_raw)]
        peak_roof_disp_mm = max(vals)
        peak_roof_drift_ratio = peak_roof_disp_mm / story_height_mm

    abs_acc_raw = payload.get("floor_absolute_accelerations_g")
    peak_floor_abs_acc_g: Optional[float] = None
    if abs_acc_raw is not None:
        if not isinstance(abs_acc_raw, list) or not abs_acc_raw:
            raise ValueError("'floor_absolute_accelerations_g' must be a non-empty list when set")
        vals = [abs(_validate_finite_float(v, f"floor_absolute_accelerations_g[{i}]")) for i, v in enumerate(abs_acc_raw)]
        peak_floor_abs_acc_g = max(vals)

    result_body: Dict[str, Any] = {
        "operation_id": OP_KYH_RESPONSE_ENVELOPE,
        "record_name": str(payload.get("record_name") or "KYH"),
        "sample_count": len(acc_vals),
        "dt_s": dt_s,
        "duration_s": float(max(0, len(acc_vals) - 1)) * dt_s,
        "damping_ratio": zeta,
        "pga_mps2": pga_mps2,
        "pga_g": pga_g,
        "pgv_mps": pgv_mps,
        "arias_intensity_mps": arias_intensity_mps,
        "dominant_period_s": dominant_period_s,
        "sa_max_g": sa_max_g,
        "peak_roof_displacement_mm": peak_roof_disp_mm,
        "peak_roof_drift_ratio": peak_roof_drift_ratio,
        "peak_floor_abs_acceleration_g": peak_floor_abs_acc_g,
        "response_spectrum": spectrum,
    }
    provenance = {
        "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
        "operation_id": OP_KYH_RESPONSE_ENVELOPE,
        "algorithm_version": ALGORITHM_VERSION_KYH_ENVELOPE,
        "input_sha256": canonical_json_sha256(payload),
        "output_sha256": canonical_json_sha256(result_body),
        "engineering_certified": False,
        "executed_at_utc": utc_now_iso(),
    }
    return result_body, [], provenance, "Computed"


_ALLOWED_SWEEP_KEYS = frozenset(
    {
        "parameter_name",
        "parameter_unit",
        "values",
        "baseline_value",
        "reference_period_s",
        "reference_drift_mm",
        "stiffness_exponent",
    }
)


def compute_parameter_sensitivity_sweep(
    payload: Dict[str, Any],
) -> Tuple[Dict[str, Any], List[Dict[str, Any]], Dict[str, Any], str]:
    """Computes bounded deterministic stiffness-scaling sensitivity points (non-certifying aid)."""
    backend = probe_scientific_backend()
    if not backend["numpy_available"]:
        raise RuntimeError(
            "DEPENDENCY_MISSING: Optional scientific package 'numpy' is required for parameter sensitivity sweeps."
        )

    unknown = set(payload.keys()) - _ALLOWED_SWEEP_KEYS
    if unknown:
        raise ValueError(f"Unknown input field(s) rejected: {sorted(unknown)}")

    param_name = str(payload.get("parameter_name") or "").strip()
    if not param_name:
        raise ValueError("'parameter_name' must be non-empty")
    param_unit = _validate_unit_label(payload.get("parameter_unit"), "parameter_unit")

    values_raw = payload.get("values")
    if not isinstance(values_raw, list) or len(values_raw) < 2 or len(values_raw) > 64:
        raise ValueError("'values' must contain between 2 and 64 strictly positive finite numbers")
    values = []
    for i, v_raw in enumerate(values_raw):
        v = _validate_finite_float(v_raw, f"values[{i}]")
        if v <= 0.0:
            raise ValueError(f"values[{i}] must be strictly positive")
        values.append(v)

    baseline = _validate_finite_float(payload.get("baseline_value", values[0]), "baseline_value")
    if baseline <= 0.0:
        raise ValueError("'baseline_value' must be strictly positive")
    ref_period = _validate_finite_float(payload.get("reference_period_s", 0.25), "reference_period_s")
    ref_drift = _validate_finite_float(payload.get("reference_drift_mm", 4.0), "reference_drift_mm")
    exp = _validate_finite_float(payload.get("stiffness_exponent", 1.0), "stiffness_exponent")
    if ref_period <= 0.0 or ref_drift < 0.0:
        raise ValueError("'reference_period_s' must be > 0 and 'reference_drift_mm' >= 0")

    points = []
    for v in values:
        k_ratio = (v / baseline) ** exp
        t_eff = ref_period / math.sqrt(k_ratio)
        f_eff = 1.0 / t_eff
        drift_est = ref_drift / k_ratio
        points.append(
            {
                "parameter_value": v,
                "stiffness_scale_factor": k_ratio,
                "effective_period_s": t_eff,
                "effective_frequency_hz": f_eff,
                "estimated_drift_mm": drift_est,
            }
        )

    result_body: Dict[str, Any] = {
        "operation_id": OP_PARAMETER_SENSITIVITY_SWEEP,
        "parameter_name": param_name,
        "parameter_unit": param_unit,
        "baseline_value": baseline,
        "reference_period_s": ref_period,
        "reference_drift_mm": ref_drift,
        "stiffness_exponent": exp,
        "point_count": len(points),
        "min_estimated_drift_mm": min(p["estimated_drift_mm"] for p in points),
        "max_estimated_drift_mm": max(p["estimated_drift_mm"] for p in points),
        "points": points,
    }
    diagnostics = [
        make_diagnostic(
            "ANALYTICAL_SENSITIVITY_ESTIMATE",
            "info",
            "Sensitivity sweep uses elastic stiffness scaling; full FE solve in RFEM/SAP2000 required for engineering verification.",
        )
    ]
    provenance = {
        "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
        "operation_id": OP_PARAMETER_SENSITIVITY_SWEEP,
        "algorithm_version": ALGORITHM_VERSION_SWEEP,
        "input_sha256": canonical_json_sha256(payload),
        "output_sha256": canonical_json_sha256(result_body),
        "engineering_certified": False,
        "executed_at_utc": utc_now_iso(),
    }
    return result_body, diagnostics, provenance, "RequiresEngineeringReview"
