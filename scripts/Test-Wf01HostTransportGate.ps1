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
    $excelExe = Find-HostExe -CandidateSubpaths @(
        "Program Files\Microsoft Office\root\Office16\EXCEL.EXE",
        "Program Files (x86)\Microsoft Office\root\Office16\EXCEL.EXE"
    )
    $p6Exe = Find-HostExe -CandidateSubpaths @(
        "Program Files\Oracle\Primavera P6\P6 Professional\PM.exe",
        "Program Files (x86)\Oracle\Primavera P6\P6 Professional\PM.exe"
    )
    if ($null -eq $p6Exe) {
        $p6Candidate = Get-ChildItem "C:\Program Files\Oracle\Primavera P6\P6 Professional\*\PM.exe", "C:\Program Files (x86)\Oracle\Primavera P6\P6 Professional\*\PM.exe" -ErrorAction SilentlyContinue | Sort-Object FullName -Descending | Select-Object -First 1
        if ($null -ne $p6Candidate) { $p6Exe = $p6Candidate.FullName }
    }
    $acadWorker = Join-Path $RepoRoot "workers\autocad-dotnet\src\Cemp.AutoCad.Worker\bin\Release\net10.0\Cemp.AutoCad.Worker.exe"
    $sapWorker = Join-Path $RepoRoot "workers\sap2000-dotnet\src\Cemp.Sap2000.Worker\bin\Release\net10.0\Cemp.Sap2000.Worker.exe"
    $latestInstaller = Get-ChildItem -Path (Join-Path $RepoRoot "dist") -Filter "*setup.exe" -ErrorAction SilentlyContinue | Sort-Object LastWriteTime -Descending | Select-Object -First 1
    $installerSig = if ($null -ne $latestInstaller) { (Get-AuthenticodeSignature $latestInstaller.FullName).Status.ToString() } else { "not_found" }
    $installerSha256 = if ($null -ne $latestInstaller) { (Get-FileHash $latestInstaller.FullName -Algorithm SHA256).Hash } else { $null }

    $report = [ordered]@{
        schema_version = "cemp.wf01.windows_gate.v2"
        commit_sha = $gitSha
        username = $env:USERNAME
        autocad_2027_installed = ($null -ne $acadExe)
        autocad_2027_path = $acadExe
        sap2000_26_installed = ($null -ne $sapExe)
        sap2000_26_path = $sapExe
        excel_installed = ($null -ne $excelExe)
        excel_path = $excelExe
        primavera_p6_installed = ($null -ne $p6Exe)
        primavera_p6_path = $p6Exe
        autocad_gate_status = if ($null -ne $acadExe) { "ready_for_opt_in_live_gate" } else { "blocked_missing_host" }
        sap2000_gate_status = if ($null -ne $sapExe) { "ready_for_opt_in_live_gate" } else { "blocked_missing_host" }
        autocad_live_smoke_status = "SKIPPED_OPT_IN_REQUIRED"
        sap2000_live_roundtrip_status = "SKIPPED_OPT_IN_REQUIRED"
        p6_professional_live_status = if ($null -ne $p6Exe) { "BLOCKED_OPERATOR_GUI_REQUIRED" } else { "blocked_missing_host" }
        windows_codesign_status = if ($installerSig -eq "Valid") { "signed_valid" } else { "BLOCKED_SIGNING_IDENTITY_MISSING ($installerSig)" }
        latest_installer_name = if ($null -ne $latestInstaller) { $latestInstaller.Name } else { $null }
        latest_installer_sha256 = $installerSha256
        autocad_worker_sha256 = if (Test-Path $acadWorker) { (Get-FileHash $acadWorker -Algorithm SHA256).Hash } else { $null }
        sap2000_worker_sha256 = if (Test-Path $sapWorker) { (Get-FileHash $sapWorker -Algorithm SHA256).Hash } else { $null }
    }

    if (-not $JsonOnly) {
        Write-Host "[WF-01] Running Rust transport & SAP-H12 acceptance tests (mock/fixture IPC scope)..." -ForegroundColor Cyan
        cargo test -p cemp-mcp --test http_transport_test --test wf01_host_transport_gate_test --test sap2000_h12_complete_mcp_acceptance_test --test stdio_handshake_test
        if ($LASTEXITCODE -ne 0) { throw "WF-01 transport gate failed" }
        Write-Host "[WF-01] SKIPPED/BLOCKED native & signing gates: autocad_live_smoke=$($report.autocad_live_smoke_status), sap2000_live_roundtrip=$($report.sap2000_live_roundtrip_status), p6_live=$($report.p6_professional_live_status), codesign=$($report.windows_codesign_status)" -ForegroundColor Yellow
    }

    $report | ConvertTo-Json -Depth 4
}
finally {
    Pop-Location
}
