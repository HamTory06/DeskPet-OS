@echo off
setlocal DisableDelayedExpansion
if not exist "%SystemRoot%\System32\wsl.exe" goto :missing
if /i "%~1"=="--check" goto :check
if /i "%~1"=="--resolution" goto :mode
if "%~1"=="" goto :default
"%SystemRoot%\System32\wsl.exe" --distribution Ubuntu --cd "%~dp0." --exec /usr/bin/python3 -I -S -B -u ./viewer.py --image "%~f1"
goto :done
:default
"%SystemRoot%\System32\wsl.exe" --distribution Ubuntu --cd "%~dp0." --exec /usr/bin/python3 -I -S -B -u ./viewer.py
goto :done
:check
if /i "%~2"=="--resolution" goto :checkmode
if "%~2"=="" goto :checkdefault
"%SystemRoot%\System32\wsl.exe" --distribution Ubuntu --cd "%~dp0." --exec /usr/bin/python3 -I -S -B -u ./viewer.py --check --image "%~f2"
exit /b %errorlevel%
:checkdefault
"%SystemRoot%\System32\wsl.exe" --distribution Ubuntu --cd "%~dp0." --exec /usr/bin/python3 -I -S -B -u ./viewer.py --check
exit /b %errorlevel%
:checkmode
if "%~3"=="" exit /b 2
if "%~4"=="" goto :checkmodeauto
"%SystemRoot%\System32\wsl.exe" --distribution Ubuntu --cd "%~dp0." --exec /usr/bin/python3 -I -S -B -u ./viewer.py --check --resolution "%~3" --image "%~f4"
exit /b %errorlevel%
:checkmodeauto
"%SystemRoot%\System32\wsl.exe" --distribution Ubuntu --cd "%~dp0." --exec /usr/bin/python3 -I -S -B -u ./viewer.py --check --resolution "%~3"
exit /b %errorlevel%
:mode
if "%~2"=="" exit /b 2
if "%~3"=="" goto :modeauto
"%SystemRoot%\System32\wsl.exe" --distribution Ubuntu --cd "%~dp0." --exec /usr/bin/python3 -I -S -B -u ./viewer.py --resolution "%~2" --image "%~f3"
goto :done
:modeauto
"%SystemRoot%\System32\wsl.exe" --distribution Ubuntu --cd "%~dp0." --exec /usr/bin/python3 -I -S -B -u ./viewer.py --resolution "%~2"
goto :done
:missing
echo Please install WSL 2 with Ubuntu 24.04 and WSLg first.
pause
exit /b 2
:done
set "result=%errorlevel%"
if not "%result%"=="0" pause
exit /b %result%
