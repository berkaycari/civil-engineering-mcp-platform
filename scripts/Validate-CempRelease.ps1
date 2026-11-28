<#
.SYNOPSIS
    Local CEMP release validation gate (mirrors CI checks offline without GitHub Actions minutes).
.DESCRIPTION
    Runs:
    1. git diff --check
    2. Offline Python RFEM & M8 Python runtime unit tests
    3. C# AutoCAD and SAP2000 worker Release builds + contract unit tests (Windows)
    4. Rust fmt check, workspace check, all-targets test suite, and clippy (-D warnings)
    5. Optional Rust --release full test suite (-IncludeReleaseTest)
    6. CEMP Desktop Rust tests, Vitest UI tests, and TypeScript/Vite production build
#>
param(
    [switch]$IncludeReleaseTest,
    [switch]$SkipDesktop,
    [switch]$SkipPython,
    [switch]$SkipDotNet
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot

function Invoke-Step {
    param(
        [string]$Label,
        [scriptblock]$Action
    )
    Write-Host "`n=== [cemp-validate] $Label ===" -ForegroundColor Cyan
    & $Action
    if ($LASTEXITCODE -ne 0) {
        throw "Validation step failed ($Label) with exit code $LASTEXITCODE"
    }
}

Push-Location $RepoRoot
try {
    Invoke-Step "Git diff whitespace check" {
        git diff --check
    }

    if (-not $SkipPython) {
        $VenvPython = Join-Path $RepoRoot "workers\python-runtime\.venv\Scripts\python.exe"
        $PythonExe = $null
        if (Test-Path $VenvPython) {
            $PythonExe = $VenvPython
        }
        else {
            foreach ($cand in @("python.exe", "python3.exe")) {
                $cmd = Get-Command $cand -ErrorAction SilentlyContinue
                if ($null -ne $cmd -and $cmd.Source -notlike "*\WindowsApps\*") {
                    $PythonExe = $cmd.Source
                    break
                }
            }
            if ($null -eq $PythonExe) {
                $pyCmd = Get-Command py -ErrorAction SilentlyContinue
                if ($null -ne $pyCmd) {
                    $resolved = & $pyCmd.Source -3 -c "import sys; print(sys.executable)" 2>$null
                    if ($LASTEXITCODE -eq 0 -and -not [string]::IsNullOrWhiteSpace($resolved)) {
                        $PythonExe = $resolved.Trim()
                    }
                }
            }
        }
        if ([string]::IsNullOrWhiteSpace($PythonExe)) {
            throw "python executable not found (pass -SkipPython only for partial validation)"
        }
        Write-Host "[cemp-validate] Using Python interpreter: $PythonExe" -ForegroundColor DarkGray
        Invoke-Step "Python RFEM offline worker unit tests" {
            & $PythonExe -m unittest discover -s workers/rfem-python/tests -p "test_worker.py" -v
        }
        Invoke-Step "Python RFEM diagnostic CLI smoke check" {
            & $PythonExe -c "import json, subprocess, sys; p = subprocess.run([sys.executable, 'workers/rfem-python/scripts/diagnose_rfem.py', '--json'], capture_output=True, text=True); json.loads(p.stdout); sys.exit(0 if p.returncode in (0, 1, 2) else 1)"
        }
        Invoke-Step "M8 Python worker probe and zero-dependency core tests" {
            & $PythonExe -I workers/python-runtime/cemp_python_worker/probe.py
            if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
            & $PythonExe -m unittest discover -s workers/python-runtime/tests -p "test_*.py" -v
        }
    }

    if ($IsWindows -or $env:OS -eq "Windows_NT") {
        if (-not $SkipDotNet) {
            $dotnetCmd = Get-Command dotnet -ErrorAction SilentlyContinue
            if ($null -eq $dotnetCmd) {
                throw "dotnet SDK not found on PATH"
            }
            Invoke-Step "C# AutoCAD worker Release build & unit tests" {
                dotnet build workers/autocad-dotnet/Cemp.AutoCad.sln -c Release -m:1 --disable-build-servers
                if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
                & "$RepoRoot\workers\autocad-dotnet\tests\Cemp.AutoCad.Tests\bin\Release\net10.0\Cemp.AutoCad.Tests.exe"
            }
            Invoke-Step "C# SAP2000 worker Release build & unit tests" {
                dotnet build workers/sap2000-dotnet/Cemp.Sap2000.sln -c Release -m:1 --disable-build-servers
                if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
                & "$RepoRoot\workers\sap2000-dotnet\tests\Cemp.Sap2000.Tests\bin\Release\net10.0\Cemp.Sap2000.Tests.exe"
            }
        }
    }

    Invoke-Step "Rust formatting check (cargo fmt --check)" {
        cargo fmt --check
    }
    Invoke-Step "Rust workspace compile check (cargo check --workspace --all-targets)" {
        cargo check --workspace --all-targets
    }
    Invoke-Step "Rust catalog/router parity & schema validation" {
        cargo test -p cemp-mcp --test catalog_discovery_profiles_test --test m11_cross_app_workflow_test
    }
    if ($IsWindows -or $env:OS -eq "Windows_NT") {
        Invoke-Step "Rust Windows junction containment test" {
            cargo test -p cemp-project --test manifest_test test_junction_escape_rejected -- --exact --nocapture
        }
    }
    Invoke-Step "Rust workspace tests (cargo test --workspace --all-targets)" {
        cargo test --workspace --all-targets
    }
    Invoke-Step "Rust clippy strict check (cargo clippy --workspace --all-targets -- -D warnings)" {
        cargo clippy --workspace --all-targets -- -D warnings
    }

    if ($IncludeReleaseTest) {
        Invoke-Step "Rust workspace release tests (cargo test --workspace --release)" {
            cargo test --workspace --release
        }
    }

    if (-not $SkipDesktop) {
        Invoke-Step "CEMP MCP binary debug build for Desktop tests" {
            cargo build -p cemp-mcp --bin cemp-mcp
        }
        Invoke-Step "CEMP Desktop Rust tests" {
            cargo test --manifest-path apps\cemp-desktop\src-tauri\Cargo.toml --tests
        }
        Invoke-Step "CEMP Desktop frontend tests and production build" {
            Push-Location apps\cemp-desktop
            try {
                npm test
                if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
                npm run build
            }
            finally {
                Pop-Location
            }
        }
    }

    Write-Host "`n[cemp-validate] All local release validation gates PASSED cleanly." -ForegroundColor Green
}
finally {
    Pop-Location
}
