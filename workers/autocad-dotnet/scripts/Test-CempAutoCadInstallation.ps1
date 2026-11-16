# Test-CempAutoCadInstallation.ps1
# Diagnostics and verification script for CEMP AutoCAD Native Integration installation.
[CmdletBinding()]
param (
    [ValidateSet("CurrentUser", "AllUsers", "AutoDetect")]
    [string]$InstallScope = "AutoDetect"
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

Write-Host "==> Testing CEMP AutoCAD Integration Installation..."

$TargetPaths = [System.Collections.Generic.List[string]]::new()
if ($InstallScope -eq "CurrentUser" -or $InstallScope -eq "AutoDetect") {
    $TargetPaths.Add((Join-Path $env:APPDATA "Autodesk\ApplicationPlugins\CEMP.AutoCad.bundle"))
}
if ($InstallScope -eq "AllUsers" -or $InstallScope -eq "AutoDetect") {
    $TargetPaths.Add((Join-Path $env:ProgramFiles "Autodesk\ApplicationPlugins\CEMP.AutoCad.bundle"))
}

$report = [pscustomobject]@{
    Installed = $false
    BundlePath = $null
    Version = $null
    ProductCode = $null
    AssembliesValid = $false
    ManifestValid = $false
    RuntimeCompatible = $false
    Discoverable = $false
    ActiveProcesses = @()
    ActiveInstancesCount = 0
    Diagnostics = [System.Collections.Generic.List[string]]::new()
}

# 1. Locate Bundle
foreach ($p in $TargetPaths) {
    if (Test-Path $p) {
        $report.Installed = $true
        $report.BundlePath = $p
        $report.Discoverable = $true
        $report.Diagnostics.Add("Bundle located at '$p'")
        break
    }
}

if (-not $report.Installed) {
    $report.Diagnostics.Add("CEMP.AutoCad.bundle not found in inspected ApplicationPlugins scopes.")
} else {
    # 2. Inspect PackageContents.xml
    $pkgXmlPath = Join-Path $report.BundlePath "PackageContents.xml"
    if (Test-Path $pkgXmlPath) {
        try {
            [xml]$pkgXml = Get-Content $pkgXmlPath -Raw
            $report.Version = $pkgXml.ApplicationPackage.AppVersion
            $report.ProductCode = $pkgXml.ApplicationPackage.ProductCode
            if ($report.ProductCode -eq "{7C39D64D-1D9E-464B-AD7E-2D04A95B1027}") {
                $report.Diagnostics.Add("PackageContents.xml valid with CEMP ProductCode.")
            } else {
                $report.Diagnostics.Add("Warning: ProductCode mismatch ($($report.ProductCode)).")
            }
        }
        catch {
            $report.Diagnostics.Add("Error parsing PackageContents.xml: $_")
        }
    } else {
        $report.Diagnostics.Add("Error: PackageContents.xml missing from bundle directory.")
    }

    # 3. Inspect Required Assemblies
    $contentsWin64 = Join-Path $report.BundlePath "Contents\Win64"
    $reqDlls = @("Cemp.AutoCad.Plugin.dll", "Cemp.AutoCad.Core.dll", "Cemp.AutoCad.Contracts.dll")
    $allPresent = $true
    foreach ($dll in $reqDlls) {
        $dllPath = Join-Path $contentsWin64 $dll
        if (-not (Test-Path $dllPath)) {
            $allPresent = $false
            $report.Diagnostics.Add("Missing assembly: '$dll'")
        }
    }
    $report.AssembliesValid = $allPresent
    if ($allPresent) {
        $report.Diagnostics.Add("All required CEMP assemblies present in Contents\Win64.")
    }

    # 4. Verify Manifest if present
    $manifestPath = Join-Path $report.BundlePath "package-manifest.json"
    if (Test-Path $manifestPath) {
        try {
            $manifest = Get-Content $manifestPath -Raw | ConvertFrom-Json
            $sha = [System.Security.Cryptography.SHA256]::Create()
            $mValid = $true
            try {
                foreach ($item in $manifest.files) {
                    $fPath = Join-Path $report.BundlePath ($item.relative_path -replace '/', '\')
                    if (-not (Test-Path $fPath)) {
                        $mValid = $false
                        $report.Diagnostics.Add("Manifest file missing: $($item.relative_path)")
                        break
                    }
                    $fs = [System.IO.File]::OpenRead($fPath)
                    try {
                        $hex = (-join ($sha.ComputeHash($fs) | ForEach-Object { '{0:x2}' -f $_ }))
                        if ($hex -ne $item.sha256_hex) {
                            $mValid = $false
                            $report.Diagnostics.Add("Manifest checksum mismatch for: $($item.relative_path)")
                            break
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
            $report.ManifestValid = $mValid
            if ($mValid) {
                $report.Diagnostics.Add("Package manifest and all file SHA-256 checksums verified.")
            }
        }
        catch {
            $report.Diagnostics.Add("Failed to verify manifest: $_")
        }
    }
}

# 5. Check .NET 10 Runtime
try {
    $runtimes = dotnet --list-runtimes 2>$null
    if ($runtimes -match "Microsoft\.NETCore\.App 10\.") {
        $report.RuntimeCompatible = $true
        $report.Diagnostics.Add(".NET 10 Runtime available.")
    } else {
        $report.Diagnostics.Add("Warning: .NET 10 Runtime (Microsoft.NETCore.App 10.x) not detected.")
    }
}
catch {
    $report.Diagnostics.Add("Could not execute 'dotnet --list-runtimes'.")
}

# 6. Check Running AutoCAD Processes
$acadProcs = @(Get-Process -Name "acad", "accoreconsole" -ErrorAction SilentlyContinue)
if ($acadProcs.Count -gt 0) {
    foreach ($p in $acadProcs) {
        $report.ActiveProcesses += [pscustomobject]@{
            ProcessName = $p.ProcessName
            Id = $p.Id
            StartTime = $p.StartTime
        }
    }
    $report.Diagnostics.Add("Active AutoCAD process(es) detected: $($acadProcs.Count)")
} else {
    $report.Diagnostics.Add("No active AutoCAD process running.")
}

# 7. Check Instance Discovery Directory
$instanceDir = $env:CEMP_AUTOCAD_INSTANCE_DIR
if ([string]::IsNullOrWhiteSpace($instanceDir)) {
    $instanceDir = Join-Path $env:LOCALAPPDATA "cemp\autocad\instances"
}
try {
    if (Test-Path $instanceDir -ErrorAction SilentlyContinue) {
        $records = @(Get-ChildItem -Path $instanceDir -Filter "*.json" -ErrorAction SilentlyContinue)
        if ($records.Count -gt 0) {
            $report.ActiveInstancesCount = $records.Count
            $report.Diagnostics.Add("Instance discovery directory has $($records.Count) instance record(s).")
        }
    }
} catch {
    # Ignore restricted sandbox permissions
}

Write-Host "==> Verification Summary:"
Write-Host "    Installed:          $($report.Installed)"
Write-Host "    Bundle Path:        $($report.BundlePath)"
Write-Host "    Version:            $($report.Version)"
Write-Host "    Assemblies Valid:   $($report.AssembliesValid)"
Write-Host "    Manifest Valid:     $($report.ManifestValid)"
Write-Host "    Runtime Compatible: $($report.RuntimeCompatible)"
Write-Host "    Active Procs:       $($report.ActiveProcesses.Count)"
Write-Host "    Active Instances:   $($report.ActiveInstancesCount)"

return $report
