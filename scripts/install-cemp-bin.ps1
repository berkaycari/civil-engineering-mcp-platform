# Builds and stages the stable CEMP MCP server release binary into <repo>/bin/cemp-mcp.exe.
# Uses an isolated target directory (--target-dir target/dist-stage) so an active host MCP
# process holding a Windows lock on target/release/cemp-mcp.exe does not block packaging.

param(
    [string]$WorkspaceRoot = (Split-Path -Parent $PSScriptRoot),
    [string]$ProfileArgs = ""
)

$ErrorActionPreference = "Stop"

Push-Location $WorkspaceRoot
try {
    $stageTarget = Join-Path $WorkspaceRoot "target\dist-stage"
    $binDir = Join-Path $WorkspaceRoot "bin"
    New-Item -ItemType Directory -Force -Path $binDir | Out-Null

    Write-Host "[cemp] Building cemp-mcp (release) into $stageTarget ..."
    cargo build --release -p cemp-mcp --bin cemp-mcp --target-dir $stageTarget
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build --release -p cemp-mcp failed with exit code $LASTEXITCODE"
    }

    $builtExe = Join-Path $stageTarget "release\cemp-mcp.exe"
    if (-not (Test-Path $builtExe)) {
        throw "Built executable not found at $builtExe"
    }

    $destExe = Join-Path $binDir "cemp-mcp.exe"
    $tempDest = Join-Path $binDir "cemp-mcp.exe.tmp"
    Copy-Item -Path $builtExe -Destination $tempDest -Force
    Move-Item -Path $tempDest -Destination $destExe -Force

    Write-Host "[cemp] Staged stable binary at: $destExe"
    & $destExe --system-info | Out-Null
    if ($LASTEXITCODE -ne 0) {
        throw "Smoke check (--system-info) failed on staged binary $destExe"
    }
    Write-Host "[cemp] Verified --system-info smoke check cleanly."
}
finally {
    Pop-Location
}
