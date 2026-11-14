param(
    [string]$OutputDir = ""
)

$ErrorActionPreference = "Stop"

$WorkerRoot = Split-Path -Parent $PSScriptRoot
$RepoRoot = Split-Path -Parent (Split-Path -Parent $WorkerRoot)

if ([string]::IsNullOrWhiteSpace($OutputDir)) {
    $OutputDir = Join-Path $RepoRoot "dist\cemp-rfem-worker"
}

if (Test-Path $OutputDir) {
    Remove-Item -Recurse -Force $OutputDir
}
New-Item -ItemType Directory -Force -Path $OutputDir | Out-Null
$ScriptsOut = Join-Path $OutputDir "scripts"
New-Item -ItemType Directory -Force -Path $ScriptsOut | Out-Null

# Portable CEMP RFEM worker files ONLY (never bundle Dlubal binaries, secrets, or __pycache__)
$RootFiles = @(
    "cemp_rfem_worker.py",
    "client.py",
    "compatibility.py",
    "diagnostics.py",
    "lifecycle_acceptance.py",
    "protocol.py"
)

$ManifestFiles = @()

foreach ($rel in $RootFiles) {
    $src = Join-Path $WorkerRoot $rel
    if (-not (Test-Path $src)) {
        throw "Missing required worker file: $src"
    }
    $dst = Join-Path $OutputDir $rel
    Copy-Item -Path $src -Destination $dst -Force
    $hash = (Get-FileHash -Path $dst -Algorithm SHA256).Hash.ToLowerInvariant()
    $size = (Get-Item $dst).Length
    $ManifestFiles += [ordered]@{
        path   = $rel
        sha256 = $hash
        bytes  = $size
    }
}

$DiagSrc = Join-Path $WorkerRoot "scripts\diagnose_rfem.py"
if (-not (Test-Path $DiagSrc)) {
    throw "Missing required diagnostic script: $DiagSrc"
}
$DiagDst = Join-Path $ScriptsOut "diagnose_rfem.py"
Copy-Item -Path $DiagSrc -Destination $DiagDst -Force
$DiagHash = (Get-FileHash -Path $DiagDst -Algorithm SHA256).Hash.ToLowerInvariant()
$ManifestFiles += [ordered]@{
    path   = "scripts/diagnose_rfem.py"
    sha256 = $DiagHash
    bytes  = (Get-Item $DiagDst).Length
}

$Manifest = [ordered]@{
    schema_version              = "cemp.rfem_worker_package.v1"
    worker_id                   = "cemp-rfem"
    protocol_id                 = "cemp.worker.ipc"
    protocol_version            = "1.0"
    verified_rfem_baseline      = "6.16.0006.370"
    verified_dlubal_api_baseline = "2.16.6.370"
    excludes_proprietary_binaries = $true
    excludes_secrets            = $true
    files                       = $ManifestFiles
}

$ManifestPath = Join-Path $OutputDir "package-manifest.json"
$ManifestJson = $Manifest | ConvertTo-Json -Depth 5
[System.IO.File]::WriteAllText($ManifestPath, $ManifestJson + "`n", [System.Text.UTF8Encoding]::new($false))

Write-Host "Packaged portable CEMP RFEM worker to $OutputDir ($($ManifestFiles.Count) files)."
