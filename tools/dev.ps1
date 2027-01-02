# Runs this checkout's bbar in place of the installed one, with data of its own. The installed one comes back afterwards.
param([switch]$New)
$ErrorActionPreference = 'Stop'
Set-Location "$PSScriptRoot\.."
$data = Join-Path $env:LOCALAPPDATA 'bbar-dev'
$installed = Join-Path $env:LOCALAPPDATA 'Programs\bbar\bbar.exe'
$startup = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'

New-Item -ItemType Directory -Force target | Out-Null
$preview = "$PWD\target\bbar-dev.exe"
# An earlier preview still holds the hotkey and the data.
Get-Process bbar-dev -ErrorAction SilentlyContinue | Where-Object Path -eq $preview | Stop-Process -PassThru | Wait-Process
blood build --dev -o $preview
if ($LASTEXITCODE) { exit $LASTEXITCODE }

if ($New -and (Test-Path -LiteralPath $data)) { Remove-Item -LiteralPath $data -Recurse -Force }
$others = @(Get-Process bbar -ErrorAction SilentlyContinue | Where-Object Path -eq $installed)
$starts = @{}
foreach ($name in 'dev.aquitano.bbar', 'bbar') { $starts[$name] = (Get-ItemProperty $startup -Name $name -ErrorAction SilentlyContinue).$name }
$others | Stop-Process -PassThru | Wait-Process
$bbar = $null
try {
    $env:BBAR_DATA = $data
    $bbar = Start-Process $preview -PassThru
    Write-Host "`nbbar runs from this checkout. Quit it in the tray, or press Ctrl+C here, to get yours back."
    while (-not $bbar.WaitForExit(300)) { }
}
finally {
    $env:BBAR_DATA = $null
    if ($bbar -and -not $bbar.HasExited) { $bbar.Kill() }
    # Turning "Start with Windows" on or off in the preview must not change it for the installed one.
    foreach ($name in @($starts.Keys)) {
        if ((Get-ItemProperty $startup -Name $name -ErrorAction SilentlyContinue).$name -eq $starts[$name]) { continue }
        if ($starts[$name]) { Set-ItemProperty $startup -Name $name -Value $starts[$name] }
        else { Remove-ItemProperty $startup -Name $name -ErrorAction SilentlyContinue }
    }
    if ($others) { Start-Process $installed -ArgumentList '--background' }
}
