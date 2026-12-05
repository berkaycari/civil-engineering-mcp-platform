# Packages CEMP Desktop and bundled CEMP runtime/worker assets for Windows (NSIS/MSI).
param(
    [string]$Bundles = "nsis,msi",
    [switch]$SkipDotNetWorkers,
    [switch]$SkipValidation,
    [switch]$IncludeReleaseTest,
    [string]$SignThumbprint = $env:CEMP_CODESIGN_THUMBPRINT,
    [string]$SignPfxPath = $env:CEMP_CODESIGN_PFX_PATH,
    [SecureString]$SignPfxPassword = $(if (-not [string]::IsNullOrEmpty($env:CEMP_CODESIGN_PFX_PASSWORD)) {
        ConvertTo-SecureString -String $env:CEMP_CODESIGN_PFX_PASSWORD -AsPlainText -Force
    }),
    [string]$TimestampUrl = $(if ($env:CEMP_CODESIGN_TIMESTAMP_URL) { $env:CEMP_CODESIGN_TIMESTAMP_URL } else { "http://timestamp.digicert.com" }),
    [switch]$RequireAuthenticode
)

$ErrorActionPreference = "Stop"

$RepoRoot = Split-Path -Parent $PSScriptRoot
$DesktopDir = Join-Path $RepoRoot "apps\cemp-desktop"

function Find-SignTool {
    $cmd = Get-Command signtool.exe -ErrorAction SilentlyContinue
    if ($null -ne $cmd) { return $cmd.Source }
    $kits = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" -ErrorAction SilentlyContinue |
        Sort-Object FullName -Descending |
        Select-Object -First 1
    if ($null -ne $kits) { return $kits.FullName }
    return $null
}

function Invoke-AuthenticodeSign {
    param(
        [string]$SignToolExe,
        [string[]]$Files,
        [string]$Thumbprint,
        [string]$PfxPath,
        [SecureString]$PfxPassword,
        [string]$TsaUrl
    )
    foreach ($f in $Files) {
        if (-not (Test-Path $f)) { continue }
        $signArgs = @("sign", "/fd", "SHA256", "/tr", $TsaUrl, "/td", "SHA256")
        if (-not [string]::IsNullOrWhiteSpace($Thumbprint)) {
            $signArgs += @("/sha1", $Thumbprint)
        } elseif (-not [string]::IsNullOrWhiteSpace($PfxPath)) {
            $signArgs += @("/f", $PfxPath)
            if ($null -ne $PfxPassword -and $PfxPassword.Length -gt 0) {
                # SignTool's /p option requires a plaintext process argument.
                $signArgs += @("/p", [PSCredential]::new("signing", $PfxPassword).GetNetworkCredential().Password)
            }
        }
        $signArgs += $f
        try {
            & $SignToolExe @signArgs
            if ($LASTEXITCODE -ne 0) { throw "signtool failed for $f" }
        } finally {
            $signArgs = $null
        }
        $sig = Get-AuthenticodeSignature -FilePath $f
        if ($sig.Status -ne "Valid") {
            throw "Authenticode signature verification failed for ${f}: $($sig.Status) ($($sig.StatusMessage))"
        }
        Write-Host "[cemp-desktop] Verified Authenticode signature: $f (Issuer: $($sig.SignerCertificate.Subject))" -ForegroundColor Green
    }
}

$HasSigningIdentity = (-not [string]::IsNullOrWhiteSpace($SignThumbprint)) -or (-not [string]::IsNullOrWhiteSpace($SignPfxPath))
if ($RequireAuthenticode -and -not $HasSigningIdentity) {
    throw "BLOCKED_SIGNING_IDENTITY_MISSING: -RequireAuthenticode was specified without SignThumbprint or SignPfxPath."
}
$SignToolExe = if ($HasSigningIdentity) { Find-SignTool } else { $null }
if ($HasSigningIdentity -and $null -eq $SignToolExe) {
    throw "signtool.exe not found on PATH or Windows Kits 10 SDK."
}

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
        if (-not $SkipDotNetWorkers) {
            Write-Host "[cemp-desktop] Staging runtime binaries & workers before optional payload signing..."
            node scripts/stage-runtime.mjs
            if ($LASTEXITCODE -ne 0) { throw "stage-runtime.mjs failed" }
        }
        if ($HasSigningIdentity) {
            $stagedFiles = Get-ChildItem -Path (Join-Path $DesktopDir "src-tauri\staged") -Recurse -Include "cemp-*.exe","Cemp.*.exe","Cemp.*.dll" -ErrorAction SilentlyContinue |
                Select-Object -ExpandProperty FullName
            if ($stagedFiles.Count -gt 0) {
                Write-Host "[cemp-desktop] Signing $($stagedFiles.Count) first-party staged Windows binaries..."
                Invoke-AuthenticodeSign -SignToolExe $SignToolExe -Files $stagedFiles -Thumbprint $SignThumbprint -PfxPath $SignPfxPath -PfxPassword $SignPfxPassword -TsaUrl $TimestampUrl
            }
        } else {
            Write-Host "[cemp-desktop] BLOCKED_SIGNING_IDENTITY_MISSING: building unsigned internal release candidate (no Authenticode cert configured)." -ForegroundColor Yellow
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

        $bundleRoot = Join-Path $DesktopDir "src-tauri\target\release\bundle"
        if (Test-Path $bundleRoot) {
            $installers = Get-ChildItem -Path $bundleRoot -Recurse -Include "*setup.exe","*.msi" -ErrorAction SilentlyContinue |
                Select-Object -ExpandProperty FullName
            if ($HasSigningIdentity -and $installers.Count -gt 0) {
                Write-Host "[cemp-desktop] Signing $($installers.Count) final Windows installer package(s)..."
                Invoke-AuthenticodeSign -SignToolExe $SignToolExe -Files $installers -Thumbprint $SignThumbprint -PfxPath $SignPfxPath -PfxPassword $SignPfxPassword -TsaUrl $TimestampUrl
            }
            foreach ($subDir in (Get-ChildItem -Path $bundleRoot -Directory -ErrorAction SilentlyContinue)) {
                $artifacts = Get-ChildItem -Path $subDir.FullName -File | Where-Object { $_.Name -ne "SHA256SUMS.txt" }
                if ($artifacts.Count -gt 0) {
                    $lines = foreach ($art in $artifacts) {
                        $hash = (Get-FileHash -Path $art.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
                        "$hash  $($art.Name)"
                    }
                    $shaFile = Join-Path $subDir.FullName "SHA256SUMS.txt"
                    $lines | Set-Content -Path $shaFile -Encoding UTF8
                    Write-Host "[cemp-desktop] Wrote SHA-256 manifest: $shaFile" -ForegroundColor Cyan
                }
            }
        }
    }
    finally {
        Pop-Location
    }
}
finally {
    Pop-Location
}
