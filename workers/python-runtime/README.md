# CEMP Python Engineering Worker Runtime (`cemp-python-worker`)

Trusted, isolated Python 3.12+ engineering worker package for CEMP (M8).

## Optional Dependency Profiles

- Base runtime (`dependencies = []`): zero third-party dependencies; runs `cemp-python-core` (`cemp.parametric.rectangular_section.v1`, `cemp.runtime.health.v1`, `cemp.runtime.capabilities.v1`) on Python 3.12 standard library alone.
- `scientific`: `numpy`, `scipy` for `cemp.scientific.linear_system.solve.v1`.
- `symbolic`: `sympy` for future symbolic checks.
- `data`: `pandas` for future structured table processing.
- `dev`: `pytest`, `ruff`.

## Setup

```bash
cd workers/python-runtime
python -m venv .venv
# Activate .venv, then:
python -m pip install --upgrade pip
python -m pip install -e ".[scientific,dev]"
```

Or with `uv`:

```bash
cd workers/python-runtime
uv sync --extra scientific --extra dev
```

## Offline Verification

```bash
python -m unittest discover -s tests -p "test_*.py" -v
python -I cemp_python_worker/probe.py
```
