<p align="center"><img src="assets/icon.png" alt="A white drop on red" width="96"></p>

<h1 align="center">bbar</h1>

<p align="center">Open apps, files and commands from the keyboard.</p>

<p align="center"><a href="https://github.com/Aquitano/bbar/releases/latest"><img src="https://img.shields.io/github/v/release/Aquitano/bbar?style=flat-square" alt="Latest release"></a> <a href="LICENSE"><img src="https://img.shields.io/github/license/Aquitano/bbar?style=flat-square" alt="Apache-2.0 license"></a></p>

Press `Alt+Shift+Space` to open bbar, type what you need, and press `Enter` to open the first result. Press `Ctrl+K` to see the other actions.

<p align="center"><img src="assets/readme-screenshot.png" alt="bbar showing search results" width="100%"></p>

## What it finds and does

- Apps from the Start menu, open windows, and bookmarks of Brave and LibreWolf
- Files on all your drives, with searches such as `kind:image larger:5m`
- Running programs and ports: `port 3000` shows who has it and can stop it
- Clipboard history of the last 7 days, where `Ctrl+P` pins what should stay
- Copied text in another form: formatted JSON, upper case, or a link without its tracking, from the history or for the last copy with `Upper Case` and the like
- Timers and alarms: `timer 25m`, `10 min tea` or `alarm 14:30`, with a notification at the end. `Timers` shows what is running and stops it
- Emoji: `Search Emoji` finds them by English and German words, such as `heart` or `daumen hoch`
- Quicklinks: `Create Quicklink` keeps an address such as `github.com/search?q={query}` under a keyword, and then `gh rust` searches there
- Snippets: `"email` and a space write your address in any program, and `{date}` and `{time}` in a snippet become today and now
- Answers to `12*7+3`, `20% off 150`, `15% tip on 80`, `50 usd in chf`, `business days until 24 dec` and `15:00 berlin in tokyo`
- Answers for programmers: `uuid`, `password 20`, `base64 hello` and back, and what a cron line such as `0 9 * * 1-5` or a pasted JWT means. Passwords stay out of the clipboard history
- Commands such as Lock Screen, and a hotkey or short name for anything in the list
- Settings in a window of their own, with a search over all of them: `Ctrl+,`
- App Letters: open `App Letters` once to turn them on, then hold Right Ctrl (Right Command on a Mac, and the settings have other keys) and press the first letter of an open app to switch to it. Hold the key alone to see every letter. With Shift, a letter is pinned to the app in front, and it opens that app when it is closed
- On macOS, native app shortcuts and saved workspaces appear under `App Shortcuts and Workspaces`; Right Command plus an assigned letter switches directly, Caps Lock plus a workspace letter restores it, Caps Lock plus `=` saves the visible apps to the next free workspace letter, and Caps Lock plus `-` closes the active workspace
- Workspaces are currently macOS-only because they use macOS application and window APIs. On Windows the Workspaces plugin stays hidden, while the rest of bbar continues to use the Windows-native launcher and file actions.

## Install

On 64-bit Windows 10 or 11, run this in PowerShell. The same line updates bbar later.

```powershell
irm https://raw.githubusercontent.com/Aquitano/bbar/main/install.ps1 | iex
```

It needs no administrator rights. bbar then waits in the tray and starts with Windows, which you can turn off in Settings. You can also download [the installer](https://github.com/Aquitano/bbar/releases/latest/download/bbar-windows-x64-setup.exe), or a zip from the [latest release](https://github.com/Aquitano/bbar/releases/latest) that runs without installing.

On an Apple-silicon Mac with macOS 13 or later, run this in Terminal. The same line installs updates later.

```sh
curl -fsSL https://raw.githubusercontent.com/Aquitano/bbar/main/install.sh | sh
```

bbar starts at login. To paste, expand snippets, read window titles or close windows, allow bbar under System Settings > Privacy & Security > Accessibility. The direct Right Command app shortcuts also need Input Monitoring permission.

File search comes from [blood-tree](https://github.com/Aquitano/blood-tree) on Windows. Pick `Turn On File Search` once, and bbar starts it from then on. macOS searches files with Spotlight, so its `kind:` and `larger:` filters are unavailable. The programs are not signed, so your system may ask you to confirm the first launch.

## Vim mode

Vim mode is off until you turn it on in Settings. Press `Esc` to stop typing.

<details>
<summary>Keys</summary>

| Keys | |
|---|---|
| `j` `k` `gg` `G` `Ctrl+D` `Ctrl+U` | move |
| `l` or `o`, `h` | open, go back |
| `y` `p` `x` | copy, paste, and close, stop or remove, but never a snippet |
| `Space` | show the actions |
| `i`, `s` | type again, `s` with an empty field |

</details>

## Your own commands

Pick `Open Commands Folder` in bbar and put a script there. Add a few comment lines at the top to describe it:

```python
# bbar.name: Copy Date
# bbar.output: copy
# bbar.run: python
import datetime
print(datetime.date.today())
```

`output` can be `copy`, `paste` or `show`. Without it, bbar only runs the script. `run` is the program that runs it, in quotes if its path has spaces, and `.ps1`, `.cmd` and `.bat` files need none. PowerShell scripts with letters such as `ü` need `bbar.run: pwsh -File`. On a Mac, `.sh` files need no `run`, and Python scripts use `python3`.

Scripts run with your rights, so only add ones you trust. One that writes something for bbar has 30 seconds.

## Privacy

On Windows, bbar keeps its data in `%LOCALAPPDATA%\bbar`, and on a Mac in `~/Library/Application Support/bbar`. Clipboard history is encrypted for your account, lasts 7 days except for what you pin, and skips what password managers mark as private. Snippets make bbar follow the keyboard, but it only remembers the last word and never writes it down. The only download is the European Central Bank's currency rates, and only when you ask about money.

## Build it yourself

You need [mise](https://mise.jdx.dev), Rust, PowerShell 7, the MSVC toolchain and LLVM, and Inno Setup 6 for the installer. Clone blood-tree beside bbar.

```sh
git clone https://github.com/Aquitano/bbar.git
git clone https://github.com/Aquitano/blood-tree.git
cd bbar
mise trust
mise install
mise run dist
mise run test
```

The result is in `dist/`. Keep the files there together.

On a Mac you need mise, Rust, the Xcode Command Line Tools and LLVM. Clone blood-tree there too, because Cargo looks for its folder, but nothing of it is built. Run `mise run dist:mac`, then open `dist/bbar.app`. For pasting, snippets, window titles and closing windows, allow bbar under System Settings > Privacy & Security > Accessibility. Enable Input Monitoring for direct Right Command app shortcuts. macOS asks by itself when bbar first needs Finder or System Events.

## Development

`mise run dev` starts a debug bbar beside the installed one. It uses `%LOCALAPPDATA%\bbar-dev`, has the `Ctrl+Alt+Shift+Space` hotkey, and says development in its tray menu. `mise run dev:new` clears that development folder first, so every run starts as a new user. The installed bbar keeps its own data, autostart and hotkey.

The debug build has a Development page in Settings. It restarts First Steps, clears the development user, or jumps to a step. Release builds cannot show this page. When both instances enable App Letters, the development instance starts its keyboard hook last and wins. Its own data still keeps the setting separate.

## How it works

`core/` is the launcher in [Blood](https://blood-lang.org). `src/` draws the window with Rune and calls Windows or macOS. Every feature is a plugin, and [core/README.md](core/README.md) explains how to add one.

## License

Licensed under [Apache-2.0](LICENSE). The list of emoji comes from [switchblade](https://github.com/anomalyco/switchblade) and has [its own licences](THIRD-PARTY.txt).
