"""Versioned worker IPC (cemp.worker.ipc v1.0/v1.1) and Python operation protocol (cemp.python.worker.v1)."""

from __future__ import annotations

import hashlib
import json
import math
import os
import re
import stat
import sys
import tempfile
from datetime import datetime, timezone
from typing import Any, Dict, List, Optional, Tuple

IPC_PROTOCOL_ID = "cemp.worker.ipc"
IPC_PROTOCOL_MAJOR = 1
IPC_PROTOCOL_MINOR = 1
FEATURE_ARTIFACT_TRANSPORT_V1 = "cemp.artifact_transport.v1"
DEFAULT_MAX_TRANSPORT_ARTIFACT_BYTES = 64 * 1024 * 1024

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
_SHA256_HEX_RE = re.compile(r"^[0-9a-f]{64}$")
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


def _is_reparse_or_symlink(path: str) -> bool:
    try:
        st = os.lstat(path)
    except OSError:
        return False
    if stat.S_ISLNK(st.st_mode):
        return True
    file_attrs = getattr(st, "st_file_attributes", 0)
    reparse_flag = getattr(stat, "FILE_ATTRIBUTE_REPARSE_POINT", 0x0400)
    return bool(file_attrs & reparse_flag)


def validate_safe_relative_artifact_path(rel: Any) -> str:
    if not isinstance(rel, str) or not rel.strip() or "\0" in rel:
        raise ValueError("artifact relative_path must be a non-empty string without NUL bytes")
    if rel.startswith("/") or rel.startswith("\\") or ":" in rel:
        raise ValueError(f"artifact relative_path '{rel}' must be strictly relative without drive prefix")
    segments = [seg for seg in re.split(r"[/\\]", rel)]
    for seg in segments:
        if not seg or seg in (".", ".."):
            raise ValueError(f"artifact relative_path '{rel}' contains disallowed segment '{seg}'")
    return rel


def validate_sha256_hex(digest: Any) -> str:
    if not isinstance(digest, str) or not _SHA256_HEX_RE.match(digest):
        raise ValueError(f"invalid sha256 digest '{digest}'; expected 64 lowercase hex characters")
    return digest


def resolve_contained_artifact_path(
    artifact_root: str,
    relative_path: str,
    *,
    create_parents: bool = False,
) -> str:
    """Resolves a strictly contained regular artifact path without crossing symlinks or junctions."""
    if not isinstance(artifact_root, str) or not artifact_root.strip():
        raise ValueError("artifact_root must be provided as a non-empty path")
    validate_safe_relative_artifact_path(relative_path)
    if not os.path.exists(artifact_root):
        raise ValueError(f"artifact_root '{artifact_root}' does not exist")
    if _is_reparse_or_symlink(artifact_root):
        raise ValueError("artifact_root cannot be a symlink or reparse point")
    if not os.path.isdir(artifact_root):
        raise ValueError("artifact_root must be a directory")

    canonical_root = os.path.realpath(artifact_root)
    segments = re.split(r"[/\\]", relative_path)
    cur = artifact_root
    for idx, seg in enumerate(segments):
        cur = os.path.join(cur, seg)
        is_last = idx == len(segments) - 1
        if os.path.exists(cur) or _is_reparse_or_symlink(cur):
            if _is_reparse_or_symlink(cur):
                raise ValueError(f"artifact path segment '{seg}' is a symlink or junction (forbidden)")
            if not is_last and not os.path.isdir(cur):
                raise ValueError(f"artifact parent segment '{seg}' is not a directory")
        elif not is_last:
            if not create_parents:
                raise ValueError(f"artifact parent directory for '{relative_path}' does not exist")
            os.mkdir(cur)

    resolved = os.path.realpath(cur)
    if os.path.commonpath([canonical_root, resolved]) != canonical_root:
        raise ValueError(f"artifact path '{relative_path}' escapes artifact_root")
    return cur


def check_artifact_json_safety(
    value: Any,
    *,
    max_depth: int = 64,
    max_string_len: int = DEFAULT_MAX_TRANSPORT_ARTIFACT_BYTES,
    _depth: int = 0,
) -> None:
    """Validates offloaded JSON payloads (rejects NaN/Inf/extreme depth without 4096 inline cap)."""
    if _depth > max_depth:
        raise ValueError(f"Artifact JSON nesting depth exceeds maximum allowed ({max_depth})")
    if isinstance(value, float):
        if not math.isfinite(value):
            raise ValueError("Non-finite floating-point value (NaN or Infinity) is forbidden")
        return
    if isinstance(value, str):
        if len(value) > max_string_len:
            raise ValueError(f"Artifact string length exceeds maximum ({max_string_len})")
        return
    if isinstance(value, list):
        for item in value:
            check_artifact_json_safety(
                item,
                max_depth=max_depth,
                max_string_len=max_string_len,
                _depth=_depth + 1,
            )
        return
    if isinstance(value, dict):
        for k, v in value.items():
            if not isinstance(k, str) or len(k) > max_string_len:
                raise ValueError("Artifact object keys must be bounded strings")
            check_artifact_json_safety(
                v,
                max_depth=max_depth,
                max_string_len=max_string_len,
                _depth=_depth + 1,
            )


def load_input_artifact_json(
    artifact_root: str,
    ref: Any,
    *,
    expected_operation_id: str,
    max_bytes: int = DEFAULT_MAX_TRANSPORT_ARTIFACT_BYTES,
) -> Any:
    if not isinstance(ref, dict):
        raise ValueError("input artifact reference must be a JSON object")
    validate_identifier("artifact_id", ref.get("artifact_id"))
    validate_identifier("request_operation_id", ref.get("request_operation_id"))
    if ref.get("request_operation_id") != expected_operation_id:
        raise ValueError(
            f"input artifact operation mismatch: expected '{expected_operation_id}', got '{ref.get('request_operation_id')}'"
        )
    if ref.get("direction") != "host_input_to_worker":
        raise ValueError(f"unexpected input artifact direction '{ref.get('direction')}'")
    byte_length = ref.get("byte_length")
    if isinstance(byte_length, bool) or not isinstance(byte_length, int) or byte_length <= 0:
        raise ValueError("input artifact byte_length must be a positive integer")
    if byte_length > max_bytes:
        raise ValueError(f"input artifact byte_length ({byte_length}) exceeds max ({max_bytes})")
    expected_sha256 = validate_sha256_hex(ref.get("sha256"))
    target = resolve_contained_artifact_path(artifact_root, ref.get("relative_path"), create_parents=False)
    if _is_reparse_or_symlink(target):
        raise ValueError("input artifact target cannot be a symlink")
    if not os.path.isfile(target):
        raise ValueError("input artifact target must be a regular file")
    st = os.lstat(target)
    if not stat.S_ISREG(st.st_mode):
        raise ValueError("input artifact target is not a regular file")
    if st.st_size > max_bytes:
        raise ValueError(f"input artifact file size ({st.st_size}) exceeds max ({max_bytes})")
    with open(target, "rb") as fh:
        raw = fh.read(max_bytes + 1)
    if len(raw) != byte_length:
        raise ValueError(
            f"input artifact byte_length mismatch: expected {byte_length}, actual {len(raw)}"
        )
    actual_sha = hashlib.sha256(raw).hexdigest()
    if actual_sha != expected_sha256:
        raise ValueError(
            f"input artifact sha256 mismatch: expected {expected_sha256}, actual {actual_sha}"
        )
    parsed = json.loads(
        raw.decode("utf-8"),
        parse_constant=lambda c: (_ for _ in ()).throw(
            ValueError(f"Non-standard JSON constant '{c}' rejected")
        ),
    )
    check_artifact_json_safety(parsed)
    return parsed


def write_output_artifact_json(
    artifact_root: str,
    slot: Any,
    value: Any,
    *,
    operation_id: str,
    max_bytes: int = DEFAULT_MAX_TRANSPORT_ARTIFACT_BYTES,
) -> Dict[str, Any]:
    if not isinstance(slot, dict):
        raise ValueError("output slot must be a JSON object")
    artifact_id = validate_identifier("artifact_id", slot.get("artifact_id"))
    media_type = slot.get("media_type")
    if not isinstance(media_type, str) or not media_type.strip() or len(media_type) > 128:
        raise ValueError("output slot media_type must be a bounded non-empty string")
    slot_max = slot.get("max_byte_length")
    if isinstance(slot_max, bool) or not isinstance(slot_max, int) or slot_max <= 0:
        raise ValueError("output slot max_byte_length must be a positive integer")
    rel_path = validate_safe_relative_artifact_path(slot.get("relative_path"))
    check_artifact_json_safety(value)
    raw = json.dumps(value, ensure_ascii=True, allow_nan=False).encode("utf-8")
    limit = min(slot_max, max_bytes)
    if len(raw) > limit:
        raise ValueError(
            f"output artifact '{artifact_id}' byte size ({len(raw)}) exceeds slot limit ({limit})"
        )

    target = resolve_contained_artifact_path(artifact_root, rel_path, create_parents=True)
    parent = os.path.dirname(target)
    fd, tmp_path = tempfile.mkstemp(prefix=".cemp-out-", suffix=".tmp", dir=parent)
    try:
        with os.fdopen(fd, "wb") as fh:
            fh.write(raw)
            fh.flush()
            os.fsync(fh.fileno())
        os.replace(tmp_path, target)
    except Exception:
        try:
            if os.path.exists(tmp_path):
                os.unlink(tmp_path)
        except OSError:
            pass
        raise

    return {
        "artifact_id": artifact_id,
        "media_type": media_type,
        "relative_path": rel_path,
        "byte_length": len(raw),
        "sha256": hashlib.sha256(raw).hexdigest(),
        "direction": "worker_output_to_host",
        "request_operation_id": operation_id,
    }
