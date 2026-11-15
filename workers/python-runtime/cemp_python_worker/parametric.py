"""Parametric engineering computation contracts and reference rectangular section worker."""

from __future__ import annotations

from decimal import ROUND_HALF_EVEN, Decimal, InvalidOperation, localcontext
from typing import Any, Dict, List, Tuple

from .protocol import (
    PYTHON_WORKER_PROTOCOL_VERSION,
    canonical_json_sha256,
    make_diagnostic,
    utc_now_iso,
)

MODEL_ID_RECTANGULAR_SECTION = "cemp.parametric.rectangular_section.v1"
ALGORITHM_VERSION_RECTANGULAR_SECTION = "1.0.0"

# Exact metric base-10 scale factors relative to meter ("m").
_METRIC_LENGTH_TO_METER: Dict[str, Decimal] = {
    "m": Decimal("1"),
    "cm": Decimal("0.01"),
    "mm": Decimal("0.001"),
}

_DERIVED_UNIT_SYMBOLS: Dict[str, Dict[str, str]] = {
    "m": {"length": "m", "area": "m²", "modulus": "m³", "inertia": "m⁴"},
    "cm": {"length": "cm", "area": "cm²", "modulus": "cm³", "inertia": "cm⁴"},
    "mm": {"length": "mm", "area": "mm²", "modulus": "mm³", "inertia": "mm⁴"},
}

_ALLOWED_TOP_LEVEL_KEYS = frozenset({"width", "height", "output_length_unit", "model_revision"})


def _parse_positive_decimal(raw_value: Any, field_name: str) -> Tuple[Decimal, str]:
    if isinstance(raw_value, bool):
        raise ValueError(f"Parameter '{field_name}' must be a decimal string or number, not boolean")
    if isinstance(raw_value, (int, float)):
        if isinstance(raw_value, float) and (raw_value != raw_value or raw_value in (float("inf"), float("-inf"))):
            raise ValueError(f"Parameter '{field_name}' must be finite")
        raw_str = str(raw_value)
    elif isinstance(raw_value, str):
        raw_str = raw_value.strip()
        if not raw_str:
            raise ValueError(f"Parameter '{field_name}' cannot be empty")
    else:
        raise ValueError(f"Parameter '{field_name}' must be a decimal string or finite number")

    lower = raw_str.lower()
    if lower in ("nan", "+nan", "-nan", "inf", "+inf", "-inf", "infinity", "+infinity", "-infinity"):
        raise ValueError(f"Parameter '{field_name}' must be finite")

    try:
        dec = Decimal(raw_str)
    except InvalidOperation as exc:
        raise ValueError(f"Parameter '{field_name}' is not a valid base-10 decimal: '{raw_str}'") from exc

    if not dec.is_finite():
        raise ValueError(f"Parameter '{field_name}' must be finite")
    if dec <= Decimal("0"):
        raise ValueError(f"Parameter '{field_name}' must be strictly positive (> 0), got {raw_str}")
    if dec > Decimal("1e9"):
        raise ValueError(f"Parameter '{field_name}' exceeds bounded upper limit (1e9)")

    return dec, raw_str


def _parse_length_parameter(param: Any, name: str) -> Tuple[Decimal, str, str]:
    if not isinstance(param, dict):
        raise ValueError(f"Parameter '{name}' must be an object with 'value' and 'unit'")

    unknown = set(param.keys()) - {"value", "unit"}
    if unknown:
        raise ValueError(f"Parameter '{name}' contains unsupported fields: {sorted(unknown)}")

    if "value" not in param:
        raise ValueError(f"Parameter '{name}' is missing required 'value'")
    if "unit" not in param or not isinstance(param["unit"], str) or not param["unit"].strip():
        raise ValueError(
            f"Parameter '{name}' is missing explicit 'unit'; numeric values without units are forbidden"
        )

    unit = param["unit"].strip()
    if unit not in _METRIC_LENGTH_TO_METER:
        raise ValueError(
            f"Parameter '{name}' has unsupported length unit '{unit}'; supported: {sorted(_METRIC_LENGTH_TO_METER.keys())}"
        )

    dec_val, raw_str = _parse_positive_decimal(param["value"], name)
    return dec_val, unit, raw_str


def _format_decimal(value: Decimal, *, scale_context_prec: int = 28) -> Tuple[str, bool]:
    """Formats a Decimal deterministically without scientific notation clutter.

    Returns (formatted_str, exact_terminating_at_precision).
    """
    normalized = value.normalize()
    s = format(normalized, "f")
    if "." in s:
        s = s.rstrip("0").rstrip(".")
    if s == "-0":
        s = "0"
    # Check if the computation hit the localcontext precision boundary
    exact = len(value.as_tuple().digits) < scale_context_prec
    return s, exact


def evaluate_rectangular_section(payload: Dict[str, Any]) -> Tuple[Dict[str, Any], List[Dict[str, Any]], Dict[str, Any], str]:
    """Evaluates cemp.parametric.rectangular_section.v1 using exact/high-precision Decimal math."""
    unknown_keys = set(payload.keys()) - _ALLOWED_TOP_LEVEL_KEYS
    if unknown_keys:
        raise ValueError(f"Unknown parameter(s) rejected: {sorted(unknown_keys)}")

    if "width" not in payload:
        raise ValueError("Missing required parameter 'width'")
    if "height" not in payload:
        raise ValueError("Missing required parameter 'height'")

    width_val, width_unit, width_raw = _parse_length_parameter(payload["width"], "width")
    height_val, height_unit, height_raw = _parse_length_parameter(payload["height"], "height")

    default_output_applied = False
    if "output_length_unit" in payload and payload["output_length_unit"] is not None:
        if not isinstance(payload["output_length_unit"], str):
            raise ValueError("Parameter 'output_length_unit' must be a string")
        out_len_unit = payload["output_length_unit"].strip()
        if out_len_unit not in _METRIC_LENGTH_TO_METER:
            raise ValueError(
                f"Unsupported 'output_length_unit' '{out_len_unit}'; supported: {sorted(_METRIC_LENGTH_TO_METER.keys())}"
            )
    else:
        out_len_unit = "m"
        default_output_applied = True

    model_revision = payload.get("model_revision", 1)
    if isinstance(model_revision, bool) or not isinstance(model_revision, int) or model_revision < 1:
        raise ValueError("Parameter 'model_revision' must be a positive integer")

    # Convert inputs cleanly to canonical SI meters (exact power-of-10 scaling)
    b_m = width_val * _METRIC_LENGTH_TO_METER[width_unit]
    h_m = height_val * _METRIC_LENGTH_TO_METER[height_unit]

    # Convert canonical SI meters to requested output length unit (also exact power-of-10 scaling)
    out_scale_inv = Decimal("1") / _METRIC_LENGTH_TO_METER[out_len_unit]
    b_out = b_m * out_scale_inv
    h_out = h_m * out_scale_inv

    prec = 50
    with localcontext() as ctx:
        ctx.prec = prec
        ctx.rounding = ROUND_HALF_EVEN

        area = b_out * h_out
        perimeter = Decimal("2") * (b_out + h_out)
        centroid_x = b_out / Decimal("2")
        centroid_y = h_out / Decimal("2")
        ix = (b_out * (h_out ** 3)) / Decimal("12")
        iy = (h_out * (b_out ** 3)) / Decimal("12")
        sx = (b_out * (h_out ** 2)) / Decimal("6")
        sy = (h_out * (b_out ** 2)) / Decimal("6")

    units = _DERIVED_UNIT_SYMBOLS[out_len_unit]

    def _qty(val: Decimal, unit_sym: str, formula: str) -> Dict[str, Any]:
        text, exact = _format_decimal(val, scale_context_prec=prec)
        return {
            "decimal": text,
            "value": float(val),
            "unit": unit_sym,
            "exact_decimal": exact,
            "formula": formula,
        }

    outputs = {
        "area": _qty(area, units["area"], "b * h"),
        "perimeter": _qty(perimeter, units["length"], "2 * (b + h)"),
        "centroid_x": _qty(centroid_x, units["length"], "b / 2"),
        "centroid_y": _qty(centroid_y, units["length"], "h / 2"),
        "moment_of_inertia_ix": _qty(ix, units["inertia"], "b * h^3 / 12"),
        "moment_of_inertia_iy": _qty(iy, units["inertia"], "h * b^3 / 12"),
        "elastic_section_modulus_sx": _qty(sx, units["modulus"], "b * h^2 / 6"),
        "elastic_section_modulus_sy": _qty(sy, units["modulus"], "h * b^2 / 6"),
    }

    canonical_inputs = {
        "model_id": MODEL_ID_RECTANGULAR_SECTION,
        "algorithm_version": ALGORITHM_VERSION_RECTANGULAR_SECTION,
        "model_revision": model_revision,
        "width_m": _format_decimal(b_m, scale_context_prec=prec)[0],
        "height_m": _format_decimal(h_m, scale_context_prec=prec)[0],
        "output_length_unit": out_len_unit,
    }
    input_sha256 = canonical_json_sha256(canonical_inputs)

    canonical_outputs = {
        "model_id": MODEL_ID_RECTANGULAR_SECTION,
        "model_revision": model_revision,
        "algorithm_version": ALGORITHM_VERSION_RECTANGULAR_SECTION,
        "numerical_semantics_mode": "ExactDecimal",
        "outputs": outputs,
    }
    output_sha256 = canonical_json_sha256(canonical_outputs)

    result_body: Dict[str, Any] = {
        "model_id": MODEL_ID_RECTANGULAR_SECTION,
        "model_revision": model_revision,
        "algorithm_version": ALGORITHM_VERSION_RECTANGULAR_SECTION,
        "numerical_semantics": {
            "mode": "ExactDecimal",
            "decimal_precision": prec,
            "rounding": "ROUND_HALF_EVEN",
            "note": "Exact base-10 decimal arithmetic for terminating fractions; 50-digit ROUND_HALF_EVEN for non-terminating thirds.",
        },
        "normalized_inputs_si": {
            "width": {"decimal": canonical_inputs["width_m"], "unit": "m", "original_value": width_raw, "original_unit": width_unit},
            "height": {"decimal": canonical_inputs["height_m"], "unit": "m", "original_value": height_raw, "original_unit": height_unit},
        },
        "outputs": outputs,
    }

    diagnostics = [
        make_diagnostic(
            "PARAMETRIC_EVALUATED",
            "info",
            f"Evaluated {MODEL_ID_RECTANGULAR_SECTION} with output unit '{out_len_unit}'.",
        )
    ]
    if default_output_applied:
        diagnostics.append(
            make_diagnostic(
                "EXPLICIT_DEFAULT_APPLIED",
                "info",
                "output_length_unit omitted; explicit canonical SI default 'm' applied and recorded.",
                field="output_length_unit",
            )
        )

    provenance = {
        "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
        "model_id": MODEL_ID_RECTANGULAR_SECTION,
        "algorithm_version": ALGORITHM_VERSION_RECTANGULAR_SECTION,
        "model_revision": model_revision,
        "input_sha256": input_sha256,
        "output_sha256": output_sha256,
        "default_output_length_unit_applied": default_output_applied,
        "engineering_certified": False,
        "executed_at_utc": utc_now_iso(),
    }

    return result_body, diagnostics, provenance, "NumericallyChecked"
