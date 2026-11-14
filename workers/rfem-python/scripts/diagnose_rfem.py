#!/usr/bin/env python3
"""Read-only CEMP RFEM 6 diagnostic and compatibility preflight CLI."""

import argparse
import json
import os
import sys

SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
WORKER_ROOT = os.path.dirname(SCRIPT_DIR)
if WORKER_ROOT not in sys.path:
    sys.path.insert(0, WORKER_ROOT)

from diagnostics import build_comprehensive_diagnostic_report  # noqa: E402


def _format_human_report(report: dict) -> str:
    lines = [
        "=== CEMP RFEM 6 Diagnostic & Compatibility Report ===",
        f"Overall Status      : {report.get('overall_status')}",
        f"Ready for Live RFEM : {report.get('ready_for_live_rfem')}",
        f"OS / Arch           : {report['environment']['os']} {report['environment']['os_release']} ({report['environment']['architecture']})",
        f"Python Runtime      : {report['python_runtime']['version']} ({report['python_runtime']['executable']})",
        f"Worker              : {report['worker']['worker_id']} v{report['worker']['implementation_version']} ({report['worker']['protocol_id']} v{report['worker']['protocol_version']})",
        f"dlubal.api Version  : {report['dlubal_api']['version'] or 'NOT_INSTALLED'}",
        f"RFEM Installed      : {report['rfem_installation']['installed']} ({report['rfem_installation']['executable_path'] or 'N/A'})",
        f"RFEM Exe FileVersion: {report['rfem_installation']['executable_file_version'] or 'N/A'}",
        f"RFEM Process Running: {report['rfem_process']['running']}",
        f"gRPC Endpoint       : {report['grpc']['endpoint']} (reachable={report['grpc']['reachable']})",
        f"API Key Configured  : {report['api_key']['configured']} (source={report['api_key']['source']})",
        f"Compatibility       : {report['compatibility']['overall_status']} (error_code={report['compatibility']['error_code']})",
        f"Compat Reason       : {report['compatibility']['reason']}",
        "Capabilities        :",
    ]
    for cap_name, cap_info in report.get("capabilities", {}).items():
        lines.append(f"  - {cap_name}: {cap_info.get('status')} ({cap_info.get('reason')})")
    if report.get("remediations"):
        lines.append("Remediations        :")
        for rem in report["remediations"]:
            lines.append(f"  * {rem}")
    return "\n".join(lines)


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(
        description="Read-only CEMP RFEM 6 environment and compatibility diagnostics."
    )
    parser.add_argument("--host", default="127.0.0.1", help="Local loopback RFEM gRPC host (default: 127.0.0.1)")
    parser.add_argument("--port", type=int, default=9000, help="RFEM gRPC port (default: 9000)")
    parser.add_argument("--live", action="store_true", help="Probe live RFEM get_application_info() and subscription status (0 Core calls)")
    parser.add_argument("--json", action="store_true", help="Emit machine-readable JSON output")
    args = parser.parse_args(argv)

    report = build_comprehensive_diagnostic_report(
        host=args.host,
        port=args.port,
        probe_live=args.live,
    )

    if args.json:
        print(json.dumps(report, indent=2, sort_keys=True))
    else:
        print(_format_human_report(report))

    compat_err = report.get("compatibility", {}).get("error_code")
    if compat_err:
        return 2
    if report.get("ready_for_live_rfem"):
        return 0
    return 1


if __name__ == "__main__":
    sys.exit(main())
