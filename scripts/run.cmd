@echo off
rem Rune Music launcher - double-click to build (if needed) and open the app window.
rem Any arguments are handed to the binary, e.g.  run.cmd --scene music --snap shot.png
setlocal
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0run.ps1" %*
set code=%ERRORLEVEL%
if not "%code%"=="0" (
    echo.
    echo Rune Music exited with an error ^(exit %code%^). See the messages above.
    pause
)
endlocal & exit /b %code%
