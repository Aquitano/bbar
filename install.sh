#!/bin/sh
# Installs or updates bbar on a Mac: curl -fsSL https://raw.githubusercontent.com/Aquitano/bbar/main/install.sh | sh
set -eu

main() {
  from=${BBAR_FROM:-https://github.com/Aquitano/bbar/releases/latest/download}
  [ "$(uname -sm)" = "Darwin arm64" ] || { echo "bbar needs a Mac with Apple silicon." >&2; exit 1; }
  folder=$(mktemp -d)
  trap 'rm -rf "$folder"' EXIT
  cd "$folder"
  echo "Downloading bbar..."
  curl -fsSLO "$from/bbar-macos.zip"
  curl -fsSLO "$from/bbar-macos.zip.sha256"
  shasum -a 256 -c bbar-macos.zip.sha256 >/dev/null || { echo "The download is damaged. Try again." >&2; exit 1; }
  ditto -x -k bbar-macos.zip .
  minimum=$(/usr/libexec/PlistBuddy -c 'Print :LSMinimumSystemVersion' bbar.app/Contents/Info.plist)
  if ! awk -v have="$(sw_vers -productVersion)" -v need="$minimum" 'BEGIN {
    split(have, h, "."); split(need, n, ".")
    for (i = 1; i <= 3; i++) if (h[i]+0 != n[i]+0) exit (h[i]+0 < n[i]+0)
  }'; then
    echo "This version of bbar needs macOS $minimum or newer. Your current copy is unchanged." >&2
    exit 1
  fi

  apps=/Applications
  [ -w "$apps" ] || { apps=$HOME/Applications; mkdir -p "$apps"; }
  if pkill -x bbar; then sleep 1; fi
  rm -rf "$apps/bbar.app"
  mv bbar.app "$apps/"
  open "$apps/bbar.app"
  echo "bbar is in $apps. Press Option+Shift+Space to open it."
  echo "To paste and to expand snippets, allow it in System Settings > Privacy & Security > Accessibility, then start it again."
}

# In a function, so that half a download does nothing.
main
