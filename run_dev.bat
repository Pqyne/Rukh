@echo off
cd /d "%~dp0"
taskkill /F /IM rukh.exe >nul 2>&1
cargo run
pause
