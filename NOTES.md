# Notes

Things we know about and left alone on purpose.

## Measuring memory

On a clean Windows runner, `tools/measure.ps1` starts the published 0.2.1
zip and the new zip separately. It measures each after five seconds in the
tray and after a fresh launch with the panel open. Working set includes
shared pages. Private bytes measure committed memory.

The Windows backing bitmap is the size of the panel at the current DPI.
Hiding the panel frees it and the cached icons on both platforms.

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
