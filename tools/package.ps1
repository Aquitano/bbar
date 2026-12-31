# -Portable leaves a runnable folder in dist. A release also needs Inno Setup 6.
param([switch]$Portable)
$ErrorActionPreference = 'Stop'
Set-Location "$PSScriptRoot\.."
$env:BLOOD_CPU = 'x86-64-v2'
New-Item -ItemType Directory -Force target | Out-Null
if (-not $Portable) {
    mise run fetch
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    $env:PATH = "$(Split-Path (mise which blood));$env:PATH"
}
$build = [Diagnostics.Stopwatch]::StartNew()
blood build --release -o target\bbar.exe
if ($LASTEXITCODE) { exit $LASTEXITCODE }
"bbar built in $([math]::Round($build.Elapsed.TotalSeconds, 2)) s, $((Get-Item target\bbar.exe).Length) bytes"

# The published companion speaks the same named-pipe protocol. The
# launcher never loads its DLL and does not need it to start.
$version = '0.2.0'
$sha256 = '28a12ec94bfa75811fd8268e4ecbb822ca9eb694ca01f10c5be04efb8eb1b1c9'
$archive = "$PWD\target\blood-tree-$version.zip"
if (-not (Test-Path $archive) -or (Get-FileHash $archive).Hash -ne $sha256) {
    Invoke-WebRequest "https://github.com/Aquitano/blood-tree/releases/download/v$version/blood-tree-windows-x64.zip" -OutFile $archive
}
if ((Get-FileHash $archive).Hash -ne $sha256) { throw 'The downloaded blood-tree archive failed its checksum.' }

$folder = if ($Portable) { "$PWD\dist" } else { "$PWD\target\package-$([guid]::NewGuid())\bbar" }
New-Item -ItemType Directory -Force $folder | Out-Null
Copy-Item target\bbar.exe $folder -Force
$zip = [IO.Compression.ZipFile]::OpenRead($archive)
try {
    foreach ($name in 'blood-tree.exe', 'bloodtree.dll', 'vcruntime140.dll') {
        $entry = $zip.GetEntry("blood-tree/$name")
        if (-not $entry) { throw "Missing $name in the blood-tree download." }
        $dest = "$folder\$name"
        if ($Portable -and (Test-Path $dest)) {
            $stream = $entry.Open()
            try { $hash = (Get-FileHash -InputStream $stream).Hash } finally { $stream.Dispose() }
            if ((Get-FileHash $dest).Hash -eq $hash) { continue }
        }
        [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $dest, $true)
    }
} finally { $zip.Dispose() }
if ($Portable) { return }

$inno = (Get-Command iscc -ErrorAction Ignore).Source ?? "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
if (-not (Test-Path $inno)) { throw 'Install Inno Setup 6.' }
Copy-Item README.md, LICENSE, THIRD-PARTY.txt $folder
New-Item -ItemType Directory -Force "$folder\assets" | Out-Null
Copy-Item assets\icon.png, assets\readme-screenshot.png "$folder\assets"
foreach ($file in Get-ChildItem $folder | Where-Object Extension -in '.exe', '.dll') {
    $text = [Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes($file.FullName)).Replace("`0", '')
    if ($text.Contains($env:USERNAME)) { throw "$($file.Name) contains the user name." }
}
Compress-Archive $folder target\bbar-windows-x64.zip -Force
# A small portable download for people who already have blood-tree or
# don't need its file index and disk maps.
Compress-Archive -Path "$folder\bbar.exe", "$folder\vcruntime140.dll", "$folder\LICENSE", "$folder\THIRD-PARTY.txt" -DestinationPath target\bbar-windows-x64-launcher.zip -Force
$version = [regex]::Match((Get-Content package.blood -Raw), '(?m)^\s*version: "([^"]+)"').Groups[1].Value
if (-not $version) { throw 'Missing version in package.blood.' }
& $inno /Qp "/DVersion=$version" "/DFolder=$folder" tools\bbar.iss
if ($LASTEXITCODE) { exit $LASTEXITCODE }
Remove-Item -Recurse (Split-Path $folder)
foreach ($file in Get-Item target\bbar-windows-x64.zip, target\bbar-windows-x64-launcher.zip, target\bbar-windows-x64-setup.exe) {
    $hash = (Get-FileHash $file).Hash.ToLowerInvariant()
    Set-Content "$file.sha256" "$hash  $($file.Name)" -NoNewline
    $file
}
