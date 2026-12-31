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

$folder = if ($Portable) { "$PWD\dist" } else { "$PWD\target\package-$([guid]::NewGuid())\bbar" }
New-Item -ItemType Directory -Force $folder | Out-Null
Copy-Item target\bbar.exe $folder -Force
New-Item -ItemType Directory -Force "$folder\fonts" | Out-Null
Copy-Item assets\fonts\Inter-*.ttf "$folder\fonts" -Force

# The separate blood-tree release predates ef503bd's fix for losing settings
# on forced shutdown. Use exactly the three companion files shipped in bbar
# 0.2.1, skipping the download when a local dist already has them.
$files = @{
    'blood-tree.exe' = '249fa5181a5084dd19291308dcadff6f5c55f3c554811de49c24323a9076871e'
    'bloodtree.dll' = 'c5395ff614feaa352fce353f8b286f2ec0ee904acf11f37b97f0da88c8d99aa5'
    'vcruntime140.dll' = 'eb1ee979bf02324712346e5bdbfc59c785388bc50d18cc2688aae4b0734915a0'
}
$needed = @($files.Keys | Where-Object {
    -not (Test-Path -LiteralPath "$folder\$_") -or (Get-FileHash -LiteralPath "$folder\$_").Hash -ne $files[$_]
})
if ($needed.Count) {
    $archive = [IO.Path]::GetTempFileName()
    try {
        Invoke-WebRequest 'https://github.com/Aquitano/bbar/releases/download/v0.2.1/bbar-windows-x64.zip' -OutFile $archive
        if ((Get-FileHash $archive).Hash -ne '4ccb0b9c1494c607e0972d6f3da23ee11986d169d71bbba5bcfe511ebf3d50b0') {
            throw 'The companion download failed its checksum.'
        }
        $zip = [IO.Compression.ZipFile]::OpenRead($archive)
        try {
            foreach ($name in $needed) {
                $entry = $zip.GetEntry("bbar/$name")
                if (-not $entry) { throw "Missing $name in the companion download." }
                [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, "$folder\$name", $true)
                if ((Get-FileHash -LiteralPath "$folder\$name").Hash -ne $files[$name]) { throw "Unexpected $name." }
            }
        } finally { $zip.Dispose() }
    } finally { Remove-Item -LiteralPath $archive -Force }
}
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
Compress-Archive -Path "$folder\bbar.exe", "$folder\fonts", "$folder\vcruntime140.dll", "$folder\LICENSE", "$folder\THIRD-PARTY.txt" -DestinationPath target\bbar-windows-x64-launcher.zip -Force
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
