"""Host/live RFEM integration tests (excluded from required CI when RFEM 6 is absent)."""

import os
import sys
import unittest
from pathlib import Path

WORKER_ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(WORKER_ROOT))

from diagnostics import diagnose_health


def _rfem_installed_or_forced() -> bool:
    if os.environ.get("CEMP_RUN_LIVE_RFEM_TESTS") == "1":
        return True
    try:
        return bool(diagnose_health().get("installed", False))
    except Exception:
        return False


class RfemHostIntegrationTests(unittest.TestCase):
    """Integration checks requiring a local Dlubal RFEM 6 installation."""

    @unittest.skipUnless(
        _rfem_installed_or_forced(),
        "RFEM 6 installation not detected; skipping live host integration test",
    )
    def test_live_rfem_diagnostic_environment(self):
        """Verifies that diagnostic health checks detect installed RFEM 6 on the host machine."""
        diag = diagnose_health()
        self.assertTrue(diag["installed"], "RFEM 6 must be detected on this host machine")
        self.assertIn("Dlubal", str(diag["rfem_executable"]))
        self.assertIsInstance(diag["process_running"], bool)
        self.assertIsInstance(diag["grpc_port_reachable"], bool)
        self.assertIn(
            diag["status"],
            ("PROCESS_NOT_RUNNING", "GRPC_PORT_UNREACHABLE", "API_KEY_MISSING", "READY"),
            f"Health status '{diag['status']}' must be one of the known diagnostic statuses",
        )
        if not diag["process_running"]:
            self.assertEqual(diag["status"], "PROCESS_NOT_RUNNING")
        elif diag["grpc_port_reachable"]:
            self.assertIn(diag["status"], ("API_KEY_MISSING", "READY"))


if __name__ == "__main__":
    unittest.main()

