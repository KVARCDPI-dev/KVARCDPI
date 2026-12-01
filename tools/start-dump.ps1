$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$vendor = Join-Path $repo 'vendor\windivert-release\WinDivert-2.2.2-A\x64'
$dump = Join-Path $PSScriptRoot 'dump.txt'
if (Test-Path $dump) { Remove-Item $dump -Force }
$cmd = "`"$vendor\netdump.exe`" `"outbound and tcp.DstPort == 443 and tcp.PayloadLength > 0`" > `"$dump`" 2>&1"
Start-Process -FilePath 'cmd.exe' -ArgumentList '/c', $cmd -Verb RunAs | Out-Null
Start-Sleep -Seconds 3
Write-Output 'netdump запущен'
