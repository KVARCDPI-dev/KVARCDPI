param(
  [string]$Label = 'ui'
)
# Запуск GUI от администратора + снимок экрана для проверки интерфейса.
$ErrorActionPreference = 'Continue'
$repo = Split-Path -Parent $PSScriptRoot
$dir = Join-Path $repo 'target\release'
$shot = Join-Path $repo "target\$Label.png"
$log = Join-Path $repo "target\$Label.txt"

Get-Process kvarcdpi -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Seconds 1
Start-Process -FilePath "$dir\kvarcdpi.exe" -WorkingDirectory $dir
Start-Sleep -Seconds 12

Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$bmp = New-Object System.Drawing.Bitmap $bounds.Width, $bounds.Height
$gfx = [System.Drawing.Graphics]::FromImage($bmp)
$gfx.CopyFromScreen($bounds.Location, [System.Drawing.Point]::Empty, $bounds.Size)
$bmp.Save($shot, [System.Drawing.Imaging.ImageFormat]::Png)
$gfx.Dispose(); $bmp.Dispose()

$proc = Get-Process kvarcdpi -ErrorAction SilentlyContinue
$info = "Приложение запущено: $($null -ne $proc)"
if ($proc) { $info += " | PID=$($proc.Id) | окон=$($proc.MainWindowTitle)" }
Set-Content -Path $log -Value $info -Encoding utf8
Write-Output $info
Write-Output "Снимок: $shot"
Get-Process kvarcdpi -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
