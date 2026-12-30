@echo off
setlocal
cd /d "%~dp0"
set "FRAMEFLOW_PORT=8787"
set "VIDEO_WORKBENCH_DATA=./data"
echo Frameflow  http://127.0.0.1:8787/#distribution
curl.exe --noproxy "*" -fsS --max-time 2 -H "X-Frameflow: studio" "http://127.0.0.1:8787/api/studio/deliveries" >nul 2>nul
if not errorlevel 1 (
    start "" "http://127.0.0.1:8787/#distribution"
    exit /b 0
)
for %%F in ("video-workbench.exe" "target\Frameflow-Distribution\current\video-workbench.exe" "target\release\video-workbench.exe") do (
    if exist "%%~F" (
        "%%~F"
        goto finished
    )
)
cargo run --locked --release --bin video-workbench
:finished
if errorlevel 1 pause
