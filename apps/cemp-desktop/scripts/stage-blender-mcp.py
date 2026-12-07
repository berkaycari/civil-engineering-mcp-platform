"""Build the self-contained Blender Lab MCP payload for Windows x64 Desktop."""

from hashlib import sha256
import json
from pathlib import Path
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
from threading import Timer
from urllib.request import urlopen
from zipfile import ZIP_DEFLATED, ZipFile


UPSTREAM = "https://projects.blender.org/lab/blender_mcp.git"
REVISION = "dbbf836ad4b1025f14a2b3b504c43903f39e0b04"
PYTHON_VERSION = "3.13.17"
PYTHON_URL = f"https://www.python.org/ftp/python/{PYTHON_VERSION}/python-{PYTHON_VERSION}-embed-amd64.zip"
PYTHON_SHA256 = "9e35319bffedab8b36ad44d8f377cb4f1733bcec257a0b6d04d94f01486ddb38"
ADDON_NAME = "blender-lab-mcp-addon.zip"
PAYLOAD_LAYOUT_VERSION = 2


def fetch_upstream(work: Path) -> Path:
    repo = work / "blender-source"
    repo.mkdir()
    subprocess.run(["git", "init", "-q", repo], check=True)
    subprocess.run(
        ["git", "-C", repo, "fetch", "--depth=1", UPSTREAM, REVISION], check=True
    )
    archive = work / "blender-lab-mcp-source.zip"
    subprocess.run(
        ["git", "-C", repo, "archive", "--format=zip", f"--output={archive}", REVISION],
        check=True,
    )
    return archive


def stage_python(python_dir: Path, work: Path) -> None:
    archive = work / "python.zip"
    with urlopen(PYTHON_URL, timeout=60) as response, archive.open("wb") as dest:
        shutil.copyfileobj(response, dest)
    with archive.open("rb") as file:
        if sha256(file.read()).hexdigest() != PYTHON_SHA256:
            raise RuntimeError("Embedded CPython checksum mismatch")
    with ZipFile(archive) as package:
        package.extractall(python_dir)
    (python_dir / "python313._pth").write_text(
        "python313.zip\n.\n../site-packages\n", encoding="utf-8"
    )


def mcp_smoke(payload: Path) -> None:
    """Prove the packaged launcher can initialize and advertise CEMP's two views offline."""
    python = payload / "python" / "python.exe"
    launcher = payload / "run_blender_mcp.py"
    with subprocess.Popen(
        [python, "-I", "-B", launcher], cwd=python.parent, stdin=subprocess.PIPE,
        stdout=subprocess.PIPE, text=True, encoding="utf-8",
    ) as server:
        watchdog = Timer(30, server.kill)
        watchdog.start()
        try:
            def send(method, params, request_id=None):
                message = {"jsonrpc": "2.0", "method": method, "params": params}
                if request_id is not None:
                    message["id"] = request_id
                server.stdin.write(json.dumps(message) + "\n")
                server.stdin.flush()

            def receive(request_id):
                for line in server.stdout:
                    message = json.loads(line)
                    if message.get("id") == request_id:
                        return message["result"]
                raise RuntimeError(f"Blender MCP closed before replying to request {request_id}")

            send("initialize", {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": {"name": "cemp-bundle-smoke", "version": "1"},
            }, 1)
            receive(1)
            send("notifications/initialized", {})
            send("tools/list", {}, 2)
            names = {tool["name"] for tool in receive(2)["tools"]}
            required = {"get_blendfile_summary_datablocks", "get_objects_summary"}
            if not required.issubset(names):
                raise RuntimeError(f"Packaged Blender MCP is missing {required - names}")
            server.stdin.close()
            if server.wait(timeout=5) != 0:
                raise RuntimeError("Packaged Blender MCP did not exit cleanly")
        finally:
            watchdog.cancel()
            if server.poll() is None:
                server.kill()


def stage(destination: Path) -> None:
    stamp = {
        "blender_mcp_revision": REVISION,
        "python_version": PYTHON_VERSION,
        "payload_layout_version": PAYLOAD_LAYOUT_VERSION,
    }
    manifest = destination / "versions.json"
    if manifest.is_file() and json.loads(manifest.read_text(encoding="utf-8")) == stamp:
        if (destination / ADDON_NAME).is_file() and (destination / "blender-lab-mcp-source.zip").is_file():
            mcp_smoke(destination)
            return

    destination.parent.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(prefix="cemp-blender-stage-", dir=destination.parent) as scratch:
        work = Path(scratch)
        payload = work / "payload"
        payload.mkdir()
        archive = fetch_upstream(work)
        source = work / "source"
        with ZipFile(archive) as package:
            package.extractall(source)
        stage_python(payload / "python", work)

        site = payload / "site-packages"
        subprocess.run(
            [
                sys.executable, "-m", "pip", "--isolated", "install",
                "--ignore-installed", "--only-binary=:all:", "--no-compile",
                "--platform", "win_amd64", "--python-version", "3.13",
                "--implementation", "cp", "--abi", "cp313",
                "--target", site, "--report", payload / "dependencies.json",
                "-r", source / "mcp" / "requirements.txt",
            ],
            check=True,
        )
        for folder in ("bin", "Scripts"):
            if (site / folder).is_dir():
                shutil.rmtree(site / folder)
        shutil.copytree(source / "mcp" / "blmcp", site / "blmcp")
        shutil.copy2(source / "LICENSE", payload / "Blender-Lab-LICENSE.txt")
        shutil.copy2(archive, payload / "blender-lab-mcp-source.zip")
        addon = source / "addon" / "blender_mcp_addon"
        if not (addon / "blender_manifest.toml").is_file():
            raise RuntimeError("Blender Lab extension manifest missing from pinned source")
        with ZipFile(payload / ADDON_NAME, "w", ZIP_DEFLATED) as package:
            for file in sorted(addon.rglob("*")):
                if file.is_file():
                    package.write(file, file.relative_to(addon).as_posix())
            if "LICENSE" not in package.namelist():
                package.write(source / "LICENSE", "LICENSE")
        (payload / "run_blender_mcp.py").write_text(
            "from pathlib import Path\n"
            "import site\n\n"
            "# Process wheel setup files (including pywin32.pth) only in the bundled directory.\n"
            "site.addsitedir(str(Path(__file__).resolve().parent / 'site-packages'))\n\n"
            "from blmcp import main\n\n"
            "raise SystemExit(main())\n",
            encoding="utf-8",
        )
        mcp_smoke(payload)
        (payload / manifest.name).write_text(json.dumps(stamp, indent=2), encoding="utf-8")
        if destination.exists():
            shutil.rmtree(destination)
        payload.rename(destination)


if __name__ == "__main__":
    stage(Path(sys.argv[1]).resolve())
