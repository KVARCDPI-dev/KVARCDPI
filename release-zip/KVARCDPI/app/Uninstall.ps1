$ErrorActionPreference = 'SilentlyContinue'
$dst = Join-Path $env:ProgramFiles 'KVARCDPI'
$legacy = Join-Path $env:ProgramFiles 'DPI Bypass'

Get-Process -Name 'kvarcdpi','dpi-bypass' -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 250

# Удаляем только помеченные блоки hosts, созданные этой программой.
$hostsPath = Join-Path $env:SystemRoot 'System32\drivers\etc\hosts'
if (Test-Path -LiteralPath $hostsPath) {
    try {
        $text = [System.IO.File]::ReadAllText($hostsPath)
        $patterns = @(
            '(?ms)^[ \t]*# >>> KVARCDPI: OFF >>>[ \t]*\r?\n.*?^[ \t]*# <<< KVARCDPI: OFF <<<[ \t]*(?:\r?\n|$)',
            '(?ms)^[ \t]*# >>> dpi-bypass: OFF >>>[ \t]*\r?\n.*?^[ \t]*# <<< dpi-bypass: OFF <<<[ \t]*(?:\r?\n|$)'
        )
        $updated = $text
        foreach ($p in $patterns) { $updated = [regex]::Replace($updated, $p, '') }
        if ($updated -ne $text) {
            [System.IO.File]::WriteAllText($hostsPath, $updated, [System.Text.UTF8Encoding]::new($false))
        }
    } catch {
        Write-Warning "Не удалось очистить помеченный блок hosts: $($_.Exception.Message)"
    }
}

$desktop = [Environment]::GetFolderPath('Desktop')
$startMenu = Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs'
foreach ($name in @('KVARCDPI.lnk','DPI Bypass.lnk')) {
    Remove-Item -LiteralPath (Join-Path $desktop $name) -Force
    Remove-Item -LiteralPath (Join-Path $startMenu $name) -Force
}

Remove-Item -LiteralPath $dst -Recurse -Force
Remove-Item -LiteralPath $legacy -Recurse -Force

Write-Host 'Удалено. Исключения Microsoft Defender не изменялись.'
