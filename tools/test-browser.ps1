param(
  [string]$Strategy = 'split2',
  [int]$FragSize = 16,
  [string]$BlockQuic = 'true',
  [string]$DnsDoh = 'true',
  [int]$DelayMs = 0,
  [string]$Fake = 'false',
  [int]$Hold = 90,
  [string]$Url = 'https://www.youtube.com/'
)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$dir = Join-Path $repo 'target\release\examples'
$cfg = @"
# KVARCDPI config
version=2
strategy=$Strategy
block_quic=$BlockQuic
dns_doh=$DnsDoh
frag_size=$FragSize
split_delay_ms=$DelayMs
fake_hello=$Fake
debug=true
"@
Set-Content -Path "$dir\config.txt" -Value $cfg -Encoding utf8
if (Test-Path "$dir\probe-result.txt") { Remove-Item "$dir\probe-result.txt" -Force }

# Поднимаем движок с повышенными правами и держим его живым.
Start-Process -FilePath "$dir\probe.exe" -ArgumentList "--hold=$Hold" -Verb RunAs
Start-Sleep -Seconds 6

$edge = 'C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe'
$prof = Join-Path $env:TEMP 'edge-dpi-test'
Write-Output "=== Edge -> $Url С движком ==="
$sw = [Diagnostics.Stopwatch]::StartNew()
$out = & $edge --headless --disable-gpu --no-first-run --user-data-dir="$prof" --virtual-time-budget=25000 --dump-dom $Url 2>$null
$sw.Stop()
$dom = ($out -join "`n")
Write-Output ("время: {0} с | длина DOM: {1}" -f [math]::Round($sw.Elapsed.TotalSeconds,1), $dom.Length)
if ($dom.Length -gt 0) {
  Write-Output $dom.Substring(0, [Math]::Min(400, $dom.Length))
} else {
  Write-Output 'DOM пуст — страница не загрузилась'
}
