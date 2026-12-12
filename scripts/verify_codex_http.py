"""Verify the installed Codex MCP client without a model request. Python 3.11+."""

import argparse
import http.client
import json
import os
import queue
import re
import secrets
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import tomllib
from contextlib import contextmanager
from pathlib import Path
from urllib.parse import urlsplit


@contextmanager
def probe_directory():
    """Do not let late Windows file handles hide the actual MCP result."""
    temp = tempfile.TemporaryDirectory(prefix="cemp-codex-")
    try:
        yield Path(temp.name)
    finally:
        code = None
        for delay in (0, 0.1, 0.25, 0.5, 1, 2):
            if delay:
                time.sleep(delay)
            try:
                temp.cleanup()
                break
            except OSError as error:
                code = getattr(error, "winerror", None) or error.errno
                if code != 32:
                    break
        if code is not None and Path(temp.name).exists():
            print(
                f"Warning: temporary directory {Path(temp.name).name} remains "
                f"after cleanup (code {code}).",
                file=sys.stderr,
            )


def launch(args, root, **env):
    return subprocess.Popen(
        args,
        cwd=root,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        env=dict(os.environ, **env),
        creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
    )


def close(proc):
    proc.stdin.close()
    try:
        proc.wait(timeout=10)
    except subprocess.TimeoutExpired:
        proc.kill()
        proc.wait()


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def codex_binary():
    # IDE terminals can inherit a stale PATH or a Windows app execution alias.
    installed = Path.home() / "AppData/Local/Programs/OpenAI/Codex/bin/codex.exe"
    if installed.is_file():
        return installed
    command = shutil.which("codex.exe" if os.name == "nt" else "codex")
    require(command and Path(command).is_absolute(), "Codex CLI executable not found.")
    return Path(command)


def start_codex(root, token):
    binary = codex_binary()
    try:
        return launch(
            [binary, "app-server"],
            root,
            CODEX_HOME=str(root),
            CEMP_VERIFY_HTTP=token,
        )
    except OSError as error:
        code = getattr(error, "winerror", None) or error.errno
        raise RuntimeError(
            f"Cannot start Codex app-server ({type(error).__name__}, code {code}). "
            "No settings changed."
        ) from None


def wait_for_tools(rpc, tid):
    # Server discovery can still be running when thread/start returns.
    deadline = time.monotonic() + 20
    for attempt in range(41):
        servers = rpc(10 + attempt, "mcpServerStatus/list", {"threadId": tid})
        entries = [s for s in servers["data"] if s["name"] == "cemp"]
        if len(entries) == 1 and "cemp_system_info" in entries[0]["tools"]:
            return entries[0]["tools"]
        if time.monotonic() >= deadline:
            break
        time.sleep(0.5)
    raise RuntimeError("No cemp_system_info in Codex HTTP discovery. STDIO preserved.")


def verify(root, url, token):
    folder = str(root)
    require(
        re.fullmatch(r"[A-Za-z0-9_.~-]{32,}", token),
        "Invalid desktop credential format",
    )
    endpoint = urlsplit(url)
    require(
        re.fullmatch(r"http://127\.0\.0\.1:[0-9]{1,5}/mcp", url) and endpoint.port,
        "Expected a loopback MCP URL",
    )

    def health(secret, expected):
        conn = http.client.HTTPConnection("127.0.0.1", endpoint.port, timeout=10)
        try:
            try:
                conn.connect()
            except OSError:
                raise RuntimeError(
                    f"TCP BLOCKED at 127.0.0.1:{endpoint.port}. No Codex settings changed."
                ) from None
            conn.request(
                "GET",
                "/health",
                headers={"Authorization": "Bearer " + secret} if secret else {},
            )
            resp = conn.getresponse()
            require(resp.status == expected, f"Health returned HTTP {resp.status}")
            return json.loads(resp.read())
        finally:
            conn.close()

    health(None, 401)
    health("wrong", 401)
    before = health(token, 200)
    print("Loopback and HTTP authentication passed", flush=True)
    (root / "config.toml").write_text(
        f'[mcp_servers.cemp]\nurl = "{url}"\nbearer_token_env_var = "CEMP_VERIFY_HTTP"\n',
        encoding="utf8",
    )
    print("Temporary configuration ready. Starting Codex app-server.", flush=True)
    client = start_codex(root, token)
    try:
        responses = queue.Queue()

        def reader():
            try:
                for line in client.stdout:
                    responses.put(json.loads(line))
            except (OSError, ValueError):
                pass
            finally:
                responses.put(None)

        threading.Thread(target=reader, daemon=True).start()

        def rpc(i, method, params):
            msg = {"method": method, "params": params}
            if i:
                msg["id"] = i
            client.stdin.write(json.dumps(msg).encode() + b"\n")
            client.stdin.flush()
            deadline = time.monotonic() + 60
            while i:
                try:
                    r = responses.get(timeout=max(0.1, deadline - time.monotonic()))
                except queue.Empty:
                    raise RuntimeError(f"Codex timed out during {method}") from None
                require(r is not None, f"Codex output stopped during {method}")
                if r.get("id") == i:
                    if "error" in r:
                        raise RuntimeError(
                            f"Codex {method} failed with {r['error']['code']}"
                        )
                    return r["result"]

        rpc(
            1,
            "initialize",
            {
                "clientInfo": {"name": "cemp_test", "title": "CEMP", "version": "1"},
                "capabilities": {"experimentalApi": True},
            },
        )
        rpc(None, "initialized", {})
        thread = rpc(
            2,
            "thread/start",
            {
                "cwd": folder,
                "ephemeral": True,
                "approvalPolicy": "never",
                "sandbox": "read-only",
            },
        )
        tid = thread["thread"]["id"]
        print("Codex thread ready. Checking HTTP tools.", flush=True)
        print("Codex HTTP tools:", len(wait_for_tools(rpc, tid)), flush=True)
        output = rpc(
            4,
            "mcpServer/tool/call",
            {
                "threadId": tid,
                "server": "cemp",
                "tool": "cemp_system_info",
                "arguments": {},
            },
        )
        require(output.get("isError") is False, "Codex tool call failed")
        after = health(token, 200)

        def count(snapshot):
            return sum(
                row["count"]
                for row in snapshot["tool_call_counts"]
                if row["tool_name"] == "cemp_system_info"
            )

        require(
            after["total_tool_calls"] == before["total_tool_calls"] + 1
            and count(after) == count(before) + 1,
            "Unexpected counter delta. Retry on an idle server.",
        )
        require(
            any(
                "codex" in (s.get("client_name") or "").lower()
                for s in after["session_attributions"]
            ),
            "Missing Codex HTTP attribution",
        )
        print("Codex HTTP session verified. cemp_system_info +1, total +1.")
        return after["workspace"]
    finally:
        close(client)


def isolated(root):
    binary = Path(__file__).resolve().parents[1] / "target/debug/cemp-mcp.exe"
    token = secrets.token_hex(32)
    ready = root / "ready.json"
    server = launch(
        [
            binary,
            "--transport",
            "http",
            "--host",
            "127.0.0.1",
            "--port",
            "0",
            "--workspace",
            root,
            "--profiles",
            "all",
            "--exit-on-stdin-eof",
            "--ready-file",
            ready,
        ],
        root,
        CEMP_MCP_HTTP_TOKEN=token,
    )
    try:
        for _ in range(200):
            if ready.is_file() and ready.stat().st_size:
                break
            time.sleep(0.05)
        verify(root, json.loads(ready.read_bytes())["endpoint"], token)
    finally:
        close(server)


def switch(raw, workspace, use_desktop=False):
    """Only disable the standalone CEMP entry, retaining all its launch parameters."""
    config = tomllib.loads(raw)
    servers = config["mcp_servers"]
    local = servers.get("cemp_local", {})
    require(local.get("enabled", True), "STDIO already disabled")
    require(
        Path(local.get("command", "")).name.lower() in ("cemp-mcp", "cemp-mcp.exe"),
        "Unknown cemp_local command",
    )
    args = local.get("args", [])
    require(
        "--transport" in args and args[args.index("--transport") + 1] == "stdio",
        "Expected explicit STDIO transport",
    )
    if not use_desktop:
        require(
            "--workspace" in args
            and os.path.samefile(args[args.index("--workspace") + 1], workspace),
            "Different workspaces. Select the project in Desktop or explicitly use --use-desktop-workspace.",
        )
    match = re.search(
        r"(?m)^\[mcp_servers\.cemp_local\][ \t]*(?:#[^\r\n]*)?(\r?\n)", raw
    )
    require(
        match and "enabled" not in local,
        "Expected a standard cemp_local table without an enabled override",
    )
    updated = raw[: match.end()] + "enabled = false" + match[1] + raw[match.end() :]
    local["enabled"] = False
    require(tomllib.loads(updated) == config, "Unexpected changes to Codex settings")
    return updated


def desktop(root, prefer_http, use_desktop):
    home = Path(os.environ.get("CODEX_HOME") or Path.home() / ".codex")
    path = home / "config.toml"
    require(path.is_file() and not path.is_symlink(), "Codex config unavailable")
    data = path.read_bytes()
    raw = data.decode("utf-8-sig")
    entry = tomllib.loads(raw)["mcp_servers"]["cemp"]
    require(
        entry.get("enabled", True) and "command" not in entry,
        "Enable the managed cemp HTTP entry first",
    )
    if prefer_http:
        require(
            set(entry) <= {"url", "http_headers", "enabled"}
            and set(entry.get("http_headers", {})) == {"Authorization"},
            "Custom Codex HTTP settings require manual verification. STDIO was preserved.",
        )
    token = (
        (Path(os.environ["APPDATA"]) / "CEMP Desktop" / "mcp-http-token.secret")
        .read_text()
        .strip()
    )
    require(
        entry["http_headers"].get("Authorization") == "Bearer " + token,
        "Repair the Codex HTTP credential in CEMP Desktop",
    )
    workspace = verify(root, entry["url"], token)
    if prefer_http:
        updated = switch(raw, workspace, use_desktop)
        backup = home / ("config.toml.cemp-" + secrets.token_hex(8) + ".bak")
        with backup.open("xb") as out:
            out.write(data)
        with tempfile.NamedTemporaryFile(dir=home, delete=False) as out:
            tmp = Path(out.name)
            out.write(
                updated.encode(
                    "utf-8-sig" if data.startswith(b"\xef\xbb\xbf") else "utf-8"
                )
            )
        try:
            require(
                path.read_bytes() == data, "Configuration changed during verification"
            )
            os.replace(tmp, path)
        finally:
            tmp.unlink(missing_ok=True)
        print("Disabled cemp_local. Restart Codex. Backup:", backup.name)


def start_desktop():
    """Use the workspace server for this Desktop launch only."""
    desktop_exe = (
        Path.home() / "AppData/Local/Civil Engineering MCP Platform/cemp-desktop.exe"
    )
    server = Path(__file__).resolve().parents[1] / "target/debug/cemp-mcp.exe"
    require(desktop_exe.is_file(), "Installed CEMP Desktop executable not found.")
    require(
        server.is_file(), "Build the workspace server with cargo build -p cemp-mcp."
    )
    subprocess.Popen(
        [desktop_exe],
        cwd=desktop_exe.parent,
        env=dict(os.environ, CEMP_DESKTOP_MCP_BIN=str(server)),
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    print("Desktop launch requested with workspace MCP. Start the server, then verify.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--start-desktop",
        action="store_true",
        help="after exiting Desktop, launch it with the local debug server only",
    )
    parser.add_argument(
        "--isolated",
        action="store_true",
        help="use a temporary all-profile CEMP server",
    )
    parser.add_argument(
        "--prefer-http",
        action="store_true",
        help="disable cemp_local after live verification",
    )
    parser.add_argument(
        "--use-desktop-workspace",
        action="store_true",
        help="accept a different HTTP workspace",
    )
    args = parser.parse_args()
    if args.start_desktop:
        require(
            not (args.isolated or args.prefer_http or args.use_desktop_workspace),
            "Run --start-desktop separately from verification.",
        )
        start_desktop()
        return
    require(
        not (args.isolated and args.prefer_http),
        "Isolated mode cannot change Codex settings",
    )
    with probe_directory() as folder:
        if args.isolated:
            isolated(folder)
        else:
            desktop(folder, args.prefer_http, args.use_desktop_workspace)


if __name__ == "__main__":
    try:
        main()
    except RuntimeError as error:
        raise SystemExit(str(error))
    except PermissionError as error:
        import traceback

        steps = traceback.extract_tb(error.__traceback__)
        step = next(s for s in reversed(steps) if s.filename == __file__)
        code = getattr(error, "winerror", None) or error.errno
        raise SystemExit(
            f"Permission denied in {step.name} at line {step.lineno} (code {code})."
        ) from None
    except (
        OSError,
        ValueError,
        LookupError,
        TypeError,
        queue.Empty,
        http.client.HTTPException,
    ) as error:
        raise SystemExit(
            f"Verification stopped ({type(error).__name__}). Check the desktop server and Codex configuration."
        ) from None
