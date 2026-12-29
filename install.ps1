# Installs or updates bbar for this user: irm https://raw.githubusercontent.com/Aquitano/bbar/main/install.ps1 | iex
param([string]$From = 'https://github.com/Aquitano/bbar/releases/latest/download')
& {
    $ErrorActionPreference = 'Stop'
    # Windows PowerShell draws a progress bar that makes a download many times slower.
    $ProgressPreference = 'SilentlyContinue'
    $name = 'bbar-windows-x64-setup.exe'
    $folder = Join-Path ([IO.Path]::GetTempPath()) "bbar-$([guid]::NewGuid())"
    $null = New-Item -ItemType Directory $folder
    try {
        Write-Host 'Downloading bbar...'
        foreach ($file in $name, "$name.sha256") { Invoke-WebRequest "$From/$file" -OutFile "$folder\$file" -UseBasicParsing }
        $hash = (Get-Content "$folder\$name.sha256" -Raw).Split(' ')[0]
        if ((Get-FileHash "$folder\$name").Hash -ne $hash) { throw 'The download is damaged. Try again.' }
        $setup = Start-Process "$folder\$name" '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART' -PassThru -Wait
        if ($setup.ExitCode) { throw "The installation failed with code $($setup.ExitCode)." }
        Write-Host 'bbar waits in the tray. Press Alt+Shift+Space to open it.'
    } finally {
        Remove-Item $folder -Recurse -Force -ErrorAction SilentlyContinue
    }
}
