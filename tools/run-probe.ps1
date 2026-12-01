param(
  [string]$Strategy = 'split2',
  [int]$FragSize = 16,
  [string]$BlockQuic = 'true',
  [string]$DnsDoh = 'true',
  [int]$DelayMs = 0,
  [string]$Fake = 'false',
  [string]$Debug = 'true',
  [switch]$ShowLog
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
debug=$Debug
"@
Set-Content -Path "$dir\config.txt" -Value $cfg -Encoding utf8
if (Test-Path "$dir\probe-result.txt") { Remove-Item "$dir\probe-result.txt" -Force }
if (Test-Path "$dir\kvarcdpi.log") { Remove-Item "$dir\kvarcdpi.log" -Force }
Start-Process -FilePath "$dir\probe.exe" -Verb RunAs
for ($i = 0; $i -lt 40; $i++) {
  Start-Sleep -Seconds 2
  if (Test-Path "$dir\probe-result.txt") { break }
}
if (Test-Path "$dir\probe-result.txt") { Get-Content "$dir\probe-result.txt" } else { 'результат не получен' }
if ($ShowLog) {
  Write-Output '=== ЛОГ ДВИЖКА ==='
  if (Test-Path "$dir\kvarcdpi.log") { Get-Content "$dir\kvarcdpi.log" | Select-Object -First 60 } else { 'лог пуст' }
}
