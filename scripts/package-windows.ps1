# Build and stage the native Windows release of L.A.R.P.Y.
# Usage (PowerShell):
#   powershell -ExecutionPolicy Bypass -File scripts\package-windows.ps1
# Requires Rust/Cargo. Installer creation additionally requires Inno Setup 6 (ISCC.exe).
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

cargo build --release -p larpy-app --bin larpy
if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed" }

$stage = Join-Path $root "dist\stage"
New-Item -ItemType Directory -Force -Path $stage | Out-Null
Copy-Item "target\release\larpy.exe" (Join-Path $stage "larpy.exe") -Force
Copy-Item "assets\icon.ico" (Join-Path $stage "icon.ico") -Force
Copy-Item "README.md" (Join-Path $stage "README.md") -Force

$iscc = Get-Command "ISCC.exe" -ErrorAction SilentlyContinue
if (-not $iscc) {
    $candidates = @(
        "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
        "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
    )
    foreach ($candidate in $candidates) {
        if (Test-Path $candidate) { $iscc = Get-Item $candidate; break }
    }
}
if ($iscc) {
    & $iscc.Source "packaging\larpy.iss"
    if ($LASTEXITCODE -ne 0) { throw "Inno Setup failed" }
    Write-Host "Installer created under dist\."
} else {
    Write-Host "Staged native executable at $stage\larpy.exe"
    Write-Host "Install Inno Setup 6 and rerun to build the installer (packaging\larpy.iss)."
}
