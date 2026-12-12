"""Local-only configuration tests. No running desktop or credentials required."""

import tempfile
import tomllib
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

import verify_codex_http as http


class DirectHttpTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.config = f"""# keep
[mcp_servers.cemp]
url = "http://127.0.0.1:43120/mcp"
[mcp_servers.cemp_local]
command = "cemp-mcp.exe"
args = ["--transport", "stdio", "--workspace", '{self.root}']
[mcp_servers.other]
command = "other"
"""

    @unittest.skipUnless(http.os.name == "nt", "Windows sharing violation")
    def test_locked_file_is_retried_after_handle_release(self):
        with patch.object(http.time, "sleep") as sleep:
            with http.probe_directory() as folder:
                handle = (folder / "busy.db").open("wb")
                self.addCleanup(handle.close)
                sleep.side_effect = lambda _: handle.close()
            sleep.assert_called()
            self.assertFalse(folder.exists())

    def test_cleanup_does_not_mask_discovery_failure(self):
        temp = Mock(name="temporary")
        temp.name = str(self.root)
        temp.cleanup.side_effect = PermissionError(32, "private")
        with (
            patch.object(http.tempfile, "TemporaryDirectory", return_value=temp),
            patch.object(http.time, "sleep"),
            patch.object(http.sys, "stderr") as stderr,
            self.assertRaisesRegex(RuntimeError, "discovery failed"),
            http.probe_directory(),
        ):
            raise RuntimeError("discovery failed")
        self.assertEqual(temp.cleanup.call_count, 6)
        self.assertNotIn("private", str(stderr.write.call_args_list))

    def test_discovery_retries_only_status(self):
        tools = {"cemp_system_info": {}}
        rpc = Mock(
            side_effect=[
                {"data": []},
                {"data": [{"name": "cemp", "tools": tools}]},
            ]
        )
        with patch.object(http.time, "sleep"):
            self.assertEqual(http.wait_for_tools(rpc, "test"), tools)
        self.assertEqual(
            [c.args[1] for c in rpc.call_args_list], ["mcpServerStatus/list"] * 2
        )

    def test_desktop_server_override_is_process_local(self):
        original = http.os.environ.get("CEMP_DESKTOP_MCP_BIN")
        with (
            patch.object(Path, "is_file", return_value=True),
            patch.object(http.subprocess, "Popen") as launch,
        ):
            http.start_desktop()
        launch.assert_called_once()
        server = Path(launch.call_args.kwargs["env"]["CEMP_DESKTOP_MCP_BIN"])
        self.assertEqual(
            server,
            Path(http.__file__).resolve().parents[1] / "target/debug/cemp-mcp.exe",
        )
        self.assertEqual(http.os.environ.get("CEMP_DESKTOP_MCP_BIN"), original)

    def test_installed_codex_precedes_terminal_alias(self):
        binary = self.root / "AppData/Local/Programs/OpenAI/Codex/bin/codex.exe"
        binary.parent.mkdir(parents=True)
        binary.touch()
        with (
            patch.object(Path, "home", return_value=self.root),
            patch.object(http.shutil, "which") as lookup,
        ):
            self.assertEqual(http.codex_binary(), binary)
            lookup.assert_not_called()

    def test_denied_launch_reports_stage_without_credentials(self):
        with (
            patch.object(http, "codex_binary", return_value=self.root / "codex.exe"),
            patch.object(http, "launch", side_effect=PermissionError(13, "private")),
            self.assertRaisesRegex(RuntimeError, "start Codex app-server") as result,
        ):
            http.start_codex(self.root, "private")
        self.assertNotIn("private", str(result.exception))

    def test_live_switch_requires_verification_and_preserves_backup(self):
        home = self.root
        settings = home / "config.toml"
        desktop = home / "CEMP Desktop"
        desktop.mkdir()
        (desktop / "mcp-http-token.secret").write_text("a" * 32)
        original = self.config.replace(
            "[mcp_servers.cemp_local]",
            'http_headers = { Authorization = "Bearer '
            + "a" * 32
            + '" }\n[mcp_servers.cemp_local]',
        ).encode("utf-8-sig")
        settings.write_bytes(original)
        with (
            patch.dict(http.os.environ, CODEX_HOME=str(home), APPDATA=str(home)),
            patch.object(http, "verify") as verify,
        ):
            verify.side_effect = RuntimeError("TCP BLOCKED")
            with self.assertRaisesRegex(RuntimeError, "TCP BLOCKED"):
                http.desktop(home, True, False)
            self.assertEqual(settings.read_bytes(), original)
            self.assertFalse(list(home.glob("*.bak")))
            verify.side_effect = None
            verify.return_value = home
            http.desktop(home, True, False)
            (backup,) = home.glob("*.bak")
            self.assertEqual(backup.read_bytes(), original)
            self.assertEqual(
                settings.read_bytes().replace(b"enabled = false\n", b""), original
            )

    def test_only_target_is_disabled(self):
        raw = self.config.replace("\n", "\r\n")
        updated = http.switch(raw, self.root)
        self.assertEqual(updated.replace("enabled = false\r\n", ""), raw)
        self.assertFalse(tomllib.loads(updated)["mcp_servers"]["cemp_local"]["enabled"])

    def test_unknown_clients_and_wrong_workspaces_are_protected(self):
        other = self.root / "sub"
        other.mkdir()
        with self.assertRaises(RuntimeError):
            http.switch(self.config, other)
        with self.assertRaises(RuntimeError):
            http.switch(self.config.replace("cemp-mcp.exe", "other.exe"), self.root)
        self.assertIn("enabled = false", http.switch(self.config, other, True))

    def test_no_secret_sent_to_external_url(self):
        with patch("verify_codex_http.http.client.HTTPConnection") as conn:
            for url in [
                "http://example.org/mcp",
                "http://127.0.0.1:1234/mcp?other",
                "http://127.0.0.1:22@host/mcp",
            ]:
                with self.assertRaises(RuntimeError):
                    http.verify(self.root, url, "a" * 32)
            conn.assert_not_called()

    def test_blocked_tcp_does_not_touch_config(self):
        with (
            patch(
                "verify_codex_http.http.client.HTTPConnection.connect",
                side_effect=TimeoutError,
            ),
            self.assertRaisesRegex(RuntimeError, "TCP BLOCKED"),
        ):
            http.verify(self.root, "http://127.0.0.1:1234/mcp", "a" * 32)
        self.assertFalse((self.root / "config.toml").exists())


if __name__ == "__main__":
    unittest.main()
