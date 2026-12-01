param(
  [string]$Label = 'v',
  [string]$Strategy = 'frag',
  [int]$FragSize = 40,
  [string]$Url = 'https://www.youtube.com/',
  [int]$Hold = 90,
  [int]$Wait = 25
)
# Полная проверка в одном запуске (нужны права администратора для WinDivert).
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$dir = Join-Path $repo 'target\release\examples'
$browser = 'C:\Program Files\Yandex\YandexBrowser\Application\Browser.exe'
$prof = Join-Path $env:TEMP "yb-$Label"
$out = "$dir\verify-$Label.txt"
$lines = New-Object System.Collections.Generic.List[string]
function Say($t) { $lines.Add([string]$t); Write-Output $t }

Get-Process Browser -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Get-Process msedge -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Get-Process probe -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Seconds 2

$cfg = @"
# KVARCDPI config
version=2
strategy=$Strategy
block_quic=true
dns_doh=true
frag_size=$FragSize
split_delay_ms=0
fake_hello=false
debug=false
sni_filter=
"@
Set-Content -Path "$dir\config.txt" -Value $cfg -Encoding utf8
if (Test-Path "$dir\kvarcdpi.log") { Remove-Item "$dir\kvarcdpi.log" -Force }

Say "=== ДВИЖОК: стратегия=$Strategy frag=$FragSize, цель=$Url ==="
Start-Process -FilePath "$dir\probe.exe" -ArgumentList "--hold=$Hold" -WorkingDirectory $dir
Start-Sleep -Seconds 6

# Проверка curl (Schannel — «обычный» TLS-клиент, в отличие от rustls).
foreach ($u in @('https://www.youtube.com/', 'https://yandex.ru/')) {
  $r = & curl.exe -sS -o NUL -w "http=%{http_code} time=%{time_total}" --max-time 12 $u 2>&1
  Say ("CURL {0} -> {1}" -f $u, ($r -join ' '))
}

$port = 9333
Start-Process -FilePath $browser -ArgumentList "--remote-debugging-port=$port", "--user-data-dir=$prof", "--no-first-run", "--no-default-browser-check", $Url
Start-Sleep -Seconds $Wait
try {
  $tabs = Invoke-RestMethod -Uri "http://127.0.0.1:$port/json" -TimeoutSec 10
  $page = $tabs | Where-Object { $_.type -eq 'page' -and $_.url -notmatch 'about:' } | Select-Object -First 1
  if ($page) { Say ("БРАУЗЕР: url={0} | title={1}" -f $page.url, $page.title) } else { Say 'БРАУЗЕР: вкладка не найдена' }
} catch {
  Say ("БРАУЗЕР: ошибка чтения вкладок: {0}" -f $_.Exception.Message)
}
$expr = 'JSON.stringify({ready:document.readyState,len:(document.body?document.body.innerText.length:0),title:document.title,text:(document.body?document.body.innerText.slice(0,120):"")})'
try {
  $raw = & (Join-Path $PSScriptRoot 'cdp-eval.ps1') -Port $port -Expr $expr 2>&1
  foreach ($l in $raw) { if ($l -match '^VALUE:') { Say ("СТРАНИЦА: {0}" -f $l) } }
} catch {
  Say ("СТРАНИЦА: ошибка CDP: {0}" -f $_.Exception.Message)
}

Get-Process Browser -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Get-Process probe -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Set-Content -Path $out -Value ($lines -join "`r`n") -Encoding utf8
Say "ГОТОВО: $out"
