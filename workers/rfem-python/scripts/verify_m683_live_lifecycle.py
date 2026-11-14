#!/usr/bin/env python3
"""
M6.8.3 isolated synthetic RFEM 6.16 model lifecycle verifier.
Creates a unique CEMP-owned 3D frame, verifies readback within tolerances,
and cleans it up with close_model(save_changes=False). Never runs solver.
"""

import argparse
import json
import os
import sys

SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
WORKER_ROOT = os.path.dirname(SCRIPT_DIR)
if WORKER_ROOT not in sys.path:
    sys.path.insert(0, WORKER_ROOT)

from lifecycle_acceptance import run_m683_synthetic_lifecycle  # noqa: E402


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(
        description="M6.8.3 isolated synthetic RFEM model lifecycle verifier (no solver)."
    )
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=9000)
    parser.add_argument("--live", action="store_true", help="Run against live RFEM 6.16 instead of offline mock")
    args = parser.parse_args(argv)

    report = run_m683_synthetic_lifecycle(
        host=args.host,
        port=args.port,
        mock_mode=not args.live,
    )
    print(json.dumps(report, indent=2, sort_keys=True))
    return 0 if report.get("overall_status") == "PASS" else 1


if __name__ == "__main__":
    sys.exit(main())
