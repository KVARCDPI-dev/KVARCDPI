param(
    [string]$DnsServer
)

$ErrorActionPreference = 'Stop'
$HostName = 'www.youtube.com'
$Port = 443
$TimeoutMs = 10000
$Node = Get-Command node.exe -ErrorAction SilentlyContinue

Write-Host ('=== Прямое соединение с {0}:{1} ===' -f $HostName, $Port)

try {
    if ($DnsServer) {
        $Records = Resolve-DnsName -Name $HostName -Type A -Server $DnsServer -DnsOnly -ErrorAction Stop |
            Where-Object { $_.Type -eq 'A' -and $_.IPAddress }
        $Addresses = @($Records | ForEach-Object { [System.Net.IPAddress]::Parse($_.IPAddress) })
    } else {
        $Addresses = @([System.Net.Dns]::GetHostAddresses($HostName) | Where-Object { $_.AddressFamily -eq [System.Net.Sockets.AddressFamily]::InterNetwork })
    }
    if (-not $Addresses -or $Addresses.Count -eq 0) {
        throw ('DNS не вернул IPv4-адресов для {0}' -f $HostName)
    }
    if ($DnsServer) {
        Write-Host ('DNS OK через {0}: {1}' -f $DnsServer, ($Addresses -join ', ')) -ForegroundColor Green
    } else {
        Write-Host ('DNS OK через системный резолвер: {0}' -f ($Addresses -join ', ')) -ForegroundColor Green
    }
} catch {
    Write-Host ('DNS FAIL: {0}' -f $_.Exception.Message) -ForegroundColor Red
    exit 1
}

$Connected = $false
foreach ($Address in $Addresses) {
    $Tcp = $null
    $Ssl = $null
    $Async = $null
    $TempJsPath = $null
    try {
        $Tcp = [System.Net.Sockets.TcpClient]::new($Address.AddressFamily)
        $Async = $Tcp.BeginConnect($Address, $Port, $null, $null)
        if (-not $Async.AsyncWaitHandle.WaitOne($TimeoutMs)) {
            throw ('TCP timeout after {0}ms' -f $TimeoutMs)
        }
        $Tcp.EndConnect($Async)
        Write-Host ('TCP OK: {0}:{1}' -f $Address, $Port) -ForegroundColor Green

        if ($Node) {
            # Node/OpenSSL обходит локальную ошибку Windows Schannel
            # SEC_E_NO_CREDENTIALS и проверяет сертификат для того же SNI.
            $Tcp.Dispose()
            $Tcp = $null
            $Js = @'
const tls = require('tls');
const host = process.argv[2];
const ip = process.argv[3];
const timeout = Number(process.argv[4] || 10000);
const lookup = (_host, options, callback) => {
  if (options && options.all) callback(null, [{ address: ip, family: 4 }]);
  else callback(null, ip, 4);
};
const socket = tls.connect({
  host,
  port: 443,
  servername: host,
  rejectUnauthorized: true,
  timeout,
  lookup
}, () => {
  const certificate = socket.getPeerCertificate();
  console.log(`TLS OK: ${socket.getProtocol()}; cipher: ${socket.getCipher().name}`);
  console.log(`Сертификат: ${certificate.subject?.CN || certificate.subject?.O || 'проверен'}`);
  console.log(`Проверка сертификата: ${socket.authorized ? 'OK' : 'FAIL'}`);
  socket.end();
});
socket.setTimeout(timeout);
socket.on('timeout', () => {
  console.error(`TLS TIMEOUT after ${timeout}ms`);
  socket.destroy(new Error('TLS timeout'));
});
socket.on('error', error => {
  console.error('TLS FAIL:', error.code || '', error.message);
  process.exitCode = 1;
});
'@
            $TempJsPath = Join-Path ([System.IO.Path]::GetTempPath()) ('check-youtube-tls-{0}.js' -f [guid]::NewGuid().ToString('N'))
            [System.IO.File]::WriteAllText($TempJsPath, $Js, [System.Text.UTF8Encoding]::new($false))
            & $Node.Source $TempJsPath $HostName $Address.ToString() $TimeoutMs
            if ($LASTEXITCODE -ne 0) {
                throw ('Node/OpenSSL TLS handshake завершился с кодом {0}' -f $LASTEXITCODE)
            }
        } else {
            $NetworkStream = $Tcp.GetStream()
            $NetworkStream.ReadTimeout = $TimeoutMs
            $NetworkStream.WriteTimeout = $TimeoutMs
            $Ssl = [System.Net.Security.SslStream]::new($NetworkStream, $false)
            $Ssl.AuthenticateAsClient($HostName) # SNI и проверка сертификата
            Write-Host ('TLS OK: {0}; шифр: {1} {2} bit' -f $Ssl.SslProtocol, $Ssl.CipherAlgorithm, $Ssl.CipherStrength) -ForegroundColor Green
            Write-Host ('Сертификат: {0}' -f $Ssl.RemoteCertificate.Subject)
        }
        $Connected = $true
        break
    } catch {
        Write-Host ('Не прошло для {0}: {1}' -f $Address, $_.Exception.Message) -ForegroundColor Yellow
    } finally {
        if ($Ssl) {
            $Ssl.Dispose()
        }
        if ($Tcp) {
            if ($Async -and $Async.AsyncWaitHandle) {
                $Async.AsyncWaitHandle.Close()
            }
            $Tcp.Dispose()
        }
        if ($TempJsPath -and (Test-Path -LiteralPath $TempJsPath)) {
            Remove-Item -LiteralPath $TempJsPath -Force -ErrorAction SilentlyContinue
        }
    }
}

if (-not $Connected) {
    Write-Host 'Итог: ни один адрес не завершил прямой TLS handshake.' -ForegroundColor Red
    Write-Host 'Это проверяет прямое соединение, а не прокси/маршрут или уже открытую вкладку браузера.'
    exit 2
}

Write-Host 'Итог: прямой TLS handshake с проверкой сертификата успешен.' -ForegroundColor Green
