param(
  [string]$Label = 'ui',
  [string]$Pages = 'overview,check,settings,about'
)
# Снимки страниц приложения. Запуск от администратора (нужен WinDivert).
$ErrorActionPreference = 'Continue'
$repo = Split-Path -Parent $PSScriptRoot
$app = Join-Path $repo 'target\release'
$outDir = Join-Path $repo 'target\shots'
New-Item -ItemType Directory -Force -Path $outDir | Out-Null

Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class Win {
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
    [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr h);
}
"@

function Focus-App {
  Start-Sleep -Milliseconds 700
  $p = Get-Process kvarcdpi -ErrorAction SilentlyContinue | Select-Object -First 1
  if ($p -and $p.MainWindowHandle -ne 0) {
    [void][Win]::ShowWindow($p.MainWindowHandle, 9)   # SW_RESTORE
    [void][Win]::BringWindowToTop($p.MainWindowHandle)
    [void][Win]::SetForegroundWindow($p.MainWindowHandle)
    Start-Sleep -Milliseconds 900
    return $true
  }
  return $false
}

function Capture($path) {
  $bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $bmp = New-Object System.Drawing.Bitmap $bounds.Width, $bounds.Height
  $gfx = [System.Drawing.Graphics]::FromImage($bmp)
  $gfx.CopyFromScreen($bounds.Location, [System.Drawing.Point]::Empty, $bounds.Size)
  $bmp.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
  $gfx.Dispose(); $bmp.Dispose()
}

foreach ($page in $Pages.Split(',')) {
  Get-Process kvarcdpi -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
  Start-Sleep -Seconds 2
  Start-Process -FilePath "$app\kvarcdpi.exe" -ArgumentList "--page=$page" -WorkingDirectory $app
  Start-Sleep -Seconds 8
  $ok = Focus-App
  $path = Join-Path $outDir "$Label-$page.png"
  Capture $path
  Write-Output ("{0} -> {1} (окно на переднем плане: {2})" -f $page, $path, $ok)
}

Get-Process kvarcdpi -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Write-Output 'ГОТОВО'
