# Run on a clean Windows runner. Compare the same counters on the same
# desktop. Private bytes measure committed memory, working set measures RAM.
$ErrorActionPreference = 'Stop'
if (Get-Process bbar -ErrorAction Ignore) { throw 'Quit bbar before measuring.' }
function Measure-Bbar([string]$Path, [string]$Build, [bool]$Hidden) {
    $env:BBAR_DATA = Join-Path $env:RUNNER_TEMP "$Build-$Hidden"
    $state = if ($Hidden) { 'tray' } else { 'open' }
    $options = @{ FilePath = $Path; PassThru = $true }
    if ($Hidden) { $options.ArgumentList = '--background' }
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $process = Start-Process @options
    try {
        $visible = $null
        while ($clock.ElapsedMilliseconds -lt 5000) {
            $process.Refresh()
            if ($process.HasExited) { throw "$Build exited with $($process.ExitCode) while $state." }
            if (-not $visible -and $process.MainWindowHandle -ne [IntPtr]::Zero) {
                $visible = $clock.ElapsedMilliseconds
            }
            Start-Sleep -Milliseconds 20
        }
        if (-not $Hidden -and -not $visible) { throw "$Build did not show a window." }
        if ($Hidden -and $visible) { Write-Warning "$Build showed a window while starting in the tray." }
        [pscustomobject]@{
            Build = $Build
            State = $state
            FirstWindowMs = $visible
            WorkingSetMiB = [math]::Round($process.WorkingSet64 / 1MB, 2)
            PrivateMiB = [math]::Round($process.PrivateMemorySize64 / 1MB, 2)
        }
    } finally {
        if (-not $process.HasExited) { $process.Kill(); $process.WaitForExit() }
        $process.Dispose()
    }
}
$main = "$env:RUNNER_TEMP\main\bbar-windows-x64.zip"
if (Test-Path $main) {
    Expand-Archive $main "$env:RUNNER_TEMP\main-package"
    $env:BBAR_MAIN = "$env:RUNNER_TEMP\main-package\bbar\bbar.exe"
    foreach ($hidden in $true, $false) { Measure-Bbar $env:BBAR_MAIN 'main' $hidden }
}
$latest = Get-Item target\bbar-windows-x64.zip
Expand-Archive $latest.FullName "$env:RUNNER_TEMP\current"
$env:BBAR_CURRENT = "$env:RUNNER_TEMP\current\bbar\bbar.exe"
foreach ($hidden in $true, $false) { Measure-Bbar $env:BBAR_CURRENT 'Blood' $hidden }

$env:BBAR_DATA = Join-Path $env:RUNNER_TEMP 'startup'
$env:BLOOD_NO_VERDICT_CACHE = '1'
mise exec -- blood test tools/launch_tests.blood --tag packaged --show-output --timeout 120
if ($LASTEXITCODE) { exit $LASTEXITCODE }
