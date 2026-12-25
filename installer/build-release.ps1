[CmdletBinding()]
param(
    [string]$Python = ""
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
$CanonicalRoot = [System.IO.Path]::GetFullPath("D:\Jeff_App\iPhoneManager").TrimEnd('\')
$ResolvedRoot = [System.IO.Path]::GetFullPath($Root).TrimEnd('\')
if (-not [string]::Equals($ResolvedRoot, $CanonicalRoot, [System.StringComparison]::OrdinalIgnoreCase)) {
    throw "OpenPhoneDesk must be built from $CanonicalRoot on both computers. Current path: $ResolvedRoot"
}

$env:LLVM_MINGW_HOME = Join-Path $Root "build\toolchain\llvm-mingw-20261215-ucrt-x86_64"
if (-not (Test-Path -LiteralPath $env:LLVM_MINGW_HOME -PathType Container)) {
    throw "The pinned LLVM-MinGW toolchain is missing at $env:LLVM_MINGW_HOME"
}

if (-not $Python) {
    $PythonLauncher = Get-Command py -ErrorAction SilentlyContinue
    if ($PythonLauncher) {
        $Python = (& $PythonLauncher.Source -3.13 -c "import sys; print(sys.executable)" 2>$null)
        if ($LASTEXITCODE -eq 0 -and $Python) { $Python = $Python.Trim() } else { $Python = "" }
    }
    if (-not $Python) {
        $PythonCommand = Get-Command python -ErrorAction SilentlyContinue
        if ($PythonCommand) { $Python = $PythonCommand.Source }
    }
}
if (-not $Python) { throw "Python 3.13 x64 is required to build OpenPhoneDesk" }
$PythonVersion = (& $Python -c "import sys; print(f'{sys.version_info.major}.{sys.version_info.minor}')").Trim()
if ($LASTEXITCODE -ne 0 -or $PythonVersion -ne "3.13") {
    throw "The unified build requires Python 3.13; found $PythonVersion at $Python"
}

& (Join-Path $Root "native-music\scripts\build-rustunes-windows.ps1")
if ($LASTEXITCODE -ne 0) { throw "Rust music backends failed to build" }

if ($Python) {
    & (Join-Path $PSScriptRoot "build-desktop.ps1") -Python $Python -OutputFolder "OpenPhoneDesk"
} else {
    & (Join-Path $PSScriptRoot "build-desktop.ps1") -OutputFolder "OpenPhoneDesk"
}
if ($LASTEXITCODE -ne 0) { throw "Desktop package failed to build" }

$OutputDir = Join-Path $Root "dist\OpenPhoneDesk"
$VersionText = Get-Content (Join-Path $Root "app\__init__.py") -Raw
if ($VersionText -notmatch '__version__\s*=\s*"([0-9]+(?:\.[0-9]+){1,3})"') {
    throw "APP version not found in app\__init__.py"
}
$Version = $Matches[1]
$PortableZip = Join-Path $Root "dist\OpenPhoneDesk-$Version-win-x64-portable.zip"
$VenvPython = Join-Path $Root "build\desktop-venv\Scripts\python.exe"
& $VenvPython (Join-Path $PSScriptRoot "package-portable.py") $OutputDir $PortableZip
if ($LASTEXITCODE -ne 0) { throw "Portable ZIP creation or CRC verification failed" }

Write-Host "Canonical output: $OutputDir" -ForegroundColor Green
Write-Host "Portable ZIP: $PortableZip" -ForegroundColor Green
