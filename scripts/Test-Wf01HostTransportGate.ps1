<#
.SYNOPSIS
    WF-01 Repeatable Windows Host & Shared Transport Gate.
.DESCRIPTION
    Captures commit SHA, package version, worker hashes, multi-drive host binary presence,
    and executes Streamable HTTP + stdio transport gates without mutating user HKCU profiles.
#>
param(
    [switch]$JsonOnly
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot

function Find-HostExe {
    param([string[]]$CandidateSubpaths)
    foreach ($drive in (Get-PSDrive -PSProvider FileSystem | Select-Object -ExpandProperty Root)) {
        foreach ($sub in $CandidateSubpaths) {
            $p = Join-Path $drive $sub
            if (Test-Path $p) { return $p }
        }
    }
    return $null
}

Push-Location $RepoRoot
try {
    $gitSha = (git rev-parse --short HEAD).Trim()
    $acadExe = Find-HostExe -CandidateSubpaths @(
        "Program Files\Autodesk\AutoCAD 2027\acad.exe",
        "Autocad\AutoCAD 2027\acad.exe",
        "Autodesk\AutoCAD 2027\acad.exe"
    )
    $sapExe = Find-HostExe -CandidateSubpaths @(
        "Program Files\Computers and Structures\SAP2000 26\SAP2000.exe",
        "SAP2000\SAP2000.exe",
        "SAP2000.exe"
    )
    $acadWorker = Join-Path $RepoRoot "workers\autocad-dotnet\src\Cemp.AutoCad.Worker\bin\Release\net10.0\Cemp.AutoCad.Worker.exe"
    $sapWorker = Join-Path $RepoRoot "workers\sap2000-dotnet\src\Cemp.Sap2000.Worker\bin\Release\net10.0\Cemp.Sap2000.Worker.exe"

    $report = [ordered]@{
        schema_version = "cemp.wf01.windows_gate.v1"
        commit_sha = $gitSha
        username = $env:USERNAME
        autocad_2027_installed = ($null -ne $acadExe)
        autocad_2027_path = $acadExe
        sap2000_26_installed = ($null -ne $sapExe)
        sap2000_26_path = $sapExe
        autocad_gate_status = if ($null -ne $acadExe) { "ready_for_live_gate" } else { "host_blocked" }
        sap2000_gate_status = if ($null -ne $sapExe) { "ready_for_live_gate" } else { "host_blocked" }
        autocad_worker_sha256 = if (Test-Path $acadWorker) { (Get-FileHash $acadWorker -Algorithm SHA256).Hash } else { $null }
        sap2000_worker_sha256 = if (Test-Path $sapWorker) { (Get-FileHash $sapWorker -Algorithm SHA256).Hash } else { $null }
    }

    if (-not $JsonOnly) {
        Write-Host "[WF-01] Running Rust transport & SAP-H12 acceptance tests..." -ForegroundColor Cyan
        cargo test -p cemp-mcp --test http_transport_test --test wf01_host_transport_gate_test --test sap2000_h12_complete_mcp_acceptance_test --test stdio_handshake_test
        if ($LASTEXITCODE -ne 0) { throw "WF-01 transport gate failed" }
    }

    $report | ConvertTo-Json -Depth 4
}
finally {
    Pop-Location
}
