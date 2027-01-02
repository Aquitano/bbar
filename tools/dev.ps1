# Runs this checkout's bbar in place of the installed one, with data of its own. The installed one comes back afterwards.
param([switch]$New)
$ErrorActionPreference = 'Stop'
Set-Location "$PSScriptRoot\.."
$data = Join-Path $env:LOCALAPPDATA 'bbar-dev'
$installed = Join-Path $env:LOCALAPPDATA 'Programs\bbar\bbar.exe'

New-Item -ItemType Directory -Force target | Out-Null
$preview = "$PWD\target\bbar-dev.exe"
# Two of them, because a small one waits to bring the other back after a mistake.
function Get-Preview { Get-Process bbar-dev -ErrorAction SilentlyContinue | Where-Object Path -eq $preview }
# An earlier preview still holds the hotkey and the data.
Get-Preview | Stop-Process -PassThru | Wait-Process
blood build --dev -o $preview
if ($LASTEXITCODE) { exit $LASTEXITCODE }

if ($New -and (Test-Path -LiteralPath $data)) { Remove-Item -LiteralPath $data -Recurse -Force }
$others = @(Get-Process bbar -ErrorAction SilentlyContinue | Where-Object Path -eq $installed)
$others | Stop-Process -PassThru | Wait-Process
try {
    $env:BBAR_DATA = $data
    # Under a name of its own it also leaves the startup entry of the installed one alone.
    $env:BBAR_ID = 'dev.aquitano.bbar.dev'
    Start-Process $preview
    Write-Host "`nbbar runs from this checkout. Quit it in the tray, or press Ctrl+C here, to get yours back."
    while (Get-Preview) { Start-Sleep -Milliseconds 300 }
}
finally {
    $env:BBAR_DATA = $null
    $env:BBAR_ID = $null
    # The installed one cannot have the hotkey before this one is gone.
    Get-Preview | Stop-Process -PassThru | Wait-Process
    if ($others) { Start-Process $installed -ArgumentList '--background' }
}
