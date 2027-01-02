#!/bin/sh
# Builds dist/bbar.app and dist/bbar-macos.zip.
set -eu
cd "$(dirname "$0")/.."
# The oldest macOS that Info.plist promises below.
export MACOSX_DEPLOYMENT_TARGET=14.4
version=$(sed -n 's/^ *version: "\([^"]*\)".*/\1/p' package.blood | head -n 1)
test -n "$version"
mkdir -p target
time blood build --release -o target/bbar
wc -c target/bbar

app=dist/bbar.app
rm -rf "$app" dist/bbar-macos.zip*
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/bbar "$app/Contents/MacOS/"
cp assets/Inter.ttc "$app/Contents/Resources/"
cp LICENSE THIRD-PARTY.txt "$app/Contents/Resources/"
sips -s format icns assets/icon.png --out "$app/Contents/Resources/icon.icns" >/dev/null
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>bbar</string>
  <key>CFBundleIconFile</key><string>icon</string>
  <key>CFBundleIdentifier</key><string>dev.aquitano.bbar</string>
  <key>CFBundleName</key><string>bbar</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
  <key>LSUIElement</key><true/>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSAppleEventsUsageDescription</key><string>bbar asks Finder to show file info and empty the Trash, and System Events to lock, restart, shut down and log out.</string>
</dict>
</plist>
PLIST

# macOS ties the permissions and the key of the clipboard history to the signature.
identity=${BBAR_SIGN_IDENTITY:-bbar}
if ! security find-identity -p codesigning | grep -q "\"$identity\""; then
  echo "There is no certificate \"$identity\", so macOS will ask for all permissions again after each build. See NOTES.md."
  identity=-
fi
codesign --force --sign "$identity" "$app"
codesign --verify --strict "$app"
(cd dist && zip -qry bbar-macos.zip bbar.app && shasum -a 256 bbar-macos.zip > bbar-macos.zip.sha256)
echo "Built dist/bbar.app and dist/bbar-macos.zip"
