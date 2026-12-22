@echo off
setlocal
cd /d "%~dp0"
title VISF+ - Build (dist + zip)
echo ==== VISF+ - Build (dist + zip) ====
echo.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\build.ps1" %* || goto :fail
echo.
echo Done.
pause
exit /b 0
:fail
echo.
echo ERROR - see the message above.
pause
exit /b 1
