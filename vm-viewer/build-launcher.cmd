@echo off
setlocal DisableDelayedExpansion
if "%~1"=="" exit /b 2
if not exist "%~f1\" exit /b 2
if exist "%~f1\Start-DeskPet-VM.exe" exit /b 3
set "COMPILER=%WINDIR%\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
if not exist "%COMPILER%" exit /b 4
set "TEMP=%~f1"
set "TMP=%~f1"
"%COMPILER%" /nologo /target:winexe /platform:x64 /optimize+ /warnaserror+ /codepage:65001 /reference:System.Drawing.dll /reference:System.Windows.Forms.dll /win32icon:"%~dp0..\simulator\momo.ico" /resource:"%~dp0..\simulator\momo.ico",momo.ico /out:"%~f1\Start-DeskPet-VM.exe" "%~dp0Launcher.cs"
exit /b %errorlevel%
