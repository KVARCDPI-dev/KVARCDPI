@echo off
cd /d C:\Users\Winstor\DpiBypass\tools
"C:\Users\Winstor\DpiBypass\vendor\windivert-release\WinDivert-2.2.2-A\x64\netdump.exe" "tcp.DstPort == 443 or tcp.SrcPort == 443" > dump2.txt 2>&1
