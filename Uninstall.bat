@echo off
setlocal
cd /d "%~dp0"
title VISF+ - Uninstall
echo ==== VISF+ - Uninstall ====
echo.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\uninstall.ps1" %* || goto :fail
echo.
echo Done.
pause
exit /b 0
:fail
echo.
echo ERROR - see the message above.
pause
exit /b 1
