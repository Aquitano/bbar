# Notes

Things we know about and left alone on purpose.

## Measuring startup and memory

Each package job measures a fresh process after five seconds in the tray
and another with the panel open. On macOS, compare the physical footprint
from `vmmap`. On Windows, working set includes shared pages. Private bytes
measure committed memory. The numbers cover bbar alone.

The launch test waits for the operating system to report a visible panel
at least 500 by 300 pixels. Set `BBAR_MAIN` to an older executable to time
the two in alternating order. On Windows run `tools/measure.ps1` after
packaging. On a Mac, quit bbar and run the test after `mise run dist:mac`.

Put a `settings.txt` in that folder first, or the first steps open in place of the bar.

```sh
BBAR_DATA="$(mktemp -d)" BBAR_CURRENT="$PWD/dist/bbar.app/Contents/MacOS/bbar" \
  BLOOD_NO_VERDICT_CACHE=1 mise exec -- blood test tools/launch_tests.blood --tag packaged --show-output --timeout 120
```

The Windows backing bitmap is the size of the panel at the current DPI.
Hiding the panel frees that bitmap. Both platforms drop cached icons and
the clipboard preview when the panel closes.

## Small limits

- **Clock changes:** on these two days a year a time without a city, such as
  `9am in tokyo`, can be an hour off shortly after midnight. In the week after, so can
  the copy times in the history.
- **Timers:** they do not wake the computer, and need bbar to run. What ended meanwhile is
  told as soon as both are back, with how late it is. Notification settings can mute the alert.
- **Changing copied text:** the commands use the last text in the history, so they do not see
  what a password manager copied.
- **Hotkeys on Restart, Shut Down and the like** act at once. Only Enter asks twice.
- **Bookmarks:** only from Brave's first profile. LibreWolf locks its database, so bbar
  reads the copy that it writes about once a day. Other browsers are a line in
  `core/bookmarks.blood`. All open in the default browser.
- **Running programs:** all processes with the same file are one row, so `node.exe` stops
  every Node program. To stop a single server, stop its port.
- **macOS:** disk maps are missing. File search uses Spotlight, so `kind:` and `larger:` do not work.
- **Signing on a Mac:** macOS ties the permissions to the app's signature. To keep them across builds, open
  Keychain Access and choose Certificate Assistant > Create a Certificate. Name it `bbar` and choose Code
  Signing, and `mise run dist:mac` uses it. The Keychain may still ask once after a build whether bbar can
  have the key of the clipboard history.
- **Linux:** support has not started.
