#!/usr/bin/env python3
"""Trusted isolated entrypoint for CEMP Python engineering workers.

Launched via `python -I -u run_worker.py --worker-id <id>`.
In `-I` (isolated) mode Python ignores PYTHONPATH, PYTHONSTARTUP, user site-packages,
and does not add the CWD to sys.path. This file inserts only its own trusted parent
directory so `cemp_python_worker` cannot be shadowed by workspace files.
"""

from __future__ import annotations

import os
import sys

_TRUSTED_ROOT = os.path.dirname(os.path.realpath(__file__))
if _TRUSTED_ROOT not in sys.path:
    sys.path.insert(0, _TRUSTED_ROOT)

from cemp_python_worker.host import main  # noqa: E402

if __name__ == "__main__":
    raise SystemExit(main())
