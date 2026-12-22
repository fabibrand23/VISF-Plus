@echo off
setlocal
cd /d "%~dp0"
title VISF+ - Setup (Software + Build + Install)
echo ==== VISF+ - Setup (Software + Build + Install) ====
echo.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\setup-toolchain.ps1" || goto :fail
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\install.ps1" -Build %* || goto :fail
echo.
echo Done.
pause
exit /b 0
:fail
echo.
echo ERROR - see the message above.
pause
exit /b 1
