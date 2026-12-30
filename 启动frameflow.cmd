@echo off
setlocal
cd /d "%~dp0"
set "FRAMEFLOW_PORT=8787"
set "FRAMEFLOW_DATA=./data"
echo frameflow  http://127.0.0.1:8787/#distribution
curl.exe --noproxy "*" -fsS --max-time 2 -H "X-Frameflow: studio" "http://127.0.0.1:8787/api/studio/deliveries" >nul 2>nul
if not errorlevel 1 (
    start "" "http://127.0.0.1:8787/#distribution"
    exit /b 0
)
for %%F in ("frameflow.exe" "target\release\frameflow.exe") do (
    if exist "%%~F" (
        "%%~F"
        goto finished
    )
)
cargo run --locked --release --bin frameflow
:finished
if errorlevel 1 pause
