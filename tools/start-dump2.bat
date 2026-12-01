@echo off
cd /d "%~dp0"
"%~dp0..\vendor\windivert-release\WinDivert-2.2.2-A\x64\netdump.exe" "tcp.DstPort == 443 or tcp.SrcPort == 443" > dump2.txt 2>&1
