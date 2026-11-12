"""Diagnostic and environment health checks for Dlubal RFEM 6."""

import configparser
import os
import re
import socket
import subprocess
import sys
from pathlib import Path
from typing import Any, Dict, Optional, Tuple

DEFAULT_RFEM_PORT = 9000
DEFAULT_RFEM_HOST = "127.0.0.1"

# Standard known installation paths for RFEM 6 on Windows
KNOWN_RFEM_PATHS = [
    r"D:\Dlubal\RFEM 6.16\bin\RFEM6.exe",
    r"C:\Program Files\Dlubal\RFEM 6.16\bin\RFEM6.exe",
    r"C:\Program Files\Dlubal\RFEM 6\bin\RFEM6.exe",
]

# Regex pattern for potential API keys (Dlubal keys typically start with AK- or ak-)
API_KEY_PATTERN = re.compile(r"(?i)\b(?:ak[-_][a-z0-9_-]{8,}|api[-_]?key\s*[:=]\s*['\"]?[a-z0-9_-]{8,}['\"]?)")


def validate_endpoint(host: str = DEFAULT_RFEM_HOST, port: int = DEFAULT_RFEM_PORT) -> Tuple[str, int]:
    """
    Validates that the host and port specify a safe local loopback endpoint.
    Strictly restricts connections to local loopback (127.0.0.1, ::1, localhost).
    Fails closed on any remote, external, unresolvable, or malformed address or invalid port.
    """
    # 1. Validate port
    if not isinstance(port, int) or isinstance(port, bool):
        try:
            port = int(port)
        except (ValueError, TypeError) as exc:
            raise ValueError(f"Invalid gRPC port '{port}'. Port must be an integer between 1 and 65535.") from exc
    if port < 1 or port > 65535:
        raise ValueError(f"Invalid gRPC port {port}. Port must be between 1 and 65535.")

    # 2. Validate host
    if not host or not isinstance(host, str):
        raise ValueError("Target host cannot be empty.")

    trimmed = host.strip()
    if "@" in trimmed or "/" in trimmed or "\\" in trimmed or " " in trimmed:
        raise ValueError(f"Malformed host '{redact_secrets(trimmed)}'. Host contains invalid characters.")

    import ipaddress

    # Handle IPv6 brackets e.g. [::1]
    host_to_check = trimmed[1:-1] if (trimmed.startswith("[") and trimmed.endswith("]")) else trimmed

    try:
        ip = ipaddress.ip_address(host_to_check)
        if ip.is_loopback:
            return trimmed, port
        raise PermissionError(
            f"Access to non-loopback host '{ip}' is blocked. RFEM connections are strictly restricted to local loopback (127.0.0.1, ::1, localhost)."
        )
    except ValueError:
        pass

    # Hostname resolution check
    if host_to_check.lower() == "localhost":
        try:
            addr_info = socket.getaddrinfo("localhost", port, proto=socket.IPPROTO_TCP)
            if not addr_info:
                raise PermissionError("Could not resolve 'localhost'.")
            for res in addr_info:
                sockaddr = res[4]
                ip_str = sockaddr[0]
                resolved_ip = ipaddress.ip_address(ip_str)
                if not resolved_ip.is_loopback:
                    raise PermissionError(
                        f"'localhost' resolved to non-loopback address '{resolved_ip}'. Access blocked."
                    )
            return trimmed, port
        except PermissionError:
            raise
        except Exception as exc:
            raise PermissionError(f"Failed to safely verify 'localhost' loopback resolution: {exc}") from exc

    raise PermissionError(
        f"Host '{redact_secrets(trimmed)}' is not a permitted loopback address. RFEM connections are strictly restricted to local loopback (127.0.0.1, ::1, localhost)."
    )


def redact_secrets(text: str) -> str:
    """Redacts API keys and sensitive tokens from error messages and logs."""
    if not text:
        return text

    def _replace(match: re.Match) -> str:
        s = match.group(0)
        return s[:4] + "***[REDACTED]***"

    redacted = API_KEY_PATTERN.sub(_replace, text)

    # Also check if explicit environment key is present in text
    env_key = os.environ.get("DLUBAL_API_KEY", "").strip()
    if env_key and len(env_key) >= 6 and env_key in redacted:
        redacted = redacted.replace(env_key, "***[REDACTED_API_KEY]***")

    return redacted


def check_rfem_installation() -> Dict[str, Any]:
    """Inspects filesystem for installed RFEM 6 executable."""
    custom_exe = os.environ.get("CEMP_RFEM_EXE")
    if custom_exe and os.path.isfile(custom_exe):
        return {
            "installed": True,
            "executable_path": custom_exe,
            "source": "ENVIRONMENT_OVERRIDE",
        }

    custom_dir = os.environ.get("CEMP_RFEM_DIR")
    if custom_dir:
        cand = os.path.join(custom_dir, "bin", "RFEM6.exe")
        if os.path.isfile(cand):
            return {
                "installed": True,
                "executable_path": cand,
                "source": "ENVIRONMENT_DIR_OVERRIDE",
            }

    for path in KNOWN_RFEM_PATHS:
        if os.path.isfile(path):
            return {
                "installed": True,
                "executable_path": path,
                "source": "STANDARD_PATH",
            }

    return {
        "installed": False,
        "executable_path": None,
        "source": "NOT_FOUND",
    }


def is_process_running(process_name: str = "RFEM6.exe") -> bool:
    """Checks whether the specified process is running using Windows Toolhelp32 API."""
    # Allow testing override
    if os.environ.get("CEMP_TEST_MOCK_PROCESS_RUNNING") == "1":
        return True

    if sys.platform != "win32":
        return False

    target = process_name.lower().replace(".exe", "")

    # Fast and reliable in-process check via Toolhelp32
    try:
        import ctypes
        from ctypes import wintypes

        class PROCESSENTRY32(ctypes.Structure):
            _fields_ = [
                ("dwSize", wintypes.DWORD),
                ("cntUsage", wintypes.DWORD),
                ("th32ProcessID", wintypes.DWORD),
                ("th32DefaultHeapID", ctypes.c_size_t),
                ("th32ModuleID", wintypes.DWORD),
                ("cntThreads", wintypes.DWORD),
                ("th32ParentProcessID", wintypes.DWORD),
                ("pcPriClassBase", wintypes.LONG),
                ("dwFlags", wintypes.DWORD),
                ("szExeFile", ctypes.c_char * 260),
            ]

        kernel32 = ctypes.windll.kernel32
        h_snapshot = kernel32.CreateToolhelp32Snapshot(0x00000002, 0)
        if h_snapshot == -1 or h_snapshot == 0xFFFFFFFF:
            return False

        pe = PROCESSENTRY32()
        pe.dwSize = ctypes.sizeof(PROCESSENTRY32)
        found = False

        if kernel32.Process32First(h_snapshot, ctypes.byref(pe)):
            while True:
                name = pe.szExeFile.decode("utf-8", errors="ignore").lower().replace(".exe", "")
                if name == target or target in name:
                    found = True
                    break
                if not kernel32.Process32Next(h_snapshot, ctypes.byref(pe)):
                    break

        kernel32.CloseHandle(h_snapshot)
        return found
    except Exception as exc:
        sys.stderr.write(f"[rfem-diagnostics] toolhelp process check error: {exc}\n")

    # Fallback to tasklist
    try:
        cmd = ["tasklist", "/FI", f"IMAGENAME eq {process_name}", "/FO", "CSV", "/NH"]
        result = subprocess.run(
            cmd,
            capture_output=True,
            text=True,
            timeout=2,
            check=False,
        )
        return target in result.stdout.lower()
    except Exception as exc:
        sys.stderr.write(f"[rfem-diagnostics] fallback tasklist check error: {exc}\n")
        return False


def is_grpc_port_reachable(host: str = DEFAULT_RFEM_HOST, port: int = DEFAULT_RFEM_PORT, timeout_sec: float = 1.0) -> bool:
    """Tests TCP socket reachability for the gRPC endpoint."""
    # Allow testing override
    if os.environ.get("CEMP_TEST_MOCK_PORT_REACHABLE") == "1":
        return True

    try:
        valid_host, valid_port = validate_endpoint(host, port)
        with socket.create_connection((valid_host, valid_port), timeout=timeout_sec):
            return True
    except (socket.timeout, ConnectionRefusedError, OSError, ValueError, PermissionError):
        return False


def check_api_key_configuration() -> Tuple[bool, str]:
    """
    Checks whether an API key is configured without exposing its value.

    Returns:
        (api_key_configured: bool, key_source: str)
        where key_source is "ENVIRONMENT" | "CONFIG_FILE" | "NONE".
    """
    # 1. Environment variable check
    raw_key = os.environ.get("DLUBAL_API_KEY", "")
    env_key = raw_key.strip()
    if (env_key.startswith('"') and env_key.endswith('"')) or (env_key.startswith("'") and env_key.endswith("'")):
        env_key = env_key[1:-1].strip()
    if env_key.lower().startswith("bearer "):
        env_key = env_key[7:].strip()
    if env_key:
        return True, "ENVIRONMENT"

    # 2. Check config file in %LOCALAPPDATA%\Dlubal\api\config.ini
    config_override = os.environ.get("CEMP_RFEM_CONFIG_PATH")
    if config_override:
        config_path = Path(config_override)
    elif sys.platform == "win32":
        local_app_data = os.environ.get("LOCALAPPDATA")
        if local_app_data:
            config_path = Path(local_app_data) / "Dlubal" / "api" / "config.ini"
        else:
            config_path = Path.home() / "AppData" / "Local" / "Dlubal" / "api" / "config.ini"
    else:
        config_path = Path.home() / ".config" / "Dlubal" / "api" / "config.ini"

    try:
        if config_path.is_file():
            parser = configparser.ConfigParser()
            parser.read(str(config_path), encoding="utf-8")
            if parser.has_section("api_keys"):
                keys = parser.options("api_keys")
                if keys:
                    return True, "CONFIG_FILE"
    except (PermissionError, OSError, configparser.Error) as exc:
        sys.stderr.write(f"[rfem-diagnostics] config.ini read notice: {exc}\n")

    return False, "NONE"


def diagnose_health(host: str = DEFAULT_RFEM_HOST, port: int = DEFAULT_RFEM_PORT) -> Dict[str, Any]:
    """
    Evaluates complete health state of RFEM environment.

    Returns typed status:
    - "READY": Process running, port reachable, API key configured.
    - "API_KEY_MISSING": Process running and port reachable, but API key missing.
    - "GRPC_PORT_UNREACHABLE": Process running, but gRPC port is closed.
    - "PROCESS_NOT_RUNNING": RFEM installed, but RFEM6.exe is not running.
    - "NOT_INSTALLED": RFEM6.exe not found on system.
    - "ENDPOINT_SECURITY_VIOLATION": Non-loopback host or invalid port specified.
    """
    try:
        valid_host, valid_port = validate_endpoint(host, port)
    except (ValueError, PermissionError) as exc:
        err_msg = redact_secrets(str(exc))
        return {
            "status": "ENDPOINT_SECURITY_VIOLATION",
            "installed": False,
            "rfem_executable": None,
            "process_running": False,
            "grpc_port_reachable": False,
            "grpc_endpoint": f"{redact_secrets(str(host))}:{port}",
            "api_key_configured": False,
            "key_source": "NONE",
            "details": f"Endpoint validation rejected: {err_msg}",
        }

    inst = check_rfem_installation()
    installed = inst["installed"]
    exe_path = inst["executable_path"]

    proc_running = is_process_running("RFEM6.exe")
    port_reachable = is_grpc_port_reachable(valid_host, valid_port)
    key_configured, key_source = check_api_key_configuration()

    if not installed:
        status = "NOT_INSTALLED"
        details = "RFEM 6 executable was not found in standard directories or environment paths."
    elif not proc_running:
        status = "PROCESS_NOT_RUNNING"
        details = "RFEM 6 is installed, but the RFEM6.exe process is not currently running. Please launch RFEM 6."
    elif not port_reachable:
        status = "GRPC_PORT_UNREACHABLE"
        details = f"RFEM6.exe is running, but gRPC port {valid_port} on {valid_host} is unreachable. Check Options > Program Options > API Settings in RFEM."
    elif not key_configured:
        status = "API_KEY_MISSING"
        details = "RFEM 6 gRPC server is reachable, but no Dlubal API key is configured. Set DLUBAL_API_KEY or configure %LOCALAPPDATA%\\Dlubal\\api\\config.ini."
    else:
        status = "READY"
        raw_key = os.environ.get("DLUBAL_API_KEY", "")
        clean_key = raw_key.strip().strip('"\'')
        if clean_key.lower().startswith("bearer "):
            clean_key = clean_key[7:].strip()
        if key_source == "ENVIRONMENT" and clean_key and not clean_key.startswith("ak-"):
            details = (
                "RFEM 6 environment is ready, but DLUBAL_API_KEY does not start with 'ak-'. "
                "Dlubal API keys generated in Extranet typically start with 'ak-'. "
                "Ensure you configured the actual generated secret key value rather than its label/name."
            )
        else:
            details = "RFEM 6 environment is fully ready for API connectivity."

    return {
        "status": status,
        "installed": installed,
        "rfem_executable": exe_path,
        "process_running": proc_running,
        "grpc_port_reachable": port_reachable,
        "grpc_endpoint": f"{valid_host}:{valid_port}",
        "api_key_configured": key_configured,
        "key_source": key_source,
        "details": details,
    }
