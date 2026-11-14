#!/usr/bin/env python3
"""
M6.8.4 — RFEM Linear Static Solver Execution & Analytical Verification CLI.

Defaults to offline mock mode. Pass `--live` to run against live RFEM 6.16.
Strictly executes Linear Static Analysis ONLY on an isolated CEMP-owned
statically determinate cantilever model, verifies results against closed-form
analytical calculations, and cleans up the synthetic model.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

WORKER_ROOT = Path(__file__).resolve().parent.parent
if str(WORKER_ROOT) not in sys.path:
    sys.path.insert(0, str(WORKER_ROOT))

from lifecycle_acceptance import run_m684_static_solver_acceptance


def main() -> int:
    parser = argparse.ArgumentParser(description="Verify M6.8.4 RFEM Linear Static Solver & Analytical Verification")
    parser.add_argument("--live", action="store_true", help="Execute against live RFEM 6.16 gRPC endpoint")
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=9000)
    args = parser.parse_args()

    report = run_m684_static_solver_acceptance(
        host=args.host,
        port=args.port,
        mock_mode=not args.live,
    )
    print(json.dumps(report, indent=2, sort_keys=True, default=str))
    return 0 if report.get("overall_status") == "PASS" else 1


if __name__ == "__main__":
    sys.exit(main())
