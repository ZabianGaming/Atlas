param(
    [Parameter(Position = 0)]
    [ValidateSet('Status', 'Enable', 'Disable')]
    [string]$Action = 'Status'
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'atlas.exe'
$startup = [Environment]::GetFolderPath('Startup', 'DoNotVerify')
if (-not $startup) {
    throw "Windows could not locate the current user's Startup folder."
}

$shortcutPath = Join-Path $startup 'Atlas.lnk'
$shortcutExists = Test-Path -LiteralPath $shortcutPath
if (-not $shortcutExists -and $Action -ne 'Enable') {
    Write-Output 'Atlas has no Startup shortcut.'
    return
}

$shell = New-Object -ComObject WScript.Shell
$shortcut = $shell.CreateShortcut($shortcutPath)
if ($shortcutExists -and $shortcut.TargetPath -ine $exe) {
    $message = "The Startup shortcut '$shortcutPath' points to '$($shortcut.TargetPath)'."
    if ($Action -eq 'Status') {
        Write-Output $message
        return
    }
    throw "$message Resolve the existing shortcut before changing login startup for this copy of Atlas."
}

switch ($Action) {
    'Status' {
        Write-Output "Atlas Startup shortcut points to '$exe'."
        if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) {
            Write-Output 'The executable is missing. Run scripts\build-exe.ps1 to rebuild it.'
        }
    }
    'Enable' {
        if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) {
            throw 'Run scripts\build-exe.ps1 to build atlas.exe before enabling launch at login.'
        }
        [IO.Directory]::CreateDirectory($startup) | Out-Null
        $shortcut.TargetPath = $exe
        $shortcut.WorkingDirectory = $root
        $shortcut.Arguments = ''
        $shortcut.Description = 'Open Atlas'
        $shortcut.IconLocation = "$exe,0"
        $shortcut.Save()
        Write-Output "Created or updated '$shortcutPath'. Atlas can open at your next Windows sign-in."
    }
    'Disable' {
        Remove-Item -LiteralPath $shortcutPath
        Write-Output "Removed '$shortcutPath'."
    }
}
