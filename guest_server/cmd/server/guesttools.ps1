# Installs Guesthouse's guest tools (agent service, session helper) from a staged folder.
# The WinBoat Guest Server runs this as SYSTEM. The desktop viewer needs the agent for its
# clipboard, so without this copying between Linux and the Windows desktop does nothing.
#
# The last line of the output is the answer of guest-tools.ps1, which the host reads.
param(
    [Parameter(Mandatory)][string]$Stage,
    [Parameter(Mandatory)][string]$ToolsVersion
)
$ErrorActionPreference = 'Stop'

$agentPort = 8765
$dataDir = Join-Path $env:ProgramData 'Guesthouse'
$programDir = Join-Path $env:ProgramFiles 'Guesthouse'
foreach ($folder in $programDir, $dataDir) { [void][IO.Directory]::CreateDirectory($folder) }

# Limits Guesthouse's guest scripts to its own two folders, away from C:\gpupv and the sign-in settings.
$alsoStartsPc = $true

# SYSTEM runs what is in these folders, so other accounts may only read them.
. (Join-Path $Stage 'guest-rights.ps1') | Out-Null

# The file is created empty and locked down before the token goes in, so no other account can read it.
$tokenFile = Join-Path $dataDir 'token.txt'
$token = [IO.File]::ReadAllText((Join-Path $Stage 'token')).Trim()
$current = if (Test-Path -LiteralPath $tokenFile) { [IO.File]::ReadAllText($tokenFile).Trim() } else { '' }
if ($current -cne $token) {
    [IO.File]::Delete($tokenFile)
    [IO.File]::Open($tokenFile, 'CreateNew', 'Write', 'None').Dispose()
    & icacls.exe $tokenFile /inheritance:r /grant:r '*S-1-5-18:F' '*S-1-5-32-544:F' | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "could not restrict access to $tokenFile" }
    [IO.File]::WriteAllText($tokenFile, $token)
}

# Only the host end of QEMU's user network may reach the agent.
if (-not (Get-NetFirewallRule -DisplayName 'gpupv-agent' -ErrorAction SilentlyContinue)) {
    New-NetFirewallRule -DisplayName 'gpupv-agent' -Direction Inbound -Protocol TCP -LocalPort $agentPort -RemoteAddress 10.0.2.2 -Action Allow | Out-Null
}

function Read-Folder([string]$Folder) {
    $found = @{}
    foreach ($file in @(Get-ChildItem -LiteralPath $Folder -File -Recurse)) {
        $found[$file.FullName.Substring($Folder.Length + 1)] = [IO.File]::ReadAllBytes($file.FullName)
    }
    $found
}
$files = Read-Folder (Join-Path $Stage 'files')
$refresh = Read-Folder (Join-Path $Stage 'refresh')
$version = $ToolsVersion
$answer = @(. (Join-Path $Stage 'guest-tools.ps1'))[-1]

# A new service only starts with Windows, and the clipboard is wanted now. During a hand-over the
# service belongs to handover.ps1.
if ("$answer" -match '^tools (installed|current)') {
    $agent = Get-Service -Name 'GuesthouseAgent' -ErrorAction SilentlyContinue
    if ($agent -and $agent.Status -ne 'Running') { Start-Service -InputObject $agent }
}
$answer
