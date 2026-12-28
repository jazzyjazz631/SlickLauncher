@echo off
setlocal
cd /d "%~dp0"
if not exist node_modules (
  echo Installing JavaScript dependencies...
  call npm install || exit /b 1
)
call npm run build:windows
