param([string]$Label = 'test', [switch]$WithEngine)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$dir = Join-Path $repo 'target\release\examples'
$edge = 'C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe'
$prof = Join-Path $env:TEMP "edge-$Label"

if ($WithEngine) {
  $cfg = @"
# KVARCDPI config
version=2
strategy=split2
block_quic=true
dns_doh=true
frag_size=16
split_delay_ms=0
fake_hello=false
debug=true
"@
  Set-Content -Path "$dir\config.txt" -Value $cfg -Encoding utf8
  Start-Process -FilePath "$dir\probe.exe" -ArgumentList '--hold=70' -Verb RunAs
  Start-Sleep -Seconds 6
  Write-Output 'ДВИЖОК: ВКЛЮЧЁН'
} else {
  Write-Output 'ДВИЖОК: ВЫКЛЮЧЕН'
}

Get-Process msedge -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
$sw = [Diagnostics.Stopwatch]::StartNew()
$out = & $edge --headless --disable-gpu --no-first-run --user-data-dir="$prof" --virtual-time-budget=25000 --dump-dom https://www.youtube.com/ 2>$null
$sw.Stop()
$dom = ($out -join "`n")
$ok = if ($dom -match 'ytcfg' -or $dom -match 'YouTube') { 'ЗАГРУЗИЛАСЬ' } elseif ($dom.Length -gt 0) { 'загрузилась, но не YouTube' } else { 'ПУСТО (не загрузилась)' }
Write-Output ("Edge -> youtube: {0} | {1} с | DOM {2} байт" -f $ok, [math]::Round($sw.Elapsed.TotalSeconds,1), $dom.Length)
