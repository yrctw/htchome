@echo off
rem HTC Home v3 (Rust + GPUI) - build Windows ARM64 (aarch64) release ZIP
rem
rem Usage: double-click this file, or run from a command prompt:
rem   scripts\build-windows-arm64.bat            build + test + package
rem   scripts\build-windows-arm64.bat /nopause   same, no pause at the end
rem   scripts\build-windows-arm64.bat /skiptests build + package, skip tests
rem
rem Prerequisites (checked below / by package-windows.ps1):
rem   - Rust via rustup, target aarch64-pc-windows-msvc
rem   - Visual Studio Build Tools (C++ workload, MSVC ARM64 tools)
rem   - Windows SDK (dxc.exe, used to compile GPUI D3D11 shaders)
rem   - LLVM clang-cl for aws-lc-sys (default C:\Program Files\LLVM\bin;
rem     override with the LLVM_BIN environment variable)
rem Output: dist\windows\HTC-Home-Windows-ARM64.zip
rem         (4 exe + LICENSE + NOTICE.md + README.txt)
setlocal
cd /d "%~dp0.."

set "EXTRA_ARGS="
set "NOPAUSE="
for %%A in (%*) do (
  if /i "%%A"=="/nopause" set "NOPAUSE=1"
  if /i "%%A"=="/skiptests" set "EXTRA_ARGS=%EXTRA_ARGS% -SkipTests"
)

where cargo >nul 2>nul
if errorlevel 1 (
  echo [ERROR] cargo not found. Install Rust from https://rustup.rs then re-run.
  goto :fail
)
where rustup >nul 2>nul
if errorlevel 1 (
  echo [ERROR] rustup not found. Install Rust via https://rustup.rs then re-run.
  goto :fail
)
rustup target list --installed | findstr /x /c:"aarch64-pc-windows-msvc" >nul
if errorlevel 1 (
  echo Rust target aarch64-pc-windows-msvc is not installed; installing...
  rustup target add aarch64-pc-windows-msvc
  if errorlevel 1 (
    echo [ERROR] Failed to install target aarch64-pc-windows-msvc.
    goto :fail
  )
)
if not defined LLVM_BIN set "LLVM_BIN=C:\Program Files\LLVM\bin"
if exist "%LLVM_BIN%\clang-cl.exe" (
  set "PATH=%LLVM_BIN%;%PATH%"
) else (
  where clang-cl >nul 2>nul
  if errorlevel 1 (
    echo [ERROR] LLVM clang-cl not found ^(needed by aws-lc-sys on ARM64^).
    echo Install LLVM, or set LLVM_BIN to its bin directory, then re-run.
    goto :fail
  )
)

echo Building HTC Home for Windows ARM64 ^(native MSVC^)...
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0package-windows.ps1" -Build -Arch arm64 %EXTRA_ARGS%
if errorlevel 1 goto :fail

echo.
echo [OK] Done: dist\windows\HTC-Home-Windows-ARM64.zip
if not defined NOPAUSE pause
exit /b 0

:fail
echo.
echo [FAILED] See the messages above. Common causes: missing Visual Studio
echo Build Tools ^(C++ workload^), Windows SDK, or LLVM clang-cl.
if not defined NOPAUSE pause
exit /b 1
