param([string]$File, [string]$Ip = '142.251.154.4')
$ErrorActionPreference = 'Stop'
if (-not $File) { $File = Join-Path $PSScriptRoot 'dump2.txt' }

function Get-Checksum([byte[]]$data) {
    $sum = 0
    for ($i = 0; $i + 1 -lt $data.Length; $i += 2) { $sum += ($data[$i] -shl 8) + $data[$i + 1] }
    if ($data.Length % 2 -eq 1) { $sum += $data[$data.Length - 1] -shl 8 }
    while ($sum -gt 0xFFFF) { $sum = ($sum -band 0xFFFF) + ($sum -shr 16) }
    return (-bnot $sum) -band 0xFFFF
}

$txt = Get-Content $File -Raw
$blocks = $txt -split '(?m)^Packet \['
$n = 0
foreach ($b in $blocks) {
    if ($b -notmatch [regex]::Escape($Ip)) { continue }
    if ($b -notmatch 'Direction=outbound') { continue }
    $hex = ''
    foreach ($line in ($b -split "`n")) {
        if ($line -match '^\s+([0-9A-F]{8,64})\s*$') { $hex += $matches[1] }
    }
    if ($hex.Length -lt 80) { continue }
    $bytes = New-Object byte[] ($hex.Length / 2)
    for ($i = 0; $i -lt $bytes.Length; $i++) { $bytes[$i] = [Convert]::ToByte($hex.Substring($i * 2, 2), 16) }
    $ihl = ($bytes[0] -band 0x0F) * 4
    $total = ($bytes[2] -shl 8) + $bytes[3]
    if ($bytes[9] -ne 6) { continue }
    $tcpLen = $total - $ihl
    if ($tcpLen -lt 20 -or $total -gt $bytes.Length) { continue }
    $captured = ($bytes[$ihl + 16] -shl 8) + $bytes[$ihl + 17]
    $seg = New-Object byte[] $tcpLen
    [Array]::Copy($bytes, $ihl, $seg, 0, $tcpLen)
    $seg[16] = 0; $seg[17] = 0
    $pseudo = New-Object byte[] 12
    [Array]::Copy($bytes, 12, $pseudo, 0, 4)
    [Array]::Copy($bytes, 16, $pseudo, 4, 4)
    $pseudo[8] = 0; $pseudo[9] = 6
    $pseudo[10] = ($tcpLen -shr 8) -band 0xFF
    $pseudo[11] = $tcpLen -band 0xFF
    $all = New-Object byte[] ($pseudo.Length + $seg.Length)
    [Array]::Copy($pseudo, 0, $all, 0, 12)
    [Array]::Copy($seg, 0, $all, 12, $seg.Length)
    $calc = Get-Checksum $all
    $n++
    $seq = ([regex]::Match($b, 'SeqNum=(\d+)')).Groups[1].Value
    $ts = ([regex]::Match($b, 'Timestamp=([\d.]+)')).Groups[1].Value
    $ipid = ([regex]::Match($b, 'Id=0x([0-9A-F]+)')).Groups[1].Value
    $ok = if ($calc -eq $captured) { 'OK  ' } else { 'BAD ' }
    Write-Output ("{0} ts={1,-10} seq={2,-12} ipid={3,-6} payload={4,-6} captured=0x{5:X4} calc=0x{6:X4}" -f $ok, $ts, $seq, $ipid, ($tcpLen - (($bytes[$ihl + 12] -shr 4) * 4)), $captured, $calc)
}
