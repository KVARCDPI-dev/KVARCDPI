@echo off
cd /d C:\Users\Winstor\DpiBypass\tools
"C:\Users\Winstor\DpiBypass\vendor\windivert-release\WinDivert-2.2.2-A\x64\netdump.exe" "outbound and tcp.DstPort == 443 and tcp.PayloadLength > 0" > dump.txt 2>&1
