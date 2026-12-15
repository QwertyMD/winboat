if (Test-Path 'Z:\') {
    exit 0
}
$client = New-Object System.Net.Sockets.TcpClient
try {
    $iar = $client.BeginConnect('10.0.2.4', 445, $null, $null)
    if ($iar.AsyncWaitHandle.WaitOne(400) -and $client.Connected) {
        $client.EndConnect($iar)
        $client.Close()
        & net use Z: '\\10.0.2.4\qemu' /persistent:yes 2>&1 | Out-Null
    } else {
        $client.Close()
    }
} catch {
    $client.Close()
}
