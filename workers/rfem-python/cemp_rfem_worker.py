#!/usr/bin/env python3
"""CEMP Dlubal RFEM 6 Python Worker Host.

Communicates with CEMP MCP host over stdio using cemp.worker.ipc v1.0.
Strictly non-mutating and read-only.
"""

import json
import os
import sys

# Ensure local worker directory is in sys.path (safe under Python -I isolated mode)
SCRIPT_DIR = os.path.dirname(os.path.realpath(__file__))
if SCRIPT_DIR not in sys.path:
    sys.path.insert(0, SCRIPT_DIR)

from client import RfemClient, RfemClientError
from diagnostics import diagnose_health, redact_secrets
from protocol import (
    DEFAULT_MAX_FRAME_BYTES,
    PROTOCOL_MINOR,
    WORKER_ID,
    build_worker_descriptor,
    load_input_artifact_json,
    make_envelope,
    parse_frame,
    send_frame,
    write_output_artifact_json,
)


def handle_operation(capability_id: str, payload: dict) -> tuple:
    """
    Executes a requested capability.

    Returns:
        (state: str, data: dict | None, error: dict | None, verification_level: str)
    """
    if capability_id == "rfem.health":
        host = payload.get("host") or "127.0.0.1"
        port = int(payload.get("port") or 9000)
        diag = diagnose_health(host=host, port=port)
        if diag.get("status") == "ENDPOINT_SECURITY_VIOLATION":
            err = {
                "code": "ERR_ENDPOINT_SECURITY",
                "message": diag.get("details", "Endpoint security violation"),
                "retryable": False,
                "details": diag,
            }
            return "failed", None, err, "Documented"
        return "succeeded", diag, None, "ContractVerified"

    if capability_id == "rfem.application_info":
        host = payload.get("host") or "127.0.0.1"
        port = int(payload.get("port") or 9000)
        client = RfemClient(host=host, port=port)
        try:
            info = client.get_application_info()
            return "succeeded", info, None, "ApiSuccess"
        except RfemClientError as exc:
            err = {
                "code": exc.code,
                "message": exc.message,
                "retryable": exc.retryable,
                "details": exc.details,
            }
            return "failed", None, err, "Called"
        except Exception as exc:
            err_msg = redact_secrets(str(exc))
            err = {
                "code": "ERR_UNHANDLED_EXCEPTION",
                "message": f"Unexpected error during get_application_info: {err_msg}",
                "retryable": False,
                "details": {"exception_type": type(exc).__name__},
            }
            return "failed", None, err, "Called"

    if capability_id == "rfem.model.inspect":
        host = payload.get("host") or "127.0.0.1"
        port = int(payload.get("port") or 9000)
        client = RfemClient(host=host, port=port)
        try:
            model_data = client.inspect_model()
            return "succeeded", model_data, None, "ContractVerified"
        except RfemClientError as exc:
            err = {
                "code": exc.code,
                "message": exc.message,
                "retryable": exc.retryable,
                "details": exc.details,
            }
            return "failed", None, err, "Called"
        except Exception as exc:
            err_msg = redact_secrets(str(exc))
            err = {
                "code": "ERR_UNHANDLED_EXCEPTION",
                "message": f"Unexpected error during inspect_model: {err_msg}",
                "retryable": False,
                "details": {"exception_type": type(exc).__name__},
            }
            return "failed", None, err, "Called"

    if capability_id == "rfem.model.mutate":
        host = payload.get("host") or "127.0.0.1"
        port = int(payload.get("port") or 9000)
        target_model_name = payload.get("target_model_name") or "CEMP_MODEL"
        plan = payload.get("plan") or {}
        project_id = payload.get("project_id") or "DEFAULT"
        revision = str(payload.get("revision") or "1")
        client = RfemClient(host=host, port=port)
        try:
            report = client.create_and_populate_model(
                plan=plan,
                target_model_name=target_model_name,
                project_id=project_id,
                revision=revision,
            )
            return "succeeded", report, None, "ContractVerified"
        except RfemClientError as exc:
            err = {
                "code": exc.code,
                "message": exc.message,
                "retryable": exc.retryable,
                "details": exc.details,
            }
            return "failed", None, err, "Called"
        except Exception as exc:
            err_msg = redact_secrets(str(exc))
            err = {
                "code": "ERR_UNHANDLED_EXCEPTION",
                "message": f"Unexpected error during model mutation: {err_msg}",
                "retryable": False,
                "details": {"exception_type": type(exc).__name__},
            }
            return "failed", None, err, "Called"

    if capability_id == "rfem.analysis.run":
        host = payload.get("host") or "127.0.0.1"
        port = int(payload.get("port") or 9000)
        target_model_name = payload.get("target_model_name")
        expected_model_id = payload.get("expected_model_id")
        calculate_all = bool(payload.get("calculate_all", True))
        loading_ids = payload.get("loading_ids")
        skip_warnings = bool(payload.get("skip_warnings", True))
        allow_active_model_fallback = bool(payload.get("allow_active_model_fallback", False))
        is_mock_mode = os.environ.get("CEMP_TEST_MOCK_SOLVER") == "1"
        execution_mode = "mock" if is_mock_mode else "live"
        client = RfemClient(host=host, port=port)
        try:
            report = client.run_analysis(
                target_model_name=target_model_name,
                expected_model_id=expected_model_id,
                calculate_all=calculate_all,
                loading_ids=loading_ids,
                skip_warnings=skip_warnings,
                allow_active_model_fallback=allow_active_model_fallback,
            )
            return "succeeded", report, None, "ContractVerified"
        except RfemClientError as exc:
            details = dict(exc.details or {})
            details.setdefault("execution_mode", execution_mode)
            details.setdefault("is_fake_solver", is_mock_mode)
            err = {
                "code": exc.code,
                "message": exc.message,
                "retryable": exc.retryable,
                "details": details,
            }
            return "failed", None, err, "Called"
        except Exception as exc:
            err_msg = redact_secrets(str(exc))
            err = {
                "code": "ERR_UNHANDLED_EXCEPTION",
                "message": f"Unexpected error during analysis execution: {err_msg}",
                "retryable": False,
                "details": {
                    "exception_type": type(exc).__name__,
                    "execution_mode": execution_mode,
                    "is_fake_solver": is_mock_mode,
                },
            }
            return "failed", None, err, "Called"

    if capability_id == "rfem.analysis.reconcile":
        host = payload.get("host") or "127.0.0.1"
        port = int(payload.get("port") or 9000)
        target_model_name = payload.get("target_model_name")
        expected_model_id = payload.get("expected_model_id")
        has_results_before = payload.get("has_results_before")
        is_mock_mode = os.environ.get("CEMP_TEST_MOCK_SOLVER") == "1"
        execution_mode = "mock" if is_mock_mode else "live"
        client = RfemClient(host=host, port=port)
        try:
            report = client.reconcile_analysis(
                target_model_name=target_model_name,
                expected_model_id=expected_model_id,
                has_results_before=has_results_before,
            )
            return "succeeded", report, None, "ContractVerified"
        except RfemClientError as exc:
            details = dict(exc.details or {})
            details.setdefault("execution_mode", execution_mode)
            details.setdefault("is_fake_solver", is_mock_mode)
            err = {
                "code": exc.code,
                "message": exc.message,
                "retryable": exc.retryable,
                "details": details,
            }
            return "failed", None, err, "Called"
        except Exception as exc:
            err_msg = redact_secrets(str(exc))
            err = {
                "code": "ERR_UNHANDLED_EXCEPTION",
                "message": f"Unexpected error during analysis reconciliation: {err_msg}",
                "retryable": False,
                "details": {
                    "exception_type": type(exc).__name__,
                    "execution_mode": execution_mode,
                    "is_fake_solver": is_mock_mode,
                },
            }
            return "failed", None, err, "Called"

    if capability_id == "rfem.results.preview":
        host = payload.get("host") or "127.0.0.1"
        port = int(payload.get("port") or 9000)
        target_model_name = payload.get("target_model_name")
        expected_model_id = payload.get("expected_model_id")
        loading_filter = payload.get("loading_filter")
        include_dynamic = bool(payload.get("include_dynamic", False))
        is_mock_mode = os.environ.get("CEMP_TEST_MOCK_SOLVER") == "1"
        execution_mode = "mock" if is_mock_mode else "live"
        client = RfemClient(host=host, port=port)
        try:
            report = client.preview_results(
                target_model_name=target_model_name,
                expected_model_id=expected_model_id,
                loading_filter=loading_filter,
                include_dynamic=include_dynamic,
            )
            return "succeeded", report, None, "ContractVerified"
        except RfemClientError as exc:
            details = dict(exc.details or {})
            details.setdefault("execution_mode", execution_mode)
            details.setdefault("is_fake_solver", is_mock_mode)
            err = {
                "code": exc.code,
                "message": exc.message,
                "retryable": exc.retryable,
                "details": details,
            }
            return "failed", None, err, "Called"
        except Exception as exc:
            err_msg = redact_secrets(str(exc))
            err = {
                "code": "ERR_UNHANDLED_EXCEPTION",
                "message": f"Unexpected error during results preview: {err_msg}",
                "retryable": False,
                "details": {
                    "exception_type": type(exc).__name__,
                    "execution_mode": execution_mode,
                    "is_fake_solver": is_mock_mode,
                },
            }
            return "failed", None, err, "Called"

    if capability_id == "rfem.results.extract":
        host = payload.get("host") or "127.0.0.1"
        port = int(payload.get("port") or 9000)
        target_model_name = payload.get("target_model_name")
        expected_model_id = payload.get("expected_model_id")
        loading_filter = payload.get("loading_filter")
        include_dynamic = bool(payload.get("include_dynamic", False))
        include_surface_results = bool(payload.get("include_surface_results", False))
        is_mock_mode = os.environ.get("CEMP_TEST_MOCK_SOLVER") == "1"
        execution_mode = "mock" if is_mock_mode else "live"
        client = RfemClient(host=host, port=port)
        try:
            report = client.extract_results(
                target_model_name=target_model_name,
                expected_model_id=expected_model_id,
                loading_filter=loading_filter,
                include_dynamic=include_dynamic,
                include_surface_results=include_surface_results,
            )
            return "succeeded", report, None, "ContractVerified"
        except RfemClientError as exc:
            details = dict(exc.details or {})
            details.setdefault("execution_mode", execution_mode)
            details.setdefault("is_fake_solver", is_mock_mode)
            err = {
                "code": exc.code,
                "message": exc.message,
                "retryable": exc.retryable,
                "details": details,
            }
            return "failed", None, err, "Called"
        except Exception as exc:
            err_msg = redact_secrets(str(exc))
            err = {
                "code": "ERR_UNHANDLED_EXCEPTION",
                "message": f"Unexpected error during results extraction: {err_msg}",
                "retryable": False,
                "details": {
                    "exception_type": type(exc).__name__,
                    "execution_mode": execution_mode,
                    "is_fake_solver": is_mock_mode,
                },
            }
            return "failed", None, err, "Called"

    if capability_id == "rfem.dynamic_results.extract":
        host = payload.get("host") or "127.0.0.1"
        port = int(payload.get("port") or 9000)
        target_model_name = payload.get("target_model_name")
        expected_model_id = payload.get("expected_model_id")
        modal_setting_id = int(payload.get("modal_setting_id", 1))
        time_history_case_ids = payload.get("time_history_case_ids")
        is_mock_mode = os.environ.get("CEMP_TEST_MOCK_SOLVER") == "1"
        execution_mode = "mock" if is_mock_mode else "live"
        client = RfemClient(host=host, port=port)
        try:
            report = client.extract_dynamic_results(
                target_model_name=target_model_name,
                expected_model_id=expected_model_id,
                modal_setting_id=modal_setting_id,
                time_history_case_ids=time_history_case_ids,
            )
            return "succeeded", report, None, "ContractVerified"
        except RfemClientError as exc:
            details = dict(exc.details or {})
            details.setdefault("execution_mode", execution_mode)
            details.setdefault("is_fake_solver", is_mock_mode)
            err = {
                "code": exc.code,
                "message": exc.message,
                "retryable": exc.retryable,
                "details": details,
            }
            return "failed", None, err, "Called"
        except Exception as exc:
            err_msg = redact_secrets(str(exc))
            err = {
                "code": "ERR_UNHANDLED_EXCEPTION",
                "message": f"Unexpected error during dynamic results extraction: {err_msg}",
                "retryable": False,
                "details": {
                    "exception_type": type(exc).__name__,
                    "execution_mode": execution_mode,
                    "is_fake_solver": is_mock_mode,
                },
            }
            return "failed", None, err, "Called"

    if capability_id == "rfem.model.export":
        host = payload.get("host") or "127.0.0.1"
        port = int(payload.get("port") or 9000)
        target_model_name = payload.get("target_model_name")
        expected_model_id = payload.get("expected_model_id")
        export_format = payload.get("export_format") or ""
        output_path = payload.get("output_path") or payload.get("output_file") or ""
        printout_report_no = int(payload.get("printout_report_no") or 1)
        table_type = payload.get("table_type")
        client = RfemClient(host=host, port=port)
        try:
            report = client.export_model(
                output_path=output_path,
                export_format=export_format,
                target_model_name=target_model_name,
                expected_model_id=expected_model_id,
                printout_report_no=printout_report_no,
                table_type=table_type,
            )
            return "succeeded", report, None, "ContractVerified"
        except RfemClientError as exc:
            err = {
                "code": exc.code,
                "message": exc.message,
                "retryable": exc.retryable,
                "details": exc.details,
            }
            return "failed", None, err, "Called"
        except Exception as exc:
            err_msg = redact_secrets(str(exc))
            err = {
                "code": "ERR_UNHANDLED_EXCEPTION",
                "message": f"Unexpected error during model export: {err_msg}",
                "retryable": False,
                "details": {"exception_type": type(exc).__name__},
            }
            return "failed", None, err, "Called"

    err = {
        "code": "ERR_UNKNOWN_CAPABILITY",
        "message": f"Worker '{WORKER_ID}' does not support capability '{capability_id}'",
        "retryable": False,
        "details": None,
    }
    return "failed", None, err, "Documented"


def run_worker_loop():
    """Main event loop over stdio JSON Lines."""
    # Ensure stdin and stdout use UTF-8 and line buffering on Windows
    if hasattr(sys.stdin, "reconfigure"):
        sys.stdin.reconfigure(encoding="utf-8", errors="replace")
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8", line_buffering=True)

    sys.stderr.write(f"[{WORKER_ID}] starting worker process (pid={os.getpid()})\n")
    sys.stderr.flush()

    negotiated_max_frame = DEFAULT_MAX_FRAME_BYTES
    negotiated_minor = PROTOCOL_MINOR

    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue

        try:
            envelope = parse_frame(line, negotiated_max_frame)
        except Exception as exc:
            sys.stderr.write(f"[{WORKER_ID}] malformed frame rejected: {exc}\n")
            sys.stderr.flush()
            err_env = make_envelope(
                correlation_id="corr-proto-err",
                message={
                    "kind": "protocol_error",
                    "body": {
                        "code": "ERR_PROTOCOL_VALIDATION",
                        "message": str(exc),
                        "retryable": False,
                    },
                },
            )
            send_frame(err_env)
            continue

        corr_id = envelope.get("correlation_id", "unknown-corr")
        op_id = envelope.get("operation_id")
        msg = envelope.get("message", {})
        kind = msg.get("kind")
        body = msg.get("body", {})

        if kind == "host_handshake":
            sys.stderr.write(f"[{WORKER_ID}] received host_handshake (corr={corr_id})\n")
            sys.stderr.flush()
            host_max = int(body.get("max_frame_bytes") or DEFAULT_MAX_FRAME_BYTES)
            negotiated_max_frame = min(DEFAULT_MAX_FRAME_BYTES, max(4096, host_max))
            host_range = body.get("host_protocol_range")
            if isinstance(host_range, dict):
                negotiated_minor = min(PROTOCOL_MINOR, int(host_range.get("max_minor", 0)))
            hello_body = {
                "descriptor": build_worker_descriptor(),
                "required_features": [],
            }
            resp_env = make_envelope(
                correlation_id=corr_id,
                message={
                    "kind": "worker_hello",
                    "body": hello_body,
                },
            )
            send_frame(resp_env, max_frame_bytes=negotiated_max_frame)

        elif kind == "host_handshake_response":
            neg_ver = body.get("negotiated_version")
            if isinstance(neg_ver, dict) and isinstance(neg_ver.get("minor"), int):
                negotiated_minor = min(PROTOCOL_MINOR, int(neg_ver["minor"]))
            sys.stderr.write(f"[{WORKER_ID}] handshake confirmed by host (minor={negotiated_minor})\n")
            sys.stderr.flush()

        elif kind == "health_query":
            diag = diagnose_health()
            status = diag["status"]
            if status == "READY":
                health_status = {"state": "healthy", "detail": "RFEM environment ready"}
            elif status == "NOT_INSTALLED":
                health_status = {"state": "unavailable", "reason": diag["details"]}
            else:
                health_status = {"state": "degraded", "reason": diag["details"]}

            resp_env = make_envelope(
                correlation_id=corr_id,
                message={
                    "kind": "health_response",
                    "body": {
                        "worker_id": WORKER_ID,
                        "health": health_status,
                        "active_operations": 0,
                    },
                },
            )
            send_frame(resp_env)

        elif kind == "operation_request":
            cap_id = body.get("capability_id", "")
            payload = body.get("payload", {}) or {}
            artifact_root = body.get("artifact_root")
            input_artifacts = body.get("input_artifacts") or []
            output_slots = body.get("output_slots") or []
            sys.stderr.write(f"[{WORKER_ID}] executing op={op_id} cap={cap_id}\n")
            sys.stderr.flush()

            transport_error = None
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
                        loaded_payload = load_input_artifact_json(
                            artifact_root,
                            input_artifacts[0],
                            expected_operation_id=op_id,
                        )
                        if isinstance(loaded_payload, dict):
                            payload = loaded_payload
                    except ValueError as exc:
                        transport_error = {
                            "code": "ERR_ARTIFACT_TRANSPORT_INVALID",
                            "message": str(exc),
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
                state, data, error, vlevel = handle_operation(cap_id, payload)
                resp_body = {
                    "capability_id": cap_id,
                    "state": state,
                    "verification_level": vlevel,
                }
                if data is not None:
                    resp_body["data"] = data
                if error is not None:
                    resp_body["error"] = error

                preview_env = make_envelope(
                    correlation_id=corr_id,
                    operation_id=op_id,
                    message={"kind": "operation_response", "body": resp_body},
                )
                encoded_len = len(
                    json.dumps(preview_env, ensure_ascii=True, allow_nan=False).encode("utf-8")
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
                                "message": str(exc),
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

            resp_env = make_envelope(
                correlation_id=corr_id,
                operation_id=op_id,
                message={
                    "kind": "operation_response",
                    "body": resp_body,
                },
            )
            send_frame(resp_env, max_frame_bytes=negotiated_max_frame)

        elif kind == "shutdown_request":
            sys.stderr.write(f"[{WORKER_ID}] received shutdown_request, acknowledging and exiting\n")
            sys.stderr.flush()
            resp_env = make_envelope(
                correlation_id=corr_id,
                message={
                    "kind": "shutdown_ack",
                    "body": {
                        "worker_id": WORKER_ID,
                        "clean_exit": True,
                    },
                },
            )
            send_frame(resp_env)
            break

        else:
            sys.stderr.write(f"[{WORKER_ID}] unhandled message kind: {kind}\n")
            sys.stderr.flush()

    sys.stderr.write(f"[{WORKER_ID}] worker loop terminated cleanly\n")
    sys.stderr.flush()


if __name__ == "__main__":
    run_worker_loop()
