@echo off
setlocal
set "TARGET=%~dp0.agents\skills\rust-skills"
if not exist "%~dp0.agents\skills" mkdir "%~dp0.agents\skills"
if exist "%TARGET%" (
  echo Updating existing rust-skills...
  git -C "%TARGET%" pull --ff-only
) else (
  echo Cloning leonardomso/rust-skills...
  git clone --depth 1 https://github.com/leonardomso/rust-skills.git "%TARGET%"
)
if errorlevel 1 (
  echo Failed to download rust-skills. Check internet or VPN access to github.com.
  pause
  exit /b 1
)
echo Done. Installed at %TARGET%
pause
