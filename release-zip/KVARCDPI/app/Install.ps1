$ErrorActionPreference = 'Stop'
$src = $PSScriptRoot
$dst = Join-Path $env:ProgramFiles 'KVARCDPI'
$log = Join-Path $src 'install.log'
function L($m) { Add-Content -Path $log -Value ("{0}  {1}" -f (Get-Date -Format 'yyyy-MM-dd HH:mm:ss'), $m) }
Set-Content -Path $log -Value '=== KVARCDPI install ==='

try {
    if (-not (Test-Path (Join-Path $src 'kvarcdpi.exe'))) { throw 'Не найден kvarcdpi.exe' }

    $packageRoot = Split-Path -Parent $src
    $icoSource = Join-Path $packageRoot 'KVARCDPI.ico'
    if (-not (Test-Path -LiteralPath $icoSource)) { throw 'Не найден KVARCDPI.ico' }

    New-Item -ItemType Directory -Force -Path $dst | Out-Null
    Copy-Item -Path (Join-Path $src '*') -Destination $dst -Force -Recurse
    Copy-Item -LiteralPath $icoSource -Destination (Join-Path $dst 'KVARCDPI.ico') -Force
    L 'files copied'

    $wsh = New-Object -ComObject WScript.Shell
    $desktop = [Environment]::GetFolderPath('Desktop')
    $startMenu = Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs'

    foreach ($legacy in @(
        (Join-Path $desktop 'DPI Bypass.lnk'),
        (Join-Path $startMenu 'DPI Bypass.lnk'),
        (Join-Path $desktop 'KVARCDPI.lnk'),
        (Join-Path $startMenu 'KVARCDPI.lnk')
    )) { Remove-Item -LiteralPath $legacy -Force -ErrorAction SilentlyContinue }

    foreach ($lnk in @(
        (Join-Path $desktop 'KVARCDPI.lnk'),
        (Join-Path $startMenu 'KVARCDPI.lnk')
    )) {
        $sc = $wsh.CreateShortcut($lnk)
        $sc.TargetPath = Join-Path $dst 'kvarcdpi.exe'
        $sc.WorkingDirectory = $dst
        $sc.IconLocation = (Join-Path $dst 'KVARCDPI.ico') + ',0'
        $sc.Description = 'KVARCDPI'
        $sc.Save()
        L "shortcut: $lnk"
    }

    # Сразу запускаем установленную программу.
    Start-Process -FilePath (Join-Path $dst 'kvarcdpi.exe') -WorkingDirectory $dst
    L 'app launched'
    L 'INSTALL OK'
} catch {
    L "ERROR: $($_.Exception.Message)"
    throw
}
