$ErrorActionPreference = 'Stop'
$log = Join-Path $PSScriptRoot 'install.log'
function L($m) { Add-Content -Path $log -Value ("{0}  {1}" -f (Get-Date -Format 'yyyy-MM-dd HH:mm:ss'), $m) }
Set-Content -Path $log -Value '=== KVARCDPI install ==='

try {
    $root = Split-Path -Parent $PSScriptRoot
    $src = Join-Path $root 'dist'
    # Keep the established install directory so upgrades do not strand the old installation.
    $dst = Join-Path $env:ProgramFiles 'KVARCDPI'
    $iconSource = Join-Path $root 'crates\app\assets\KVARCDPI.ico'
    L "src=$src"
    L "dst=$dst"

    if (-not (Test-Path -LiteralPath (Join-Path $src 'kvarcdpi.exe'))) { throw 'Не найден dist\kvarcdpi.exe' }
    if (-not (Test-Path -LiteralPath $iconSource)) { throw 'Не найден crates\app\assets\KVARCDPI.ico' }

    New-Item -ItemType Directory -Force -Path $dst | Out-Null
    Copy-Item -Path (Join-Path $src '*') -Destination $dst -Force -Recurse
    Copy-Item -LiteralPath $iconSource -Destination (Join-Path $dst 'KVARCDPI.ico') -Force
    L 'files and icon copied'

    $wsh = New-Object -ComObject WScript.Shell
    $desktop = [Environment]::GetFolderPath('Desktop')
    $startMenu = Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs'
    foreach ($legacy in @(
        (Join-Path $desktop 'DPI Bypass.lnk'),
        (Join-Path $startMenu 'DPI Bypass.lnk'),
        (Join-Path $desktop 'KVARCDPI.lnk'),
        (Join-Path $startMenu 'KVARCDPI.lnk')
    )) { Remove-Item -LiteralPath $legacy -Force -ErrorAction SilentlyContinue }

    $targets = @(
        (Join-Path $desktop 'KVARCDPI.lnk'),
        (Join-Path $startMenu 'KVARCDPI.lnk')
    )
    foreach ($lnk in $targets) {
        $sc = $wsh.CreateShortcut($lnk)
        $sc.TargetPath = Join-Path $dst 'kvarcdpi.exe'
        $sc.WorkingDirectory = $dst
        $sc.IconLocation = (Join-Path $dst 'KVARCDPI.ico') + ',0'
        $sc.Description = 'KVARCDPI — обход DPI-фильтрации'
        $sc.Save()
        L "shortcut: $lnk"
    }
    L 'INSTALL OK'
} catch {
    L "ERROR: $($_.Exception.Message)"
    throw
}
