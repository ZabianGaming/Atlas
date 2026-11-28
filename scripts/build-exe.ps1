# Build a release atlas.exe into the repo root (next to atlas.toml).
#
# If this repo's atlas.exe is running on the configured port, it is stopped,
# the new exe is swapped in, and the server is restarted without opening a
# new window: the already-open Atlas window notices the new version and
# reloads itself. A failed build or copy never leaves Atlas stopped.
#
# Usage:  powershell -ExecutionPolicy Bypass -File scripts\build-exe.ps1

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
$target = Join-Path $root 'target'

cargo build --release --target-dir $target
if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed; nothing was changed" }

$built = Join-Path $target 'release\atlas.exe'
$exe = Join-Path $root 'atlas.exe'
$staged = "$exe.new"
$old = "$exe.old"

# Stage the new binary first: if this fails, the running Atlas is untouched.
Copy-Item $built $staged -Force

# Port from atlas.toml (default 7878).
$port = 7878
$toml = Join-Path $root 'atlas.toml'
if (Test-Path $toml) {
    $m = Select-String -Path $toml -Pattern '^\s*port\s*=\s*(\d+)' | Select-Object -First 1
    if ($m) { $port = [int]$m.Matches[0].Groups[1].Value }
}

# Only stop the server if it is THIS repo's atlas.exe (never another program).
$wasRunning = $false
$conn = Get-NetTCPConnection -LocalPort $port -State Listen -ErrorAction SilentlyContinue | Select-Object -First 1
if ($conn) {
    $proc = Get-Process -Id $conn.OwningProcess -ErrorAction SilentlyContinue
    if ($proc -and $proc.Path -and ([IO.Path]::GetFullPath($proc.Path) -ieq [IO.Path]::GetFullPath($exe))) {
        $wasRunning = $true
        Stop-Process -Id $proc.Id -Force
        $proc.WaitForExit(5000) | Out-Null
    } elseif ($proc) {
        Write-Host "Port $port is used by $($proc.Path); leaving it alone."
    }
}

try {
    # Swap: renaming works even if a stray copy still has atlas.exe open.
    if (Test-Path $old) { Remove-Item $old -Force -ErrorAction SilentlyContinue }
    if (Test-Path $exe) { Move-Item $exe $old -Force }
    Move-Item $staged $exe -Force
} finally {
    # Whatever happened, bring Atlas back if it was running.
    if (-not (Test-Path $exe) -and (Test-Path $old)) { Move-Item $old $exe -Force }
    if ($wasRunning) {
        Start-Process -FilePath $exe -ArgumentList '--no-window' -WorkingDirectory $root
    }
}

if ($wasRunning) {
    $ok = $false
    foreach ($i in 1..20) {
        Start-Sleep -Milliseconds 250
        try {
            $r = Invoke-WebRequest -UseBasicParsing -TimeoutSec 2 "http://127.0.0.1:$port/health"
            if ($r.Content -eq 'atlas') { $ok = $true; break }
        } catch { }
    }
    if ($ok) { Write-Host "atlas.exe rebuilt and restarted on port $port (the open window reloads itself)." }
    else { throw "atlas.exe was rebuilt but did not answer on port $port; see %LOCALAPPDATA%\Atlas\atlas.log" }
} else {
    Write-Host "atlas.exe rebuilt at $exe (it was not running here; double-click it to start)."
}
