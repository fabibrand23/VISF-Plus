@echo off
setlocal
cd /d "%~dp0"
title VISF+ - Update
echo ==== VISF+ - Update ====
echo.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\update.ps1" %* || goto :fail
echo.
echo Done.
pause
exit /b 0
:fail
echo.
echo ERROR - see the message above.
pause
exit /b 1
