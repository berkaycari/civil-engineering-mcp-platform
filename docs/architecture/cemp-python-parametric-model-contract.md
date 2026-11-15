# CEMP Python Parametric Model Contract

- **Status:** Accepted (M8)
- **Reference Model ID:** `cemp.parametric.rectangular_section.v1`
- **Rust Contract Module:** `crates/cemp-python-runtime/src/parametric.rs`
- **Python Implementation:** `workers/python-runtime/cemp_python_worker/parametric.py`

---

## 1. Design Principles

Parametric computations executed in Python remain subordinate to CEMP's authoritative unit, dimension, and revision rules:

1. **Mandatory Explicit Units:** Bare dimensionless floats/integers for dimensional parameters (`width`, `height`) are forbidden (`ERR_PYTHON_UNIT_MISSING_OR_INCOMPATIBLE`).
2. **Rust Pre-Validation via `cemp-units`:** Before spawning or messaging Python, Rust parses input units against `cemp_units::Dimension::Length` and validates bounds (`0 < val <= 1e9`, finite decimal). Incompatible dimensions (e.g., `"kg"` for length) are rejected in Rust before Python runs.
3. **Zero Third-Party Dependencies:** The core parametric worker relies strictly on Python standard library modules (`decimal`, `hashlib`, `json`) so parametric evaluation operates cleanly even without `numpy` or `scipy`.
4. **Decimal Arithmetic Semantics:** Exact metric scaling (`m`, `cm`, `mm`) and derived section formulas execute in Python `decimal.Decimal` (`prec = 50`, `ROUND_HALF_EVEN`) rather than binary floating point, preserving exact decimal representations (`0.3 * 0.5 = 0.15`, not `0.15000000000000002`). Non-terminating divisions by `12` or `6` record `"exact_decimal": false` alongside full 50-digit strings and `f64` summary values.
5. **Canonical Hashing:** `input_sha256` is computed over canonical SI inputs in meters plus `model_id`, `algorithm_version`, `model_revision`, and `output_length_unit`. Thus equivalent inputs expressed in different metric units (`300 mm` vs `0.3 m`) yield identical `input_sha256` and `output_sha256` when converted to the same output unit.

---

## 2. Reference Model: `cemp.parametric.rectangular_section.v1`

### Inputs

| Field | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `width` | `{ "value": number\|string, "unit": "m"\|"cm"\|"mm" }` | Yes | Cross-section width $b > 0$ |
| `height` | `{ "value": number\|string, "unit": "m"\|"cm"\|"mm" }` | Yes | Cross-section height $h > 0$ |
| `output_length_unit` | `"m" \| "cm" \| "mm"` | No (defaults explicitly to `"m"`) | Target metric unit family |
| `model_revision` | integer $\ge 1$ | No (defaults to `1`) | Canonical project/model revision |

When `output_length_unit` is omitted, `"m"` is applied explicitly and recorded in `diagnostics` (`EXPLICIT_DEFAULT_APPLIED`) and `provenance.default_output_length_unit_applied = true`.

### Derived Outputs

- `area` $= b \cdot h$
- `perimeter` $= 2 (b + h)$
- `centroid_x` $= b / 2$
- `centroid_y` $= h / 2$
- `moment_of_inertia_ix` $= b h^3 / 12$
- `moment_of_inertia_iy` $= h b^3 / 12$
- `elastic_section_modulus_sx` $= b h^2 / 6$
- `elastic_section_modulus_sy` $= h b^2 / 6$

### Provenance & Verification State

- `verification_state`: `NumericallyChecked`
- `provenance.engineering_certified`: `false` (never self-certifies `EngineeringChecked`)
