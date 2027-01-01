@echo off
setlocal
cd /d "%~dp0" || exit /b 1
if not defined CARGO_TARGET_DIR set "CARGO_TARGET_DIR=%~dp0target"
if "%~1"=="" goto release
cargo %*
exit /b %errorlevel%
:release
cargo build --locked --release || exit /b 1
copy /y "%CARGO_TARGET_DIR%\release\SacredEqualizerRust.exe" "%~dp0SacredEqualizerRust.exe" >nul || exit /b 1
echo Ready: %~dp0SacredEqualizerRust.exe
