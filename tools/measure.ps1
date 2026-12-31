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
            VisibleMs = $visible
            WorkingSetMiB = [math]::Round($process.WorkingSet64 / 1MB, 2)
            PrivateMiB = [math]::Round($process.PrivateMemorySize64 / 1MB, 2)
        }
    } finally {
        if (-not $process.HasExited) { $process.Kill(); $process.WaitForExit() }
        $process.Dispose()
    }
}
$previous = "$env:RUNNER_TEMP\bbar-old.zip"
$main = "$env:RUNNER_TEMP\main\bbar-windows-x64.zip"
if (Test-Path $main) {
    Expand-Archive $main "$env:RUNNER_TEMP\main-package"
    foreach ($hidden in $true, $false) { Measure-Bbar "$env:RUNNER_TEMP\main-package\bbar\bbar.exe" 'main' $hidden }
}
$latest = Get-Item target\bbar-windows-x64.zip
Expand-Archive $latest.FullName "$env:RUNNER_TEMP\current"
try {
    Invoke-WebRequest 'https://github.com/Aquitano/bbar/releases/download/v0.2.1/bbar-windows-x64.zip' -OutFile $previous
    if ((Get-FileHash $previous).Hash -ne '4ccb0b9c1494c607e0972d6f3da23ee11986d169d71bbba5bcfe511ebf3d50b0') {
        throw 'The old release failed its checksum.'
    }
    Expand-Archive $previous "$env:RUNNER_TEMP\previous"
    foreach ($hidden in $true, $false) { Measure-Bbar "$env:RUNNER_TEMP\previous\bbar\bbar.exe" '0.2.1' $hidden }
} catch { Write-Warning "Baseline unavailable. $_" }
foreach ($hidden in $true, $false) { Measure-Bbar "$env:RUNNER_TEMP\current\bbar\bbar.exe" 'Blood' $hidden }
