@echo off
rem HTC Home v3 (Rust + GPUI) - build Windows x64 (x86_64) release ZIP
rem
rem Usage: double-click this file, or run from a command prompt:
rem   scripts\build-windows-x64.bat            build + test + package
rem   scripts\build-windows-x64.bat /nopause   same, no pause at the end
rem   scripts\build-windows-x64.bat /skiptests build + package, skip tests
rem
rem Prerequisites (checked below / by package-windows.ps1):
rem   - Rust via rustup, target x86_64-pc-windows-msvc
rem   - Visual Studio Build Tools (C++ workload, MSVC)
rem   - Windows SDK (dxc.exe, used to compile GPUI D3D11 shaders)
rem   - NASM for aws-lc-sys, or AWS_LC_SYS_PREBUILT_NASM=1 (set
rem     automatically by package-windows.ps1 when NASM is absent)
rem Output: dist\windows\HTC-Home-Windows-x64.zip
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
rustup target list --installed | findstr /x /c:"x86_64-pc-windows-msvc" >nul
if errorlevel 1 (
  echo Rust target x86_64-pc-windows-msvc is not installed; installing...
  rustup target add x86_64-pc-windows-msvc
  if errorlevel 1 (
    echo [ERROR] Failed to install target x86_64-pc-windows-msvc.
    goto :fail
  )
)

echo Building HTC Home for Windows x64 ^(native MSVC^)...
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0package-windows.ps1" -Build -Arch x64 %EXTRA_ARGS%
if errorlevel 1 goto :fail

echo.
echo [OK] Done: dist\windows\HTC-Home-Windows-x64.zip
if not defined NOPAUSE pause
exit /b 0

:fail
echo.
echo [FAILED] See the messages above. Common causes: missing Visual Studio
echo Build Tools ^(C++ workload^) or Windows SDK.
if not defined NOPAUSE pause
exit /b 1
