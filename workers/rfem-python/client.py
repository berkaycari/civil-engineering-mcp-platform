"""Dlubal RFEM 6 API client wrapper for CEMP worker."""

import os
import sys
from typing import Any, Dict, Optional, Tuple

from diagnostics import (
    DEFAULT_RFEM_HOST,
    DEFAULT_RFEM_PORT,
    diagnose_health,
    redact_secrets,
)


class RfemClientError(Exception):
    """Structured error raised by RFEM client."""

    def __init__(self, code: str, message: str, retryable: bool = False, details: Optional[Dict[str, Any]] = None):
        super().__init__(message)
        self.code = code
        self.message = redact_secrets(message)
        self.retryable = retryable
        self.details = details or {}


class RfemClient:
    """Wrapper around dlubal.api.rfem.Application for CEMP worker operations."""

    def __init__(self, host: str = DEFAULT_RFEM_HOST, port: int = DEFAULT_RFEM_PORT):
        self.host = host
        self.port = port
        self.api_key_value = os.environ.get("DLUBAL_API_KEY", "").strip() or None

    def get_application_info(self) -> Dict[str, Any]:
        """
        Calls Dlubal Service method `get_application_info()`.

        Note:
            Per official Dlubal API accounting rules, `get_application_info()` is a
            Service method: it is tracked in session logs but consumes 0 Core request quota.
        """
        # Testing mock mode
        if os.environ.get("CEMP_TEST_MOCK_APPLICATION_INFO") == "1":
            return {
                "name": "RFEM 6",
                "type": "RFEM",
                "version": "6.16",
                "full_version": "6.16.0006.370",
                "is_server_instance": True,
                "language_name": "English",
                "language_id": 1,
                "options": ["STEEL_DESIGN", "CONCRETE_DESIGN", "TIMBER_DESIGN"],
            }

        diag = diagnose_health(self.host, self.port)
        if diag["status"] == "NOT_INSTALLED":
            raise RfemClientError(
                "ERR_NOT_INSTALLED",
                diag["details"],
                retryable=False,
                details=diag,
            )
        if diag["status"] == "PROCESS_NOT_RUNNING":
            raise RfemClientError(
                "ERR_PROCESS_NOT_RUNNING",
                diag["details"],
                retryable=False,
                details=diag,
            )
        if diag["status"] == "GRPC_PORT_UNREACHABLE":
            raise RfemClientError(
                "ERR_GRPC_PORT_UNREACHABLE",
                diag["details"],
                retryable=False,
                details=diag,
            )
        if diag["status"] == "API_KEY_MISSING":
            raise RfemClientError(
                "ERR_API_KEY_MISSING",
                diag["details"],
                retryable=False,
                details=diag,
            )

        # Attempt to connect to Dlubal API
        try:
            from dlubal.api.rfem import Application

            app = Application(
                api_key_value=self.api_key_value,
                url=self.host,
                port=self.port,
            )
            app_info = app.get_application_info()

            # Map protobuf ApplicationInfo to CEMP dictionary
            options = []
            if hasattr(app_info, "options"):
                options = [str(opt) for opt in app_info.options]

            return {
                "name": getattr(app_info, "name", "RFEM 6"),
                "type": getattr(app_info, "type", "RFEM"),
                "version": getattr(app_info, "version", "6.16"),
                "full_version": getattr(app_info, "full_version", ""),
                "is_server_instance": bool(getattr(app_info, "is_server_instance", False)),
                "language_name": getattr(app_info, "language_name", ""),
                "language_id": int(getattr(app_info, "language_id", 0)),
                "options": options,
            }
        except Exception as exc:
            err_msg = redact_secrets(str(exc))
            sys.stderr.write(f"[rfem-client] get_application_info failed: {err_msg}\n")
            raise RfemClientError(
                "ERR_APPLICATION_UNAVAILABLE",
                f"Dlubal get_application_info() call failed: {err_msg}",
                retryable=False,
                details={"exception_type": type(exc).__name__, "grpc_endpoint": f"{self.host}:{self.port}"},
            ) from exc
