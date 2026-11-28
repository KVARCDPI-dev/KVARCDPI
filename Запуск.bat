@echo off
title KVARCDPI
setlocal
set "APP=%~dp0target\release\dpi-bypass.exe"
if not exist "%APP%" (
    echo KVARCDPI executable not found: "%APP%"
    echo Build it with: cargo build --release
    pause
    exit /b 1
)
start "" "%APP%"
