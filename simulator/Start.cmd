@echo off
if exist "%~dp0DeskPet-Simulator.exe" (
    start "" "%~dp0DeskPet-Simulator.exe"
) else (
    pushd "%~dp0.."
    python.exe -B -X utf8 -m deskpet
    popd
)
