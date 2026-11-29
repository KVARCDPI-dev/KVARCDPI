param(
  [string]$Label = 'final'
)
# Финальная проверка: GUI-приложение с автозапуском движка + реальные сайты.
$ErrorActionPreference = 'Continue'
$app = 'C:\Users\Winstor\DpiBypass\target\release'
$dir = "$app\examples"
$browser = 'C:\Program Files\Yandex\YandexBrowser\Application\Browser.exe'
$out = "$dir\final-$Label.txt"
$lines = New-Object System.Collections.Generic.List[string]
function Say($t) { $lines.Add([string]$t); Write-Output $t }

Get-Process dpi-bypass -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Get-Process Browser -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Seconds 2

Say '=== GUI-приложение (--autostart) ==='
Start-Process -FilePath "$app\dpi-bypass.exe" -ArgumentList '--autostart' -WorkingDirectory $app
Start-Sleep -Seconds 10
$proc = Get-Process dpi-bypass -ErrorAction SilentlyContinue
Say ("Приложение: {0} | окно: {1}" -f ($null -ne $proc), $(if ($proc) { $proc.MainWindowTitle } else { 'нет' }))

Say '--- прямые запросы (curl / Schannel) ---'
foreach ($u in @('https://www.youtube.com/', 'https://www.instagram.com/', 'https://vk.com/', 'https://yandex.ru/')) {
  $r = & curl.exe -sS -o NUL -w "http=%{http_code} time=%{time_total}" --max-time 15 $u 2>&1
  Say ("{0} -> {1}" -f $u, ($r -join ' '))
}

Say '--- браузер (Яндекс.Браузер) ---'
$port = 9333
$expr = 'JSON.stringify({ready:document.readyState,len:(document.body?document.body.innerText.length:0),title:document.title})'
$i = 0
foreach ($u in @('https://www.youtube.com/', 'https://www.instagram.com/', 'https://vk.com/')) {
  $i++
  $prof = "C:\Users\Winstor\AppData\Local\Temp\yb-final-$i"
  Get-Process Browser -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
  Start-Sleep -Seconds 2
  Start-Process -FilePath $browser -ArgumentList "--remote-debugging-port=$port", "--user-data-dir=$prof", "--no-first-run", "--no-default-browser-check", $u
  Start-Sleep -Seconds 22
  try {
    $raw = & 'C:\Users\Winstor\DpiBypass\tools\cdp-eval.ps1' -Port $port -Expr $expr 2>&1
    foreach ($l in $raw) { if ($l -match '^VALUE:') { Say ("{0} -> {1}" -f $u, $l) } }
  } catch { Say ("{0} -> ошибка CDP" -f $u) }
}

Get-Process Browser -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Get-Process dpi-bypass -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Set-Content -Path $out -Value ($lines -join "`r`n") -Encoding utf8
Say "ГОТОВО: $out"
