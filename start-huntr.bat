@echo off
title HUNTR Daemon (http://127.0.0.1:8787)
cd /d "%~dp0"

if not exist "target\release\huntr.exe" (
    echo [HUNTR] Binary belum ada, sedang build release...
    cargo build --release
    if errorlevel 1 (
        echo [HUNTR] Build gagal!
        pause
        exit /b 1
    )
)

:loop
echo ============================================================
echo [HUNTR] Menjalankan server di http://127.0.0.1:8787
echo [HUNTR] Recording Proxy di http://127.0.0.1:8788
echo [HUNTR] Tekan Ctrl+C untuk berhenti.
echo ============================================================
target\release\huntr.exe serve
echo [HUNTR] Proses berhenti (exit code %ERRORLEVEL%). Restart dalam 3 detik...
timeout /t 3 /nobreak >nul
goto loop
