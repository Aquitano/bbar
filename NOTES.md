# Notes

Things we know about and left alone on purpose.

## Memory: Rune's window buffers are too large (28 December 2026)

bbar takes 30.5 MB in the tray and 55 MB once it was open. 28 MB of that are two
window buffers. Rune makes them as large as the display so that a window can grow,
but ours never does.

**Decision:** keep it. 55 MB is fine, and a changed copy of Rune is one more thing
to look after.

**Look at it again if** the memory becomes a problem, or when we update Rune anyway:
it may be fixed there by then.

**The fix**, for Rune `fe9b5cf`, in `crates/rune-host/src/window/win32/cpu_frame.rs`:

```diff
         let size = drawable_size(None, (phys.width, phys.height), max_surface_dim(None));
+        // A window that keeps its size needs no room to grow.
         let display = window
             .current_monitor()
+            .filter(|_| self.options.resizable)
             .map_or((0, 0), |m| (m.size().width, m.size().height));
```

Measured: 18.5 MB in the tray, 32 MB once it was open, and it opens as fast. Not
checked: whether every picture stays the same.

Rune takes no pull requests, only [issues](https://github.com/anomalyco/rune/issues).
Until it is fixed there, bbar would need a local copy of Rune as a path dependency,
as it has for blood-tree.

## Small limits

- **Long snippets:** they are pasted, so the clipboard is given back afterwards. Formats
  that Rune does not read are lost then, such as "cut" for files.
- **File search:** if blood-tree hangs, four searches block bbar's other background work.
  A time limit belongs into blood-tree's pipe.
- **Clock changes:** on these two days a year a time without a city, such as
  `9am in tokyo`, can be an hour off shortly after midnight. In the week after, so can
  the copy times in the history.
- **Timers:** they do not wake the computer, and need bbar to run. What ended meanwhile is
  told as soon as both are back, with how late it is. If the user turned notifications off
  for bbar, its window opens instead, without a sound.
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
