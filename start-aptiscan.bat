@echo off
title AptiScan Daemon (http://127.0.0.1:8787)
cd /d "%~dp0"

if not exist "target\release\aptiscan.exe" (
    echo [AptiScan] Binary belum ada, sedang build release...
    cargo build --release
    if errorlevel 1 (
        echo [AptiScan] Build gagal!
        pause
        exit /b 1
    )
)

:loop
echo ============================================================
echo [AptiScan] Menjalankan server di http://127.0.0.1:8787
echo [AptiScan] Recording Proxy di http://127.0.0.1:8788
echo [AptiScan] Tekan Ctrl+C untuk berhenti.
echo ============================================================
target\release\aptiscan.exe serve
echo [AptiScan] Proses berhenti (exit code %ERRORLEVEL%). Restart dalam 3 detik...
timeout /t 3 /nobreak >nul
goto loop
