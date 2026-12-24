param(
    [switch]$Background,
    [string]$Addr = "127.0.0.1:8787",
    [string]$ProxyAddr = "127.0.0.1:8788",
    [string]$NoiseProfile = "balanced"
)

Set-Location $PSScriptRoot
$exe = Join-Path $PSScriptRoot "target\release\haven.exe"

if (-not (Test-Path $exe)) {
    Write-Host "[HAVEN] Binary belum ada, menjalankan cargo build --release..." -ForegroundColor Yellow
    cargo build --release
    if ($LASTEXITCODE -ne 0) { exit 1 }
}

$env:HAVEN_NOISE_PROFILE = $NoiseProfile

if ($Background) {
    $logOut = Join-Path $PSScriptRoot "haven.log"
    $logErr = Join-Path $PSScriptRoot "haven.err.log"
    $proc = Start-Process -FilePath $exe `
        -ArgumentList "serve", "--addr", $Addr, "--proxy-addr", $ProxyAddr `
        -WorkingDirectory $PSScriptRoot `
        -WindowStyle Hidden `
        -RedirectStandardOutput $logOut `
        -RedirectStandardError $logErr `
        -PassThru
    Write-Host "[HAVEN] Daemon berjalan di background (PID: $($proc.Id))" -ForegroundColor Green
    Write-Host "  Panel UI : http://$Addr"
    Write-Host "  Proxy    : http://$ProxyAddr"
    Write-Host "  Log      : $logOut"
    Write-Host "  Stop     : Stop-Process -Id $($proc.Id)"
} else {
    Write-Host "[HAVEN] Menjalankan di foreground (http://$Addr) — Ctrl+C untuk berhenti" -ForegroundColor Cyan
    & $exe serve --addr $Addr --proxy-addr $ProxyAddr
}
