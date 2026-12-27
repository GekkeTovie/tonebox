<h1 align="center">Tonebox</h1>

<p align="center">
  <img src="assets/tonebox-512.png" alt="Tonebox logo" width="128" />
</p>

<p align="center">
  <strong>A light, fast desktop music player for Windows and Linux.</strong><br />
  Tonebox draws the window. Spotify does the playing, hidden in the background where it can't redecorate.
</p>

<p align="center">
  <a href="https://github.com/GekkeTovie/tonebox/releases/latest"><img src="https://img.shields.io/github/v/release/GekkeTovie/tonebox?style=for-the-badge&label=release&color=1DB954&labelColor=121212" alt="Latest release" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/GekkeTovie/tonebox?style=for-the-badge&color=1DB954&labelColor=121212" alt="MIT license" /></a>
  <img src="https://img.shields.io/badge/platforms-Windows%20%7C%20Linux-1DB954?style=for-the-badge&labelColor=121212" alt="Windows and Linux" />
  <img src="https://img.shields.io/badge/Rust-edition%202024-1DB954?style=for-the-badge&logo=rust&logoColor=white&labelColor=121212" alt="Written in Rust, edition 2024" />
</p>

<p align="center">
  <a href="#screenshots">Screenshots</a> ·
  <a href="#features">Features</a> ·
  <a href="#installation">Install</a> ·
  <a href="#themes">Themes &amp; CSS</a> ·
  <a href="INSTALLATION.md">Install guide</a> ·
  <a href="AGENTS.md">Theme &amp; script guide</a>
</p>

> [!NOTE]
> **Tonebox is not made by or affiliated with Spotify.** Your account, your library, your playlists and, on a free account, Spotify's ads all stay exactly as they are. The engine does the playing; Tonebox takes the credit for the interior design.

---

<a id="contents"></a>
## Contents

- [✨ Highlights](#highlights)
- [📸 Screenshots](#screenshots)
- [🎧 Features](#features)
- [🚀 Installation](#installation)
- [🎨 Themes, Custom CSS & Extensions](#themes)
- [🔄 Updates & Releases](#updates)
- [🩺 Logs & Reporting](#logs)
- [⌨️ Shortcuts & CLI](#shortcuts)
- [🛠️ Building from Source](#build)
- [🗂️ Project Structure](#structure)
- [🙌 Contributors](#contributors)
- [📜 License](#license)

---

<a id="highlights"></a>
## ✨ Highlights

- **Your real playlists, one list (`v0.2.1+`)** — on startup Tonebox reads your real library rows from the signed-in Spotify client, opens existing playlists directly and shows Discover Weekly, local pins and playlist links in the same sidebar. Pins and links stay on this device for the identified account, and Spotify remains the authority for access and playback.
- **One Spotify-style top bar (`v0.1.38+`)** — the title bar and toolbar are now one 64 px panel. The Tonebox logo scales with the bar height (28 px in that 64 px bar), back/forward sit next to it, Home and the round search field stay centered on the window axis, and the controls live on the right. Below 900 px window width the report icon steps aside so Home + Search keep their room.
- **Small enough to forget it's there** — about **14 MB RAM** and a few percent of one core for Tonebox itself. The hidden Spotify engine is kept trimmed around **32–37 MB**. Spotify still uses more RAM to show a single album cover.
- **Looks that come from somewhere** — built-in themes plus reviewed **Marketplace theme ports** with native layouts, not a remote web page in a trench coat. 114 original colour schemes, 23 local Marketplace matches, and your own `custom.css` on top of all of it.
- **Your CSS and JavaScript, live** — edit `custom.css` or `custom.js` on the Customize page or straight from disk. Tonebox picks changes up within about 1.5 seconds without a restart.
- **Updates that check the checksum** — Tonebox asks GitHub Releases, verifies the `.sha256`, and hands the official setup a silent `--silent --launch`. Your settings, themes and scripts stay put.
- **No admin prompt** — the Windows installer runs per-user. On Linux one script builds Tonebox from source and installs it for your user only.
- **Everything around the music** — library, queue, playlists, lyrics, search, extensions, Discord presence, sleep timer, A–B loop, mini player, equaliser, listening stats and a full-screen Now Playing view.

---

<a id="screenshots"></a>
## 📸 Screenshots

All screenshots come from the release build in an isolated profile, with the engine off. Even our screenshots don't get to skip the **Start the player** button.

![Tonebox with the single Spotify-style top bar](docs/topbar/default-1280.png)

| Marketplace theme · Flow (Ocean) | Own CSS · Midnight Rose |
| --- | --- |
| ![Tonebox with the Flow marketplace theme](docs/topbar/marketplace-flow-1280.png) | ![Tonebox with own custom.css colours](docs/topbar/custom-css-1280.png) |

<p align="center">
  <img src="docs/topbar/default-800.png" alt="Tonebox at 800 px wide: the top bar keeps Home and Search centered" width="70%" />
  <br />
  <sub>Narrow window (800 px): the logo shrinks with the bar and the report icon makes room for Home + Search.</sub>
</p>

---

<a id="features"></a>
## 🎧 Features

| Area | What it does |
| --- | --- |
| **Top bar** | One 64 px bar with the scaled Tonebox logo, back/forward, Home, search, connection dot (hover it for RAM use), **Make it yours** sliders, Scripts menu when your `custom.js` adds buttons, reporter bug, `</>` Customize, avatar, update pill and the window controls. |
| **Library & pages** | Your library on the left; Home, Search, playlists, albums, artists, Liked Songs, queue and track tables in the main view. Right panel shows Now Playing or the queue. |
| **Queue** | Drag to reorder rows, clear the queue, jump to what is playing and open the song menu. |
| **[Made For You in Your Library](docs/personal-playlists.md)** | Discover Weekly, the official Spotify mixes hub and user-linked playlists in the ordinary sidebar. Sort, search, pin or unpin locally by account; if Spotify withholds tracks, open the real playlist on Spotify. |
| **Playlists & recommendations** | Sort, filter, rename, duplicate and manage playlists. **Open on Spotify** and **Pin/Unpin** live in a playlist's right-click or More menu. A **Recommended for this playlist** section explains each suggestion and offers **Add to queue** / **Add to playlist**. |
| **Context menus** | Right-click any track, album, artist or playlist for a native theme-aware menu with small icons. **Alt+P** pins or unpins, **Alt+O** opens the playlist on Spotify and **Alt+C** copies its link where those actions appear. |
| **Lyrics** | Reads lyrics from Spotify's own service when a lyrics extension or Premium makes them available; a pop-out lyrics window keeps them on screen. |
| **Equaliser & Spotify settings** | Six-band equaliser with presets and your own presets, plus stream quality, volume normalisation, crossfade and autoplay. On the free plan Spotify's ads stay untouched — Tonebox never skips, mutes or hides them. |
| **Extra tools** | Sleep timer and song reminder, A–B loop, always-on-top mini player, full-screen Now Playing, listening stats and a themeable Customize page for CSS/JS. The Customize page saves and loads named custom CSS stylesheets, and colour emoji are drawn from the system emoji font. |
| **Discord Rich Presence** | Optional **Share on Discord** card with the real track, artists, album, cover, progress and public buttons. Off by default; see [docs/discord-rich-presence.md](docs/discord-rich-presence.md). |
| **Extensions page** | Groups known Spicetify extensions by what they need, shows whether the file is really there, and installs, updates, switches or removes them. Tonebox installs only the extension you press **Install** on yourself. |
| **Reporter** | The bug icon opens **Send Logs & Report Issue**: runtime log, settings, Spicetify config and Windows crash events, with private data redacted, in one GitHub issue. **Inspect Logs** and **Open log file** sit next to it. |
| **Updater** | Checks GitHub Releases, shows an **Update v…** pill when something newer exists, verifies SHA-256 and runs the official Tonebox Setup. |

---

<a id="installation"></a>
## 🚀 Installation

| Platform | How | What happens |
| --- | --- | --- |
| **Windows 10/11** (64-bit) | [`Tonebox-Setup-<version>.exe`](https://github.com/GekkeTovie/tonebox/releases/latest) | Per-user install, no admin prompt. Setup adds Spotify's normal desktop app, Spicetify, its patch and the Marketplace when they are missing. |
| **Linux** (x86-64, X11/Wayland) | `bash install-linux.sh` from the tagged source | Builds from source and installs Tonebox, its menu entry and icon for your user. Needs Spotify and Spicetify from your distribution. |

> [!WARNING]
> **Windows SmartScreen may say "Windows protected your PC".** The setup is not code-signed yet. Choose **More info → Run anyway** — or check the file first against the release's `.sha256`:
>
> ```powershell
> Get-FileHash .\Tonebox-Setup-<version>.exe -Algorithm SHA256
> ```

**Windows in short:** download the latest `Tonebox-Setup-<version>.exe` and its `.sha256`, run the setup, pick Desktop shortcut and "Open Tonebox when it's done", and click **Install**. The first start launches Spotify hidden in the background and connects to it. Updates are handled by the in-app **Update** pill, or by running a newer setup over the old one.

**Linux in short:**

```bash
git clone https://github.com/GekkeTovie/tonebox.git
cd tonebox
bash install-linux.sh
```

The script offers to install missing build tools and Rust, builds the release binary, installs `~/.local/bin/tonebox`, a desktop entry and an icon, and registers the `tonebox:` link handler without replacing another handler. `--yes`, `--help` and `--uninstall` are supported.

Full details, silent install flags, uninstall steps and Linux notes live in **[INSTALLATION.md](INSTALLATION.md)**.

---

<a id="themes"></a>
## 🎨 Themes, Custom CSS & Extensions

- **Built-in themes** — pick one under **Make it yours → Theme** or on the Spicetify page. Tonebox can also follow your active Spicetify theme and colour scheme.
- **Marketplace themes** — 276 catalog cards in the offline snapshot; **23 native local ports** (with layouts, not just colours) and 114 colour schemes bundled. Spotify web HTML/JS is never executed. See the [compatibility catalog](themes/marketplace/CATALOG.md) for coverage and original credits.
- **Custom CSS (`custom.css`)** — colour tokens, fonts and zoom on top of any theme. The top bar is painted with `sidebar` / `.Root__top-container`, so your colours reach the merged bar too. Unsupported layout rules show up under **Not used** instead of quietly doing nothing.
- **Custom JavaScript (`custom.js`)** — runs inside Spotify's hidden engine with the full `Spicetify` object and the small `Tonebox` API (`notify`, buttons, song menu items, `setColor`, …). It has access to your Spotify account, so it stays off until you switch on **Run my script**.
- **Extensions** — the Extensions page shows real state: a name without a file reads **Install**, an installed extension has **Remove**, and updates are marked. WebNowPlaying gets Tonebox's own adapter.

Your files live in `%APPDATA%\tonebox` on Windows and `~/.config/tonebox` on Linux. For themes, scripts and the `Tonebox` API, read **[AGENTS.md](AGENTS.md)**.

<details>
<summary><strong>🗺️ Native Marketplace theme ports at a glance</strong></summary>

Bundled locally (23): Blossom, BurntSienna, Default, Dribbblish, Dribbblish Dynamic, Dreary, Flow, Frutiger Aero, Matte, mcloud, Mirage, Onepunch, PioneerVFD, Retrograde, Rhythia, SharkBlue, Sleek, StarryNight, Terminal, text, Turntable, Winamp Classic, Ziro.

Themes such as Flow, StarryNight and mcloud keep their side-docked or floating layouts, adapted to the native window. Palette-only ports change colours and leave the layout alone. The remaining catalog entries stay listed as source-only; Tonebox does not download or run their scripts.

</details>

---

<a id="updates"></a>
## 🔄 Updates & Releases

Tonebox checks `GekkeTovie/tonebox` Releases on startup (at most every six hours) and manually under **Spicetify → Tonebox updates**. When a newer version exists, an **Update vX.Y.Z** pill appears in the top bar.

1. **Download & Run Setup** fetches the release's `Tonebox-Setup-<version>.exe` and its `.sha256` companion.
2. The SHA-256 is verified first. A missing, malformed or mismatched checksum stops the update before any installer runs.
3. The setup runs silently with `--silent --launch`, closes the old Tonebox once the new copy is ready and reopens it with your settings, themes and scripts intact.
4. After an update Tonebox refreshes Spicetify only when its patch is stale or broken; otherwise the player starts straight away.

Release assets are the Windows installer plus its checksum file. Linux builds from the tagged source with `install-linux.sh`. The latest notes are in [v0.2.1](https://github.com/GekkeTovie/tonebox/releases/tag/v0.2.1) and [docs/release-0.2.1.md](docs/release-0.2.1.md). Release notes are in English and detailed enough that the updater itself can show them.

---

<a id="logs"></a>
## 🩺 Logs & Reporting

Runtime logs go to `%APPDATA%\tonebox\tonebox.log` on Windows or `~/.config/tonebox/tonebox.log` on Linux, with `tonebox-crash.log` beside it.

Click the **bug icon** in the top bar to open **Send Logs & Report Issue**. It collects the runtime log, settings, Spicetify config and Windows crash events, removes private data such as usernames, tokens, e-mail addresses and IP addresses, and drafts one GitHub issue (`tonebox-issue-v1`) that an agent can work from. The **Inspect Logs** tab and **Open log file** button show the runtime log directly. In windows narrower than 900 px the bug icon hides to keep Home + Search readable — widen the window or open the report page another way.

The reporter needs a GitHub login once. It uses `github_token` in `log-reporter.json` (or `relay_url` and `relay_secret` for a relay), then the GitHub CLI login, then a pre-filled GitHub form in your browser. Keep tokens out of this repository: that file is read at runtime and never built into the program.

---

<a id="shortcuts"></a>
## ⌨️ Shortcuts & CLI

<details>
<summary><strong>⌨️ Keyboard shortcuts</strong></summary>

| Keys | Action |
| --- | --- |
| `Space` | Play / pause |
| `Ctrl+→` / `Ctrl+←` | Next / previous track |
| `Ctrl+↑` / `Ctrl+↓` | Volume up / down |
| `Shift+→` / `Shift+←` | Seek forward / back |
| `Ctrl+S` / `Ctrl+R` | Shuffle / repeat |
| `Ctrl+K` or `Ctrl+L` | Search |
| `Alt+←` / `Alt+→` | Back / forward in Tonebox |
| `Alt+Shift+B` | Heart the current song |
| `Alt+Shift+H` | Home |
| `Alt+Shift+S` | Liked Songs |
| `Alt+Shift+Q` | Queue |
| `Alt+Shift+R` | Toggle the right panel |
| `Alt+Shift+L` | Toggle Your Library |
| `Alt+A` / `Alt+B` / `Alt+X` | Set A / set B / clear the A–B loop |
| `↑` / `↓` | Move the selection on a page |
| `Enter` | Play the selected song |
| `Delete` / `Backspace` | Remove the selected song from its playlist |
| `Ctrl+C` | Copy the selected song's link |
| `Ctrl+N` | New playlist |
| `Escape` | Leave full screen, then clear the selection |

Inside a context menu, **Alt+P** pins or unpins, **Alt+O** opens the playlist in Spotify, and **Alt+C** copies the item's link, where those actions are shown. These keys act on the right-clicked item, not the currently playing or selected track. Delete and removal have no menu shortcut.

</details>

<details>
<summary><strong>🧪 Command-line flags and environment variables</strong></summary>

The flags below are mostly for screenshots and development. Running `tonebox` with no arguments is the normal way.

| Flag | Effect |
| --- | --- |
| `--screenshot <file.png>` | Captures the window and exits cleanly. |
| `--size <WxH>` | Sets the initial window size (used with `--screenshot`). |
| `--open <spotify:uri>` | Opens a Spotify page directly. |
| `--page <name>` | Opens a view: `spicetify`, `extensions`, `search`, `customize`, `report` (or `logs`), `lyrics`, `stats`, `settings`, `queue`, or a `spotify:` URI. |
| `--search <text>` | Starts on Search with that query. |
| `--panel` | Opens **Make it yours** at start. |
| `--panel-scroll <n>` | Scrolls the panel list `n` rows down (used with `--screenshot`). |
| `TONEBOX_TRACE=1` | Prints start-up timing trace. |
| `TONEBOX_THEME=<name>` | Draws one built-in theme without saving it. |
| `TONEBOX_NO_CAP=1` | Disables the engine memory cap. |
| `TONEBOX_NO_MINIMIZE=1` | Prevents keeping the hidden Spotify window minimized. |
| `TONEBOX_SHOT_POPOUT=WxH` | Photographs the small lyrics window instead of the main window. |
| `TONEBOX_SHOT_FRAME=<n>` | Photographs frame `n` (used with `--screenshot`). |
| `TONEBOX_FRAME_LOG=<file>` | Writes per-frame timing for the lyrics page. |
| `TONEBOX_DISCORD_APP_ID` | Build-time override for the Discord application ID. |

The installer has its own preview flag: `Tonebox-Setup.exe --screenshot page.png --page welcome|working|done|failed`, plus `--check`, `--silent`, `--no-desktop` and `--uninstall`.

</details>

---

<a id="build"></a>
## 🛠️ Building from Source

Requires [Rust](https://rustup.rs) (edition 2024). On Windows use the MSVC toolchain (Visual Studio Build Tools).

```powershell
# Run the tests
cargo test

# Build Tonebox (target\release\tonebox.exe)
cargo build --release

# Build Tonebox and the self-contained Windows setup (dist\Tonebox-Setup-<version>.exe + .sha256)
powershell -ExecutionPolicy Bypass -File build-installer.ps1
```

On Linux, `cargo build --release` produces `target/release/tonebox`; `install-linux.sh` runs the same build and installs the result for your user.

---

<a id="structure"></a>
## 🗂️ Project Structure

<details>
<summary><strong>Show the source tree</strong></summary>

- `src/main.rs` & `src/app.rs` — Window lifecycle, app state, event pump, shortcuts and update dialog. `src/recommend.rs` holds the explainable playlist recommendation scoring and tests.
- `src/app/*.rs` — Native views: `home`, `library`, `collection` (playlists, albums, artists, Liked Songs and search), `player_bar`, `lyrics`, `audio` (Spotify settings), `equalizer`, `extensions`, `spicetify_page`, `customize`, `panel` (Make it yours) and `dialogs`.
- `src/lyrics.rs`, `src/lyrics_view.rs` & `src/wordlyrics.rs` — Lyrics gating, Spotify lyrics, the lyrics view and pop-out window, and optional word timing from Better Lyrics or Karalyr with a local cache.
- `src/logger.rs` & `src/report/{mod,build,collect,redact,submit,ui}.rs` — Rotating runtime and crash logger, privacy filter, issue builder and the Report page behind the bug icon.
- `src/updater.rs` — Built-in GitHub Releases update checker with pure-Rust SHA-256 verification and Tonebox Setup launcher.
- `src/bridge.rs` & `src/bridge.js` — WebSocket/CDP control bridge to Spotify's background engine.
- `src/engine.rs` — Background engine launch, window hiding, memory trimming, and watchdog.
- `src/spicetify.rs` & `src/custom.rs` — Spicetify setup, theme and extension loader, and custom CSS/JS engine.
- `src/extensions.rs` & `src/app/extensions.rs` — Extension catalog, install/remove/update state and the Extensions page.
- `src/timers.rs`, `src/abloop.rs`, `src/mini.rs`, `src/stats.rs` & `src/fullscreen.rs` — Sleep timer and song reminder, A–B loop, always-on-top mini player, listening figures and full-screen Now Playing.
- `src/ui_kit.rs` & `src/themes/` — Shared widgets and built-in colour schemes (dark, light, colourful) with readability checks.
- `shared/player_setup.rs` — Spotify, Spicetify and Marketplace detection and setup shared by the app and the installer.
- `installer/` (`installer/src/`) — Standalone Rust + egui Windows installer/uninstaller (`tonebox-setup`).
- `install-linux.sh` — Interactive/scriptable Linux source builder & desktop installer.

</details>

---

<a id="contributors"></a>
## Contributors

- **GekkeTovie** ([@GekkeTovie](https://github.com/GekkeTovie)) — creator and maintainer of Tonebox.
- **Dolfijn004** ([@Dolfijn004](https://github.com/Dolfijn004)) — the single Spotify-style top bar, the logo that scales with the bar height, colour emoji and named custom CSS stylesheets.

<a id="license"></a>
## License

Licensed under the [MIT License](LICENSE).

### Spicetify Marketplace themes
Use the **Themes** screen for the offline official collection and a searchable community catalog. Original colours, native layout/component ports, and source-only listings are distinguished; no remote theme script is automatically executed. See the [coverage, credits and original sources](themes/marketplace/CATALOG.md).
