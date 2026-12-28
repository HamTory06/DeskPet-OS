@echo off
setlocal
set "NODE_OPTIONS="
set "NODE_PATH="
set "NODE_DEBUG="
set "NODE_V8_COVERAGE="
set "NODE_EXTRA_CA_CERTS="
set "NODE_TLS_REJECT_UNAUTHORIZED="
"%~dp0node.exe" --no-warnings "%~dp0launch.mjs" start
if errorlevel 1 (
  echo Momo could not start. See START.md.
  pause
  exit /b 1
)
