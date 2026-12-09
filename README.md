# Tonebox

A light, fast desktop music player for Windows, written in Rust. Tonebox is the window you use;
the music still plays through **Spotify's own desktop app**, signed in with **your own account**.
Tonebox keeps that app hidden in the background and controls it.

Tonebox is not made by or affiliated with Spotify. Everything Spotify does stays as it is: your
account, your library, and (on a free account) its ads, which play as usual.

**Step-by-step install guide for Windows and Linux: [INSTALLATION.md](INSTALLATION.md).**

## What you need

- Windows 10 or 11 (64-bit), or Linux (built from source with `install-linux.sh`; not yet tested on a Linux desktop)
- A Spotify account
- The Spotify desktop app. If it isn't installed, Tonebox offers to install it the first time it opens.
- [Spicetify](https://spicetify.app). Tonebox uses it to read and control the player, and it lets
  you use Spicetify themes and extensions in Tonebox too.

## Install

1. Download `Tonebox-Setup-<version>.exe` from the Releases page.
2. Run it. The setup window shows where Tonebox goes and lets you choose a desktop shortcut
   and whether to open Tonebox afterwards. It installs for your Windows account only, so it
   doesn't need administrator rights. Tonebox always gets a Start-menu shortcut.
3. The installer isn't code-signed, so Windows SmartScreen may say *"Windows protected your PC"*.
   Choose **More info → Run anyway**. You can compare the file's SHA-256 with the `.sha256` file
   from the release first.

To update, run a newer setup over the old one; your settings are kept.

To uninstall, use **Settings → Apps → Installed apps → Tonebox → Uninstall**. Spotify and
Spicetify stay installed. You're asked whether to keep your Tonebox settings.

For scripted installs, `Tonebox-Setup.exe --silent` installs without asking anything.
`"Uninstall Tonebox.exe" --uninstall --silent` removes Tonebox and keeps your settings.

## Make it yours

Tonebox reads Spicetify themes (colours and fonts) and runs Spicetify extensions in Spotify's
engine. It also has its own **custom CSS and JavaScript**, under the `</>` button at the top. Your
files are kept in `%APPDATA%\tonebox`.

Want an AI agent to write a theme or an extension for you? Point it at
[`AGENTS.md`](AGENTS.md); a copy is also in `%APPDATA%\tonebox`. It lists the CSS Tonebox
understands and the scripting calls known to work, with tested examples.

## Light on your computer

Measured on Windows 11 while a song plays, as a share of one CPU core:

| | Tonebox window open | Tonebox minimized |
|---|---|---|
| Tonebox | ~3% CPU, ~14 MB RAM | ~1% CPU, ~14 MB RAM |
| Spotify engine (all its processes) | ~5–8% CPU, ~37 MB RAM | ~5% CPU, ~32 MB RAM |

The Spotify app on its own usually uses several times that. Tonebox keeps it minimized and its
page undrawn, so all that's left is the music playing.

## Build it yourself

You need [Rust](https://rustup.rs) with the MSVC toolchain (Visual Studio Build Tools).

```powershell
cargo build --release                 # Tonebox: target\release\tonebox.exe
powershell -ExecutionPolicy Bypass -File build-installer.ps1   # installer: dist\Tonebox-Setup-<version>.exe
```

The installer lives in `installer/` and carries the Tonebox it was built with. It uses no
installer tools: it's a small Rust program with its own egui window.
To see each of its pages without installing anything, run
`tonebox-setup.exe --screenshot page.png --page welcome|working|done|failed`.

Options for `tonebox.exe`:

- `--screenshot <file.png>` saves a picture of the window and quits.
- `--page <name>` opens a page, for example `--page customize`.
- `TONEBOX_TRACE=1` prints start-up timing.
- `TONEBOX_NO_CAP=1` turns off the engine's memory ceiling.
- `TONEBOX_NO_MINIMIZE=1` stops Tonebox from keeping the hidden engine window minimized.

## License

Licensed under the [MIT License](LICENSE).
