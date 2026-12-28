@echo off
setlocal
if "%~1"=="" exit /b 2
if not exist "%~1\" exit /b 2
set "VCROOT="
for /f "usebackq delims=" %%i in (`"%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`) do set "VCROOT=%%i"
if not defined VCROOT exit /b 3
call "%VCROOT%\VC\Auxiliary\Build\vcvars64.bat" >nul
if errorlevel 1 exit /b 4
pushd "%~dp0"
rc.exe /nologo /fo "%~1\momo.res" launcher.rc
if errorlevel 1 exit /b 5
cl.exe /nologo /std:c++17 /W4 /O2 /MT /utf-8 /EHsc /DUNICODE /D_UNICODE /Fo"%~1\momo.obj" /Fe"%~1\DeskPet-Simulator.exe" launcher.cpp "%~1\momo.res" /link /SUBSYSTEM:WINDOWS /DYNAMICBASE /NXCOMPAT /HIGHENTROPYVA /MANIFEST:EMBED /MANIFESTUAC:"level='asInvoker' uiAccess='false'" user32.lib shell32.lib
set "result=%errorlevel%"
popd
exit /b %result%
