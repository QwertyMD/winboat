# Tells which parts of WinBoat's install-drivers.ps1 are in this Windows, as one line of JSON.
# The WinBoat Guest Server runs this, so that nobody has to tick off the setup by hand.
$ErrorActionPreference = 'Stop'

# The same folder and number install-drivers.ps1 uses.
$nvidiaInf = 'C:\Windows\System32\HostDriverStore\FileRepository\nv_dispi.inf_amd64_gpupv\nv_dispi.inf'
$renderId = [regex]::Escape('PCI\VEN_10DE&DEV_2BFE')

$display = @(Get-PnpDevice -Class Display -PresentOnly -ErrorAction SilentlyContinue | Where-Object {
    (Get-PnpDeviceProperty -InstanceId $_.InstanceId -KeyName DEVPKEY_Device_HardwareIds -ErrorAction SilentlyContinue).Data -contains 'Root\GuesthouseDisplay'
})
# Looking in the driver store takes a moment, where Get-WindowsDriver takes many seconds.
$identity = @(Get-Item -Path 'C:\Windows\System32\DriverStore\FileRepository\guesthouse-render*\guesthouse-render*.inf' -ErrorAction SilentlyContinue |
    Where-Object { Select-String -LiteralPath $_.FullName -Pattern $renderId -Quiet })

[pscustomobject]@{
    nvidia   = Test-Path -LiteralPath $nvidiaInf
    display  = $display.Count -gt 0
    identity = $identity.Count -gt 0
} | ConvertTo-Json -Compress
