@echo off
rem ============================================================================
rem  buat-exe.bat  -  Build the shipped single-exe HUNTR.exe (spec section 8).
rem
rem  Produces dist\HUNTR.exe: one double-clickable file that runs on a Windows PC
rem  with no Rust, no Node.js and no project folder. Run this from the project
rem  root on a build PC that has Rust (MSVC) and Node.js installed.
rem
rem  A .bat, not a .ps1, because the owner's PowerShell refuses unsigned scripts.
rem  Every step fails loudly: on any error the script stops with a clear message.
rem
rem  SECRETS NEVER ENTER THE EXE: no AI key, no database, no keys\, no owner
rem  huntr.json. The payload is only Node.js, the browser-agent and its licenses.
rem ============================================================================
setlocal enabledelayedexpansion
cd /d "%~dp0"

rem Run the build as a subroutine so that any `exit /b N` inside it returns here
rem (instead of closing the window), and we always pause at the end. That keeps
rem the error on screen when this file is double-clicked rather than run from a
rem terminal.
call :main
set "RC=%ERRORLEVEL%"
echo.
if "%RC%"=="0" (
    echo ============================================================================
    echo  SELESAI. dist\HUNTR.exe sudah dibuat.
    echo ============================================================================
) else (
    echo ============================================================================
    echo  BUILD GAGAL ^(kode %RC%^). Baca pesan ERROR di atas untuk langkah yang gagal.
    echo  Jendela sengaja dibiarkan terbuka supaya pesannya terbaca.
    echo ============================================================================
)
pause
endlocal
exit /b %RC%

:main
set "PAYLOAD=deploy\payload"
set "WORK=%TEMP%\huntr-build"
set "SMOKE=%WORK%\smoke-data"

echo [1/6] Checking the build tools...
where cargo >nul 2>&1 || (echo ERROR: Rust ^(cargo^) not found on PATH. Install from https://rustup.rs & exit /b 1)
where node  >nul 2>&1 || (echo ERROR: Node.js ^(node^) not found on PATH. Install the LTS from https://nodejs.org & exit /b 1)
where npm   >nul 2>&1 || (echo ERROR: npm not found on PATH. & exit /b 1)

echo [2/6] Building the Angular UI...
if not exist "web\dist\web\browser\index.html" (
    pushd web || (echo ERROR: no web\ folder. & exit /b 1)
    call npm ci        || (echo ERROR: npm ci failed in web\. & popd & exit /b 1)
    call npm run build || (echo ERROR: Angular build failed. & popd & exit /b 1)
    popd
) else (
    echo     web\dist already present - skipping ^(delete it to force a rebuild^).
)

echo [3/6] Staging the payload from deploy\bundle-manifest.txt ...
rem The small integrity anchors (agent\server.mjs, agent\package.json) are tracked
rem in %PAYLOAD%\agent already; refresh them from the project so they never drift.
if not exist "%PAYLOAD%\agent" mkdir "%PAYLOAD%\agent"
copy /y "browser-agent\server.mjs"   "%PAYLOAD%\agent\server.mjs"   >nul || (echo ERROR: missing browser-agent\server.mjs & exit /b 1)
copy /y "browser-agent\package.json" "%PAYLOAD%\agent\package.json" >nul || (echo ERROR: missing browser-agent\package.json & exit /b 1)

rem The bundled Node runtime: the node.exe on this build PC.
for /f "delims=" %%N in ('where node') do set "NODE_EXE=%%N" & goto :got_node
:got_node
copy /y "!NODE_EXE!" "%PAYLOAD%\node.exe" >nul || (echo ERROR: could not copy node.exe & exit /b 1)
for %%D in ("!NODE_EXE!") do set "NODE_DIR=%%~dpD"
if exist "!NODE_DIR!LICENSE"     copy /y "!NODE_DIR!LICENSE"     "%PAYLOAD%\node-LICENSE.txt" >nul
if exist "!NODE_DIR!LICENSE.txt" copy /y "!NODE_DIR!LICENSE.txt" "%PAYLOAD%\node-LICENSE.txt" >nul
if not exist "%PAYLOAD%\node-LICENSE.txt" echo     WARNING: node LICENSE not found beside node.exe - ship it manually.

rem The browser-agent's production dependencies (playwright-core).
pushd browser-agent || (echo ERROR: no browser-agent\ folder. & exit /b 1)
call npm ci --omit=dev || (echo ERROR: npm ci failed in browser-agent\. & popd & exit /b 1)
popd
if exist "%PAYLOAD%\agent\node_modules" rmdir /s /q "%PAYLOAD%\agent\node_modules"
xcopy /e /i /q /y "browser-agent\node_modules" "%PAYLOAD%\agent\node_modules" >nul || (echo ERROR: could not stage node_modules & exit /b 1)

echo [4/6] Building the packaged exe ^(icon + version baked in^)...
cargo build --release --features packaged || (echo ERROR: cargo build failed. & exit /b 1)
set "BUILT=target\release\huntr.exe"
if not exist "%BUILT%" (echo ERROR: %BUILT% was not produced. & exit /b 1)

echo [5/6] Smoke-testing the exe with Node removed from PATH...
if exist "%SMOKE%" rmdir /s /q "%SMOKE%"
mkdir "%SMOKE%"
rem Run the console `serve` subcommand (still available in packaged mode for
rem testing, spec section 6) in a throwaway data dir, with a PATH that has no
rem Node. A /health pass proves the exe starts and extracts its bundled payload
rem without Node on PATH; it does not exercise the browser agent itself. We launch
rem via PowerShell -PassThru to capture the PID, so we kill only THIS process and
rem leave any project huntr.exe running (spec section 8).
rem Strip Node from PATH but keep System32 and the PowerShell folder (the latter
rem is a v1.0 subdir, NOT in %SystemRoot%\System32, so it must be named explicitly
rem or the `powershell` calls below fail with "is not recognized").
set "SAVED_PATH=%PATH%"
set "PATH=%SystemRoot%\System32;%SystemRoot%;%SystemRoot%\System32\WindowsPowerShell\v1.0"
set "HUNTR_DATA_DIR=%SMOKE%\data"
set "HUNTR_KEY_DIR=%SMOKE%\keys"
set "SMOKE_PID="
rem The PID goes through a file: `for /f` would wait on the pipe the exe inherits
rem and hang until HUNTR itself exits.
powershell -NoProfile -Command "(Start-Process -FilePath '%BUILT%' -ArgumentList 'serve','--addr','127.0.0.1:8799' -WindowStyle Hidden -PassThru -RedirectStandardOutput '%WORK%\smoke.log' -RedirectStandardError '%WORK%\smoke-err.log').Id" > "%WORK%\smoke.pid"
set /p SMOKE_PID=<"%WORK%\smoke.pid"
set "PATH=%SAVED_PATH%"
set "OK="
for /l %%I in (1,1,20) do (
    if not defined OK (
        timeout /t 1 /nobreak >nul
        powershell -NoProfile -Command "try{ if((Invoke-RestMethod http://127.0.0.1:8799/health -TimeoutSec 2).name -eq 'HUNTR'){exit 0}else{exit 1} }catch{ exit 1 }" && set "OK=1"
    )
)
if defined SMOKE_PID taskkill /f /pid %SMOKE_PID% >nul 2>&1
set "HUNTR_DATA_DIR="
set "HUNTR_KEY_DIR="
if not defined OK (echo ERROR: smoke test failed - see "%WORK%\smoke.log" & type "%WORK%\smoke.log" & exit /b 1)
echo     Smoke test passed: the exe started and extracted its bundled payload with no Node on PATH.

echo [6/6] Publishing dist\HUNTR.exe ...
if not exist dist mkdir dist
copy /y "%BUILT%" "dist\HUNTR.exe" >nul || (echo ERROR: could not copy to dist\. & exit /b 1)
echo.
echo ============================================================================
echo  Built dist\HUNTR.exe
"dist\HUNTR.exe" --version
for %%A in ("dist\HUNTR.exe") do set /a SIZE_MB=%%~zA/1048576
for %%A in ("dist\HUNTR.exe") do echo  Size: %%~zA bytes ^(~!SIZE_MB! MB; ceiling 75 MB^)
echo  SHA-256 ^(send this with the file so the owner can verify it^):
certutil -hashfile "dist\HUNTR.exe" SHA256 | findstr /r /v "hash CertUtil"
echo ============================================================================
echo  Share dist\HUNTR.exe and deploy\README-exe.md. See that file for SmartScreen,
echo  Smart App Control, antivirus notes, and the one-time data-import step.
exit /b 0
