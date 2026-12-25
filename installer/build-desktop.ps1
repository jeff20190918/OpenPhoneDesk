<#
.SYNOPSIS
  Builds the self-contained Windows desktop application (EXE + support files).

.DESCRIPTION
  Uses PySide6 Qt WebEngine for a standalone desktop window and keeps the existing
  local UI and Python API together so all current screens remain available.
  Final output: dist\OpenPhoneDesk\OpenPhoneDesk.exe

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File installer\build-desktop.ps1
#>
[CmdletBinding()]
param(
    [string]$Python = "",
    [string]$OutputFolder = "OpenPhoneDesk"
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
$Root = Split-Path -Parent $PSScriptRoot
$BuildDir = Join-Path $Root "build"
$VenvDir = Join-Path $BuildDir "desktop-venv"
$StageDir = Join-Path $BuildDir "desktop-stage"
$DistDir = Join-Path $BuildDir "desktop-dist"
$ApplicationName = "OpenPhoneDesk"
$WorkDir = Join-Path $BuildDir "desktop-work-$OutputFolder"
$SpecDir = Join-Path $BuildDir "desktop-spec-$OutputFolder"
$FfmpegVersion = "9.0.2"
$FfmpegBuild = "ffmpeg-$FfmpegVersion-essentials_build"
$FfmpegArchive = Join-Path $BuildDir "$FfmpegBuild.zip"
$FfmpegUrl = "https://github.com/GyanD/codexffmpeg/releases/download/$FfmpegVersion/$FfmpegBuild.zip"
$FfmpegSha256 = "60f467265b1e312373dbcd92200c2618a74850f98d3d078e94296bb3fa2047ba"
$InitPy = Get-Content (Join-Path $Root "app\__init__.py") -Raw
if ($InitPy -notmatch '__version__\s*=\s*"([0-9]+(?:\.[0-9]+){1,3})"') { throw "APP version not found in app\__init__.py" }
$Version = $Matches[1]
$VersionParts = @($Version.Split('.') | ForEach-Object { [int]$_ })
while ($VersionParts.Count -lt 4) { $VersionParts += 0 }
$VersionTuple = "({0})" -f [string]::Join(", ", $VersionParts)
$VersionInfoPath = Join-Path $BuildDir "desktop-version-info-$OutputFolder.txt"
$VersionInfo = @"
VSVersionInfo(
  ffi=FixedFileInfo(filevers=$VersionTuple, prodvers=$VersionTuple, mask=0x3f, flags=0x0, OS=0x4, fileType=0x1, subtype=0x0, date=(0, 0)),
  kids=[
    StringFileInfo([StringTable('040904B0', [
      StringStruct('CompanyName', 'OpenPhoneDesk contributors'),
      StringStruct('FileDescription', 'OpenPhoneDesk'),
      StringStruct('FileVersion', '$Version'),
      StringStruct('InternalName', 'OpenPhoneDesk'),
      StringStruct('OriginalFilename', 'OpenPhoneDesk.exe'),
      StringStruct('ProductName', 'OpenPhoneDesk'),
      StringStruct('ProductVersion', '$Version')
    ])]),
    VarFileInfo([VarStruct('Translation', [1033, 1200])])
  ]
)
"@
Set-Content -LiteralPath $VersionInfoPath -Value $VersionInfo -Encoding ascii
if ($OutputFolder -cne "OpenPhoneDesk") {
    throw "OutputFolder is fixed to OpenPhoneDesk"
}

if (-not $Python) {
    $py = Get-Command py -ErrorAction SilentlyContinue
    if ($py) {
        foreach ($version in @("3.14", "3.13", "3.12")) {
            $candidate = (& py "-$version" -c "import sys; print(sys.executable)" 2>$null)
            if ($LASTEXITCODE -eq 0 -and $candidate) {
                $Python = $candidate.Trim()
                break
            }
        }
    }
    if (-not $Python) {
        $candidate = (Get-Command python -ErrorAction SilentlyContinue)
        if ($candidate) { $Python = $candidate.Source }
    }
}

$pythonVersion = (& $Python -c "import sys; print(f'{sys.version_info.major}.{sys.version_info.minor}')").Trim()
if ([version]$pythonVersion -lt [version]"3.12") {
    throw "Python 3.12 or later is required to package PyAV; found Python $pythonVersion at $Python"
}
$bits = (& $Python -c "import struct; print(struct.calcsize('P')*8)").Trim()
if ($bits -ne "64") { throw "A 64-bit Python is required (got $bits-bit $Python)" }
if (Test-Path $VenvDir) {
    $VenvConfig = Join-Path $VenvDir "pyvenv.cfg"
    $VenvHomeLine = if (Test-Path $VenvConfig) { Get-Content $VenvConfig | Where-Object { $_ -match '^home\s*=\s*(.+)$' } | Select-Object -First 1 }
    $VenvHome = if ($VenvHomeLine -match '^home\s*=\s*(.+)$') { $Matches[1].Trim() }
    $PythonHome = (& $Python -c "import sys; print(sys.base_prefix)").Trim()
    if (-not $VenvHome -or -not (Test-Path (Join-Path $VenvHome "python.exe")) -or
        -not [string]::Equals([System.IO.Path]::GetFullPath($VenvHome).TrimEnd('\'), [System.IO.Path]::GetFullPath($PythonHome).TrimEnd('\'), [System.StringComparison]::OrdinalIgnoreCase)) {
        $ResolvedVenvDir = [System.IO.Path]::GetFullPath($VenvDir).TrimEnd('\') + '\'
        $ResolvedBuildDir = [System.IO.Path]::GetFullPath($BuildDir).TrimEnd('\') + '\'
        if (-not $ResolvedVenvDir.StartsWith($ResolvedBuildDir, [System.StringComparison]::OrdinalIgnoreCase)) {
            throw "Refusing to recreate a virtual environment outside build/: $ResolvedVenvDir"
        }
        Remove-Item -LiteralPath $VenvDir -Recurse -Force
    }
}
if (-not (Test-Path $VenvDir)) { & $Python -m venv $VenvDir }
$VenvPython = Join-Path $VenvDir "Scripts\python.exe"
& $VenvPython -m pip install --disable-pip-version-check --no-input `
    -r (Join-Path $PSScriptRoot "desktop-requirements.txt") `
    -c (Join-Path $PSScriptRoot "constraints.txt")
if ($LASTEXITCODE -ne 0) { throw "Installing desktop build dependencies failed" }

# Stage only the native executables and their notices.
& $Python (Join-Path $Root "scripts\check-binary-privacy.py") (Join-Path $Root "native-music\bin\opendesk-music.exe") (Join-Path $Root "native-music\bin\rustunes.exe")
if ($LASTEXITCODE -ne 0) { throw "音樂執行檔隱私檢查未通過。" }
$ResolvedBuild = [System.IO.Path]::GetFullPath($BuildDir).TrimEnd('\') + '\'
$ResolvedStage = [System.IO.Path]::GetFullPath($StageDir)
if (-not $ResolvedStage.StartsWith($ResolvedBuild, [System.StringComparison]::OrdinalIgnoreCase)) {
    throw "Refusing to recreate a staging folder outside build/: $ResolvedStage"
}
if (Test-Path $StageDir) { Remove-Item -LiteralPath $StageDir -Recurse -Force }
New-Item -ItemType Directory -Force $StageDir | Out-Null
$MusicStage = Join-Path $StageDir "native-music"
New-Item -ItemType Directory -Force (Join-Path $MusicStage "bin") | Out-Null
$PythonNotices = Join-Path $StageDir "THIRD-PARTY-NOTICES-PYTHON.txt"
& $VenvPython (Join-Path $Root "installer\gen_notices.py") `
    (Join-Path $VenvDir "Lib\site-packages") $PythonNotices --desktop
if ($LASTEXITCODE -ne 0) { throw "無法產生 Python 套件授權清單。" }
foreach ($name in @("opendesk-music.exe", "rustunes.exe")) {
    Copy-Item -LiteralPath (Join-Path $Root "native-music\bin\$name") -Destination (Join-Path $MusicStage "bin")
}
Copy-Item -LiteralPath (Join-Path $Root "native-music\THIRD-PARTY-NOTICES.md") -Destination $MusicStage
Copy-Item -LiteralPath (Join-Path $Root "native-music\licenses") -Destination $MusicStage -Recurse
Copy-Item -LiteralPath (Join-Path $Root "native-music\rustunes\LICENSE") -Destination (Join-Path $MusicStage "rustunes-LICENSE")

if (-not (Test-Path -LiteralPath $FfmpegArchive)) {
    Invoke-WebRequest -Uri $FfmpegUrl -OutFile $FfmpegArchive
}
$FfmpegActualSha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $FfmpegArchive).Hash.ToLowerInvariant()
if ($FfmpegActualSha256 -ne $FfmpegSha256) {
    throw "FFmpeg archive SHA-256 mismatch: $FfmpegActualSha256"
}
$FfmpegStage = Join-Path $StageDir "ffmpeg"
Expand-Archive -LiteralPath $FfmpegArchive -DestinationPath $FfmpegStage -Force
$FfmpegBin = Join-Path $FfmpegStage "$FfmpegBuild\bin"
foreach ($name in @("ffmpeg.exe", "ffprobe.exe")) {
    if (-not (Test-Path -LiteralPath (Join-Path $FfmpegBin $name) -PathType Leaf)) {
        throw "FFmpeg archive is missing $name"
    }
}
if (-not (Test-Path -LiteralPath (Join-Path $FfmpegStage "$FfmpegBuild\LICENSE") -PathType Leaf)) {
    throw "FFmpeg archive is missing its license"
}
$FfmpegConfigPath = Join-Path $StageDir "FFMPEG-BUILD-CONFIG.txt"
# Windows PowerShell treats native stderr as an error even when FFmpeg succeeds.
$PreviousErrorAction = $ErrorActionPreference
try {
    $ErrorActionPreference = "Continue"
    & (Join-Path $FfmpegBin "ffmpeg.exe") -buildconf 2>&1 | Set-Content -LiteralPath $FfmpegConfigPath -Encoding utf8
    $FfmpegExitCode = $LASTEXITCODE
} finally {
    $ErrorActionPreference = $PreviousErrorAction
}
if ($FfmpegExitCode -ne 0) { throw "Couldn't record the bundled FFmpeg build configuration" }

$PyInstaller = Join-Path $VenvDir "Scripts\pyinstaller.exe"
$DesktopOut = Join-Path $DistDir $OutputFolder
$ResolvedDesktopOut = [System.IO.Path]::GetFullPath($DesktopOut)
$ResolvedDist = [System.IO.Path]::GetFullPath($DistDir).TrimEnd('\') + '\'
if (-not $ResolvedDesktopOut.StartsWith($ResolvedDist, [System.StringComparison]::OrdinalIgnoreCase)) {
    throw "Refusing to recreate a desktop output outside dist/: $ResolvedDesktopOut"
}
if (Test-Path $DesktopOut) { Remove-Item -LiteralPath $DesktopOut -Recurse -Force }
$Args = @(
    "--noconfirm", "--clean", "--onedir", "--windowed",
    "--name", $OutputFolder,
    "--version-file", $VersionInfoPath,
    "--icon", (Join-Path $Root "installer\app.ico"),
    "--distpath", $DistDir,
    "--workpath", $WorkDir,
    "--specpath", $SpecDir,
    "--add-data", "$(Join-Path $Root 'app\static');app/static",
    "--add-data", "$(Join-Path $Root 'app\locales');app/locales",
    "--add-data", "$(Join-Path $StageDir 'native-music');native-music",
    "--add-data", "$(Join-Path $StageDir 'ffmpeg');ffmpeg",
    "--add-data", "$(Join-Path $Root 'installer\app.ico');.",
    "--add-data", "$(Join-Path $Root 'LICENSE');.",
    "--add-data", "$(Join-Path $Root 'THIRD-PARTY-NOTICES.md');.",
    "--add-data", "$(Join-Path $StageDir 'THIRD-PARTY-NOTICES-PYTHON.txt');.",
    "--add-data", "$(Join-Path $StageDir 'FFMPEG-BUILD-CONFIG.txt');.",
    "--add-data", "$(Join-Path $Root 'docs\OPEN-SOURCE-RELEASE.md');docs",
    "--hidden-import", "pymobiledevice3.__main__",
    "--hidden-import", "pymobiledevice3.cli.restore",
    "--hidden-import", "pymobiledevice3.restore.recovery",
    "--hidden-import", "app.server",
    "--hidden-import", "win32com.shell.shell",
    "--hidden-import", "pythoncom",
    "--copy-metadata", "pyimg4",
    "--collect-all", "pillow_heif",
    "--collect-all", "av",
    "--collect-all", "libusb",
    "--collect-all", "pytun_pmd3",
    (Join-Path $Root "desktop.py")
)
& $PyInstaller @Args
if ($LASTEXITCODE -ne 0) { throw "PyInstaller failed with exit code $LASTEXITCODE" }

foreach ($name in @(
    "USER-GUIDE.zh-TW.md", "USER-GUIDE.en.md",
    "BINARY-SOURCES.zh-TW.md", "BINARY-SOURCES.md"
)) {
    Copy-Item -LiteralPath (Join-Path $Root "docs\$name") -Destination $DesktopOut
}

# Package metadata can contain bytecode with the build machine's source paths.
foreach ($metadata in Get-ChildItem -LiteralPath (Join-Path $DesktopOut "_internal") -Directory -Filter "*.dist-info") {
    $licenseCache = Join-Path $metadata.FullName "licenses\__pycache__"
    if (Test-Path -LiteralPath $licenseCache -PathType Container) {
        foreach ($cacheFile in Get-ChildItem -LiteralPath $licenseCache -File -Filter "*.pyc") {
            Remove-Item -LiteralPath $cacheFile.FullName -Force
        }
    }
}
& $Python (Join-Path $Root "scripts\check-release-privacy.py") $DesktopOut
if ($LASTEXITCODE -ne 0) { throw "桌面發布資料夾隱私檢查未通過。" }

$Exe = Join-Path $DesktopOut "$ApplicationName.exe"
$BuiltExe = Join-Path $DesktopOut "$OutputFolder.exe"
if ($BuiltExe -ne $Exe) { Move-Item -LiteralPath $BuiltExe -Destination $Exe }
if (-not (Test-Path $Exe)) { throw "Desktop executable not found: $Exe" }
Write-Host "Checking packaged desktop startup (device discovery is blocked)"
$Smoke = Start-Process -FilePath $Exe -ArgumentList "--startup-check" `
    -WorkingDirectory $env:TEMP -PassThru -Wait
if ($Smoke.ExitCode -ne 0) { throw "Packaged desktop startup check failed with exit code $($Smoke.ExitCode)" }
$files = Get-ChildItem (Split-Path $Exe) -Recurse -File
$size = ($files | Measure-Object Length -Sum).Sum
Write-Host ("Staged desktop app: {0} ({1:N0} MB, {2} files)" -f $Exe, ($size / 1MB), $files.Count)

$FinalOut = Join-Path $Root "dist\OpenPhoneDesk"
$ResolvedFinalOut = [System.IO.Path]::GetFullPath($FinalOut)
$ResolvedDist = [System.IO.Path]::GetFullPath((Join-Path $Root "dist")).TrimEnd('\') + '\'
if (-not $ResolvedFinalOut.StartsWith($ResolvedDist, [System.StringComparison]::OrdinalIgnoreCase)) {
    throw "Refusing to promote a desktop output outside dist/: $ResolvedFinalOut"
}
$DistParent = Split-Path -Parent $FinalOut
New-Item -ItemType Directory -Force -Path $DistParent | Out-Null
$PreviousOut = Join-Path $DistParent (".OpenPhoneDesk-previous-" + [guid]::NewGuid().ToString("N"))
$TempBackup = Join-Path $DistParent (".OpenPhoneDesk-Temp-" + [guid]::NewGuid().ToString("N"))
$UserDataBackup = Join-Path $DistParent (".OpenPhoneDesk-UserData-" + [guid]::NewGuid().ToString("N"))
$OldTemp = Join-Path $FinalOut "Temp"
$OldUserData = Join-Path $FinalOut "UserData"
$HadOldOutput = Test-Path -LiteralPath $FinalOut -PathType Container
$HadTemp = $HadOldOutput -and (Test-Path -LiteralPath $OldTemp -PathType Container)
$HadUserData = $HadOldOutput -and (Test-Path -LiteralPath $OldUserData -PathType Container)
try {
    if ($HadTemp) { Move-Item -LiteralPath $OldTemp -Destination $TempBackup }
    if ($HadUserData) { Move-Item -LiteralPath $OldUserData -Destination $UserDataBackup }
    if ($HadOldOutput) { Move-Item -LiteralPath $FinalOut -Destination $PreviousOut }
    Move-Item -LiteralPath $DesktopOut -Destination $FinalOut
    if ($HadTemp) { Move-Item -LiteralPath $TempBackup -Destination (Join-Path $FinalOut "Temp") }
    if ($HadUserData) { Move-Item -LiteralPath $UserDataBackup -Destination (Join-Path $FinalOut "UserData") }

    $FinalExe = Join-Path $FinalOut "$ApplicationName.exe"
    $FinalSmoke = Start-Process -FilePath $FinalExe -ArgumentList "--startup-check" `
        -WorkingDirectory $env:TEMP -PassThru -Wait
    if ($FinalSmoke.ExitCode -ne 0) {
        throw "Final desktop startup check failed with exit code $($FinalSmoke.ExitCode)"
    }
} catch {
    if ($HadTemp -and (Test-Path -LiteralPath (Join-Path $FinalOut "Temp"))) {
        Move-Item -LiteralPath (Join-Path $FinalOut "Temp") -Destination $TempBackup -Force
    }
    if ($HadUserData -and (Test-Path -LiteralPath (Join-Path $FinalOut "UserData"))) {
        Move-Item -LiteralPath (Join-Path $FinalOut "UserData") -Destination $UserDataBackup -Force
    }
    if (Test-Path -LiteralPath $FinalOut) { Remove-Item -LiteralPath $FinalOut -Recurse -Force }
    if ($HadOldOutput -and (Test-Path -LiteralPath $PreviousOut)) {
        Move-Item -LiteralPath $PreviousOut -Destination $FinalOut
    }
    if ($HadTemp -and (Test-Path -LiteralPath $TempBackup)) {
        Move-Item -LiteralPath $TempBackup -Destination (Join-Path $FinalOut "Temp") -Force
    }
    if ($HadUserData -and (Test-Path -LiteralPath $UserDataBackup)) {
        Move-Item -LiteralPath $UserDataBackup -Destination (Join-Path $FinalOut "UserData") -Force
    }
    throw
}
if (Test-Path -LiteralPath $PreviousOut) { Remove-Item -LiteralPath $PreviousOut -Recurse -Force }
Write-Host ("Portable desktop app: {0} ({1:N0} MB, {2} files)" -f $FinalExe, ($size / 1MB), $files.Count) -ForegroundColor Green
