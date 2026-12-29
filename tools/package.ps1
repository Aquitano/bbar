# Builds target\bbar-windows-x64-setup.exe and target\bbar-windows-x64.zip with bbar and the blood-tree beside this folder.
# They run on any PC with 64-bit Windows 10 or 11.
# It has its own target folder, because leaving the user's name out of the programs changes how everything is compiled.
$ErrorActionPreference = 'Stop'
Set-Location "$PSScriptRoot\.."
$tree = Resolve-Path ..\blood-tree
$env:PATH = "$(Split-Path (mise which blood));$env:PATH"
mise run fetch
if ($LASTEXITCODE) { exit $LASTEXITCODE }
$env:CARGO_TARGET_DIR = "$PWD\target\package"
$env:RUSTFLAGS = "--remap-path-prefix=$HOME=home --remap-path-prefix=$HOME\.cargo=cargo --remap-path-prefix=$PWD=bbar --remap-path-prefix=$tree=blood-tree"
cargo build --release --locked
if ($LASTEXITCODE) { exit $LASTEXITCODE }
cargo build --release --locked --manifest-path "$tree\Cargo.toml" -p blood-tree
if ($LASTEXITCODE) { exit $LASTEXITCODE }

$runtime = Get-ChildItem "$env:ProgramFiles\Microsoft Visual Studio\*\*\VC\Redist\MSVC\*\x64\Microsoft.VC*.CRT\vcruntime140.dll" |
    Sort-Object { $_.VersionInfo.FileVersionRaw } | Select-Object -Last 1
if (-not $runtime) { throw 'Install the MSVC toolchain: vcruntime140.dll is missing.' }
$inno = (Get-Command iscc -ErrorAction Ignore).Source ?? "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
if (-not (Test-Path $inno)) { throw 'Install Inno Setup 6.' }

$folder = "$env:CARGO_TARGET_DIR\bbar"
New-Item -ItemType Directory -Force $folder | Out-Null
$built = 'bbar.exe', 'bbar_core.dll', 'blood-tree.exe', 'bloodtree.dll' | ForEach-Object { "$env:CARGO_TARGET_DIR\release\$_" }
Copy-Item ($built + $runtime.FullName + 'README.md' + 'LICENSE' + 'THIRD-PARTY.txt') $folder
New-Item -ItemType Directory -Force "$folder\assets" | Out-Null
Copy-Item assets\icon.png, assets\readme-screenshot.png "$folder\assets"
foreach ($file in Get-ChildItem $folder | Where-Object Extension -in '.exe', '.dll') {
    $text = [Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes($file.FullName)).Replace("`0", '')
    if ($text.Contains($env:USERNAME)) { throw "$($file.Name) contains the user name." }
}
Compress-Archive $folder target\bbar-windows-x64.zip -Force
$version = [regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^version = "(.+)"').Groups[1].Value
& $inno /Qp "/DVersion=$version" "/DFolder=$folder" tools\bbar.iss
if ($LASTEXITCODE) { exit $LASTEXITCODE }
foreach ($file in Get-Item target\bbar-windows-x64.zip, target\bbar-windows-x64-setup.exe) {
    $hash = (Get-FileHash $file).Hash.ToLowerInvariant()
    Set-Content "$file.sha256" "$hash  $($file.Name)" -NoNewline
    $file
}
