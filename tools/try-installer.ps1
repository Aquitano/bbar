# Installs, updates and removes target\bbar-windows-x64-setup.exe. Only for a PC without bbar, such as the one that builds a release.
$ErrorActionPreference = 'Stop'
$folder = "$env:LOCALAPPDATA\Programs\bbar"
$start = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
if ((Test-Path $folder) -or (Get-Process bbar -ErrorAction Ignore)) { throw 'bbar is here already.' }

function Invoke-Silent([string]$File) {
    $process = Start-Process $File '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART' -PassThru
    if (-not $process.WaitForExit(120000)) { throw "$File does not end." }
    if ($process.ExitCode) { throw "$File failed with $($process.ExitCode)." }
}
function Get-Bbar {
    Start-Sleep 5
    $process = Get-Process bbar -ErrorAction Ignore | Where-Object Path -eq "$folder\bbar.exe"
    if (-not $process) { throw 'bbar does not run after the installation.' }
    # The other one is its watcher.
    ($process | Sort-Object StartTime)[0].Id
}

Invoke-Silent "$PSScriptRoot\..\target\bbar-windows-x64-setup.exe"
$first = Get-Bbar
if ((Get-ItemProperty $start).'dev.aquitano.bbar' -ne "`"$folder\bbar.exe`" --background") { throw 'bbar does not start with Windows.' }
if (-not (Test-Path "$folder\Inter.ttc")) { throw 'The launcher fonts are missing.' }
if (-not (Test-Path "$folder\blood-tree.exe")) { throw 'blood-tree is missing.' }

Remove-ItemProperty $start 'dev.aquitano.bbar'
New-Item -ItemType File -Path "$folder\bbar_core.dll" | Out-Null
Invoke-Silent "$PSScriptRoot\..\target\bbar-windows-x64-setup.exe"
if (Test-Path "$folder\bbar_core.dll") { throw 'The update left the old core DLL behind.' }
if ((Get-Bbar) -eq $first) { throw 'The update left the old bbar running.' }
if ((Get-ItemProperty $start -ErrorAction Ignore).'dev.aquitano.bbar') { throw 'The update starts bbar with Windows again.' }

Invoke-Silent "$folder\unins000.exe"
Start-Sleep 5
if (Get-Process bbar -ErrorAction Ignore) { throw 'bbar still runs.' }
if (Test-Path $folder) { throw "Still there: $(Get-ChildItem $folder -Name)" }
'The installer installs, updates and removes bbar.'
