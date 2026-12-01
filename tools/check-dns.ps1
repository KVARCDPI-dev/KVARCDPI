param(
  [string]$Label = 'dns'
)
# Диагностика DNS-перехвата: нужен запуск от администратора.
$ErrorActionPreference = 'Continue'
$repo = Split-Path -Parent $PSScriptRoot
$dir = Join-Path $repo 'target\release\examples'
$out = "$dir\dns-$Label.txt"
$lines = New-Object System.Collections.Generic.List[string]
function Say($t) { $lines.Add([string]$t); Write-Output $t }

Get-Process probe -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Seconds 1
$cfg = @"
version=2
strategy=frag
block_quic=true
dns_doh=true
frag_size=40
split_delay_ms=0
fake_hello=false
debug=true
sni_filter=
"@
Set-Content -Path "$dir\config.txt" -Value $cfg -Encoding utf8
if (Test-Path "$dir\kvarcdpi.log") { Remove-Item "$dir\kvarcdpi.log" -Force }

Start-Process -FilePath "$dir\probe.exe" -ArgumentList "--hold=70" -WorkingDirectory $dir
Start-Sleep -Seconds 8
Say '--- nslookup www.youtube.com 8.8.8.8 ---'
Say ((& nslookup.exe www.youtube.com 8.8.8.8 2>&1) -join "`r`n")
Say '--- Resolve-DnsName www.youtube.com -Server 8.8.8.8 ---'
Say ((& Resolve-DnsName www.youtube.com -Server 8.8.8.8 -Type A -ErrorAction SilentlyContinue | Out-String))
Say '--- системный резолвер (Get-DnsClientServerAddress) ---'
Say ((& Get-DnsClientServerAddress -AddressFamily IPv4 -ErrorAction SilentlyContinue | Select-Object InterfaceAlias, ServerAddresses | Out-String))
Say '--- curl https://www.youtube.com/ ---'
Say ((& curl.exe -sS -o NUL -w "http=%{http_code} time=%{time_total}`n" --max-time 15 https://www.youtube.com/ 2>&1) -join "`r`n")
Say '--- curl https://yandex.ru/ ---'
Say ((& curl.exe -sS -o NUL -w "http=%{http_code} time=%{time_total}`n" --max-time 15 https://yandex.ru/ 2>&1) -join "`r`n")
Say '--- лог движка (хвост) ---'
if (Test-Path "$dir\kvarcdpi.log") { Say (((Get-Content "$dir\kvarcdpi.log" | Select-Object -Last 40) -join "`r`n")) }
Say '--- статистика пробы ---'
if (Test-Path "$dir\probe-result.txt") { Say ((Get-Content "$dir\probe-result.txt") -join "`r`n") }
Get-Process probe -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Set-Content -Path $out -Value ($lines -join "`r`n") -Encoding utf8
Say "ГОТОВО: $out"
