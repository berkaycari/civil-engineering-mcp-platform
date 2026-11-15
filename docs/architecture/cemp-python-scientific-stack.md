# CEMP Python Scientific Computing Stack (`cemp-python-scientific`)

- **Status:** Accepted (M8)
- **Worker ID:** `cemp-python-scientific`
- **Reference Operation:** `cemp.scientific.linear_system.solve.v1`
- **Lockfiles:** `workers/python-runtime/uv.lock`, `workers/python-runtime/requirements-scientific.lock.txt`

---

## 1. Optional Stack Policy

The core CEMP Python worker (`cemp-python-core`) requires **zero external runtime dependencies** (`dependencies = []` in `workers/python-runtime/pyproject.toml`). Scientific packages are strictly opt-in extras:

| Extra Group | Intended Packages | Used In M8 | Dependency Requirement |
| :--- | :--- | :--- | :--- |
| *(base)* | Stdlib only (`decimal`, `json`, `hashlib`, `math`) | Yes (`cemp-python-core`, parametric models) | Mandatory (zero pip installs) |
| `scientific` | `numpy`, `scipy` | Yes (`cemp.scientific.linear_system.solve.v1`) | Required for `cemp-python-scientific` (`numpy` mandatory for op, `scipy` optional) |
| `symbolic` | `sympy` (planned future symbolic checks) | Optional probe metadata only | Optional |
| `data` | `pandas` (planned future tabular workflows) | Optional probe metadata only | Optional |
| `dev` | `pytest`, `ruff` | CI & local quality checks | Dev/CI only |

When optional dependencies are missing, the host runtime still starts normally, `cemp-python-core` remains healthy, and `cemp_python_list_capabilities` marks scientific operations `available: false` with an explicit recovery hint (`unavailability_reason`). Execution fails deterministically with `ERR_PYTHON_DEPENDENCY_MISSING` rather than `ModuleNotFoundError` tracebacks.

---

## 2. Numerical Semantics Contract

Every `cemp.scientific.linear_system.solve.v1` response carries explicit `numerical_semantics`:

- `mode`: `"FloatingPointApproximate"` (never `"ExactDecimal"`)
- `dtype`: `"float64"` (IEEE-754 binary64)
- `algorithm`: `"LU partial pivoting"`
- `method`: `"LAPACK LU factorization (IEEE-754 float64)"`
- `solver_identity`: `"scipy.linalg.solve"` when SciPy is installed, otherwise `"numpy.linalg.solve"`
- `solver_version`, `numpy_version`, `scipy_version`
- `residual_tolerance`, `condition_threshold`
- `exact_mathematical_claim`: `false`

Note that CEMP's authoritative exact-decimal schedules, calendars, and financial arithmetic stay strictly in Rust (`cemp-schedule`). Scientific floating-point outputs must never replace authoritative Rust engineering/accounting engines.

---

## 3. Input Validation & Diagnostics (`cemp.scientific.linear_system.solve.v1`)

Both Rust pre-validation (`crates/cemp-python-runtime/src/scientific.rs`) and Python execution (`workers/python-runtime/cemp_python_worker/scientific.py`) enforce:

1. **Bounded Dimension:** $1 \le n \le 256$ square matrix $A \in \mathbb{R}^{n \times n}$, vector $b \in \mathbb{R}^n$.
2. **Finiteness & Magnitude Bounds:** All entries must be finite numbers (`NaN`/`Inf` rejected), $|v| \le 10^{100}$.
3. **Explicit Unit Labels:** `matrix_unit`, `rhs_unit`, and `solution_unit` are mandatory non-empty labels (e.g. `"kN/m"`, `"kN"`, `"m"`, or `"dimensionless"`).
4. **Residual & Condition Checking:**
   - Singular matrices (`!isfinite(cond(A))` or `LinAlgError`) fail explicitly (`ERR_SINGULAR_SYSTEM` -> `ERR_PYTHON_REQUEST_INVALID`).
   - Non-finite solutions or residuals fail explicitly (`ERR_SOLVER_NONFINITE` / `ERR_RESIDUAL_NONFINITE`).
   - Relative residual $\|A x - b\|_2 / \|b\|_2$ exceeding `residual_tolerance` (default `1e-9`) fails explicitly (`ERR_RESIDUAL_TOLERANCE_EXCEEDED`).
   - Condition number $\kappa(A)$ exceeding `condition_threshold` (default `1e12`) emits warning `ILL_CONDITIONED_SYSTEM` and sets `verification_state = "RequiresEngineeringReview"`.
   - Well-conditioned verified solutions report `verification_state = "NumericallyChecked"` and `provenance.engineering_certified = false`.
