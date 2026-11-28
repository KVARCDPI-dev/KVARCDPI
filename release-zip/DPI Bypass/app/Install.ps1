$ErrorActionPreference = 'Stop'
$src = $PSScriptRoot
$dst = Join-Path $env:ProgramFiles 'DPI Bypass'
$log = Join-Path $src 'install.log'
function L($m) { Add-Content -Path $log -Value ("{0}  {1}" -f (Get-Date -Format 'yyyy-MM-dd HH:mm:ss'), $m) }
Set-Content -Path $log -Value '=== DPI Bypass install ==='

try {
    if (-not (Test-Path (Join-Path $src 'dpi-bypass.exe'))) { throw 'Не найден dpi-bypass.exe' }
    New-Item -ItemType Directory -Force -Path $dst | Out-Null
    Copy-Item -Path (Join-Path $src '*') -Destination $dst -Force -Recurse
    L 'files copied'

    $wsh = New-Object -ComObject WScript.Shell
    foreach ($lnk in @(
        (Join-Path ([Environment]::GetFolderPath('Desktop')) 'DPI Bypass.lnk'),
        (Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs\DPI Bypass.lnk')
    )) {
        $sc = $wsh.CreateShortcut($lnk)
        $sc.TargetPath = Join-Path $dst 'dpi-bypass.exe'
        $sc.WorkingDirectory = $dst
        $sc.IconLocation = (Join-Path $dst 'dpi-bypass.exe') + ',0'
        $sc.Description = 'DPI Bypass'
        $sc.Save()
        L "shortcut: $lnk"
    }
    L 'INSTALL OK'
} catch {
    L "ERROR: $($_.Exception.Message)"
    throw
}
