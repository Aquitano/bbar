<p align="center"><img src="assets/icon.png" alt="A white drop on red" width="96"></p>

<h1 align="center">bbar</h1>

<p align="center">Open apps, files and commands from the keyboard.</p>

Press `Alt+Shift+Space` and type. `Enter` opens the first result, and `Ctrl+K`
shows what else you can do with it. bbar learns what you open and puts that first.

- **Apps** from the Start menu
- **Files** through [blood-tree](https://github.com/Aquitano/blood-tree), with its
  search syntax, such as `kind:image larger:5m`
- **Open windows**, to switch to or close
- **Bookmarks** of Brave and LibreWolf
- **Running programs and ports**, to see and to stop: `port 3000` shows who has it
- **Clipboard history** of the last 7 days: text, links, colours, images and files
- **Snippets**: `"email` and a space write your address in any program
- **Answers** to `12*7+3`, `72 f to c`, `50 usd in chf`, `days until 24 dec`,
  `15:00 berlin in tokyo` and `#ff8800`
- **Commands** such as Lock Screen, Empty Recycle Bin and Change Hotkey
- **Settings** with `Ctrl+,`: how names match, which plugins are on, and all hotkeys
  and short names in one place

`Ctrl+K` also gives any app, file or command a short name or a hotkey of its own.

### Vim mode

It is off until you turn it on in the settings. `Esc` then stops typing:

| Keys | |
|---|---|
| `j` `k` `gg` `G` `Ctrl+D` `Ctrl+U` | move |
| `l` or `o`, `h` | open, go back |
| `y` `p` `x` | copy, paste, and close, stop or remove, but never a snippet |
| `Space` | show the actions |
| `i`, `s` | type again, `s` with an empty field |

Windows is the only system so far.

## Build it

You need [mise](https://mise.jdx.dev), Rust, the MSVC toolchain and LLVM, and a
checkout of blood-tree beside this folder.

```sh
mise trust
mise install
mise run dist   # bbar and blood-tree in dist/
mise run test
mise run lint
```

Keep the four files in `dist/` together. bbar starts the `blood-tree.exe` beside it
when you pick `Turn On File Search`.

## What it keeps

Everything is in `%LOCALAPPDATA%\bbar`: what you opened, short names and hotkeys in
`bbar.txt`, the settings in `settings.txt`, snippets in `snippets.txt`, and the
clipboard history in `clips/`, encrypted for your Windows account. bbar skips what
password managers mark as private.

To expand snippets, bbar follows the keyboard while you have any. It remembers the
last word only, and never writes it down.

bbar reads the bookmarks from the browsers' own files and changes nothing there.

The one thing it downloads is the European Central Bank's list of currency rates,
and only when you ask about money.

## How it works

- `core/` is the launcher in [Blood](https://blood-lang.org): search, ranking,
  answers, commands, actions and what each key does.
- `src/` draws the window with Rune and calls Windows.

The core turns each event into a list of things to do and a new list to show, so
its tests need no window.

### Add a plugin

Every feature is a plugin: `apps`, `files`, `windows`, `clips`, `snippets`,
`bookmarks`, `processes`, `answers`, `web`, `system` and `settings`. A new one is a
file in `core/` with those of the functions in `core/plugin.blood` that it needs, and
its name in `plugins()` there. What it remembers is one field of `Bar`. With a
`title` it gets a switch in the settings. `web.blood` is a short one to start from.

For every letter the list starts empty, and each plugin adds its rows in order. A
plugin cannot see or change what another one did. It returns what should happen,
such as `run` or `copy`, and bbar does it. With `get` it asks a website, and the
answer comes later as an event that the plugin named.
