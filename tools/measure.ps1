# Run on a clean Windows desktop with the packaged zips in target.
# Optionally set BBAR_MAIN to an older bbar.exe for a comparison.
$ErrorActionPreference = 'Stop'
if (Get-Process bbar -ErrorAction Ignore) { throw 'Quit bbar before measuring.' }
$root = Join-Path ([IO.Path]::GetTempPath()) "bbar-measure-$([guid]::NewGuid())"
$null = New-Item -ItemType Directory $root

function Measure-Bbar([string]$Path, [string]$Build, [bool]$Hidden) {
    $env:BBAR_DATA = Join-Path $root "$Build-$Hidden"
    # A new user would get the first steps in place of the bar.
    $null = New-Item -ItemType Directory $env:BBAR_DATA
    Set-Content (Join-Path $env:BBAR_DATA 'settings.txt') "learn`ton"
    $state = if ($Hidden) { 'tray' } else { 'open' }
    $options = @{ FilePath = $Path; PassThru = $true }
    if ($Hidden) { $options.ArgumentList = '--background' }
    $process = Start-Process @options
    try {
        Start-Sleep 5
        $process.Refresh()
        if ($process.HasExited) { throw "$Build exited with $($process.ExitCode) while $state." }
        if ($Build -eq 'Blood' -and ($process.MainWindowHandle -ne [IntPtr]::Zero) -eq $Hidden) {
            throw "Unexpected window visibility while starting $state."
        }
        [pscustomobject]@{
            Build = $Build
            State = $state
            WorkingSetMiB = [math]::Round($process.WorkingSet64 / 1MB, 2)
            PrivateMiB = [math]::Round($process.PrivateMemorySize64 / 1MB, 2)
        }
    } finally {
        if (-not $process.HasExited) { $process.Kill(); $process.WaitForExit() }
        $process.Dispose()
    }
}

try {
    Expand-Archive target\bbar-windows-x64.zip "$root\full"
    Expand-Archive target\bbar-windows-x64-launcher.zip "$root\launcher"
    if (Test-Path "$root\launcher\blood-tree.exe") { throw 'The launcher zip includes the indexer.' }
    if (-not (Test-Path "$root\launcher\Inter.ttc")) { throw 'Missing fonts in the launcher zip.' }
    $env:BBAR_CURRENT = "$root\launcher\bbar.exe"
    if ((Get-FileHash $env:BBAR_CURRENT).Hash -ne (Get-FileHash "$root\full\bbar\bbar.exe").Hash) {
        throw 'The zips contain different launcher builds.'
    }
    foreach ($hidden in $true, $false) {
        if ($env:BBAR_MAIN) { Measure-Bbar $env:BBAR_MAIN 'Previous' $hidden }
        Measure-Bbar "$root\full\bbar\bbar.exe" 'Blood' $hidden
    }

    $env:BBAR_DATA = Join-Path $root 'startup'
    $null = New-Item -ItemType Directory $env:BBAR_DATA
    Set-Content (Join-Path $env:BBAR_DATA 'settings.txt') "learn`ton"
    $env:BLOOD_NO_VERDICT_CACHE = '1'
    mise exec -- blood test tools/launch_tests.blood --tag packaged --show-output --timeout 120
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
} finally {
    Remove-Item -LiteralPath $root -Recurse -Force
}
