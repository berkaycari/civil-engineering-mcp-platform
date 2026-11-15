"""Stdio NDJSON worker host loop implementing cemp.worker.ipc v1.0/v1.1 and cemp.python.worker.v1."""

from __future__ import annotations

import argparse
import json
import sys
from typing import Any, Dict, List, Optional

from .protocol import (
    DEFAULT_MAX_FRAME_BYTES,
    IPC_PROTOCOL_MAJOR,
    IPC_PROTOCOL_MINOR,
    PYTHON_WORKER_PROTOCOL_VERSION,
    build_python_worker_response,
    check_artifact_json_safety,
    check_json_bounds,
    load_input_artifact_json,
    log_stderr,
    make_diagnostic,
    make_ipc_envelope,
    parse_ipc_frame,
    redact_secrets,
    send_ipc_frame,
    validate_python_worker_request,
    write_output_artifact_json,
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
    *,
    allow_large_collections: bool = False,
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
        if allow_large_collections:
            check_artifact_json_safety(result_body)
        else:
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
    negotiated_minor = IPC_PROTOCOL_MINOR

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
            host_range = body.get("host_protocol_range")
            if isinstance(host_range, dict):
                negotiated_minor = min(IPC_PROTOCOL_MINOR, int(host_range.get("max_minor", 0)))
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
            neg_ver = body.get("negotiated_version")
            if isinstance(neg_ver, dict) and isinstance(neg_ver.get("minor"), int):
                negotiated_minor = min(IPC_PROTOCOL_MINOR, int(neg_ver["minor"]))
            log_stderr(
                f"handshake accepted by host for worker_id={worker_id} protocol={IPC_PROTOCOL_MAJOR}.{negotiated_minor}"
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
            artifact_root = body.get("artifact_root")
            input_artifacts = body.get("input_artifacts") or []
            output_slots = body.get("output_slots") or []

            transport_error: Optional[Dict[str, Any]] = None
            if (input_artifacts or output_slots) and negotiated_minor < 1:
                transport_error = {
                    "code": "ERR_PROTOCOL_VALIDATION",
                    "message": "Artifact file transport requires cemp.worker.ipc v1.1+",
                    "retryable": False,
                }
            elif (input_artifacts or output_slots) and (
                not isinstance(artifact_root, str) or not artifact_root.strip()
            ):
                transport_error = {
                    "code": "ERR_PROTOCOL_VALIDATION",
                    "message": "artifact_root must be provided when input_artifacts or output_slots are specified",
                    "retryable": False,
                }
            elif input_artifacts:
                if not isinstance(op_id, str) or not op_id:
                    transport_error = {
                        "code": "ERR_PROTOCOL_VALIDATION",
                        "message": "operation_id must be present on envelope for artifact transport",
                        "retryable": False,
                    }
                else:
                    try:
                        loaded_req = None
                        loaded_inner = None
                        for in_ref in input_artifacts:
                            loaded = load_input_artifact_json(
                                artifact_root,
                                in_ref,
                                expected_operation_id=op_id,
                            )
                            aid = in_ref.get("artifact_id")
                            if aid == "request_payload" or loaded_req is None:
                                if aid == "inner_payload":
                                    loaded_inner = loaded
                                else:
                                    loaded_req = loaded
                        if loaded_req is not None:
                            payload = loaded_req
                        if loaded_inner is not None and isinstance(payload, dict):
                            payload = dict(payload)
                            payload["payload"] = loaded_inner
                    except ValueError as exc:
                        transport_error = {
                            "code": "ERR_ARTIFACT_TRANSPORT_INVALID",
                            "message": redact_secrets(str(exc)),
                            "retryable": False,
                        }

            if transport_error is not None:
                resp_body = {
                    "capability_id": cap_id,
                    "state": "failed",
                    "verification_level": "Documented",
                    "error": transport_error,
                }
            else:
                allow_large = bool(input_artifacts or output_slots) and negotiated_minor >= 1
                state, data, err, ver_level = execute_python_operation(
                    worker_id,
                    cap_id,
                    payload,
                    allow_large_collections=allow_large,
                )
                resp_body = {
                    "capability_id": cap_id,
                    "state": state,
                    "verification_level": ver_level,
                }
                if data is not None:
                    resp_body["data"] = data
                if err is not None:
                    resp_body["error"] = err

                env_preview = make_ipc_envelope(
                    corr_id,
                    {"kind": "operation_response", "body": resp_body},
                    operation_id=op_id,
                )
                encoded_len = len(
                    json.dumps(env_preview, ensure_ascii=True, allow_nan=False).encode("utf-8")
                ) + 1
                offload_threshold = max(4096, negotiated_max_frame // 2)
                if data is not None and encoded_len > offload_threshold:
                    if negotiated_minor >= 1 and output_slots and isinstance(op_id, str) and op_id:
                        try:
                            out_ref = write_output_artifact_json(
                                artifact_root,
                                output_slots[0],
                                data,
                                operation_id=op_id,
                            )
                            resp_body.pop("data", None)
                            resp_body["output_artifacts"] = [out_ref]
                        except ValueError as exc:
                            resp_body.pop("data", None)
                            resp_body["state"] = "failed"
                            resp_body["verification_level"] = "Called"
                            resp_body["error"] = {
                                "code": "ERR_ARTIFACT_TRANSPORT_INVALID",
                                "message": redact_secrets(str(exc)),
                                "retryable": False,
                            }
                    elif encoded_len > negotiated_max_frame:
                        resp_body.pop("data", None)
                        resp_body["state"] = "failed"
                        resp_body["verification_level"] = "Called"
                        resp_body["error"] = {
                            "code": "ERR_FRAME_LIMIT_EXCEEDED",
                            "message": (
                                f"Operation response frame ({encoded_len} bytes) exceeds "
                                f"negotiated max_frame_bytes ({negotiated_max_frame}) without authorized output slot"
                            ),
                            "retryable": False,
                        }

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
