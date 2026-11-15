"""Stdio NDJSON worker host loop implementing cemp.worker.ipc v1.0 and cemp.python.worker.v1."""

from __future__ import annotations

import argparse
import sys
from typing import Any, Dict, List, Optional

from .protocol import (
    DEFAULT_MAX_FRAME_BYTES,
    IPC_PROTOCOL_MAJOR,
    IPC_PROTOCOL_MINOR,
    PYTHON_WORKER_PROTOCOL_VERSION,
    build_python_worker_response,
    check_json_bounds,
    log_stderr,
    make_diagnostic,
    make_ipc_envelope,
    parse_ipc_frame,
    redact_secrets,
    send_ipc_frame,
    validate_python_worker_request,
)
from .registry import (
    WORKER_ID_CORE,
    WORKER_ID_SCIENTIFIC,
    build_python_handshake_info,
    build_worker_descriptor,
    get_operation_handler,
)


def execute_python_operation(
    worker_id: str,
    capability_id: str,
    raw_payload: Any,
) -> tuple[str, Optional[Dict[str, Any]], Optional[Dict[str, Any]], str]:
    """Executes a registered operation inside cemp.python.worker.v1 contract.

    Returns: (ipc_state, ipc_data, ipc_error, verification_level)
    """
    request_id = "req-invalid"
    try:
        request_id, operation_id, inner_payload = validate_python_worker_request(
            raw_payload, capability_id
        )
    except ValueError as exc:
        err = {
            "code": "ERR_INVALID_REQUEST_PAYLOAD",
            "message": redact_secrets(str(exc)),
            "retryable": False,
        }
        return "failed", None, err, "Documented"

    try:
        handler = get_operation_handler(worker_id, operation_id)
    except KeyError as exc:
        err = {
            "code": "ERR_OPERATION_NOT_REGISTERED",
            "message": redact_secrets(str(exc)),
            "retryable": False,
        }
        return "failed", None, err, "Documented"
    except RuntimeError as exc:
        err = {
            "code": "ERR_DEPENDENCY_MISSING",
            "message": redact_secrets(str(exc)),
            "retryable": False,
        }
        return "failed", None, err, "Documented"

    try:
        result_body, diagnostics, provenance, verification_state = handler(inner_payload)
        check_json_bounds(result_body)
        resp_obj = build_python_worker_response(
            request_id=request_id,
            operation_id=operation_id,
            status="success",
            result=result_body,
            diagnostics=diagnostics,
            provenance=provenance,
            verification_state=verification_state,
        )
        # Never claim EngineeringChecked from Python worker.
        ipc_level = "ContractVerified"
        return "succeeded", resp_obj, None, ipc_level
    except ValueError as exc:
        msg = redact_secrets(str(exc))
        code = "ERR_NUMERICAL_INPUT_INVALID"
        if msg.startswith("ERR_SINGULAR_SYSTEM") or msg.startswith("ERR_SOLVER") or msg.startswith("ERR_RESIDUAL"):
            code = msg.split(":", 1)[0]
        diag = make_diagnostic(code, "error", msg)
        resp_obj = build_python_worker_response(
            request_id=request_id,
            operation_id=operation_id,
            status="error",
            result=None,
            diagnostics=[diag],
            provenance={"protocol_version": PYTHON_WORKER_PROTOCOL_VERSION, "engineering_certified": False},
            verification_state="RequiresEngineeringReview",
        )
        err = {
            "code": code,
            "message": msg,
            "retryable": False,
            "details": resp_obj,
        }
        return "failed", None, err, "Called"
    except RuntimeError as exc:
        msg = redact_secrets(str(exc))
        code = "ERR_DEPENDENCY_MISSING" if "DEPENDENCY_MISSING" in msg else "ERR_RUNTIME_FAILURE"
        err = {
            "code": code,
            "message": msg,
            "retryable": False,
        }
        return "failed", None, err, "Called"
    except Exception as exc:
        msg = redact_secrets(f"Unhandled worker exception ({type(exc).__name__}): {exc}")
        err = {
            "code": "ERR_WORKER_UNHANDLED",
            "message": msg,
            "retryable": False,
        }
        return "failed", None, err, "Called"


def run_worker_loop(
    *,
    worker_id: str = WORKER_ID_CORE,
    in_stream: Any = None,
    out_stream: Any = None,
) -> int:
    stdin = in_stream if in_stream is not None else sys.stdin
    stdout = out_stream if out_stream is not None else sys.stdout
    negotiated_max_frame = DEFAULT_MAX_FRAME_BYTES

    log_stderr(f"starting worker_id={worker_id} python={sys.version.split()[0]}")

    for raw_line in stdin:
        line = raw_line.strip()
        if not line:
            continue

        try:
            incoming = parse_ipc_frame(line, max_frame_bytes=negotiated_max_frame)
        except ValueError as exc:
            err_env = make_ipc_envelope(
                "corr-proto-err",
                {
                    "kind": "protocol_error",
                    "body": {
                        "code": "ERR_PROTOCOL_VALIDATION",
                        "message": redact_secrets(str(exc)),
                        "retryable": False,
                    },
                },
            )
            send_ipc_frame(err_env, out_stream=stdout, max_frame_bytes=negotiated_max_frame)
            continue

        corr_id = str(incoming.get("correlation_id") or "corr-unknown")
        op_id = incoming.get("operation_id")
        msg = incoming.get("message")
        if not isinstance(msg, dict) or "kind" not in msg:
            err_env = make_ipc_envelope(
                corr_id,
                {
                    "kind": "protocol_error",
                    "body": {
                        "code": "ERR_INVALID_ENVELOPE",
                        "message": "Missing message.kind",
                        "retryable": False,
                    },
                },
                operation_id=op_id,
            )
            send_ipc_frame(err_env, out_stream=stdout, max_frame_bytes=negotiated_max_frame)
            continue

        kind = msg["kind"]
        body = msg.get("body") if isinstance(msg.get("body"), dict) else {}

        if kind == "host_handshake":
            host_max = int(body.get("max_frame_bytes") or DEFAULT_MAX_FRAME_BYTES)
            negotiated_max_frame = min(DEFAULT_MAX_FRAME_BYTES, max(4096, host_max))
            descriptor = build_worker_descriptor(worker_id)
            hello_ext = {
                PYTHON_WORKER_PROTOCOL_VERSION: build_python_handshake_info(worker_id),
            }
            env = make_ipc_envelope(
                corr_id,
                {
                    "kind": "worker_hello",
                    "body": {
                        "descriptor": descriptor,
                        "required_features": [],
                    },
                },
                extensions=hello_ext,
            )
            send_ipc_frame(env, out_stream=stdout, max_frame_bytes=negotiated_max_frame)
            continue

        if kind == "host_handshake_response":
            log_stderr(
                f"handshake accepted by host for worker_id={worker_id} protocol={IPC_PROTOCOL_MAJOR}.{IPC_PROTOCOL_MINOR}"
            )
            continue

        if kind == "handshake_rejection":
            log_stderr(f"handshake rejected by host: {body.get('reason_code')} {body.get('message')}")
            return 2

        if kind == "health_query":
            env = make_ipc_envelope(
                corr_id,
                {
                    "kind": "health_response",
                    "body": {
                        "worker_id": worker_id,
                        "health": {
                            "state": "healthy",
                            "detail": f"{worker_id} healthy",
                        },
                        "active_operations": 0,
                    },
                },
            )
            send_ipc_frame(env, out_stream=stdout, max_frame_bytes=negotiated_max_frame)
            continue

        if kind == "operation_request":
            cap_id = str(body.get("capability_id") or "")
            payload = body.get("payload")
            state, data, err, ver_level = execute_python_operation(worker_id, cap_id, payload)
            resp_body: Dict[str, Any] = {
                "capability_id": cap_id,
                "state": state,
                "verification_level": ver_level,
            }
            if data is not None:
                resp_body["data"] = data
            if err is not None:
                resp_body["error"] = err
            env = make_ipc_envelope(
                corr_id,
                {
                    "kind": "operation_response",
                    "body": resp_body,
                },
                operation_id=op_id,
            )
            send_ipc_frame(env, out_stream=stdout, max_frame_bytes=negotiated_max_frame)
            continue

        if kind == "cancellation_request":
            env = make_ipc_envelope(
                corr_id,
                {
                    "kind": "cancellation_ack",
                    "body": {
                        "state": "cancelled",
                        "external_side_effects_possible": False,
                        "detail": "Stateless Python operation cancelled",
                    },
                },
                operation_id=op_id,
            )
            send_ipc_frame(env, out_stream=stdout, max_frame_bytes=negotiated_max_frame)
            continue

        if kind == "shutdown_request":
            env = make_ipc_envelope(
                corr_id,
                {
                    "kind": "shutdown_ack",
                    "body": {
                        "worker_id": worker_id,
                        "clean_exit": True,
                    },
                },
            )
            send_ipc_frame(env, out_stream=stdout, max_frame_bytes=negotiated_max_frame)
            log_stderr(f"graceful shutdown complete for worker_id={worker_id}")
            return 0

        err_env = make_ipc_envelope(
            corr_id,
            {
                "kind": "protocol_error",
                "body": {
                    "code": "ERR_UNSUPPORTED_MESSAGE_KIND",
                    "message": f"Unsupported message kind '{kind}'",
                    "retryable": False,
                },
            },
            operation_id=op_id,
        )
        send_ipc_frame(err_env, out_stream=stdout, max_frame_bytes=negotiated_max_frame)

    return 0


def main(argv: Optional[List[str]] = None) -> int:
    parser = argparse.ArgumentParser(description="CEMP Python Engineering Worker Host")
    parser.add_argument(
        "--worker-id",
        default=WORKER_ID_CORE,
        choices=[WORKER_ID_CORE, WORKER_ID_SCIENTIFIC],
        help="Registered CEMP Python worker identity",
    )
    args = parser.parse_args(argv)
    return run_worker_loop(worker_id=args.worker_id)


if __name__ == "__main__":
    raise SystemExit(main())
