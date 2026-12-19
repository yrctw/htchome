# Windows 原生 MSVC 打包：x64 + ARM64 兩個 zip（4 exe + LICENSE + README.txt）
#
# 重要：Windows 版必須在 Windows 上以原生 MSVC 編譯，絕不可用 Mac
# 交叉編譯。交叉編譯（llvm-mingw + vkd3d）產生的 DirectX shader
# （.cso）與真實 Windows 的 D3D11 不相容，exe 啟動時 DirectX
# renderer 初始化失敗、開不起來（2026-12-18 實測）。
#
# 用法（在 Windows VM 內、專案目錄下執行）：
#   powershell -ExecutionPolicy Bypass -File scripts\package-windows.ps1
#       只打包（要求 target\<target>\release 下已有四個 exe）
#   powershell -ExecutionPolicy Bypass -File scripts\package-windows.ps1 -Build
#       先原生編譯雙架構 + 跑 cargo test，再打包
#   ... -Build -SkipTests       編譯打包但略過測試
#   ... -Build -CopyToDesktop   另經 Parallels share 放到 Mac 桌面分資料夾：
#       ~/Desktop/HTC-Home-Windows-x64/HTC-Home-Windows-x64.zip
#       ~/Desktop/HTC-Home-Windows-ARM64/HTC-Home-Windows-ARM64.zip
#   ... -OutDir D:\releases     ZIP 另複製一份到指定目錄（分資料夾）
#   ... -Build -Arch x64|arm64   只建置打包單一架構（或用
#       scripts\build-windows-x64.bat / build-windows-arm64.bat）
#
# 一般從 Mac 一鍵執行請用 scripts/build-release.sh（會 SSH 進 VM
# 呼叫本 script 並取回 ZIP）；本 script 也可如上在 VM 內單獨手動
# 執行，作為 SSH 不通時的備援路徑。
#
# 前置需求（-Build 時會檢查並提示）：
#   - Rust（rustup）+ targets：x86_64-pc-windows-msvc、aarch64-pc-windows-msvc
#   - MSVC Build Tools（Visual Studio Build Tools，含 C++ 工作負載）
#   - Windows SDK（GPUI D3D11 shader 以 SDK 的 dxc 編譯）
#   - ARM64 另需 LLVM clang-cl（aws-lc-sys 用；預設找
#     C:\Program Files\LLVM\bin，可用環境變數 LLVM_BIN 覆寫）
#   - x64 的 aws-lc-sys 需 NASM；沒有 NASM 時本 script 自動設
#     AWS_LC_SYS_PREBUILT_NASM=1 使用預編譯版本
param(
  [switch]$Build,
  [switch]$SkipTests,
  [switch]$CopyToDesktop,
  [string]$OutDir = '',
  # both（預設，雙架構）/ x64 / arm64 單架構（build-windows-*.bat 用）
  [ValidateSet('both', 'x64', 'arm64')]
  [string]$Arch = 'both'
)
$ErrorActionPreference = 'Stop'
# 經 SSH 從 Mac 執行時主控台編碼可能是 Big5，強制 UTF-8 輸出避免繁中訊息亂碼
try { [Console]::OutputEncoding = [Text.Encoding]::UTF8 } catch {}
$root = Split-Path -Parent $PSScriptRoot
$stageRoot = Join-Path $root 'dist\windows'
$allTargets = @{
  x64   = 'x86_64-pc-windows-msvc'
  arm64 = 'aarch64-pc-windows-msvc'
}
$targets = if ($Arch -eq 'both') { @($allTargets.x64, $allTargets.arm64) } else { @($allTargets[$Arch]) }

function Assert-BuildPrereqs {
  $problems = @()
  foreach ($cmd in 'cargo', 'rustc') {
    if (-not (Get-Command $cmd -ErrorAction SilentlyContinue)) {
      $problems += "找不到 $cmd，請先安裝 Rust：https://rustup.rs"
    }
  }
  if (Get-Command rustup -ErrorAction SilentlyContinue) {
    $installed = rustup target list --installed
    foreach ($t in $targets) {
      if ($installed -notcontains $t) {
        $problems += "缺少 rustup target $t，請執行：rustup target add $t"
      }
    }
  }
  # MSVC：找 cl.exe（VS Build Tools / Visual Studio 任一版本）
  $cl = Get-Command cl.exe -ErrorAction SilentlyContinue
  if (-not $cl) {
    $vsRoots = @(
      "${env:ProgramFiles(x86)}\Microsoft Visual Studio",
      "$env:ProgramFiles\Microsoft Visual Studio"
    )
    $found = $false
    foreach ($vs in $vsRoots) {
      if ((Test-Path $vs) -and (Get-ChildItem $vs -Recurse -Filter cl.exe -ErrorAction SilentlyContinue | Select-Object -First 1)) {
        $found = $true; break
      }
    }
    if (-not $found) {
      $problems += '找不到 MSVC cl.exe，請安裝 Visual Studio Build Tools（含 C++ 工作負載）'
    }
  }
  # Windows SDK dxc（GPUI D3D11 shader 編譯需要）
  $dxc = Get-Command dxc.exe -ErrorAction SilentlyContinue
  if (-not $dxc) {
    $sdkBin = "${env:ProgramFiles(x86)}\Windows Kits\10\bin"
    $found = $false
    if (Test-Path $sdkBin) {
      if (Get-ChildItem $sdkBin -Recurse -Filter dxc.exe -ErrorAction SilentlyContinue | Select-Object -First 1) {
        $found = $true
      }
    }
    if (-not $found) {
      $problems += '找不到 Windows SDK 的 dxc.exe，請安裝 Windows SDK（GPUI shader 編譯需要）'
    }
  }
  # LLVM clang-cl（ARM64 aws-lc-sys 需要；純 x64 建置不需）
  if ($targets -contains $allTargets.arm64) {
  $llvmBin = $env:LLVM_BIN
  if (-not $llvmBin) { $llvmBin = 'C:\Program Files\LLVM\bin' }
  if (Test-Path (Join-Path $llvmBin 'clang-cl.exe')) {
    if ($env:PATH -notlike "*$llvmBin*") { $env:PATH = "$llvmBin;$env:PATH" }
  } elseif (-not (Get-Command clang-cl.exe -ErrorAction SilentlyContinue)) {
    $problems += "找不到 LLVM clang-cl（ARM64 編譯需要），請安裝 LLVM 或設環境變數 LLVM_BIN 指向其 bin 目錄"
  }
  }
  # x64 aws-lc-sys：有 NASM 用 NASM，否則用預編譯版（純 ARM64 不需）
  if (($targets -contains $allTargets.x64) -and (-not (Get-Command nasm.exe -ErrorAction SilentlyContinue))) {
    $env:AWS_LC_SYS_PREBUILT_NASM = '1'
    Write-Output '未偵測到 NASM，改用 AWS_LC_SYS_PREBUILT_NASM=1'
  }
  if ($problems.Count -gt 0) {
    foreach ($p in $problems) { Write-Error $p -ErrorAction Continue }
    throw '前置檢查未通過，請依上面提示安裝後再重跑。'
  }
  Write-Output "前置檢查通過（cargo/MSVC/Windows SDK dxc，Arch=$Arch）"
}

if ($Build) {
  Assert-BuildPrereqs
  Push-Location $root
  try {
    foreach ($t in $targets) {
      Write-Output "==> cargo build --release --workspace --target $t"
      cargo build --release --workspace --target $t
      if ($LASTEXITCODE -ne 0) { throw "cargo build 失敗（$t，exit $LASTEXITCODE）" }
    }
    if (-not $SkipTests) {
      # 測試以 VM 原生架構（ARM64）跑；x64 exe 在 ARM64 VM 上為模擬執行，
      # 實體 x64 機仍需另行驗證。
      $testTarget = if ($targets -contains $allTargets.arm64) { $allTargets.arm64 } else { $allTargets.x64 }
      Write-Output "==> cargo test --workspace --target $testTarget"
      cargo test --workspace --target $testTarget
      if ($LASTEXITCODE -ne 0) { throw "cargo test 失敗（exit $LASTEXITCODE）" }
    }
  } finally {
    Pop-Location
  }
}

New-Item -ItemType Directory -Path $stageRoot -Force | Out-Null
$utf8bom = New-Object System.Text.UTF8Encoding($true)
$cfgs = @(
  @{ Target = 'x86_64-pc-windows-msvc'; Zip = 'HTC-Home-Windows-x64.zip'; Folder = 'HTC-Home-Windows-x64'; Arch = 'x64 (x86_64)'
     Note = '適用於一般 Intel/AMD 64 位元 Windows；ARM64 Windows 亦可透過模擬執行，但建議改用 ARM64 版。' },
  @{ Target = 'aarch64-pc-windows-msvc'; Zip = 'HTC-Home-Windows-ARM64.zip'; Folder = 'HTC-Home-Windows-ARM64'; Arch = 'ARM64 (aarch64)'
     Note = '適用於 Windows on ARM 裝置（如 Snapdragon 筆電、Parallels Windows 11 ARM64 VM）。' }
)
foreach ($cfg in ($cfgs | Where-Object { $targets -contains $_.Target })) {
  $stage = Join-Path $stageRoot $cfg.Target
  if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
  New-Item -ItemType Directory -Path $stage -Force | Out-Null
  foreach ($exe in 'htchome-clock.exe', 'htchome-weather.exe', 'htchome-news.exe', 'htchome-photos.exe') {
    $src = Join-Path $root "target\$($cfg.Target)\release\$exe"
    if (-not (Test-Path $src)) { throw "missing $src - 先編譯：cargo build --release --workspace --target $($cfg.Target)，或加 -Build 參數" }
    Copy-Item $src $stage
  }
  Copy-Item (Join-Path $root 'LICENSE') $stage
  Copy-Item (Join-Path $root 'NOTICE.md') $stage
  $lines = @(
    "HTC Home v3 - Rust + GPUI 重寫（Windows $($cfg.Arch) 版）",
    '',
    $cfg.Note,
    '本版以 Windows 原生 MSVC 編譯（非交叉編譯）。',
    '',
    '內容：',
    '- htchome-clock.exe   Clock widget（功能完整：多種樣式、設定頁、天氣、動畫）',
    '- htchome-weather.exe Weather widget（目前為骨架佔位）',
    '- htchome-news.exe    News widget（目前為骨架佔位）',
    '- htchome-photos.exe  Photos widget（目前為骨架佔位）',
    '- LICENSE             Apache License 2.0',
    '- NOTICE.md           第三方授權註記（rf-glass / MIT）',
    '',
    '注意：',
    '- exe 未簽章，Windows SmartScreen 可能跳出警告，請選「其他資訊 -> 仍要執行」。',
    '- Clock 設定存於 %APPDATA%\HTC Home\clock.json，亦支援 -c <config> 自訂設定檔參數。'
  )
  [System.IO.File]::WriteAllText((Join-Path $stage 'README.txt'), ($lines -join "`r`n"), $utf8bom)
  $zipPath = Join-Path $stageRoot $cfg.Zip
  Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zipPath -Force
  if ($CopyToDesktop) {
    $destDir = Join-Path '\\Mac\Home\Desktop' $cfg.Folder
    New-Item -ItemType Directory -Path $destDir -Force | Out-Null
    Copy-Item $zipPath $destDir -Force
    Write-Output "copied to $destDir"
  }
  if ($OutDir) {
    $destDir = Join-Path $OutDir $cfg.Folder
    New-Item -ItemType Directory -Path $destDir -Force | Out-Null
    Copy-Item $zipPath $destDir -Force
    Write-Output "copied to $destDir"
  }
  $z = Get-Item $zipPath
  $hash = (Get-FileHash $zipPath -Algorithm SHA256).Hash.ToLower()
  Write-Output "$($cfg.Zip) bytes=$($z.Length) sha256=$hash"
  Add-Type -AssemblyName System.IO.Compression.FileSystem
  $zip = [System.IO.Compression.ZipFile]::OpenRead($zipPath)
  foreach ($e in $zip.Entries) { Write-Output "  $($e.FullName) $($e.Length)" }
  $zip.Dispose()
}
Write-Output 'PACKAGED_OK'
