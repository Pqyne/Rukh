@echo off
cd /d "%~dp0"
set CARGO_BUILD_JOBS=16
taskkill /IM rukh.exe /F >nul 2>&1
cargo build --profile fast --bin rukh -j 16
if errorlevel 1 (
    pause
    exit /b 1
)
start "" "%~dp0target\fast\rukh.exe"
