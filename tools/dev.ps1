# Runs this checkout's bbar in place of the installed one, with data of its own. The installed one comes back afterwards.
param([switch]$New)
$ErrorActionPreference = 'Stop'
$data = Join-Path $env:LOCALAPPDATA 'bbar-dev'
$installed = Join-Path $env:LOCALAPPDATA 'Programs\bbar\bbar.exe'

cargo build --locked --profile preview
if ($LASTEXITCODE) { exit $LASTEXITCODE }
$folder = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
$preview = (Resolve-Path (Join-Path $folder 'preview\bbar.exe')).Path

# An earlier preview still holds the hotkey and the data.
Get-Process bbar -ErrorAction SilentlyContinue | Where-Object Path -eq $preview | Stop-Process -PassThru | Wait-Process
if ($New -and (Test-Path -LiteralPath $data)) { Remove-Item -LiteralPath $data -Recurse -Force }
$others = @(Get-Process bbar -ErrorAction SilentlyContinue | Where-Object Path -eq $installed)
$others | Stop-Process -PassThru | Wait-Process
try {
    $env:BBAR_DATA = $data
    $bbar = Start-Process $preview -PassThru
    Write-Host "`nbbar runs from this checkout. Quit it in the tray, or press Ctrl+C here, to get yours back."
    while (-not $bbar.WaitForExit(300)) { }
}
finally {
    $env:BBAR_DATA = $null
    if (-not $bbar.HasExited) { $bbar.Kill() }
    if ($others) { Start-Process $installed -ArgumentList '--background' }
}
