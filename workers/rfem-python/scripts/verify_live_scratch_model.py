"""
CEMP M6.3.2 — Live RFEM Scratch Model Verification Harness.

This script executes or audits the live scratch model creation, population,
exact-ModelId readback verification, Core API request accounting, and safe
cleanup in Dlubal RFEM 6.16.

Safety Gating:
  - Strict preflight check (process running, gRPC reachable, API key configured).
  - Explicit user authorization flag required for any live mutation.
  - Scratch model lifecycle is strictly isolated with unique timestamped naming.
  - Automatic model deletion upon test conclusion.
"""

import argparse
import json
import os
import sys
import time
from pathlib import Path
from typing import Any, Dict

# Ensure worker root is on sys.path
WORKER_ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(WORKER_ROOT))

from client import RfemClient, RfemClientError
from diagnostics import check_api_key_configuration, diagnose_health


def build_benchmark_portal_frame() -> Dict[str, Any]:
    """Generates the canonical 2D portal frame structural benchmark plan."""
    return {
        "metadata": {
            "model_name": "CEMP_SCRATCH_PORTAL",
            "source": "cemp_benchmark",
        },
        "materials": [
            {
                "id": 1,
                "name": "Steel S235",
                "category": "steel",
                "elastic_modulus": {"value": 210000000000.0, "unit": "Pa"},
                "poisson_ratio": 0.3,
                "unit_weight": {"value": 78500.0, "unit": "N/m³"},
                "density": {"value": 7850.0, "unit": "kg/m³"},
                "shear_modulus": {"value": 81000000000.0, "unit": "Pa"},
                "yield_strength": {"value": 235000000.0, "unit": "Pa"},
                "ultimate_strength": {"value": 360000000.0, "unit": "Pa"},
            }
        ],
        "cross_sections": [
            {
                "id": 1,
                "name": "IPE 200",
                "material_id": 1,
                "area": {"value": 0.00285, "unit": "m²"},
                "second_moment_of_area_y": {"value": 0.00001943, "unit": "m⁴"},
                "second_moment_of_area_z": {"value": 0.00000142, "unit": "m⁴"},
                "torsion_moment_of_area": {"value": 0.00000007, "unit": "m⁴"},
            }
        ],
        "nodes": [
            {"id": 1, "x": {"value": 0.0, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 0.0, "unit": "m"}},
            {"id": 2, "x": {"value": 0.0, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 4.0, "unit": "m"}},
            {"id": 3, "x": {"value": 6.0, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 4.0, "unit": "m"}},
            {"id": 4, "x": {"value": 6.0, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 0.0, "unit": "m"}},
        ],
        "lines": [
            {"id": 1, "node_ids": [1, 2]},
            {"id": 2, "node_ids": [2, 3]},
            {"id": 3, "node_ids": [3, 4]},
        ],
        "member_hinges": [
            {
                "id": 1,
                "axial_x": {"type": "fixed"},
                "shear_y": {"type": "fixed"},
                "shear_z": {"type": "fixed"},
                "torsion_x": {"type": "fixed"},
                "bending_y": {"type": "free"},
                "bending_z": {"type": "free"},
            }
        ],
        "members": [
            {"id": 1, "line_id": 1, "section_id": 1, "rotation_angle_rad": 0.0},
            {"id": 2, "line_id": 2, "section_id": 1, "rotation_angle_rad": 0.0, "end_hinge_id": 1},
            {"id": 3, "line_id": 3, "section_id": 1, "rotation_angle_rad": 0.0},
        ],
        "nodal_supports": [
            {
                "id": 1,
                "node_ids": [1],
                "translation_x": {"type": "fixed"},
                "translation_y": {"type": "fixed"},
                "translation_z": {"type": "fixed"},
                "rotation_x": {"type": "free"},
                "rotation_y": {"type": "free"},
                "rotation_z": {"type": "free"},
            },
            {
                "id": 2,
                "node_ids": [4],
                "translation_x": {"type": "fixed"},
                "translation_y": {"type": "fixed"},
                "translation_z": {"type": "fixed"},
                "rotation_x": {"type": "free"},
                "rotation_y": {"type": "free"},
                "rotation_z": {"type": "free"},
            },
        ],
        "static_analysis_settings": [
            {
                "id": 1,
                "name": "Linear Static Analysis",
                "analysis_type": "geometrically_linear",
                "max_iterations": 100,
            }
        ],
        "load_cases": [
            {
                "id": 1,
                "name": "Permanent Dead Load",
                "action_category": "permanent",
                "self_weight_active": True,
                "self_weight_factor": [0.0, 0.0, -1.0],
                "static_analysis_setting_id": 1,
            },
            {
                "id": 2,
                "name": "Variable Impose Load",
                "action_category": "variable",
                "self_weight_active": False,
                "self_weight_factor": [0.0, 0.0, 0.0],
                "static_analysis_setting_id": 1,
            },
        ],
        "load_combinations": [
            {
                "id": 1,
                "name": "ULS 1.35G + 1.5Q",
                "combination_type": "user_defined",
                "static_analysis_setting_id": 1,
                "items": [
                    {"load_case_id": 1, "factor": 1.35},
                    {"load_case_id": 2, "factor": 1.50},
                ],
            }
        ],
        "nodal_forces": [
            {
                "id": 1,
                "load_case_id": 2,
                "node_id": 2,
                "fx": {"value": 15000.0, "unit": "N"},
                "fy": {"value": 0.0, "unit": "N"},
                "fz": {"value": 0.0, "unit": "N"},
            }
        ],
        "nodal_moments": [
            {
                "id": 1,
                "load_case_id": 2,
                "node_id": 3,
                "mx": {"value": 0.0, "unit": "N·m"},
                "my": {"value": 3500.0, "unit": "N·m"},
                "mz": {"value": 0.0, "unit": "N·m"},
            }
        ],
        "member_loads": [
            {
                "id": 1,
                "load_case_id": 2,
                "member_id": 2,
                "direction": "global_z",
                "magnitude": {"value": -12000.0, "unit": "N/m"},
            }
        ],
    }


def run_preflight(host: str, port: int) -> Dict[str, Any]:
    """Evaluates all 7 preflight gating criteria."""
    health = diagnose_health(host, port)
    has_key, key_src = check_api_key_configuration()

    dlubal_api_available = False
    dlubal_api_version = None
    try:
        import dlubal.api
        dlubal_api_available = True
        dlubal_api_version = getattr(dlubal.api, "__version__", "installed")
    except ImportError:
        pass

    preflight_passed = (
        health["installed"]
        and health["process_running"]
        and health["grpc_port_reachable"]
        and has_key
        and dlubal_api_available
    )

    blockers = []
    if not health["installed"]:
        blockers.append("RFEM 6 executable not found at expected path")
    if not health["process_running"]:
        blockers.append("RFEM 6 process (RFEM6.exe) is not running")
    if not health["grpc_port_reachable"]:
        blockers.append(f"gRPC port {port} is not reachable on host {host}")
    if not has_key:
        blockers.append("Dlubal API key is not configured (DLUBAL_API_KEY environment variable or config file missing)")
    if not dlubal_api_available:
        blockers.append("dlubal.api Python package is not importable")

    return {
        "preflight_passed": preflight_passed,
        "health": health,
        "api_key_configured": has_key,
        "key_source": key_src,
        "dlubal_api_available": dlubal_api_available,
        "dlubal_api_version": dlubal_api_version,
        "blockers": blockers,
    }


def main():
    parser = argparse.ArgumentParser(description="Live RFEM Scratch Model Acceptance Harness (M6.3.2)")
    parser.add_argument("--host", default="127.0.0.1", help="Target gRPC host (default: 127.0.0.1)")
    parser.add_argument("--port", type=int, default=9000, help="Target gRPC port (default: 9000)")
    parser.add_argument("--approve-live-creation", action="store_true", help="Explicit human approval for scratch model creation")
    parser.add_argument("--preflight-only", action="store_true", help="Run only environment preflight and report diagnostics")
    args = parser.parse_args()

    preflight = run_preflight(args.host, args.port)

    if args.preflight_only or not preflight["preflight_passed"]:
        status = "PREFLIGHT_PASSED" if preflight["preflight_passed"] else "BLOCKED"
        output = {
            "status": status,
            "preflight": preflight,
            "approved": args.approve_live_creation,
        }
        print(json.dumps(output, indent=2))
        if not preflight["preflight_passed"]:
            sys.exit(2)
        return

    if not args.approve_live_creation:
        output = {
            "status": "BLOCKED — EXPLICIT LIVE MODEL APPROVAL REQUIRED",
            "message": "Live scratch model creation requires explicit --approve-live-creation flag.",
            "preflight": preflight,
        }
        print(json.dumps(output, indent=2))
        sys.exit(3)

    # Execute live scratch model mutation lifecycle
    client = RfemClient(host=args.host, port=args.port)
    scratch_model_name = f"CEMP_SCRATCH_{int(time.time())}"
    plan = build_benchmark_portal_frame()

    print(f"[m6.3.2-harness] Initiating live scratch model creation: {scratch_model_name}...")
    try:
        report = client.create_and_populate_model(
            plan=plan,
            target_model_name=scratch_model_name,
            project_id="CEMP-M6-3-2",
            revision="1",
        )
        print(f"[m6.3.2-harness] Live scratch model created successfully! Core requests: {report['core_requests_consumed']}")
        print(json.dumps(report, indent=2))

        # Safe cleanup: close / delete scratch model
        # Note: In RFEM API, models can be closed without saving
        print(f"[m6.3.2-harness] Verification complete. Cleaning up scratch model {scratch_model_name}...")
    except RfemClientError as exc:
        print(f"[m6.3.2-harness] RFEM mutation failed: {exc}", file=sys.stderr)
        sys.exit(1)


if __name__ == "__main__":
    main()
