param(
  [string]$Root
)
# По умолчанию корень проекта — родитель папки tools/, без жёсткого пути.
if (-not $Root) { $Root = Split-Path -Parent $PSScriptRoot }
# Сборка дистрибутива: обновляет dist/, release-zip/, архив и SHA256SUMS.txt.
$ErrorActionPreference = 'Stop'
$release = Join-Path $Root 'target\release'
$dist = Join-Path $Root 'dist'
$stage = Join-Path $Root 'release-zip\KVARCDPI\app'
$zip = Join-Path $Root 'KVARCDPI.zip'

$files = @('kvarcdpi.exe', 'WinDivert.dll', 'WinDivert64.sys', 'config.txt')
foreach ($f in $files) {
  $src = Join-Path $release $f
  if (-not (Test-Path -LiteralPath $src)) { throw "Нет файла сборки: $src" }
}

# 1. dist/ — то, что ставит installer\install.bat.
New-Item -ItemType Directory -Force -Path $dist | Out-Null
foreach ($f in $files) {
  Copy-Item -LiteralPath (Join-Path $release $f) -Destination (Join-Path $dist $f) -Force
}
Copy-Item -LiteralPath (Join-Path $Root 'start.vbs') -Destination (Join-Path $dist 'start.vbs') -Force
Write-Output 'dist/ обновлён'

# 2. release-zip/ — содержимое распространяемого архива.
New-Item -ItemType Directory -Force -Path $stage | Out-Null
Remove-Item -LiteralPath (Join-Path $stage 'dpi-bypass.exe') -Force -ErrorAction SilentlyContinue
foreach ($f in $files) {
  Copy-Item -LiteralPath (Join-Path $release $f) -Destination (Join-Path $stage $f) -Force
}
Copy-Item -LiteralPath (Join-Path $Root 'crates\app\assets\KVARCDPI.ico') -Destination (Join-Path $Root 'release-zip\KVARCDPI\KVARCDPI.ico') -Force
Copy-Item -LiteralPath (Join-Path $Root 'DISCLAIMER.md') -Destination (Join-Path $Root 'release-zip\KVARCDPI\DISCLAIMER.md') -Force
Write-Output 'release-zip/ обновлён'

# 3. Архив.
if (Test-Path -LiteralPath $zip) { Remove-Item -LiteralPath $zip -Force }
Compress-Archive -Path (Join-Path $Root 'release-zip\KVARCDPI') -DestinationPath $zip -Force
Write-Output "Архив собран: $zip"

# 4. Контрольная сумма.
$hash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLower()
$sums = Join-Path $Root 'SHA256SUMS.txt'
Set-Content -LiteralPath $sums -Value "$hash  KVARCDPI.zip" -Encoding ascii
Write-Output "SHA256SUMS.txt: $hash"

# 5. Итог.
Write-Output '--- проверка ---'
foreach ($f in $files) {
  $a = (Get-FileHash -LiteralPath (Join-Path $release $f) -Algorithm SHA256).Hash
  $b = (Get-FileHash -LiteralPath (Join-Path $stage $f) -Algorithm SHA256).Hash
  $state = if ($a -eq $b) { 'OK' } else { 'РАСХОЖДЕНИЕ' }
  Write-Output ("{0,-18} {1} {2}" -f $f, $state, $a.Substring(0, 16))
}
