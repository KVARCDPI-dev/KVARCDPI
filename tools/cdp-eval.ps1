param(
  [int]$Port = 9333,
  [string]$Expr = 'document.readyState'
)
$ErrorActionPreference = 'Stop'
$tabs = Invoke-RestMethod -Uri "http://127.0.0.1:$Port/json" -TimeoutSec 8
$page = $tabs | Where-Object { $_.type -eq 'page' -and $_.url -notmatch 'about:' } | Select-Object -First 1
if (-not $page) { Write-Output 'НЕТ СТРАНИЦЫ'; exit 1 }
Write-Output ("URL: {0}" -f $page.url)
Write-Output ("TITLE: {0}" -f $page.title)

$ws = [System.Net.WebSockets.ClientWebSocket]::new()
$uri = [Uri]$page.webSocketDebuggerUrl
$cts = [Threading.CancellationTokenSource]::new()
$cts.CancelAfter(15000)
$ws.ConnectAsync($uri, $cts.Token).GetAwaiter().GetResult()

$msg = @{ id = 1; method = 'Runtime.evaluate'; params = @{ expression = $Expr; returnByValue = $true; awaitPromise = $true } } | ConvertTo-Json -Depth 8 -Compress
$bytes = [Text.Encoding]::UTF8.GetBytes($msg)
$seg = [ArraySegment[byte]]::new($bytes)
$ws.SendAsync($seg, [System.Net.WebSockets.WebSocketMessageType]::Text, $true, $cts.Token).GetAwaiter().GetResult()

$buf = New-Object byte[] 65536
$out = New-Object System.Text.StringBuilder
do {
  $rseg = [ArraySegment[byte]]::new($buf)
  $res = $ws.ReceiveAsync($rseg, $cts.Token).GetAwaiter().GetResult()
  [void]$out.Append([Text.Encoding]::UTF8.GetString($buf, 0, $res.Count))
} while (-not $res.EndOfMessage)
$raw = $out.ToString()
try {
  $j = $raw | ConvertFrom-Json
  if ($j.result.result.value -ne $null) { Write-Output ("VALUE: {0}" -f $j.result.result.value) }
  else { Write-Output ("RAW: {0}" -f $raw) }
} catch {
  Write-Output ("RAW: {0}" -f $raw)
}
$ws.CloseAsync('NormalClosure', 'bye', $cts.Token).GetAwaiter().GetResult()
