param([string]$Log)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
if (-not $Log) { $Log = Join-Path $repo 'target\release\examples\kvarcdpi.log' }
$lines = Get-Content $Log

# Находим sport, у которого был HOLD
$holdSport = $null
foreach ($l in $lines) {
  if ($l -match '^HOLD flow (\d+):') { $holdSport = $matches[1]; break }
}
if (-not $holdSport) { Write-Output 'HOLD не найден'; exit }
Write-Output "=== поток sport=$holdSport ==="
foreach ($l in $lines) {
  if ($l -match ("flow {0}:" -f $holdSport) -or $l -match ("sport={0} " -f $holdSport)) { Write-Output $l }
}
Write-Output ''
Write-Output '=== сводка по всем потокам: сколько PKT на один sport ==='
$pkt = $lines | Where-Object { $_ -match '^PKT sport=(\d+)' } | ForEach-Object { [regex]::Match($_, 'sport=(\d+)').Groups[1].Value }
$pkt | Group-Object | Sort-Object Count -Descending | Select-Object -First 8 | ForEach-Object { "sport=$($_.Name) пакетов=$($_.Count)" }
