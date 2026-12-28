@echo off
setlocal DisableDelayedExpansion
if not exist "%SystemRoot%\System32\wsl.exe" goto :missing
if /i "%~1"=="--check" goto :check
if "%~1"=="" goto :default
"%SystemRoot%\System32\wsl.exe" --distribution Ubuntu --cd "%~dp0." --exec /usr/bin/python3 -I -S -B -u ./viewer.py --image "%~f1"
goto :done
:default
"%SystemRoot%\System32\wsl.exe" --distribution Ubuntu --cd "%~dp0." --exec /usr/bin/python3 -I -S -B -u ./viewer.py
goto :done
:check
if "%~2"=="" goto :checkdefault
"%SystemRoot%\System32\wsl.exe" --distribution Ubuntu --cd "%~dp0." --exec /usr/bin/python3 -I -S -B -u ./viewer.py --check --image "%~f2"
exit /b %errorlevel%
:checkdefault
"%SystemRoot%\System32\wsl.exe" --distribution Ubuntu --cd "%~dp0." --exec /usr/bin/python3 -I -S -B -u ./viewer.py --check
exit /b %errorlevel%
:missing
echo Please install WSL 2 with Ubuntu 24.04 and WSLg first.
pause
exit /b 2
:done
set "result=%errorlevel%"
if not "%result%"=="0" pause
exit /b %result%
