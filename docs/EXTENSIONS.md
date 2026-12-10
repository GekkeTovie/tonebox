# Tonebox extensions

Every extension Tonebox can name, where it comes from, whether its file is really on this PC, and
what it does. The list is read from Spicetify's own folders and config; a file Tonebox does not know
still gets a row, with the description from its own header.

State on 10 December 2026, before the Extensions page was rebuilt:

| Extension | Source | File | Loaded then? | What it does |
| --- | --- | --- | --- | --- |
| `adblock.js` (adblockify) | Marketplace | yes | yes | Blocks ads and fakes a Premium account. The row offers Install from the Marketplace; Tonebox does not ship it and never turns it on by itself. |
| `ai_band_blocker.js` | Marketplace | yes | yes | Skips tracks by artists listed as AI-made. |
| `tovie-lean.js` | TOVIE | yes | yes | Keeps Spotify's hidden page calm: less drawing, less memory. |
| `tovie-prism.js` | TOVIE | yes | yes | Cover glow and effects inside Spotify's window. |
| `autoSkipExplicit.js` | Spicetify | yes | no | Skips tracks with an explicit label. |
| `autoSkipVideo.js` | Spicetify | yes | no | Skips video and canvas tracks. |
| `bookmark.js` | Spicetify | yes | no | Saves a track, album, playlist or a moment in a track for later. |
| `fullAppDisplay.js` | Spicetify | yes | no | A large cover-and-title screen; Tonebox is already such a screen. |
| `keyboardShortcut.js` | Spicetify | yes | no | Extra keyboard shortcuts for Spotify. |
| `loopyLoop.js` | Spicetify | yes | no | A-B markers on the progress bar to repeat a section. |
| `popupLyrics.js` | Spicetify | yes | no | Shows lyrics in a pop-up in Spotify's window; Tonebox has its own lyrics page. |
| `shuffle+.js` | Spicetify | yes | no | True shuffle without Spotify's bias. |
| `trashbin.js` | Spicetify | yes | no | Throws a track away for good. |
| `webnowplaying.js` | Tonebox (was Spicetify) | yes, after the fix | no, before the fix | Sends playback to WebNowPlaying on the desktop and lets it control the player. |

## WebNowPlaying: why the stock file did not work

Two layers:

1. **It was not enabled.** `extensions` in `config-xpui.ini` named four files; `webnowplaying.js` was
   not one of them, so Spicetify never ran it. The file sat in `%LOCALAPPDATA%\spicetify\Extensions`.
2. **The file itself is broken when it does run:**
   - `reconnectAttempts` is never set. `undefined + 1` is `NaN`, the delay becomes `NaN`, and
     `setTimeout(fn, NaN)` fires at once. With no WebNowPlaying receiver on port 8974, this is a
     tight reconnect loop that never stops.
   - `close()` tests `this.ws`, but the socket is `this._ws`, so the old socket is never closed, and
     `updateInterval` is never cleared: every reconnect adds another 500 ms timer.
   - `SendUpdateLegacy` and `SendUpdateRev1` use a bare `ws` and `cache` (both undefined) in the
     stopped branch, which throws a `ReferenceError`.
   - `SET_POSITION` sends a percentage (0 to 100) but `Spicetify.Player.seek` wants milliseconds, so
     a seek jumps to about zero.
   - The first state is only sent after a song change or a pause, so a receiver that connects while
     a song plays shows nothing.
   - The socket is created before the class declaration has run; only the stock guard's 500 ms retry
     keeps that from throwing.

## The replacement

`extensions/webnowplaying.js` is Tonebox's own adapter (MIT, same licence as Tonebox). It speaks the
public WebNowPlaying protocol and does not copy another adapter. It:

- starts only when the Spicetify player API is there;
- connects once, and after a failure waits 1 s, then 2, 4, 8, 16 and at most 30 s (one attempt at a
  time, no busy loop);
- keeps exactly one 500 ms timer while a receiver is connected, and clears it on close;
- sends the full state as soon as the receiver says hello, including cover, duration, position,
  volume, repeat, shuffle and rating;
- turns `SET_POSITION` (a percentage) into milliseconds for `Spicetify.Player.seek`;
- exposes `window.__toneboxWebNowPlaying` with `connected`, `revision`, `attempts` and `lastError`
  for checks;
- stops every timer when the page unloads.

Every Marketplace row, including an adblocker, offers **Install** from the link the Marketplace
itself used. Tonebox does not carry that code and does not switch it on; the person presses the
button, so the choice is theirs. Under the adblocker's summary a **Let op** line says that it is a
Spicetify Marketplace extension, not part of Tonebox, and that the person decides.

Tonebox writes its adapter into `%APPDATA%\spicetify\Extensions`, the folder Spicetify reads first, so it
wins over the stock file. The row's **Update** button does this; **Remove** deletes it and takes the
name out of the config, which falls back to the stock file. At the end of this work it is installed
and on: `extensions` in the config ends with `webnowplaying.js`.

## Evidence

- `cargo test`: 39 passed, including install, remove, config and apply steps, the Dutch catalog, and
  the bundled adapter's limits.
- A local WebNowPlaying receiver on port 8974 (test script, not shipped) got the connection and these
  lines from the live page:

  ```
  CONNECTED
  STATE PAUSED
  TITLE Never Gonna Give You Up - 2022 Remaster
  ARTIST Rick Astley
  ALBUM Whenever You Need Somebody (Deluxe Edition - 2022 Remaster)
  COVER https://i.scdn.co/image/ab67616d0000b2733a67639779ccabd632e1a80e
  DURATION 3:34
  POSITION 2:01
  VOLUME 57
  REPEAT ALL
  SHUFFLE 0
  RATING 0
  ```

- The page reported `{"connected":true,"revision":"1","attempts":8,"lastError":""}` and listed
  `webnowplaying.js` as a loaded resource.
- `SET_POSITION 50` moved the player to 106,786 ms of 213,560 ms: 50%.
- The **Update** button wrote the file (9,590 bytes), added the name to the config, ran
  `spicetify apply`, and the page then showed **On in Spotify** with no Update button.
- With the receiver stopped, the adapter reported 5 attempts and one error, then reconnected when
  the receiver came back: backoff, not a hot loop.
- After the installed copy was refreshed to the final file and Spotify started cold, the page
  reported `{"connected":true,"revision":"1","attempts":1,"lastError":""}`: first try, no
  error, and the same full state arrived.

## What it costs

Measured on this PC with the release build, the same 1440 x 900 window, and Spotify's engine off,
so the numbers are Tonebox alone:

| | Before (v0.1.5) | After (v0.1.6) |
| --- | --- | --- |
| First frame (median of 3) | 0.319 s | 0.246 s |
| Working set at rest (12 samples) | 8.3 MB | 8.3 MB |
| Private commit at rest | 330.6 MB | 331.4 MB |
| Peak working set while starting | 171 MB | 181 MB |

The page itself adds under 1 MB. The peak is a start-up spike (fonts, textures, the graphics
driver), not steady state; it wandered between 170 and 182 MB on both builds. Nothing on the page
ticks: the only new work is reading the 9.6 KB WebNowPlaying file to compare it, and only while the
Extensions page is open. The adapter's one timer runs only while a WebNowPlaying receiver is
connected.

## Live test of every extension

`docs/extensions-live-test.md` records one run per extension through the page's own buttons on this
PC: the `spicetify apply: done` line in the log, a fresh page load, and what each extension proved it
does. It also names the two that load with an error (`adblock.js`, `bookmark.js`).

## Screenshots

- `docs/extensions-page.png`: the page with the current build (status words, Install/Remove, the
  adblocker warning).
- `docs/extension-tests/`: one screenshot per extension right after its install.
- `docs/extensions-before-full.png`: the old inline list on the Spicetify page.
- `docs/extensions-after.png`: the new Extensions page at 1440 x 900.
- `docs/extensions-after-full.png`: the same page tall, showing all groups.
