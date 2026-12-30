@echo off
setlocal
cd /d "%~dp0"
set "FRAMEFLOW_PORT=8788"
set "VIDEO_WORKBENCH_DATA=./data/ai-studio"
echo Frameflow AI  http://127.0.0.1:8788
curl.exe --noproxy "*" -fsS --max-time 2 -H "X-Frameflow: studio" "http://127.0.0.1:8788/api/studio/deliveries" >nul 2>nul
if not errorlevel 1 (
    start "" "http://127.0.0.1:8788"
    exit /b 0
)
curl.exe --noproxy "*" -fsS --max-time 2 "http://127.0.0.1:8788/api/health" >nul 2>nul
if not errorlevel 1 (
    echo An older workbench is using port 8788. Close it before launching this version.
    pause
    exit /b 1
)
for %%F in ("video-workbench.exe" "target\Frameflow-AI\current\video-workbench.exe" "target\Frameflow-Distribution\current\video-workbench.exe" "target\release\video-workbench.exe" "target\Frameflow-AI\video-workbench.exe") do (
    if exist "%%~F" (
        "%%~F"
        goto finished
    )
)
cargo run --locked --release --bin video-workbench
:finished
if errorlevel 1 pause
