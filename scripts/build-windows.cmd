@echo off
rem Music Windows build - double-click to compile the release app into dist\Music.
rem Arguments go to build-windows.ps1 (e.g. -Zip, -Debug, -Quick).
setlocal
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0build-windows.ps1" %*
set code=%ERRORLEVEL%
if not "%code%"=="0" (
    echo.
    echo Music build did not finish ^(exit %code%^). See the messages above.
    pause
)
endlocal & exit /b %code%
