@echo off
setlocal
cd /d "%~dp0"
set "FRAMEFLOW_PORT=8796"
set "FRAMEFLOW_DATA=./data/trends-studio"
if defined FRAMEFLOW_TRENDS_PORT set "FRAMEFLOW_PORT=%FRAMEFLOW_TRENDS_PORT%"
if defined FRAMEFLOW_TRENDS_DATA set "FRAMEFLOW_DATA=%FRAMEFLOW_TRENDS_DATA%"
set "FRAMEFLOW_URL=http://127.0.0.1:%FRAMEFLOW_PORT%"
echo frameflow Trends  %FRAMEFLOW_URL%/#trends
echo Data directory  "%FRAMEFLOW_DATA%"
call :ready
if not errorlevel 1 goto browse
curl.exe --noproxy "*" -sS --max-time 2 "%FRAMEFLOW_URL%/" >nul 2>nul
if not errorlevel 1 (
    echo Port %FRAMEFLOW_PORT% is already in use by a different service.
    pause
    exit /b 1
)
for %%F in ("frameflow.exe" "target\release\frameflow.exe") do (
    if exist "%%~F" (
        start "frameflow Trends %FRAMEFLOW_PORT%" /min "%%~fF"
        goto wait_for_service
    )
)
cargo build --locked --release --bins
if errorlevel 1 goto failed
if not defined CARGO_TARGET_DIR set "CARGO_TARGET_DIR=target"
start "frameflow Trends %FRAMEFLOW_PORT%" /min "%CARGO_TARGET_DIR%\release\frameflow.exe"
:wait_for_service
for /l %%N in (1,1,20) do (
    call :ready
    if not errorlevel 1 goto browse
    timeout /t 1 /nobreak >nul
)
:failed
echo frameflow could not start. Check the server window and port %FRAMEFLOW_PORT%.
pause
exit /b 1
:browse
if /i "%~1"=="--no-browser" exit /b 0
start "" "%FRAMEFLOW_URL%/#trends"
exit /b 0
:ready
curl.exe --noproxy "*" -fsS --max-time 2 -H "X-Frameflow: studio" "%FRAMEFLOW_URL%/api/studio/trends" >nul 2>nul
exit /b %errorlevel%
