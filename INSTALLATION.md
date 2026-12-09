# Installing Tonebox

Tonebox is a light, fast music player. It plays through **Spotify's own desktop app**, signed in
with **your own account**. Tonebox runs that app in the background and gives you its own window.
Everything Spotify does stays as it is: your library, your playlists and, on a free account, its
ads.

Tonebox is not made by or affiliated with Spotify.

| | Windows 10 / 11 (64-bit) | Linux (x86-64, X11 or Wayland) |
|---|---|---|
| How | `Tonebox-Setup-<version>.exe` | `install-linux.sh` (builds from source) |
| Admin / root rights | not needed | not needed for Tonebox (only to install build tools, if missing) |
| Spotify app | installed by the setup (Spotify's normal desktop app, not the Store one) | from your distribution (see below) |
| Spicetify | installed and applied by the setup | needed: [spicetify.app](https://spicetify.app) |
| Status | tested | builds cleanly, but not yet tested on a Linux desktop (see "Linux notes") |

---

## Windows

### Run the setup

1. Download **`Tonebox-Setup-<version>.exe`** (and, if you like, its `.sha256` file) from the
   Releases page.
2. Double-click it. The installer isn't code-signed, so Windows SmartScreen may show *"Windows
   protected your PC"*. Click **More info → Run anyway**.
   - To check that the file is genuine first, run this in PowerShell and compare the result with
     the `.sha256` file:
     `Get-FileHash .\Tonebox-Setup-<version>.exe -Algorithm SHA256`
3. In the setup window:
   - Tonebox is installed for your Windows account in `%LOCALAPPDATA%\Programs\Tonebox`.
   - **Desktop shortcut:** on or off. A Start-menu shortcut is always made.
   - **Open Tonebox when it's done:** on or off.
4. Click **Install**.

After Tonebox itself is in place, the setup gets the player ready, so a new install works the first
time Tonebox opens:

- **Spotify's normal desktop app.** If it isn't on the PC, the setup downloads Spotify's own
  installer from Spotify and runs it. Spicetify cannot change the Microsoft Store version of
  Spotify, so the normal app is used; the setup says so when a Store copy is on the PC.
- **Spicetify**, the tool Tonebox reads and controls the player through.
- **Spicetify's patch on Spotify.** The setup runs `spicetify backup apply` and then checks that
  the patch really is on the Spotify that is installed.
- **The Spicetify Marketplace**, so themes and extensions can be added from inside Spotify.

Every part is skipped when it is already there, so running the setup again (or over an update) is
safe. When a part fails, the window shows the reason and a **Try again** button, and Tonebox is
not opened. To see what the player setup would still do, run
`Tonebox-Setup-<version>.exe --check`: it writes the answer to a file in the temp folder.

The first time Tonebox opens, it starts Spotify hidden in the background.

### Update

Run a newer `Tonebox-Setup` over the old one. It closes Tonebox (after asking), replaces it and
keeps your settings, themes and scripts. It also checks Spotify, Spicetify, their patch and the
Marketplace, and puts back only what is missing.

### Uninstall

Go to **Settings → Apps → Installed apps → Tonebox → Uninstall**. You can choose whether to
delete your Tonebox settings too. Spotify and Spicetify stay installed.

### Installing without questions (scripts, IT)

```powershell
Tonebox-Setup-<version>.exe --silent                 # install with Start-menu and desktop shortcuts
Tonebox-Setup-<version>.exe --silent --no-desktop    # Start-menu shortcut only
"%LOCALAPPDATA%\Programs\Tonebox\Uninstall Tonebox.exe" --uninstall --silent   # remove, keep settings
```

---

## Linux

On Linux, Tonebox is built from its source code on your own computer by one script. It works on
Arch-based (Arch, CachyOS, EndeavourOS, Manjaro), Debian/Ubuntu-based, Fedora and openSUSE
systems.

### 1. Install Spotify and Spicetify

- **Spotify:**
  - Arch: the `spotify` package from the AUR, e.g. `yay -S spotify`.
  - Debian/Ubuntu: Spotify's apt repository (see
    [spotify.com/download/linux](https://www.spotify.com/download/linux/)), or `sudo snap install spotify`.
  - Any distribution: `flatpak install flathub com.spotify.Client`.
- **Spicetify:**
  ```bash
  curl -fsSL https://raw.githubusercontent.com/spicetify/cli/main/install.sh | sh
  spicetify backup apply
  ```
  If Spotify is installed under `/opt` or `/usr/share`, Spicetify needs write access to it. Its
  installation guide ([spicetify.app/docs](https://spicetify.app/docs/advanced-usage/installation))
  explain how (`sudo chmod a+wr ...`).

### 2. Run the installer script

Download the source code (the green **Code → Download ZIP** button, or `git clone`), open a
terminal in that folder and run:

```bash
bash install-linux.sh
```

The script:

1. Checks for a C compiler and offers to install your distribution's build tools if one is
   missing. This step uses `sudo`, after asking.
2. Checks for Rust and offers to install it for your user with [rustup](https://rustup.rs) if it
   is missing.
3. Builds Tonebox. This takes a few minutes the first time.
4. Installs it for your user only:
   - the program: `~/.local/bin/tonebox`;
   - the menu entry: `~/.local/share/applications/tonebox.desktop`;
   - the icon: `~/.local/share/icons/hicolor/512x512/apps/tonebox.png`.
5. Tells you whether Spotify and Spicetify were found, and how to get them if not.

Then open **Tonebox** from your app menu.

- **Options:** `--yes` answers "yes" to every question; `--help` shows the options.
- **Update:** pull or download the newer source and run `bash install-linux.sh` again.
- **Uninstall:** run `bash install-linux.sh --uninstall`. It asks whether to delete your
  settings (`~/.config/tonebox`).

### Linux notes

- Tonebox's Linux version builds from the same code as the Windows one, but it hasn't been
  tried on a Linux desktop yet. Please open an issue if something doesn't work.
- On Windows, Tonebox hides Spotify's window completely. On Linux, it keeps Spotify's window
  minimized instead, so you may see Spotify in your taskbar or dock. On some Wayland desktops a
  window can't be minimized by the program itself; Spotify's window then stays open behind
  Tonebox.
- The window uses OpenGL through X11 or Wayland. Normal desktops have the libraries it needs
  (`libxkbcommon`, `libEGL`/`libGL`, `libwayland-client`). On a minimal system, install them from
  your distribution.
- Titles in Japanese, Chinese, Korean and other scripts use extra fonts. On Windows, Tonebox finds
  those fonts by itself. On Linux, it only uses its built-in fonts so far, so such titles may show
  empty squares.

---

## Make Tonebox yours

- **Themes and extensions:** Tonebox uses your Spicetify theme and extensions. It also has its
  own **custom CSS and JavaScript** behind the `</>` button in its top bar.
- **Your files** are in `%APPDATA%\tonebox` on Windows and `~/.config/tonebox` on Linux.
- **Using an AI agent:** point it at [`AGENTS.md`](AGENTS.md) to write a theme or an extension.
  A copy of `AGENTS.md` is also in that settings folder.

## Building it yourself

- **Windows:** install [Rust](https://rustup.rs) with the MSVC toolchain (Visual Studio Build
  Tools), then run `powershell -ExecutionPolicy Bypass -File build-installer.ps1`. It builds
  Tonebox and puts the installer in `dist\`.
- **Linux:** run `cargo build --release`; the program is `target/release/tonebox`. The install
  script does this for you.

## License

Licensed under the [MIT License](LICENSE).
