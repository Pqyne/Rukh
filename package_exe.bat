@echo off
cd /d "%~dp0"
cargo build --release --bin rukh
if errorlevel 1 (
    pause
    exit /b 1
)
if not exist "dist\Rukh" mkdir "dist\Rukh"
copy /Y "target\release\rukh.exe" "dist\Rukh\rukh.exe" >nul
xcopy /E /I /Y "assets" "dist\Rukh\assets" >nul
if exist "engines" xcopy /E /I /Y "engines" "dist\Rukh\engines" >nul
copy /Y "README.md" "dist\Rukh\README.md" >nul
start "" "dist\Rukh"
