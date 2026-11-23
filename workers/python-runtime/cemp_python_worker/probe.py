#!/usr/bin/env python3
"""Read-only bounded Python interpreter and package environment probe.

Emits a single JSON object to stdout for Rust interpreter discovery.
"""

from __future__ import annotations

import importlib.metadata
import json
import os
import platform
import sys
import sysconfig
from typing import Any, Dict, List

TRACKED_PACKAGES: tuple[str, ...] = (
    "numpy",
    "scipy",
    "pandas",
    "sympy",
    "pypdf",
    "pdfplumber",
    "openpyxl",
    "dlubal.api",
    "shapely",
    "cemp-python-worker",
)


def normalize_os(raw_platform: str) -> str:
    low = (raw_platform or "").lower()
    if low.startswith("win"):
        return "windows"
    if low.startswith("linux"):
        return "linux"
    if low == "darwin":
        return "macos"
    return low or "unknown"


def normalize_arch(raw_machine: str) -> str:
    low = (raw_machine or "").strip().lower()
    if low in ("amd64", "x86_64", "x64"):
        return "x86_64"
    if low in ("arm64", "aarch64"):
        return "aarch64"
    return low or "unknown"


def detect_arch() -> str:
    arch = normalize_arch(platform.machine())
    if arch == "unknown" and sys.platform == "win32":
        # A sanitized worker environment may omit PROCESSOR_ARCHITECTURE.
        return normalize_arch(sysconfig.get_platform().removeprefix("win-"))
    return arch


def detect_installed_packages(names: tuple[str, ...] = TRACKED_PACKAGES) -> Dict[str, str]:
    found: Dict[str, str] = {}
    for pkg in names:
        try:
            found[pkg] = importlib.metadata.version(pkg)
        except importlib.metadata.PackageNotFoundError:
            continue
        except Exception:
            continue
    return found


def collect_probe_info(extra_packages: List[str] | None = None) -> Dict[str, Any]:
    names = TRACKED_PACKAGES
    if extra_packages:
        names = tuple(dict.fromkeys([*TRACKED_PACKAGES, *extra_packages]))

    prefix = os.path.realpath(sys.prefix)
    base_prefix = os.path.realpath(getattr(sys, "base_prefix", sys.prefix))
    is_venv = prefix != base_prefix

    return {
        "schema_version": "cemp.python.probe.v1",
        "executable": os.path.realpath(sys.executable),
        "sys_executable": sys.executable,
        "version": platform.python_version(),
        "version_info": {
            "major": int(sys.version_info.major),
            "minor": int(sys.version_info.minor),
            "micro": int(sys.version_info.micro),
            "releaselevel": str(sys.version_info.releaselevel),
        },
        "implementation": platform.python_implementation(),
        "os": normalize_os(sys.platform),
        "raw_platform": sys.platform,
        "arch": detect_arch(),
        "prefix": prefix,
        "base_prefix": base_prefix,
        "is_venv": is_venv,
        "isolated_mode": bool(getattr(sys.flags, "isolated", 0)),
        "packages": detect_installed_packages(names),
    }


def main(argv: List[str] | None = None) -> int:
    _ = argv
    payload = collect_probe_info()
    sys.stdout.write(json.dumps(payload, ensure_ascii=True, sort_keys=True) + "\n")
    sys.stdout.flush()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
