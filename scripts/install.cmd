@echo off
rem Rune Music installer - double-click to build the release app and put it on the Desktop and
rem in the Start menu with the app icon. Arguments go to install.ps1 (e.g. -Remove).
setlocal
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0install.ps1" %*
set code=%ERRORLEVEL%
if not "%code%"=="0" (
    echo.
    echo Rune Music install did not finish ^(exit %code%^). See the messages above.
    pause
)
endlocal & exit /b %code%
