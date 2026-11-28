$ErrorActionPreference = 'SilentlyContinue'
$dst = Join-Path $env:ProgramFiles 'DPI Bypass'

Get-Process -Name 'dpi-bypass' -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 250

# Удаляем только помеченный блок, который создавали прежние версии приложения.
$hostsPath = Join-Path $env:SystemRoot 'System32\drivers\etc\hosts'
if (Test-Path -LiteralPath $hostsPath) {
    try {
        $text = [System.IO.File]::ReadAllText($hostsPath)
        $pattern = '(?ms)^[ \t]*# >>> dpi-bypass: OFF >>>[ \t]*\r?\n.*?^[ \t]*# <<< dpi-bypass: OFF <<<[ \t]*(?:\r?\n|$)'
        $updated = [regex]::Replace($text, $pattern, '')
        if ($updated -ne $text) {
            [System.IO.File]::WriteAllText($hostsPath, $updated, [System.Text.UTF8Encoding]::new($false))
        }
    } catch {
        Write-Warning "Не удалось очистить помеченный блок hosts: $($_.Exception.Message)"
    }
}

Remove-Item -Path (Join-Path ([Environment]::GetFolderPath('Desktop')) 'KVARCDPI.lnk') -Force
Remove-Item -Path (Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs\KVARCDPI.lnk') -Force
Remove-Item -Path (Join-Path ([Environment]::GetFolderPath('Desktop')) 'DPI Bypass.lnk') -Force
Remove-Item -Path (Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs\DPI Bypass.lnk') -Force
Remove-Item -Path $dst -Recurse -Force

Write-Host 'Удалено. Исключения Microsoft Defender не изменялись.'
