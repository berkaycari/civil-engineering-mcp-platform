"""Versioned worker IPC (cemp.worker.ipc v1.0) and Python operation protocol (cemp.python.worker.v1)."""

from __future__ import annotations

import hashlib
import json
import math
import os
import re
import sys
from datetime import datetime, timezone
from typing import Any, Dict, List, Optional, Tuple

IPC_PROTOCOL_ID = "cemp.worker.ipc"
IPC_PROTOCOL_MAJOR = 1
IPC_PROTOCOL_MINOR = 0

PYTHON_WORKER_PROTOCOL_VERSION = "cemp.python.worker.v1"
DEFAULT_MAX_FRAME_BYTES = 1024 * 1024
HARD_MAX_FRAME_BYTES = 16 * 1024 * 1024
DEFAULT_MAX_JSON_DEPTH = 32
DEFAULT_MAX_STRING_LEN = 65536
DEFAULT_MAX_COLLECTION_LEN = 4096

ALLOWED_VERIFICATION_STATES = frozenset(
    {
        "Computed",
        "ValidatedInput",
        "NumericallyChecked",
        "RequiresEngineeringReview",
    }
)

_IDENTIFIER_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$")
_SECRET_PATTERNS = (
    re.compile(r"(?i)(api[_-]?key|token|secret|password)\s*[:=]\s*([^\s,;]+)"),
    re.compile(r"(?i)(bearer\s+)([A-Za-z0-9._\-]+)"),
)


def log_stderr(message: str) -> None:
    """Writes sanitized diagnostic logging strictly to stderr (never stdout)."""
    sanitized = redact_secrets(message).replace("\r", " ").replace("\n", " ")
    sys.stderr.write(f"[cemp-python-worker] {sanitized}\n")
    sys.stderr.flush()


def redact_secrets(text: str) -> str:
    out = text
    for pat in _SECRET_PATTERNS:
        out = pat.sub(r"\1=[REDACTED]", out)
    return out


def validate_identifier(field: str, value: Any) -> str:
    if not isinstance(value, str) or not _IDENTIFIER_RE.match(value):
        raise ValueError(f"Invalid identifier for {field}")
    return value


def check_json_bounds(
    value: Any,
    *,
    max_depth: int = DEFAULT_MAX_JSON_DEPTH,
    max_collection_len: int = DEFAULT_MAX_COLLECTION_LEN,
    max_string_len: int = DEFAULT_MAX_STRING_LEN,
    _depth: int = 0,
) -> None:
    """Validates JSON depth, collection sizes, string lengths, and finite numbers."""
    if _depth > max_depth:
        raise ValueError(f"JSON nesting depth exceeds maximum allowed ({max_depth})")

    if isinstance(value, float):
        if not math.isfinite(value):
            raise ValueError("Non-finite floating-point value (NaN or Infinity) is forbidden")
        return

    if isinstance(value, str):
        if len(value) > max_string_len:
            raise ValueError(
                f"String length ({len(value)}) exceeds maximum allowed ({max_string_len})"
            )
        return

    if isinstance(value, list):
        if len(value) > max_collection_len:
            raise ValueError(
                f"Array length ({len(value)}) exceeds maximum allowed ({max_collection_len})"
            )
        for item in value:
            check_json_bounds(
                item,
                max_depth=max_depth,
                max_collection_len=max_collection_len,
                max_string_len=max_string_len,
                _depth=_depth + 1,
            )
        return

    if isinstance(value, dict):
        if len(value) > max_collection_len:
            raise ValueError(
                f"Object field count ({len(value)}) exceeds maximum allowed ({max_collection_len})"
            )
        for k, v in value.items():
            if not isinstance(k, str) or len(k) > max_string_len:
                raise ValueError("Object keys must be bounded strings")
            check_json_bounds(
                v,
                max_depth=max_depth,
                max_collection_len=max_collection_len,
                max_string_len=max_string_len,
                _depth=_depth + 1,
            )


def canonical_json_sha256(data: Any) -> str:
    """Computes deterministic SHA-256 over canonical JSON (sorted keys, compact separators)."""
    serialized = json.dumps(
        data,
        sort_keys=True,
        separators=(",", ":"),
        ensure_ascii=True,
        allow_nan=False,
    )
    return hashlib.sha256(serialized.encode("utf-8")).hexdigest()


def utc_now_iso() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def make_ipc_envelope(
    correlation_id: str,
    message: Dict[str, Any],
    *,
    operation_id: Optional[str] = None,
    extensions: Optional[Dict[str, Any]] = None,
) -> Dict[str, Any]:
    env: Dict[str, Any] = {
        "protocol_version": {
            "protocol_id": IPC_PROTOCOL_ID,
            "major": IPC_PROTOCOL_MAJOR,
            "minor": IPC_PROTOCOL_MINOR,
            "patch": 0,
        },
        "correlation_id": correlation_id,
        "message": message,
    }
    if operation_id is not None:
        env["operation_id"] = operation_id
    if extensions:
        env["extensions"] = extensions
    return env


def send_ipc_frame(
    envelope: Dict[str, Any],
    *,
    out_stream: Any = None,
    max_frame_bytes: int = DEFAULT_MAX_FRAME_BYTES,
) -> None:
    stream = out_stream if out_stream is not None else sys.stdout
    line = json.dumps(envelope, ensure_ascii=True, allow_nan=False)
    encoded_len = len(line.encode("utf-8")) + 1
    if encoded_len > max_frame_bytes:
        raise ValueError(
            f"Outgoing frame size ({encoded_len} bytes) exceeds max_frame_bytes ({max_frame_bytes})"
        )
    stream.write(line + "\n")
    stream.flush()


def parse_ipc_frame(
    line: str,
    *,
    max_frame_bytes: int = DEFAULT_MAX_FRAME_BYTES,
    max_depth: int = DEFAULT_MAX_JSON_DEPTH,
) -> Dict[str, Any]:
    if not line or "\n" in line.rstrip("\r\n") or "\r" in line.rstrip("\r\n"):
        raise ValueError("IPC frame must be a single non-empty line")
    raw_bytes = line.encode("utf-8")
    if len(raw_bytes) > max_frame_bytes:
        raise ValueError(
            f"Incoming frame size ({len(raw_bytes)} bytes) exceeds max_frame_bytes ({max_frame_bytes})"
        )
    parsed = json.loads(
        line,
        parse_constant=lambda c: (_ for _ in ()).throw(
            ValueError(f"Non-standard JSON constant '{c}' rejected")
        ),
    )
    if not isinstance(parsed, dict):
        raise ValueError("IPC frame must decode to a JSON object")
    check_json_bounds(parsed, max_depth=max_depth)
    return parsed


def validate_python_worker_request(raw: Any, expected_capability_id: str) -> Tuple[str, str, Dict[str, Any]]:
    """Validates a cemp.python.worker.v1 operation request payload."""
    if not isinstance(raw, dict):
        raise ValueError("Python worker request payload must be a JSON object")

    proto = raw.get("protocol_version")
    if proto != PYTHON_WORKER_PROTOCOL_VERSION:
        raise ValueError(
            f"Unsupported Python worker protocol_version '{proto}'; expected '{PYTHON_WORKER_PROTOCOL_VERSION}'"
        )

    request_id = validate_identifier("request_id", raw.get("request_id"))
    operation_id = validate_identifier("operation_id", raw.get("operation_id"))
    if operation_id != expected_capability_id:
        raise ValueError(
            f"Operation mismatch: IPC capability '{expected_capability_id}' != request operation_id '{operation_id}'"
        )

    inner_payload = raw.get("payload")
    if not isinstance(inner_payload, dict):
        raise ValueError("Python worker request 'payload' must be a JSON object")

    return request_id, operation_id, inner_payload


def build_python_worker_response(
    *,
    request_id: str,
    operation_id: str,
    status: str,
    result: Optional[Dict[str, Any]] = None,
    diagnostics: Optional[List[Dict[str, Any]]] = None,
    provenance: Optional[Dict[str, Any]] = None,
    verification_state: str = "Computed",
) -> Dict[str, Any]:
    if verification_state not in ALLOWED_VERIFICATION_STATES:
        raise ValueError(
            f"Python worker cannot assign verification_state '{verification_state}'"
        )
    if status not in ("success", "error"):
        raise ValueError(f"Invalid Python worker response status '{status}'")

    return {
        "protocol_version": PYTHON_WORKER_PROTOCOL_VERSION,
        "request_id": request_id,
        "operation_id": operation_id,
        "status": status,
        "result": result,
        "diagnostics": diagnostics or [],
        "provenance": provenance or {},
        "verification_state": verification_state,
    }


def make_diagnostic(
    code: str,
    severity: str,
    message: str,
    *,
    field: Optional[str] = None,
    recovery_hint: Optional[str] = None,
) -> Dict[str, Any]:
    diag: Dict[str, Any] = {
        "code": code,
        "severity": severity,
        "message": redact_secrets(message),
    }
    if field is not None:
        diag["field"] = field
    if recovery_hint is not None:
        diag["recovery_hint"] = recovery_hint
    return diag


def current_platform_constraint() -> Dict[str, str]:
    import platform

    from .probe import normalize_arch, normalize_os

    return {
        "os": normalize_os(sys.platform),
        "arch": normalize_arch(platform.machine()),
    }


def is_env_var_blocked_test_override(package_name: str) -> bool:
    """Allows deterministic offline tests to simulate missing optional packages."""
    raw = os.environ.get("CEMP_PYTHON_DISABLED_PACKAGES", "")
    if not raw.strip():
        return False
    disabled = {item.strip().lower() for item in raw.split(",") if item.strip()}
    return package_name.lower() in disabled
