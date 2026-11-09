# Install-CempAutoCad.ps1
# Safe, repeatable installer for CEMP AutoCAD Native Integration bundle.
[CmdletBinding(SupportsShouldProcess = $true)]
param (
    [string]$BundleSourcePath = "",
    [ValidateSet("CurrentUser", "AllUsers")]
    [string]$InstallScope = "CurrentUser",
    [switch]$DryRun,
    [switch]$Force,
    [string]$BackupDir = ""
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$RepoRoot = (Resolve-Path "$ScriptDir\..\..\..").Path
$DotNetDir = Join-Path $RepoRoot "workers\autocad-dotnet"

if ([string]::IsNullOrWhiteSpace($BundleSourcePath)) {
    # Prefer dist bundle if published, else staging bundle
    $distBundle = Join-Path $DotNetDir "dist\CEMP.AutoCad.bundle"
    $srcBundle = Join-Path $DotNetDir "bundle\CEMP.AutoCad.bundle"
    if (Test-Path (Join-Path $distBundle "Contents\Win64\Cemp.AutoCad.Plugin.dll")) {
        $BundleSourcePath = $distBundle
    } else {
        $BundleSourcePath = $srcBundle
    }
}

Write-Host "==> CEMP AutoCAD Integration Installer"
Write-Host "    Source:       $BundleSourcePath"
Write-Host "    Scope:        $InstallScope"
Write-Host "    DryRun:       $DryRun"
Write-Host "    Force:        $Force"

# 1. Validate Source Package
if (-not (Test-Path $BundleSourcePath)) {
    Write-Error "Bundle source path does not exist: '$BundleSourcePath'"
    exit 1
}

$PackageXmlPath = Join-Path $BundleSourcePath "PackageContents.xml"
if (-not (Test-Path $PackageXmlPath)) {
    Write-Error "Invalid bundle: PackageContents.xml missing in '$BundleSourcePath'"
    exit 1
}

[xml]$pkgXml = Get-Content $PackageXmlPath -Raw
if ($pkgXml.ApplicationPackage.ProductCode -ne "{7C39D64D-1D9E-464B-AD7E-2D04A95B1027}") {
    Write-Error "ProductCode mismatch in PackageContents.xml: expected CEMP product code"
    exit 1
}

# Validate required assemblies
$PluginDll = Join-Path $BundleSourcePath "Contents\Win64\Cemp.AutoCad.Plugin.dll"
$CoreDll = Join-Path $BundleSourcePath "Contents\Win64\Cemp.AutoCad.Core.dll"
$ContractsDll = Join-Path $BundleSourcePath "Contents\Win64\Cemp.AutoCad.Contracts.dll"

foreach ($req in @($PluginDll, $CoreDll, $ContractsDll)) {
    if (-not (Test-Path $req)) {
        Write-Error "Required assembly missing from bundle: '$req'"
        exit 1
    }
}

# Validate package manifest checksums if manifest is present
$ManifestPath = Join-Path $BundleSourcePath "package-manifest.json"
if (Test-Path $ManifestPath) {
    Write-Host "--> Verifying package manifest checksums..."
    $manifest = Get-Content $ManifestPath -Raw | ConvertFrom-Json
    $sha = [System.Security.Cryptography.SHA256]::Create()
    try {
        foreach ($item in $manifest.files) {
            $fPath = Join-Path $BundleSourcePath ($item.relative_path -replace '/', '\')
            if (-not (Test-Path $fPath)) {
                Write-Error "File listed in manifest is missing: '$fPath'"
                exit 1
            }
            $fs = [System.IO.File]::OpenRead($fPath)
            try {
                $hex = (-join ($sha.ComputeHash($fs) | ForEach-Object { '{0:x2}' -f $_ }))
                if ($hex -ne $item.sha256_hex) {
                    Write-Error "Checksum mismatch for '$($item.relative_path)'! Expected: $($item.sha256_hex), Got: $hex"
                    exit 1
                }
            }
            finally {
                $fs.Dispose()
            }
        }
    }
    finally {
        $sha.Dispose()
    }
    Write-Host "    Manifest checksums verified successfully."
}

# 2. Check Prerequisites
Write-Host "--> Checking runtime prerequisites..."
# Check .NET 10 runtime
$hasNet10 = $false
try {
    $runtimes = dotnet --list-runtimes 2>$null
    if ($runtimes -match "Microsoft\.NETCore\.App 10\.") {
        $hasNet10 = $true
        Write-Host "    .NET 10 Runtime detected."
    }
}
catch {
    Write-Warning "Could not query dotnet CLI. Make sure .NET 10 runtime is installed."
}

if (-not $hasNet10) {
    Write-Warning ".NET 10 runtime (Microsoft.NETCore.App 10.x) was not detected. AutoCAD plugin requires .NET 10."
}

# Check AutoCAD installation
$acadDetected = $false
$acadPaths = @(
    "D:\Autocad\AutoCAD 2027\acad.exe",
    "C:\Program Files\Autodesk\AutoCAD 2027\acad.exe",
    "C:\Program Files\Autodesk\AutoCAD 2026\acad.exe",
    "C:\Program Files\Autodesk\AutoCAD 2025\acad.exe"
)
foreach ($ap in $acadPaths) {
    if (Test-Path $ap) {
        $acadDetected = $true
        Write-Host "    AutoCAD executable detected: $ap"
        break
    }
}
if (-not $acadDetected) {
    Write-Warning "No standard AutoCAD executable was detected on disk. Plugin can still be installed for autoloader discovery."
}

# 3. Determine Target Destination
$TargetPluginsRoot = ""
if ($InstallScope -eq "CurrentUser") {
    $TargetPluginsRoot = Join-Path $env:APPDATA "Autodesk\ApplicationPlugins"
} else {
    $TargetPluginsRoot = Join-Path $env:ProgramFiles "Autodesk\ApplicationPlugins"
}

$DestinationBundle = Join-Path $TargetPluginsRoot "CEMP.AutoCad.bundle"
Write-Host "--> Target destination: $DestinationBundle"

# 4. Handle Existing Installation
if (Test-Path $DestinationBundle) {
    if ($DryRun) {
        Write-Host "    [DryRun] Existing bundle detected at '$DestinationBundle'."
        if (-not $Force) {
            Write-Host "    [DryRun] Overwrite would require -Force."
        } else {
            Write-Host "    [DryRun] Would backup and replace existing bundle."
        }
        exit 0
    }

    if (-not $Force) {
        Write-Warning "Existing installation detected at '$DestinationBundle'. Use -Force to upgrade/overwrite."
        exit 2
    }

    if ([string]::IsNullOrWhiteSpace($BackupDir)) {
        $BackupDir = Join-Path $TargetPluginsRoot "CEMP.AutoCad.bundle.bak_$(Get-Date -Format 'yyyyMMdd_HHmmss')"
    }

    if ($DryRun) {
        Write-Host "    [DryRun] Would backup existing bundle to '$BackupDir'"
        Write-Host "    [DryRun] Would replace bundle with source '$BundleSourcePath'"
        exit 0
    }

    Write-Host "--> Backing up existing bundle to '$BackupDir'..."
    Move-Item $DestinationBundle $BackupDir -Force
}

if ($DryRun) {
    Write-Host "    [DryRun] Would create target directory '$TargetPluginsRoot' if missing"
    Write-Host "    [DryRun] Would copy bundle to '$DestinationBundle'"
    exit 0
}

# 5. Perform Installation
Write-Host "--> Installing CEMP AutoCAD Bundle..."
if (-not (Test-Path $TargetPluginsRoot)) {
    New-Item -ItemType Directory -Path $TargetPluginsRoot -Force | Out-Null
}

Copy-Item $BundleSourcePath $DestinationBundle -Recurse -Force

Write-Host "==> Installation succeeded!"
Write-Host "    Installed to: $DestinationBundle"
Write-Host "    To enable automatic loading in AutoCAD, launch AutoCAD 2027 and confirm the CEMP plugin loads."
exit 0
