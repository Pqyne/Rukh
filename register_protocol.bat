@echo off
setlocal
set "EXE=%~dp0target\release\rukh.exe"
if not exist "%EXE%" set "EXE=%~dp0rukh.exe"
if not exist "%EXE%" set "EXE=%~dp0target\debug\rukh.exe"
if not exist "%EXE%" (
    echo rukh.exe not found. Build the project first.
    pause
    exit /b 1
)
reg add "HKCU\Software\Classes\rukh" /ve /t REG_SZ /d "URL:Rukh Protocol" /f >nul
reg add "HKCU\Software\Classes\rukh" /v "URL Protocol" /t REG_SZ /d "" /f >nul
reg add "HKCU\Software\Classes\rukh\shell\open\command" /ve /t REG_SZ /d "\"%EXE%\" \"%%1\"" /f >nul
echo Registered rukh:// protocol for: %EXE%
pause
