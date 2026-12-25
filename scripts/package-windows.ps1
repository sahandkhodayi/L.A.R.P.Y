# Build a portable native Windows distribution of L.A.R.P.Y.
# The build machine needs Python; people running the packaged app do not.
# Usage: powershell -ExecutionPolicy Bypass -File scripts\package-windows.ps1
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

if (-not (Get-Command python -ErrorAction SilentlyContinue)) {
    throw "Python 3.11+ is required only to build the Windows package."
}

python -m pip install --upgrade pip
if ($LASTEXITCODE -ne 0) { throw "pip upgrade failed" }
python -m pip install -e ".[desktop-build]"
if ($LASTEXITCODE -ne 0) { throw "L.A.R.P.Y. build dependencies failed to install" }

$dist = Join-Path $root "dist"
$build = Join-Path $root "build"
$stage = Join-Path $dist "LARPY"
Remove-Item $stage -Recurse -Force -ErrorAction SilentlyContinue
Remove-Item $build -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path $dist | Out-Null

python -m PyInstaller --noconfirm --clean --windowed --onedir --name LARPY --icon "assets\icon.ico" --add-data "assets;assets" --collect-all PySide6 --collect-all shiboken6 --collect-all PIL "scripts\larpy_windows.py"
if ($LASTEXITCODE -ne 0) { throw "PyInstaller failed to create the Windows application" }

Copy-Item "README.md" (Join-Path $stage "README.txt") -Force
$archive = Join-Path $dist "LARPY-windows-x64.zip"
Remove-Item $archive -Force -ErrorAction SilentlyContinue
Compress-Archive -Path (Join-Path $stage "*") -DestinationPath $archive -CompressionLevel Optimal
if (-not (Test-Path (Join-Path $stage "LARPY.exe"))) {
    throw "Packaged executable was not found."
}
Write-Host "Portable app: $stage\LARPY.exe"
Write-Host "Portable archive: $archive"
Write-Host "End users do not need Python, Rust, Cargo, or a WebView runtime."
