param(
  [switch]$WithEngine,
  [string]$Url = 'https://www.youtube.com/',
  [string]$Label = 'x',
  [string]$Strategy = 'split2',
  [string]$BlockQuic = 'true',
  [string]$DnsDoh = 'true',
  [int]$FragSize = 16,
  [int]$DelayMs = 0,
  [string]$Fake = 'false',
  [int]$Hold = 80
)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$dir = Join-Path $repo 'target\release\examples'
$browser = 'C:\Program Files\Yandex\YandexBrowser\Application\Browser.exe'
$prof = Join-Path $env:TEMP "yb-$Label"

Get-Process Browser -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Get-Process msedge -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Seconds 2

if ($WithEngine) {
  $cfg = @"
# KVARCDPI config
version=2
strategy=$Strategy
block_quic=$BlockQuic
dns_doh=$DnsDoh
frag_size=$FragSize
split_delay_ms=$DelayMs
fake_hello=$Fake
debug=false
"@
  Set-Content -Path "$dir\config.txt" -Value $cfg -Encoding utf8
  if (Test-Path "$dir\kvarcdpi.log") { Remove-Item "$dir\kvarcdpi.log" -Force }
  Start-Process -FilePath "$dir\probe.exe" -ArgumentList "--hold=$Hold" -Verb RunAs
  Start-Sleep -Seconds 6
  Write-Output "ДВИЖОК: ВКЛЮЧЁН (strategy=$Strategy quic=$BlockQuic doh=$DnsDoh)"
} else {
  Write-Output 'ДВИЖОК: ВЫКЛЮЧЕН'
}

$port = 9333
Start-Process -FilePath $browser -ArgumentList "--remote-debugging-port=$port", "--user-data-dir=$prof", "--no-first-run", "--no-default-browser-check", $Url
Start-Sleep -Seconds 15
for ($i = 0; $i - 0; $i++) {
  Start-Sleep -Seconds 5
  try {
    $tabs = Invoke-RestMethod -Uri "http://127.0.0.1:$port/json" -TimeoutSec 8
    $page = $tabs | Where-Object { $_.type -eq 'page' -and $_.url -notmatch 'about:' } | Select-Object -First 1
    if ($page -and $page.title -and $page.title -ne 'www.youtube.com') {
      Write-Output ("ВКЛАДКА: url={0} | title={1}" -f $page.url, $page.title)
      break
    }
  } catch { }
}
try {
  $tabs = Invoke-RestMethod -Uri "http://127.0.0.1:$port/json" -TimeoutSec 8
  foreach ($t in $tabs | Where-Object { $_.type -eq 'page' }) {
    Write-Output ("ИТОГ: url={0} | title={1}" -f $t.url, $t.title)
  }
} catch {
  Write-Output "не удалось получить вкладки: $($_.Exception.Message)"
}
if (Test-Path "$dir\probe-result.txt") {
  Write-Output '--- ПРОБА ---'
  Get-Content "$dir\probe-result.txt" | Select-Object -Last 4
}
Get-Process Browser -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Get-Process probe -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
