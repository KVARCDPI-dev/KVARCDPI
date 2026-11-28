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
  [int]$Hold = 90,
  [int]$Wait = 25
)
$ErrorActionPreference = 'Stop'
$dir = 'C:\Users\Winstor\DpiBypass\target\release\examples'
$browser = 'C:\Program Files\Yandex\YandexBrowser\Application\Browser.exe'
$prof = "C:\Users\Winstor\AppData\Local\Temp\yb-$Label"

Get-Process Browser -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Get-Process msedge -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Seconds 2

if ($WithEngine) {
  $cfg = @"
# DPI Bypass config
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
  if (Test-Path "$dir\dpi-bypass.log") { Remove-Item "$dir\dpi-bypass.log" -Force }
  Start-Process -FilePath "$dir\probe.exe" -ArgumentList "--hold=$Hold" -Verb RunAs
  Start-Sleep -Seconds 6
  Write-Output "ДВИЖОК: ВКЛЮЧЁН (strategy=$Strategy quic=$BlockQuic doh=$DnsDoh delay=$DelayMs)"
} else {
  Write-Output 'ДВИЖОК: ВЫКЛЮЧЕН'
}

$port = 9333
Start-Process -FilePath $browser -ArgumentList "--remote-debugging-port=$port", "--user-data-dir=$prof", "--no-first-run", "--no-default-browser-check", $Url
Start-Sleep -Seconds $Wait

& "$PSScriptRoot\cdp-eval.ps1" -Port $port -Expr 'JSON.stringify({ready:document.readyState,len:(document.body?document.body.innerText.length:0),head:document.title,err:(document.body?document.body.innerText.slice(0,160):"")})'
& "$PSScriptRoot\cdp-eval.ps1" -Port $port -Expr 'performance.getEntriesByType("resource").length + " ресурсов, ошибок: " + performance.getEntriesByType("resource").filter(function(r){return r.responseStatus===0||r.transferSize===0}).length'

Get-Process Browser -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Get-Process probe -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
