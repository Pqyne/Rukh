@echo off
cd /d "%~dp0"
if exist "target\release\rukh.exe" (
    start "" "target\release\rukh.exe"
) else (
    cargo run --release
)
