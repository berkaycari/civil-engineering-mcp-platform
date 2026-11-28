# Packages CEMP Desktop and bundled CEMP runtime/worker assets for Windows (NSIS/MSI).
param(
    [string]$Bundles = "nsis,msi",
    [switch]$SkipDotNetWorkers,
    [switch]$SkipValidation,
    [switch]$IncludeReleaseTest
)

$ErrorActionPreference = "Stop"

$RepoRoot = Split-Path -Parent $PSScriptRoot
$DesktopDir = Join-Path $RepoRoot "apps\cemp-desktop"

Push-Location $RepoRoot
try {
    if (-not $SkipValidation) {
        $validateScript = Join-Path $PSScriptRoot "Validate-CempRelease.ps1"
        $validateArgs = @{}
        if ($SkipDotNetWorkers) { $validateArgs.SkipDotNet = $true }
        if ($IncludeReleaseTest) { $validateArgs.IncludeReleaseTest = $true }
        Write-Host "[cemp-desktop] Running local release validation gate before packaging..."
        & $validateScript @validateArgs
        if ($LASTEXITCODE -ne 0) { throw "Release validation gate failed" }
    }
    if (-not $SkipDotNetWorkers) {
        $dotnetCmd = Get-Command dotnet -ErrorAction SilentlyContinue
        if ($null -ne $dotnetCmd) {
            $acadSln = Join-Path $RepoRoot "workers\autocad-dotnet\Cemp.AutoCad.sln"
            if (Test-Path $acadSln) {
                Write-Host "[cemp-desktop] Building C# AutoCAD worker (Release)..."
                dotnet build $acadSln -c Release -m:1 --disable-build-servers
                if ($LASTEXITCODE -ne 0) { throw "AutoCAD worker build failed" }
            }
            $sapSln = Join-Path $RepoRoot "workers\sap2000-dotnet\Cemp.Sap2000.sln"
            if (Test-Path $sapSln) {
                Write-Host "[cemp-desktop] Building C# SAP2000 worker (Release)..."
                dotnet build $sapSln -c Release -m:1 --disable-build-servers
                if ($LASTEXITCODE -ne 0) { throw "SAP2000 worker build failed" }
            }
        } else {
            Write-Host "[cemp-desktop] dotnet SDK not found; skipping .NET worker build."
        }
    }

    Push-Location $DesktopDir
    try {
        if (-not (Test-Path "node_modules")) {
            Write-Host "[cemp-desktop] Installing frontend dependencies..."
            npm install
            if ($LASTEXITCODE -ne 0) { throw "npm install failed" }
        }
        Write-Host "[cemp-desktop] Running Tauri build (bundles: $Bundles)..."
        if ([string]::IsNullOrWhiteSpace($env:TAURI_SIGNING_PRIVATE_KEY)) {
            Write-Host "[cemp-desktop] TAURI_SIGNING_PRIVATE_KEY not set; disabling updater signature artifacts for local build."
            $tempCfg = [System.IO.Path]::Combine([System.IO.Path]::GetTempPath(), "cemp-tauri-local-$([guid]::NewGuid().ToString('N')).json")
            '{"bundle":{"createUpdaterArtifacts":false}}' | Set-Content -Path $tempCfg -Encoding UTF8
            try {
                npx tauri build --bundles $Bundles --config $tempCfg
            }
            finally {
                Remove-Item -Path $tempCfg -Force -ErrorAction SilentlyContinue
            }
        }
        else {
            npx tauri build --bundles $Bundles
        }
        if ($LASTEXITCODE -ne 0) { throw "tauri build failed" }
    }
    finally {
        Pop-Location
    }
}
finally {
    Pop-Location
}
