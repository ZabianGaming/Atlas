# Build a release atlas.exe into the repo root (next to atlas.toml).
#
# If Atlas is running on the configured port, it is stopped, the new exe is
# swapped in, and the server is restarted without opening a new window: the
# already-open Atlas window notices the new version and reloads itself.
#
# Usage:  powershell -ExecutionPolicy Bypass -File scripts\build-exe.ps1

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

cargo build --release
if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed" }

$built = Join-Path $root 'target\release\atlas.exe'
$exe = Join-Path $root 'atlas.exe'
$old = "$exe.old"

# Port from atlas.toml (default 7878).
$port = 7878
$toml = Join-Path $root 'atlas.toml'
if (Test-Path $toml) {
    $m = Select-String -Path $toml -Pattern '^\s*port\s*=\s*(\d+)' | Select-Object -First 1
    if ($m) { $port = [int]$m.Matches[0].Groups[1].Value }
}

# Stop a running Atlas server (only if the listener really is atlas.exe).
$wasRunning = $false
$conn = Get-NetTCPConnection -LocalPort $port -State Listen -ErrorAction SilentlyContinue | Select-Object -First 1
if ($conn) {
    $proc = Get-Process -Id $conn.OwningProcess -ErrorAction SilentlyContinue
    if ($proc -and $proc.ProcessName -eq 'atlas') {
        $wasRunning = $true
        Stop-Process -Id $proc.Id -Force
        $proc.WaitForExit(5000) | Out-Null
    }
}

# Swap the exe. A still-running copy (e.g. a second instance) can be renamed
# but not deleted on Windows, so fall back to renaming it out of the way.
if (Test-Path $old) { Remove-Item $old -Force -ErrorAction SilentlyContinue }
if (Test-Path $exe) {
    try { Remove-Item $exe -Force } catch { Move-Item $exe $old -Force }
}
Copy-Item $built $exe

if ($wasRunning) {
    Start-Process -FilePath $exe -ArgumentList '--no-window' -WorkingDirectory $root
    Write-Host "atlas.exe rebuilt and restarted on port $port (the open window reloads itself)."
} else {
    Write-Host "atlas.exe rebuilt at $exe (Atlas was not running; double-click it to start)."
}
