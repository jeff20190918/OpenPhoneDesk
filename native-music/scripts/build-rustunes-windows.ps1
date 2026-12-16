$ErrorActionPreference = 'Stop'

$projectRoot = Split-Path -Parent $PSScriptRoot
$rustunesRoot = Join-Path $projectRoot 'rustunes'
$llvmRoot = $env:LLVM_MINGW_HOME
if ([string]::IsNullOrWhiteSpace($llvmRoot) -or -not (Test-Path -LiteralPath $llvmRoot -PathType Container)) {
    throw '請先設定 LLVM_MINGW_HOME 為 LLVM-MinGW x86_64/UCRT 根目錄。'
}

$bin = Join-Path $llvmRoot 'bin'
$cc = Join-Path $bin 'x86_64-w64-mingw32-gcc.exe'
$ar = Join-Path $bin 'x86_64-w64-mingw32-ar.exe'
$unwind = Join-Path $llvmRoot 'x86_64-w64-mingw32\lib\libunwind.a'
$builtins = Get-ChildItem -Path (Join-Path $llvmRoot 'lib\clang\*\lib\windows\libclang_rt.builtins-x86_64.a') -File |
    Sort-Object FullName |
    Select-Object -Last 1
if (-not (Test-Path -LiteralPath $cc -PathType Leaf) -or
    -not (Test-Path -LiteralPath $ar -PathType Leaf) -or
    -not (Test-Path -LiteralPath $unwind -PathType Leaf) -or
    $null -eq $builtins) {
    throw 'LLVM-MinGW 缺少 x86_64 GCC 相容驅動、libunwind 或 compiler-rt。'
}

$compat = Join-Path ([IO.Path]::GetTempPath()) 'OpenPhoneDesk-mingw-rust-runtime-compat'
New-Item -ItemType Directory -Path $compat -Force | Out-Null
Copy-Item -LiteralPath $unwind -Destination (Join-Path $compat 'libgcc_eh.a') -Force
Copy-Item -LiteralPath $builtins.FullName -Destination (Join-Path $compat 'libgcc.a') -Force

$env:CC_x86_64_pc_windows_gnu = $cc
$env:AR_x86_64_pc_windows_gnu = $ar
$env:LIBRARY_PATH = if ([string]::IsNullOrWhiteSpace($env:LIBRARY_PATH)) { $compat } else { "$compat;$env:LIBRARY_PATH" }
$env:PATH = "$bin;$env:PATH"
$env:CARGO_TARGET_DIR = Join-Path $rustunesRoot 'target'
$previousEncodedFlags = $env:CARGO_ENCODED_RUSTFLAGS
$flags = @()
if ($previousEncodedFlags) {
    $flags += $previousEncodedFlags.Split([char]31)
} elseif ($env:RUSTFLAGS) {
    $flags += $env:RUSTFLAGS.Split(' ', [System.StringSplitOptions]::RemoveEmptyEntries)
}
$flags += "--remap-path-prefix=$env:USERPROFILE=/build-user"
$flags += "--remap-path-prefix=$projectRoot=/src/native-music"
$env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
$previousCFlags = $env:CFLAGS_x86_64_pc_windows_gnu
$env:CFLAGS_x86_64_pc_windows_gnu = "$previousCFlags -ffile-prefix-map=$env:USERPROFILE=/build-user -ffile-prefix-map=$projectRoot=/src/native-music"
$cargo = (Get-Command cargo.exe -ErrorAction SilentlyContinue).Source
if ([string]::IsNullOrWhiteSpace($cargo)) {
    $userCargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
    if (Test-Path -LiteralPath $userCargo -PathType Leaf) {
        $cargo = $userCargo
    }
}
if ([string]::IsNullOrWhiteSpace($cargo)) {
    throw '找不到 cargo.exe；請安裝 Rust 工具鏈或將 Cargo 加入 PATH。'
}

Push-Location $rustunesRoot
try {
    & $cargo +stable-x86_64-pc-windows-gnu build --release --target x86_64-pc-windows-gnu -p rustunes
    if ($LASTEXITCODE -ne 0) {
        throw "Rustunes Windows Release 建置失敗，退出碼 $LASTEXITCODE。"
    }
    & $cargo +stable-x86_64-pc-windows-gnu build --release --target x86_64-pc-windows-gnu --manifest-path (Join-Path $projectRoot 'Cargo.toml')
    if ($LASTEXITCODE -ne 0) {
        throw "OpenPhoneDesk 音樂後端建置失敗，退出碼 $LASTEXITCODE。"
    }
}
finally {
    Pop-Location
    $env:CARGO_ENCODED_RUSTFLAGS = $previousEncodedFlags
    $env:CFLAGS_x86_64_pc_windows_gnu = $previousCFlags
}

$executable = Join-Path $env:CARGO_TARGET_DIR 'x86_64-pc-windows-gnu\release\rustunes.exe'
if (-not (Test-Path -LiteralPath $executable -PathType Leaf) -or (Get-Item -LiteralPath $executable).Length -lt 1MB) {
    throw 'Rustunes Windows Release 產物不存在或大小異常。'
}
Get-Item -LiteralPath $executable | Select-Object FullName, Length, LastWriteTime
$desktopExecutable = Join-Path $env:CARGO_TARGET_DIR 'x86_64-pc-windows-gnu\release\opendesk-music.exe'
$privacyCheck = Join-Path (Split-Path -Parent $projectRoot) 'scripts\check-binary-privacy.py'
& python $privacyCheck $executable $desktopExecutable
if ($LASTEXITCODE -ne 0) { throw '執行檔隱私檢查失敗，未更新發布檔。' }
$binDir = Join-Path $projectRoot 'bin'
New-Item -ItemType Directory -Force $binDir | Out-Null
Copy-Item -LiteralPath $executable -Destination (Join-Path $binDir 'rustunes.exe') -Force
Copy-Item -LiteralPath $desktopExecutable -Destination (Join-Path $binDir 'opendesk-music.exe') -Force
