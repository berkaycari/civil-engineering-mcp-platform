# Uninstall-CempAutoCad.ps1
# Safe, idempotent uninstaller for CEMP AutoCAD Native Integration bundle.
[CmdletBinding(SupportsShouldProcess = $true)]
param (
    [ValidateSet("CurrentUser", "AllUsers", "AutoDetect")]
    [string]$InstallScope = "AutoDetect",
    [switch]$DryRun
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

Write-Host "==> CEMP AutoCAD Integration Uninstaller"
Write-Host "    Scope:  $InstallScope"
Write-Host "    DryRun: $DryRun"

$TargetPaths = [System.Collections.Generic.List[string]]::new()
if ($InstallScope -eq "CurrentUser" -or $InstallScope -eq "AutoDetect") {
    $TargetPaths.Add((Join-Path $env:APPDATA "Autodesk\ApplicationPlugins\CEMP.AutoCad.bundle"))
}
if ($InstallScope -eq "AllUsers" -or $InstallScope -eq "AutoDetect") {
    $TargetPaths.Add((Join-Path $env:ProgramFiles "Autodesk\ApplicationPlugins\CEMP.AutoCad.bundle"))
}

$foundAny = $false

foreach ($bundlePath in $TargetPaths) {
    if (-not (Test-Path $bundlePath)) {
        continue
    }

    $foundAny = $true
    Write-Host "--> Inspecting bundle at: $bundlePath"

    # Verify ownership before deletion
    $pkgXmlPath = Join-Path $bundlePath "PackageContents.xml"
    if (-not (Test-Path $pkgXmlPath)) {
        Write-Warning "Directory '$bundlePath' does not contain PackageContents.xml; skipping to prevent deleting unrelated directory."
        continue
    }

    try {
        [xml]$pkgXml = Get-Content $pkgXmlPath -Raw
        if ($pkgXml.ApplicationPackage.ProductCode -ne "{7C39D64D-1D9E-464B-AD7E-2D04A95B1027}") {
            Write-Warning "Directory '$bundlePath' has non-CEMP ProductCode '$($pkgXml.ApplicationPackage.ProductCode)'; skipping."
            continue
        }
    }
    catch {
        Write-Warning "Failed to parse PackageContents.xml in '$bundlePath'; skipping deletion for safety."
        continue
    }

    if ($DryRun) {
        Write-Host "    [DryRun] Would remove CEMP bundle at: $bundlePath"
        continue
    }

    Write-Host "--> Removing CEMP bundle at: $bundlePath..."
    Remove-Item $bundlePath -Recurse -Force
    Write-Host "    Removed successfully."
}

if (-not $foundAny) {
    Write-Host "--> No CEMP AutoCAD bundle found in target scopes. Nothing to uninstall."
}

Write-Host "==> Uninstallation completed cleanly."
exit 0
