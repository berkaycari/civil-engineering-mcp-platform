"""Implementation of cemp.worker.ipc v1.0/v1.1 protocol framing for Python workers."""

import hashlib
import json
import math
import os
import re
import stat
import sys
import tempfile
from typing import Any, Dict, List, Optional

PROTOCOL_ID = "cemp.worker.ipc"
PROTOCOL_MAJOR = 1
PROTOCOL_MINOR = 1
FEATURE_ARTIFACT_TRANSPORT_V1 = "cemp.artifact_transport.v1"
DEFAULT_MAX_FRAME_BYTES = 1024 * 1024
DEFAULT_MAX_TRANSPORT_ARTIFACT_BYTES = 64 * 1024 * 1024

_IDENTIFIER_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$")
_SHA256_HEX_RE = re.compile(r"^[0-9a-f]{64}$")

WORKER_ID = "cemp-rfem"
IMPLEMENTATION_VERSION = "0.1.0"
DISPLAY_NAME = "CEMP RFEM 6 Python Worker"


def get_worker_capabilities() -> List[Dict[str, Any]]:
    """Returns the formal capability contracts advertised by the RFEM worker."""
    return [
        {
            "id": "rfem.health",
            "description": "Inspect local RFEM 6 installation, process state, gRPC port reachability, and API key presence.",
            "required_permission": "ReadOnly",
            "requires_approval": False,
            "supports_preview": False,
            "input_schema_id": "cemp.rfem.health.in.v1",
            "output_schema_id": "cemp.rfem.health.out.v1",
            "idempotency": "idempotent_read_only",
            "retry_policy": "safe_read_only_retry",
            "platform_constraints": [
                {"os": "windows", "arch": "x86_64"}
            ],
        },
        {
            "id": "rfem.application_info",
            "description": "Query RFEM 6 application information via Dlubal gRPC Service method get_application_info() (0 Core quota cost).",
            "required_permission": "ReadOnly",
            "requires_approval": False,
            "supports_preview": False,
            "input_schema_id": "cemp.rfem.application_info.in.v1",
            "output_schema_id": "cemp.rfem.application_info.out.v1",
            "idempotency": "idempotent_read_only",
            "retry_policy": "safe_read_only_retry",
            "platform_constraints": [
                {"os": "windows", "arch": "x86_64"}
            ],
        },
        {
            "id": "rfem.model.inspect",
            "description": "Inspect active RFEM 6 structural model: metadata, nodes, lines, members, materials, cross-sections, supports, hinges, and load cases.",
            "required_permission": "ReadOnly",
            "requires_approval": False,
            "supports_preview": False,
            "input_schema_id": "cemp.rfem.model.inspect.in.v1",
            "output_schema_id": "cemp.rfem.model.inspect.out.v1",
            "idempotency": "idempotent_read_only",
            "retry_policy": "safe_read_only_retry",
            "platform_constraints": [
                {"os": "windows", "arch": "x86_64"}
            ],
        },
        {
            "id": "rfem.model.mutate",
            "description": "Create an isolated RFEM 6 model and populate structural entities, boundary conditions, and static loads in batched operations.",
            "required_permission": "MutationApply",
            "requires_approval": True,
            "supports_preview": True,
            "input_schema_id": "cemp.rfem.model.mutate.in.v1",
            "output_schema_id": "cemp.rfem.model.mutate.out.v1",
            "idempotency": "non_idempotent_mutation",
            "retry_policy": "never_retry_automatically",
            "platform_constraints": [
                {"os": "windows", "arch": "x86_64"}
            ],
        },
        {
            "id": "rfem.analysis.run",
            "description": "Execute finite-element linear static analysis on RFEM 6 model with solver lifecycle tracking.",
            "required_permission": "MutationApply",
            "requires_approval": True,
            "supports_preview": False,
            "input_schema_id": "cemp.rfem.analysis.run.in.v1",
            "output_schema_id": "cemp.rfem.analysis.run.out.v1",
            "idempotency": "non_idempotent_mutation",
            "retry_policy": "never_retry_automatically",
            "platform_constraints": [
                {"os": "windows", "arch": "x86_64"}
            ],
        },
        {
            "id": "rfem.analysis.reconcile",
            "description": "Read-only solver state reconciliation checking target model reachability and has_results without retrying calculation.",
            "required_permission": "ReadOnly",
            "requires_approval": False,
            "supports_preview": False,
            "input_schema_id": "cemp.rfem.analysis.reconcile.in.v1",
            "output_schema_id": "cemp.rfem.analysis.reconcile.out.v1",
            "idempotency": "idempotent_read_only",
            "retry_policy": "safe_read_only_retry",
            "platform_constraints": [
                {"os": "windows", "arch": "x86_64"}
            ],
        },
        {
            "id": "rfem.results.preview",
            "description": "Read-only results extraction preview verifying target model identity, has_results(), loading inventory, and Core quota plan (0 Core quota cost).",
            "required_permission": "ReadOnly",
            "requires_approval": False,
            "supports_preview": False,
            "input_schema_id": "cemp.rfem.results.preview.in.v1",
            "output_schema_id": "cemp.rfem.results.preview.out.v1",
            "idempotency": "idempotent_read_only",
            "retry_policy": "safe_read_only_retry",
            "platform_constraints": [
                {"os": "windows", "arch": "x86_64"}
            ],
        },
        {
            "id": "rfem.results.extract",
            "description": "Extract and normalize RFEM 6 static analysis results (nodal displacements/rotations, global support reactions, member-local internal forces, surface internal forces) into SI CEMP DTOs.",
            "required_permission": "DeliverableExport",
            "requires_approval": True,
            "supports_preview": False,
            "input_schema_id": "cemp.rfem.results.extract.in.v1",
            "output_schema_id": "cemp.rfem.results.extract.out.v1",
            "idempotency": "non_idempotent_analysis",
            "retry_policy": "reconciliation_required_before_retry",
            "platform_constraints": [
                {"os": "windows", "arch": "x86_64"}
            ],
        },
        {
            "id": "rfem.dynamic_results.extract",
            "description": "Extract and normalize RFEM 6 dynamic analysis results (modal frequencies/mass ratios/mode shapes and time-history peak nodal displacements/accelerations) into SI CEMP DTOs.",
            "required_permission": "DeliverableExport",
            "requires_approval": True,
            "supports_preview": False,
            "input_schema_id": "cemp.rfem.dynamic_results.extract.in.v1",
            "output_schema_id": "cemp.rfem.dynamic_results.extract.out.v1",
            "idempotency": "non_idempotent_analysis",
            "retry_policy": "reconciliation_required_before_retry",
            "platform_constraints": [
                {"os": "windows", "arch": "x86_64"}
            ],
        },
        {
            "id": "rfem.model.export",
            "description": "Export RFEM 6 model or printout report natively via export_to / export_printout_report_to / Excel table exporter behind preview and approval gates.",
            "required_permission": "DeliverableExport",
            "requires_approval": True,
            "supports_preview": True,
            "input_schema_id": "cemp.rfem.model.export.in.v1",
            "output_schema_id": "cemp.rfem.model.export.out.v1",
            "idempotency": "non_idempotent_mutation",
            "retry_policy": "never_retry_automatically",
            "platform_constraints": [
                {"os": "windows", "arch": "x86_64"}
            ],
        },
    ]


def build_worker_descriptor() -> Dict[str, Any]:
    """Constructs the formal WorkerDescriptor for handshake negotiation."""
    return {
        "worker_id": WORKER_ID,
        "display_name": DISPLAY_NAME,
        "implementation_version": IMPLEMENTATION_VERSION,
        "runtime": "Python",
        "target": {
            "Rfem": {
                "version_hint": "6.16"
            }
        },
        "supported_platforms": [
            {"os": "windows", "arch": "x86_64"}
        ],
        "protocol_range": {
            "protocol_id": PROTOCOL_ID,
            "major": PROTOCOL_MAJOR,
            "min_minor": 0,
            "max_minor": PROTOCOL_MINOR,
        },
        "startup_requirements": {
            "requires_installed_application": True,
            "required_runtime_version": "Python 3.11+",
            "single_flight_only": True,
            "max_frame_bytes": DEFAULT_MAX_FRAME_BYTES,
        },
        "capabilities": get_worker_capabilities(),
        "health": {
            "state": "healthy",
            "detail": "RFEM Python worker ready",
        },
    }


def make_envelope(
    correlation_id: str,
    message: Dict[str, Any],
    operation_id: Optional[str] = None,
) -> Dict[str, Any]:
    """Wraps a message in a versioned WorkerMessageEnvelope."""
    env = {
        "protocol_version": {
            "protocol_id": PROTOCOL_ID,
            "major": PROTOCOL_MAJOR,
            "minor": PROTOCOL_MINOR,
            "patch": 0,
        },
        "correlation_id": correlation_id,
        "message": message,
    }
    if operation_id is not None:
        env["operation_id"] = operation_id
    return env


def send_frame(
    envelope: Dict[str, Any],
    out_stream=sys.stdout,
    max_frame_bytes: int = DEFAULT_MAX_FRAME_BYTES,
) -> None:
    """Serializes envelope to a single JSON line and flushes stdout."""
    line = json.dumps(envelope, ensure_ascii=True, allow_nan=False)
    encoded_len = len(line.encode("utf-8")) + 1
    if encoded_len > max_frame_bytes:
        raise ValueError(f"Outgoing frame length {encoded_len} exceeds maximum allowed {max_frame_bytes}")
    out_stream.write(line + "\n")
    out_stream.flush()


def parse_frame(line: str, max_frame_bytes: int = DEFAULT_MAX_FRAME_BYTES) -> Dict[str, Any]:
    """Validates and parses a single JSON line frame."""
    raw_bytes = line.encode("utf-8")
    if len(raw_bytes) > max_frame_bytes:
        raise ValueError(f"Frame length {len(raw_bytes)} exceeds maximum allowed {max_frame_bytes}")
    return json.loads(
        line,
        parse_constant=lambda c: (_ for _ in ()).throw(
            ValueError(f"Non-standard JSON constant '{c}' rejected")
        ),
    )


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
    for seg in re.split(r"[/\\]", rel):
        if not seg or seg in (".", ".."):
            raise ValueError(f"artifact relative_path '{rel}' contains disallowed segment '{seg}'")
    return rel


def resolve_contained_artifact_path(
    artifact_root: str,
    relative_path: str,
    *,
    create_parents: bool = False,
) -> str:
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


def _check_finite_json(value: Any, *, max_depth: int = 64, _depth: int = 0) -> None:
    if _depth > max_depth:
        raise ValueError(f"JSON nesting depth exceeds maximum allowed ({max_depth})")
    if isinstance(value, float):
        if not math.isfinite(value):
            raise ValueError("Non-finite floating-point value (NaN or Infinity) is forbidden")
    elif isinstance(value, list):
        for item in value:
            _check_finite_json(item, max_depth=max_depth, _depth=_depth + 1)
    elif isinstance(value, dict):
        for k, v in value.items():
            if not isinstance(k, str):
                raise ValueError("JSON object keys must be strings")
            _check_finite_json(v, max_depth=max_depth, _depth=_depth + 1)


def load_input_artifact_json(
    artifact_root: str,
    ref: Any,
    *,
    expected_operation_id: str,
    max_bytes: int = DEFAULT_MAX_TRANSPORT_ARTIFACT_BYTES,
) -> Any:
    if not isinstance(ref, dict):
        raise ValueError("input artifact reference must be a JSON object")
    aid = ref.get("artifact_id")
    if not isinstance(aid, str) or not _IDENTIFIER_RE.match(aid):
        raise ValueError("Invalid artifact_id")
    req_op_id = ref.get("request_operation_id")
    if not isinstance(req_op_id, str) or not _IDENTIFIER_RE.match(req_op_id):
        raise ValueError("Invalid request_operation_id")
    if req_op_id != expected_operation_id:
        raise ValueError(
            f"input artifact operation mismatch: expected '{expected_operation_id}', got '{req_op_id}'"
        )
    if ref.get("direction") != "host_input_to_worker":
        raise ValueError(f"unexpected input artifact direction '{ref.get('direction')}'")
    byte_length = ref.get("byte_length")
    if isinstance(byte_length, bool) or not isinstance(byte_length, int) or byte_length <= 0:
        raise ValueError("input artifact byte_length must be a positive integer")
    if byte_length > max_bytes:
        raise ValueError(f"input artifact byte_length ({byte_length}) exceeds max ({max_bytes})")
    digest = ref.get("sha256")
    if not isinstance(digest, str) or not _SHA256_HEX_RE.match(digest):
        raise ValueError("invalid sha256 digest in input artifact")
    target = resolve_contained_artifact_path(artifact_root, ref.get("relative_path"), create_parents=False)
    if _is_reparse_or_symlink(target) or not os.path.isfile(target):
        raise ValueError("input artifact target must be a regular non-symlink file")
    st = os.lstat(target)
    if not stat.S_ISREG(st.st_mode) or st.st_size > max_bytes:
        raise ValueError("input artifact target exceeds size limit or is not regular")
    with open(target, "rb") as fh:
        raw = fh.read(max_bytes + 1)
    if len(raw) != byte_length:
        raise ValueError(f"input artifact byte_length mismatch: expected {byte_length}, actual {len(raw)}")
    actual_sha = hashlib.sha256(raw).hexdigest()
    if actual_sha != digest:
        raise ValueError(f"input artifact sha256 mismatch: expected {digest}, actual {actual_sha}")
    parsed = json.loads(
        raw.decode("utf-8"),
        parse_constant=lambda c: (_ for _ in ()).throw(
            ValueError(f"Non-standard JSON constant '{c}' rejected")
        ),
    )
    _check_finite_json(parsed)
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
    artifact_id = slot.get("artifact_id")
    if not isinstance(artifact_id, str) or not _IDENTIFIER_RE.match(artifact_id):
        raise ValueError("Invalid artifact_id in output slot")
    media_type = slot.get("media_type")
    if not isinstance(media_type, str) or not media_type.strip() or len(media_type) > 128:
        raise ValueError("output slot media_type must be a bounded non-empty string")
    slot_max = slot.get("max_byte_length")
    if isinstance(slot_max, bool) or not isinstance(slot_max, int) or slot_max <= 0:
        raise ValueError("output slot max_byte_length must be a positive integer")
    rel_path = validate_safe_relative_artifact_path(slot.get("relative_path"))
    _check_finite_json(value)
    raw = json.dumps(value, ensure_ascii=True, allow_nan=False).encode("utf-8")
    limit = min(slot_max, max_bytes)
    if len(raw) > limit:
        raise ValueError(
            f"output artifact '{artifact_id}' byte size ({len(raw)}) exceeds slot limit ({limit})"
        )

    target = resolve_contained_artifact_path(artifact_root, rel_path, create_parents=True)
    parent = os.path.dirname(target)
    fd, tmp_path = tempfile.mkstemp(prefix=".cemp-rfem-out-", suffix=".tmp", dir=parent)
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
