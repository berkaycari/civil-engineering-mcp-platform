"""Implementation of cemp.worker.ipc v1.0 protocol framing for Python workers."""

import json
import sys
from typing import Any, Dict, List, Optional

PROTOCOL_ID = "cemp.worker.ipc"
PROTOCOL_MAJOR = 1
PROTOCOL_MINOR = 0
DEFAULT_MAX_FRAME_BYTES = 1024 * 1024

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
            "description": "Extract and normalize RFEM 6 static analysis results (nodal displacements/rotations, global support reactions, member-local internal forces) into SI CEMP DTOs.",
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


def send_frame(envelope: Dict[str, Any], out_stream=sys.stdout) -> None:
    """Serializes envelope to a single JSON line and flushes stdout."""
    line = json.dumps(envelope, ensure_ascii=True)
    out_stream.write(line + "\n")
    out_stream.flush()


def parse_frame(line: str, max_frame_bytes: int = DEFAULT_MAX_FRAME_BYTES) -> Dict[str, Any]:
    """Validates and parses a single JSON line frame."""
    raw_bytes = line.encode("utf-8")
    if len(raw_bytes) > max_frame_bytes:
        raise ValueError(f"Frame length {len(raw_bytes)} exceeds maximum allowed {max_frame_bytes}")
    return json.loads(line)
