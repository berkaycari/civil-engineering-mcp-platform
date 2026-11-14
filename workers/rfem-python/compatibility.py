"""Deterministic RFEM 6, dlubal.api, and Python runtime compatibility policy & inventory.

Centralizes version collection, compatibility classification, and feature-level
fail-closed gating so version checks are never scattered across worker methods.
"""

from __future__ import annotations

import importlib.metadata
import os
import platform
import re
import sys
from dataclasses import dataclass, field
from enum import Enum
from typing import Any, Dict, List, Optional, Sequence, Tuple

from protocol import (
    IMPLEMENTATION_VERSION,
    PROTOCOL_ID,
    PROTOCOL_MAJOR,
    PROTOCOL_MINOR,
)


class CompatibilityStatus(str, Enum):
    VERIFIED = "VERIFIED"
    SUPPORTED = "SUPPORTED"
    UNVERIFIED = "UNVERIFIED"
    UNSUPPORTED = "UNSUPPORTED"
    INCOMPATIBLE = "INCOMPATIBLE"
    UNKNOWN = "UNKNOWN"


@dataclass(frozen=True)
class CompatibilityPolicy:
    """Centrally defined version and runtime compatibility rules."""

    verified_rfem_marketing: str = "6.16"
    verified_rfem_full_versions: Tuple[str, ...] = ("6.16.0006.370",)
    supported_rfem_prefixes: Tuple[str, ...] = ("6.16.",)
    verified_dlubal_api_versions: Tuple[str, ...] = ("2.16.6.370",)
    supported_dlubal_api_prefixes: Tuple[str, ...] = ("2.16.",)
    min_python_version: Tuple[int, int, int] = (3, 12, 0)
    max_python_version_exclusive: Tuple[int, int, int] = (3, 14, 0)
    verified_python_version: str = "3.12.2"
    supported_live_os: Tuple[str, ...] = ("windows", "win32")
    supported_architectures: Tuple[str, ...] = ("x86_64", "amd64")
    expected_protocol_id: str = PROTOCOL_ID
    expected_protocol_major: int = PROTOCOL_MAJOR
    expected_protocol_minor: int = PROTOCOL_MINOR
    allow_unverified: bool = False


DEFAULT_COMPATIBILITY_POLICY = CompatibilityPolicy()


def _parse_version_tuple(raw: Optional[str]) -> Optional[Tuple[int, ...]]:
    if not raw or not isinstance(raw, str):
        return None
    cleaned = raw.strip()
    match = re.search(r"(\d+(?:\.\d+)+)", cleaned)
    if not match:
        return None
    parts = match.group(1).split(".")
    try:
        return tuple(int(p) for p in parts)
    except ValueError:
        return None


def get_windows_exe_file_version(exe_path: Optional[str]) -> Optional[str]:
    """Reads PE FileVersion string from RFEM6.exe on Windows without guessing from directory names."""
    if not exe_path or sys.platform != "win32" or not os.path.isfile(exe_path):
        return None
    try:
        import ctypes
        from ctypes import wintypes

        version_dll = ctypes.windll.version
        size = version_dll.GetFileVersionInfoSizeW(exe_path, None)
        if not size:
            return None
        buf = ctypes.create_string_buffer(size)
        if not version_dll.GetFileVersionInfoW(exe_path, 0, size, buf):
            return None

        class VS_FIXEDFILEINFO(ctypes.Structure):
            _fields_ = [
                ("dwSignature", wintypes.DWORD),
                ("dwStrucVersion", wintypes.DWORD),
                ("dwFileVersionMS", wintypes.DWORD),
                ("dwFileVersionLS", wintypes.DWORD),
                ("dwProductVersionMS", wintypes.DWORD),
                ("dwProductVersionLS", wintypes.DWORD),
                ("dwFileFlagsMask", wintypes.DWORD),
                ("dwFileFlags", wintypes.DWORD),
                ("dwFileOS", wintypes.DWORD),
                ("dwFileType", wintypes.DWORD),
                ("dwFileSubtype", wintypes.DWORD),
                ("dwFileDateMS", wintypes.DWORD),
                ("dwFileDateLS", wintypes.DWORD),
            ]

        ptr = ctypes.c_void_p()
        length = wintypes.UINT()
        if not version_dll.VerQueryValueW(buf, "\\", ctypes.byref(ptr), ctypes.byref(length)):
            return None
        if not ptr.value:
            return None
        ffi = ctypes.cast(ptr, ctypes.POINTER(VS_FIXEDFILEINFO)).contents
        major = (ffi.dwFileVersionMS >> 16) & 0xFFFF
        minor = ffi.dwFileVersionMS & 0xFFFF
        build = (ffi.dwFileVersionLS >> 16) & 0xFFFF
        rev = ffi.dwFileVersionLS & 0xFFFF
        return f"{major}.{minor}.{build}.{rev}"
    except Exception:
        return None


def get_dlubal_api_version() -> Optional[str]:
    """Inspects installed `dlubal.api` package version without importing gRPC stubs unnecessarily."""
    override = os.environ.get("CEMP_TEST_DLUBAL_API_VERSION")
    if override is not None:
        val = override.strip()
        return val or None
    try:
        return importlib.metadata.version("dlubal.api")
    except importlib.metadata.PackageNotFoundError:
        pass
    except Exception:
        pass
    try:
        import dlubal.api as api_mod  # type: ignore

        ver = getattr(api_mod, "__version__", None)
        return str(ver) if ver else None
    except Exception:
        return None


def _normalize_arch(raw_arch: str) -> str:
    low = (raw_arch or "").strip().lower()
    if low in ("amd64", "x86_64", "x64"):
        return "x86_64"
    return low or "unknown"


@dataclass
class VersionInventory:
    rfem_application_name: Optional[str] = None
    rfem_marketing_version: Optional[str] = None
    rfem_full_build_version: Optional[str] = None
    rfem_executable_file_version: Optional[str] = None
    rfem_application_reported_version: Optional[str] = None
    dlubal_api_package_version: Optional[str] = None
    python_interpreter_version: str = field(default_factory=platform.python_version)
    python_executable_path: str = field(default_factory=lambda: sys.executable)
    worker_implementation_version: str = IMPLEMENTATION_VERSION
    worker_ipc_protocol_version: str = f"{PROTOCOL_ID} v{PROTOCOL_MAJOR}.{PROTOCOL_MINOR}"
    operating_system: str = field(default_factory=lambda: sys.platform)
    architecture: str = field(default_factory=lambda: _normalize_arch(platform.machine()))
    grpc_endpoint: str = "127.0.0.1:9000"
    grpc_reachable: bool = False
    available_options: List[str] = field(default_factory=list)
    addon_statuses: Dict[str, Any] = field(default_factory=dict)

    def to_dict(self) -> Dict[str, Any]:
        return {
            "rfem_application_name": self.rfem_application_name,
            "rfem_marketing_version": self.rfem_marketing_version,
            "rfem_full_build_version": self.rfem_full_build_version,
            "rfem_executable_file_version": self.rfem_executable_file_version,
            "rfem_application_reported_version": self.rfem_application_reported_version,
            "dlubal_api_package_version": self.dlubal_api_package_version,
            "python_interpreter_version": self.python_interpreter_version,
            "python_executable_path": self.python_executable_path,
            "worker_implementation_version": self.worker_implementation_version,
            "worker_ipc_protocol_version": self.worker_ipc_protocol_version,
            "operating_system": self.operating_system,
            "architecture": self.architecture,
            "grpc_endpoint": self.grpc_endpoint,
            "grpc_reachable": self.grpc_reachable,
            "available_options": list(self.available_options),
            "addon_statuses": dict(self.addon_statuses),
        }


def collect_version_inventory(
    *,
    executable_path: Optional[str] = None,
    app_info: Optional[Dict[str, Any]] = None,
    addon_statuses: Optional[Dict[str, Any]] = None,
    grpc_endpoint: str = "127.0.0.1:9000",
    grpc_reachable: bool = False,
) -> VersionInventory:
    """Collects an explicit version inventory without assuming version from directory names."""
    exe_ver = get_windows_exe_file_version(executable_path)
    app_name = app_info.get("name") if app_info else None
    app_ver = app_info.get("version") if app_info else None
    app_full = app_info.get("full_version") if app_info else None
    options = [str(o) for o in (app_info.get("options") or [])] if app_info else []

    return VersionInventory(
        rfem_application_name=app_name,
        rfem_marketing_version=app_ver,
        rfem_full_build_version=app_full,
        rfem_executable_file_version=exe_ver,
        rfem_application_reported_version=app_full or app_ver,
        dlubal_api_package_version=get_dlubal_api_version(),
        python_interpreter_version=platform.python_version(),
        python_executable_path=sys.executable,
        worker_implementation_version=IMPLEMENTATION_VERSION,
        worker_ipc_protocol_version=f"{PROTOCOL_ID} v{PROTOCOL_MAJOR}.{PROTOCOL_MINOR}",
        operating_system=sys.platform,
        architecture=_normalize_arch(platform.machine()),
        grpc_endpoint=grpc_endpoint,
        grpc_reachable=grpc_reachable,
        available_options=options,
        addon_statuses=dict(addon_statuses or {}),
    )


def _has_addon(
    inventory: VersionInventory,
    addon_key: str,
    option_keywords: Sequence[str],
) -> Tuple[Optional[bool], str]:
    """Distinguishes explicit add-on entitlement from mere protobuf schema existence."""
    if addon_key in inventory.addon_statuses:
        val = inventory.addon_statuses[addon_key]
        if isinstance(val, bool):
            return val, f"addon_statuses[{addon_key}]={val}"
        if isinstance(val, dict):
            for k in ("licensed", "available", "enabled", "active"):
                if k in val and isinstance(val[k], bool):
                    return val[k], f"addon_statuses[{addon_key}].{k}={val[k]}"
    if inventory.available_options:
        opts_upper = [o.upper() for o in inventory.available_options]
        if any(any(kw in opt for kw in option_keywords) for opt in opts_upper):
            return True, "present in ApplicationInfo.options"
        return False, "absent from ApplicationInfo.options"
    return None, "API did not expose add-on entitlement status; remains UNKNOWN"


@dataclass
class CompatibilityReport:
    overall_status: CompatibilityStatus
    error_code: Optional[str]
    reason: str
    remediation: str
    runtime_status: CompatibilityStatus
    api_status: CompatibilityStatus
    rfem_status: CompatibilityStatus
    capabilities: Dict[str, Dict[str, Any]]
    inventory: VersionInventory

    def to_dict(self) -> Dict[str, Any]:
        return {
            "overall_status": self.overall_status.value,
            "error_code": self.error_code,
            "reason": self.reason,
            "remediation": self.remediation,
            "components": {
                "runtime": self.runtime_status.value,
                "dlubal_api": self.api_status.value,
                "rfem": self.rfem_status.value,
            },
            "capabilities": self.capabilities,
            "inventory": self.inventory.to_dict(),
        }


def evaluate_compatibility(
    inventory: VersionInventory,
    policy: CompatibilityPolicy = DEFAULT_COMPATIBILITY_POLICY,
    *,
    require_live_rfem: bool = False,
) -> CompatibilityReport:
    """Deterministically classifies runtime, dlubal.api, RFEM, and feature capabilities."""
    # 1. Python runtime check
    py_tuple = _parse_version_tuple(inventory.python_interpreter_version)
    if py_tuple is None:
        runtime_status = CompatibilityStatus.UNKNOWN
    elif py_tuple < policy.min_python_version or py_tuple >= policy.max_python_version_exclusive:
        runtime_status = CompatibilityStatus.INCOMPATIBLE
    elif inventory.python_interpreter_version == policy.verified_python_version:
        runtime_status = CompatibilityStatus.VERIFIED
    else:
        runtime_status = CompatibilityStatus.SUPPORTED

    # 2. dlubal.api check
    api_ver = inventory.dlubal_api_package_version
    api_tuple = _parse_version_tuple(api_ver)
    if not api_ver:
        api_status = CompatibilityStatus.UNKNOWN
    elif api_ver in policy.verified_dlubal_api_versions:
        api_status = CompatibilityStatus.VERIFIED
    elif any(api_ver.startswith(p) for p in policy.supported_dlubal_api_prefixes):
        api_status = CompatibilityStatus.SUPPORTED
    elif api_tuple is not None and (api_tuple[0] != 2 or (len(api_tuple) > 1 and api_tuple[1] != 16)):
        api_status = CompatibilityStatus.INCOMPATIBLE
    else:
        api_status = CompatibilityStatus.UNVERIFIED

    # 3. RFEM version check (reported full/marketing version or PE file version; never directory name)
    rfem_ver = (
        inventory.rfem_full_build_version
        or inventory.rfem_executable_file_version
        or inventory.rfem_application_reported_version
        or inventory.rfem_marketing_version
    )
    rfem_tuple = _parse_version_tuple(rfem_ver)
    if not rfem_ver:
        rfem_status = CompatibilityStatus.UNKNOWN
    elif rfem_ver in policy.verified_rfem_full_versions:
        rfem_status = CompatibilityStatus.VERIFIED
    elif any(rfem_ver.startswith(p) for p in policy.supported_rfem_prefixes) or (
        inventory.rfem_marketing_version == policy.verified_rfem_marketing
        and rfem_tuple is not None
        and rfem_tuple[:2] == (6, 16)
    ):
        rfem_status = CompatibilityStatus.SUPPORTED
    elif rfem_tuple is not None and rfem_tuple[0] < 6:
        rfem_status = CompatibilityStatus.UNSUPPORTED
    elif rfem_tuple is not None and rfem_tuple[0] == 6 and len(rfem_tuple) > 1 and rfem_tuple[1] < 16:
        rfem_status = CompatibilityStatus.UNSUPPORTED
    elif rfem_tuple is not None and rfem_tuple[0] != 6:
        rfem_status = CompatibilityStatus.INCOMPATIBLE
    else:
        # e.g., RFEM 6.17+ shares major version 6 but is NOT automatically supported
        rfem_status = CompatibilityStatus.UNVERIFIED

    # 4. Aggregate overall status & deterministic fail-closed error code
    os_ok = (inventory.operating_system or "").lower() in policy.supported_live_os
    arch_ok = _normalize_arch(inventory.architecture) in policy.supported_architectures

    error_code: Optional[str] = None
    reason = "Environment matches verified/supported RFEM 6.16 reference policy."
    remediation = "No action required."

    if runtime_status == CompatibilityStatus.INCOMPATIBLE:
        overall = CompatibilityStatus.INCOMPATIBLE
        error_code = "ERR_RFEM_RUNTIME_INCOMPATIBLE"
        reason = (
            f"Python interpreter {inventory.python_interpreter_version} is outside supported range "
            f"{'.'.join(map(str, policy.min_python_version))}..<{'.'.join(map(str, policy.max_python_version_exclusive))}."
        )
        remediation = f"Configure CEMP_PYTHON_EXE to Python {policy.verified_python_version} (3.12.x)."
    elif api_status == CompatibilityStatus.INCOMPATIBLE:
        overall = CompatibilityStatus.INCOMPATIBLE
        error_code = "ERR_RFEM_API_VERSION_INCOMPATIBLE"
        reason = (
            f"dlubal.api package version '{api_ver}' is incompatible with CEMP RFEM 6.16 adapter "
            f"(requires {', '.join(policy.supported_dlubal_api_prefixes)}*)."
        )
        remediation = f"Install compatible dlubal.api {policy.verified_dlubal_api_versions[0]}."
    elif rfem_status == CompatibilityStatus.INCOMPATIBLE:
        overall = CompatibilityStatus.INCOMPATIBLE
        error_code = "ERR_RFEM_API_VERSION_INCOMPATIBLE"
        reason = f"Detected RFEM version '{rfem_ver}' is incompatible with RFEM 6.16 adapter."
        remediation = f"Install and run RFEM {policy.verified_rfem_full_versions[0]}."
    elif rfem_status == CompatibilityStatus.UNSUPPORTED:
        overall = CompatibilityStatus.UNSUPPORTED
        error_code = "ERR_RFEM_VERSION_UNSUPPORTED"
        reason = f"Detected RFEM version '{rfem_ver}' is unsupported (minimum verified baseline: RFEM 6.16)."
        remediation = f"Upgrade RFEM to {policy.verified_rfem_full_versions[0]}."
    elif rfem_status == CompatibilityStatus.UNVERIFIED or api_status == CompatibilityStatus.UNVERIFIED:
        overall = CompatibilityStatus.UNVERIFIED
        if not policy.allow_unverified:
            error_code = "ERR_RFEM_VERSION_UNSUPPORTED"
            reason = (
                f"Detected RFEM='{rfem_ver or 'unknown'}', dlubal.api='{api_ver or 'unknown'}' "
                f"is unverified against policy (verified baseline: RFEM {policy.verified_rfem_full_versions[0]}, "
                f"dlubal.api {policy.verified_dlubal_api_versions[0]})."
            )
            remediation = "Use the verified RFEM 6.16.0006.370 + dlubal.api 2.16.6.370 environment."
    elif rfem_status == CompatibilityStatus.UNKNOWN and require_live_rfem:
        overall = CompatibilityStatus.UNKNOWN
        error_code = "ERR_RFEM_VERSION_UNKNOWN"
        reason = "RFEM version could not be determined from executable FileVersion or get_application_info()."
        remediation = "Ensure RFEM 6.16 is installed, running, and reachable on 127.0.0.1:9000."
    elif (
        rfem_status == CompatibilityStatus.VERIFIED
        and api_status == CompatibilityStatus.VERIFIED
        and runtime_status == CompatibilityStatus.VERIFIED
        and os_ok
        and arch_ok
    ):
        overall = CompatibilityStatus.VERIFIED
    elif rfem_status == CompatibilityStatus.UNKNOWN or api_status == CompatibilityStatus.UNKNOWN:
        overall = CompatibilityStatus.UNKNOWN
        if require_live_rfem:
            error_code = "ERR_RFEM_VERSION_UNKNOWN"
            reason = "RFEM or dlubal.api version is unknown in live mode."
            remediation = "Install dlubal.api 2.16.6.370 and ensure RFEM 6.16 is running."
    else:
        overall = CompatibilityStatus.SUPPORTED

    base_ok = overall in (CompatibilityStatus.VERIFIED, CompatibilityStatus.SUPPORTED)
    modal_avail, modal_detail = _has_addon(inventory, "modal_analysis", ("MODAL", "MODAL_ANALYSIS"))
    th_avail, th_detail = _has_addon(inventory, "time_history_analysis", ("TIME_HISTORY", "TIME_HISTORY_ANALYSIS"))

    if modal_avail is True or th_avail is True:
        dyn_avail: Optional[bool] = True
        dyn_detail = "At least one dynamic add-on (Modal or Time-History) is verified available"
    elif modal_avail is False and th_avail is False:
        dyn_avail = False
        dyn_detail = "Both Modal and Time-History add-ons are unavailable"
    else:
        dyn_avail = None
        dyn_detail = "Dynamic add-on entitlement is not verified by API; remains UNKNOWN"

    def _cap_status(avail: Optional[bool]) -> str:
        if not base_ok:
            return error_code or overall.value
        if avail is True:
            return "AVAILABLE"
        if avail is False:
            return "UNAVAILABLE"
        return "UNKNOWN"

    capabilities = {
        "static_analysis": {
            "available": base_ok,
            "status": overall.value if base_ok else (error_code or overall.value),
            "requires_addon": False,
            "entitlement_verified": base_ok,
            "evidence_kind": "DIRECT_API" if base_ok else "UNVERIFIED",
            "detail": "Base RFEM 6.16 static analysis" if base_ok else reason,
        },
        "surfaces_and_orthotropic": {
            "available": base_ok,
            "status": overall.value if base_ok else (error_code or overall.value),
            "requires_addon": False,
            "entitlement_verified": base_ok,
            "evidence_kind": "DIRECT_API" if base_ok else "UNVERIFIED",
            "detail": "2D surfaces, thicknesses, openings, orthotropic timber" if base_ok else reason,
        },
        "modal_analysis": {
            "available": bool(base_ok and modal_avail is True),
            "status": _cap_status(modal_avail),
            "requires_addon": True,
            "entitlement_verified": modal_avail is not None,
            "evidence_kind": "DIRECT_API" if modal_avail is not None else "UNVERIFIED",
            "detail": modal_detail,
        },
        "time_history_analysis": {
            "available": bool(base_ok and th_avail is True),
            "status": _cap_status(th_avail),
            "requires_addon": True,
            "entitlement_verified": th_avail is not None,
            "evidence_kind": "DIRECT_API" if th_avail is not None else "UNVERIFIED",
            "detail": th_detail,
        },
        "dynamic_result_extraction": {
            "available": bool(base_ok and dyn_avail is True),
            "status": _cap_status(dyn_avail),
            "requires_addon": True,
            "entitlement_verified": dyn_avail is not None,
            "evidence_kind": "DIRECT_API" if dyn_avail is not None else "UNVERIFIED",
            "detail": dyn_detail,
        },
    }

    return CompatibilityReport(
        overall_status=overall,
        error_code=error_code,
        reason=reason,
        remediation=remediation,
        runtime_status=runtime_status,
        api_status=api_status,
        rfem_status=rfem_status,
        capabilities=capabilities,
        inventory=inventory,
    )
