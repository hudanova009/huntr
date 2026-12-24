@echo off
title HAVEN Daemon (http://127.0.0.1:8787)
cd /d "%~dp0"

if not exist "target\release\haven.exe" (
    echo [HAVEN] Binary belum ada, sedang build release...
    cargo build --release
    if errorlevel 1 (
        echo [HAVEN] Build gagal!
        pause
        exit /b 1
    )
)

:loop
echo ============================================================
echo [HAVEN] Menjalankan server di http://127.0.0.1:8787
echo [HAVEN] Recording Proxy di http://127.0.0.1:8788
echo [HAVEN] Tekan Ctrl+C untuk berhenti.
echo ============================================================
target\release\haven.exe serve
echo [HAVEN] Proses berhenti (exit code %ERRORLEVEL%). Restart dalam 3 detik...
timeout /t 3 /nobreak >nul
goto loop
