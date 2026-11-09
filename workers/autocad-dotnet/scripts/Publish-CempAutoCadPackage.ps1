# Publish-CempAutoCadPackage.ps1
# Builds and packages the CEMP AutoCAD plugin bundle and worker into a distributable archive.
[CmdletBinding()]
param (
    [string]$Configuration = "Release",
    [string]$OutputDir = "",
    [string]$Version = "0.1.0",
    [string]$CommitSha = ""
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$RepoRoot = (Resolve-Path "$ScriptDir\..\..\..").Path
$DotNetDir = Join-Path $RepoRoot "workers\autocad-dotnet"
$SolutionPath = Join-Path $DotNetDir "Cemp.AutoCad.sln"

if ([string]::IsNullOrWhiteSpace($OutputDir)) {
    $OutputDir = Join-Path $DotNetDir "dist"
}

# Resolve git commit SHA if not provided
if ([string]::IsNullOrWhiteSpace($CommitSha)) {
    try {
        $CommitSha = (git -C $RepoRoot rev-parse HEAD).Trim()
    }
    catch {
        $CommitSha = "UNKNOWN"
    }
}

Write-Host "==> Publishing CEMP AutoCAD Integration ($Configuration, Version: $Version, Commit: $CommitSha)..."

# 1. Build Solution in requested configuration
Write-Host "--> Building C# Solution ($Configuration)..."
dotnet build $SolutionPath -c $Configuration -m:1 --disable-build-servers
if ($LASTEXITCODE -ne 0) {
    throw "dotnet build failed with exit code $LASTEXITCODE"
}

# 2. Prepare staging directories
$StagingRoot = Join-Path $OutputDir "staging"
$BundleStaging = Join-Path $StagingRoot "CEMP.AutoCad.bundle"
$ContentsDir = Join-Path $BundleStaging "Contents\Win64"
$WorkerStaging = Join-Path $StagingRoot "worker"

if (Test-Path $StagingRoot) {
    Remove-Item $StagingRoot -Recurse -Force
}
New-Item -ItemType Directory -Path $ContentsDir -Force | Out-Null
New-Item -ItemType Directory -Path $WorkerStaging -Force | Out-Null

# 3. Copy PackageContents.xml
$SourcePackageXml = Join-Path $DotNetDir "bundle\CEMP.AutoCad.bundle\PackageContents.xml"
if (-not (Test-Path $SourcePackageXml)) {
    throw "PackageContents.xml not found at '$SourcePackageXml'"
}
Copy-Item $SourcePackageXml (Join-Path $BundleStaging "PackageContents.xml") -Force

# 4. Copy Plugin Assemblies
$PluginBuildDir = Join-Path $DotNetDir "src\Cemp.AutoCad.Plugin\bin\$Configuration\net10.0-windows"
$RequiredPluginFiles = @(
    "Cemp.AutoCad.Plugin.dll",
    "Cemp.AutoCad.Core.dll",
    "Cemp.AutoCad.Contracts.dll"
)

foreach ($file in $RequiredPluginFiles) {
    $src = Join-Path $PluginBuildDir $file
    if (-not (Test-Path $src)) {
        throw "Required plugin assembly '$file' not found in '$PluginBuildDir'"
    }
    Copy-Item $src (Join-Path $ContentsDir $file) -Force
}

# Verify forbidden assemblies are NOT present in bundle
$ForbiddenFiles = @("acdbmgd.dll", "accoremgd.dll", "acmgd.dll", "Cemp.AutoCad.Tests.dll")
foreach ($forbidden in $ForbiddenFiles) {
    $testPath = Join-Path $ContentsDir $forbidden
    if (Test-Path $testPath) {
        throw "FORBIDDEN assembly '$forbidden' was copied into the plugin bundle!"
    }
}

# 5. Copy Worker Executable & Dependencies
$WorkerBuildDir = Join-Path $DotNetDir "src\Cemp.AutoCad.Worker\bin\$Configuration\net10.0"
$RequiredWorkerFiles = @(
    "Cemp.AutoCad.Worker.exe",
    "Cemp.AutoCad.Worker.dll",
    "Cemp.AutoCad.Worker.runtimeconfig.json",
    "Cemp.AutoCad.Worker.deps.json",
    "Cemp.AutoCad.Core.dll",
    "Cemp.AutoCad.Contracts.dll"
)

foreach ($file in $RequiredWorkerFiles) {
    $src = Join-Path $WorkerBuildDir $file
    if (-not (Test-Path $src)) {
        throw "Required worker file '$file' not found in '$WorkerBuildDir'"
    }
    Copy-Item $src (Join-Path $WorkerStaging $file) -Force
}

# 6. Generate Package Manifest with Checksums
Write-Host "--> Generating package manifest..."
function Get-FileSha256Hex([string]$filePath) {
    $sha = [System.Security.Cryptography.SHA256]::Create()
    $stream = [System.IO.File]::OpenRead($filePath)
    try {
        $hashBytes = $sha.ComputeHash($stream)
        return (-join ($hashBytes | ForEach-Object { '{0:x2}' -f $_ }))
    }
    finally {
        $stream.Dispose()
        $sha.Dispose()
    }
}

$ManifestFiles = [System.Collections.Generic.List[PSObject]]::new()
$AllBundleFiles = Get-ChildItem -Recurse -File $BundleStaging
foreach ($f in $AllBundleFiles) {
    $relPath = $f.FullName.Substring($BundleStaging.Length).TrimStart('\', '/') -replace '\\', '/'
    $hash = Get-FileSha256Hex $f.FullName
    $ManifestFiles.Add([pscustomobject]@{
        relative_path = $relPath
        size_bytes = $f.Length
        sha256_hex = $hash
    })
}

$PackageManifest = [pscustomobject]@{
    manifest_version = "1.0"
    package_name = "CEMP.AutoCad.bundle"
    package_version = $Version
    cemp_commit_sha = $CommitSha
    target_products = @("AutoCAD 2025", "AutoCAD 2026", "AutoCAD 2027")
    target_runtime = ".NET 10.0 (net10.0-windows)"
    build_configuration = $Configuration
    build_timestamp_utc = (Get-Date).ToUniversalTime().ToString("O")
    files = $ManifestFiles
}

$ManifestJson = $PackageManifest | ConvertTo-Json -Depth 5
$ManifestPath = Join-Path $BundleStaging "package-manifest.json"
[System.IO.File]::WriteAllText($ManifestPath, $ManifestJson, [System.Text.Encoding]::UTF8)

# 7. Create Distributable Zip Archive
Write-Host "--> Creating distributable zip archive..."
$ZipFileName = "CEMP.AutoCad.bundle.zip"
$ZipOutputPath = Join-Path $OutputDir $ZipFileName

if (Test-Path $ZipOutputPath) {
    Remove-Item $ZipOutputPath -Force
}

Add-Type -AssemblyName System.IO.Compression.FileSystem
[System.IO.Compression.ZipFile]::CreateFromDirectory($BundleStaging, $ZipOutputPath)

$ZipHash = Get-FileSha256Hex $ZipOutputPath
$ZipChecksumPath = Join-Path $OutputDir "$ZipFileName.sha256"
[System.IO.File]::WriteAllText($ZipChecksumPath, "$ZipHash *$ZipFileName`n", [System.Text.Encoding]::UTF8)

# Also copy manifest and bundle to dist output
$DistBundleDir = Join-Path $OutputDir "CEMP.AutoCad.bundle"
if (Test-Path $DistBundleDir) {
    Remove-Item $DistBundleDir -Recurse -Force
}
Copy-Item $BundleStaging $DistBundleDir -Recurse -Force

# Dist worker directory
$DistWorkerDir = Join-Path $OutputDir "worker"
if (Test-Path $DistWorkerDir) {
    Remove-Item $DistWorkerDir -Recurse -Force
}
Copy-Item $WorkerStaging $DistWorkerDir -Recurse -Force

# Cleanup staging
Remove-Item $StagingRoot -Recurse -Force

Write-Host "==> Packaging complete!"
Write-Host "    Bundle:   $DistBundleDir"
Write-Host "    Worker:   $DistWorkerDir"
Write-Host "    Archive:  $ZipOutputPath"
Write-Host "    Checksum: $ZipHash"

return [pscustomobject]@{
    Success = $true
    BundlePath = $DistBundleDir
    WorkerPath = $DistWorkerDir
    ZipPath = $ZipOutputPath
    Sha256 = $ZipHash
    Version = $Version
    CommitSha = $CommitSha
}
