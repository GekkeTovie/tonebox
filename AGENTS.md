# Making themes and extensions for Tonebox (instructions for AI agents)

Read this file completely before writing anything. It describes exactly what Tonebox can do.
Everything under "Known working examples" was run in Tonebox and works as shown.

## What Tonebox is

Tonebox is a desktop music player for Windows. Its window is native: it is drawn by Tonebox
itself, not by a web page. Music still plays through the official Spotify app. Tonebox starts
Spotify hidden and controls it through Spicetify. That has two consequences:

- **CSS** cannot select or restyle page elements. Tonebox reads only the parts of CSS that
  describe a look: colours, fonts and a zoom. See "Themes (CSS)".
- **JavaScript** runs inside Spotify's hidden engine page, the same place Spicetify extensions
  run. It has the full `Spicetify` object. Spotify's own page is never shown, so DOM changes are
  invisible. Anything the person should see goes through the small `Tonebox` object. See
  "Extensions (JavaScript)".

## Where the files are

The theme and the extension are one file each, in Tonebox's settings folder:

| File | Path |
| --- | --- |
| Theme | `%APPDATA%\tonebox\custom.css` (e.g. `C:\Users\<name>\AppData\Roaming\tonebox\custom.css`) |
| Extension | `%APPDATA%\tonebox\custom.js` |
| This guide | `%APPDATA%\tonebox\AGENTS.md` (Tonebox writes it there at start-up) |

- Edit these files directly. Tonebox notices changes within about 1.5 seconds and applies them
  without a restart.
- The person can also edit them on Tonebox's **Customize** page (the `</>` button in the top
  bar): tabs CSS, JavaScript and Reference.
- The CSS is on by default. It can be switched off with "Use my CSS".
- The JavaScript only runs after the person switches on **Run my script** on the Customize page.
  Tell them to do so. Never change Tonebox's settings.json yourself.
- To keep several themes or extensions, save them elsewhere (e.g. `themes\midnight.css`) and copy
  the chosen one over `custom.css`. Tonebox only reads `custom.css` and `custom.js`.

## Rules

- Change only `custom.css` and `custom.js`. Leave Spotify's and Spicetify's own files alone, and
  Tonebox's program files too.
- Respect Spotify's terms of use. Don't block, skip, mute or hide ads. Don't download or record
  audio. Don't get around the limits of a free account, and don't scrape other users' data.
- Don't send the person's data (account, listening history, playlists) anywhere outside their own
  computer unless they explicitly ask for it.
- Explain to the person what the script does before they switch it on: it runs with access to
  their Spotify account.

## Themes (CSS)

Tonebox reads `custom.css` on top of the active Spicetify theme. Only these things are used:

| Write | Where | Effect |
| --- | --- | --- |
| `--spice-<name>: <colour>;` | `:root`, `html`, `body`, `*` | Sets one of the colours below |
| `--spice-rgb-<name>: r, g, b;` | same | The same, in Spicetify's rgb form |
| `--tonebox-zoom: 1.2;` or `zoom: 120%;` | same | Scales the whole window (0.5 to 3) |
| `font-family: "Name", "Fallback";` | same | The first font installed on the PC becomes Tonebox's font |
| `--tonebox-mono-font: "Name";` | same | Font for times and code |
| `background-color` / `background` | `body` | Same as `--spice-main` |
| `color` | `body` | Same as `--spice-text` |
| `background-color` | `.Root__main-view`, `.Root__nav-bar`, `.Root__right-sidebar` | `--spice-main` (the three panels share it) |
| `background-color` | `.Root__top-container`, `.Root__now-playing-bar` | `--spice-sidebar` (window background and player bar) |
| `background-color` | `.main-card-card` | `--spice-card` |

**Colours:**
- Accepted forms are `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb(…)`, `rgba(…)` (commas or
  spaces), and basic names (`black`, `white`, `red`, `hotpink`, `navy`, `teal`, `transparent` and a
  few more).
- `!important` is allowed and ignored.
- Gradients, `var(…)`, `calc(…)` and `hsl(…)` are **not** understood.

**Not supported:**
- Other selectors and other properties.
- `@media`, `@import`, `@font-face` and animations.
- Images, layout and sizes of single elements.

Tonebox lists every rule it couldn't use, with its line number, under the CSS editor. "Applied:"
shows what it did use. A finished theme should have no "Not used" lines.

### Colour names and what they paint

| Name | Paints in Tonebox |
| --- | --- |
| `text` | Main text, titles, icons when hovered |
| `subtext` | Secondary text (artists, times, labels), idle icons |
| `main` | The three panels: Your Library, the main view, the right panel |
| `sidebar` | The window background around the panels, and the player bar |
| `main-elevated` | Raised surfaces: chips, text fields, menus, editors, the search box |
| `highlight` | A row under the mouse |
| `highlight-elevated` | The selected or open row |
| `card` | Cards and empty cover squares |
| `button` | Main buttons (the big play button, "Save and apply") |
| `button-active` | Second colour of the Liked Songs cover |
| `accent` | The playing song, sliders, liked marks, active toggles, focus |
| `accent-active` | Shuffle and repeat when on |
| `notification` | Notice (toast) background |
| `notification-error` | Errors, the "not connected" dot |
| `border-inactive` | Divider lines in song tables |
| `shadow` | Shadow under menus and pop-ups |

`player`, `selected-row`, `button-disabled`, `tab-active`, `misc`, `accent-inactive`, `banner`,
`border-active` and `header` are accepted, but nothing in Tonebox uses them yet.

**Contrast:**
- Keep `text` readable on `main`, `sidebar` and `main-elevated`, and `subtext` slightly dimmer
  than `text`.
- Text on `button` and `accent` is drawn in black or white automatically, whichever reads better.

### Proper Spicetify themes

A Spicetify theme (`color.ini` plus `user.css` in Spicetify's Themes folder) also works:

- Tonebox uses its colour scheme and the font families named in its `user.css`.
- The person picks it on Tonebox's Spicetify page.
- `custom.css` is then applied on top of it.

Make a Spicetify theme only when the person asks for one. Otherwise write `custom.css`.

## Extensions (JavaScript)

`custom.js` is the body of an `async` function. It gets three names:

- `Tonebox`: the API below.
- `Spicetify`: Spicetify's full object.
- `console`: `console.log/info/debug/warn/error` write to the output panel on the Customize page.
  They don't go to DevTools.

Top-level `await` works.

### Lifecycle

- The script runs when the person switches it on, when the file is saved (from the editor or any
  other program), and again by itself when Spotify's engine restarts.
- Before each new run, the previous run is stopped. Its `Tonebox.onUnload` functions are called,
  and its menu items and buttons are removed.
- **Anything you add to Spotify, remove again in `onUnload`:** event listeners, timers, intervals.
  Otherwise every save adds another copy.
- Errors thrown while the script starts, and in your menu and button functions, show in red in
  the output panel. The status line then says "Stopped with an error".

### The `Tonebox` object

| Call | What it does |
| --- | --- |
| `Tonebox.addSongMenuItem(label, async (uri) => {…})` | Adds an item to the right-click menu of every song in Tonebox (song tables, queue, recently played). `uri` is the song's `spotify:track:…` / `spotify:episode:…` |
| `Tonebox.addButton(label, async () => {…})` | Adds a button to the **Scripts** menu in Tonebox's top bar |
| `Tonebox.notify(text)` | Shows a notice at the bottom of Tonebox for 4 seconds |
| `Tonebox.log(...values)` / `warn` / `error` | Writes to the output panel (objects as JSON) |
| `Tonebox.setColor(name, colour)` | Changes one of the theme colours above while the script runs. `name` is with or without `--spice-`, and the colour uses the CSS forms |
| `Tonebox.resetColors()` | Undoes all `setColor` calls |
| `Tonebox.onUnload(() => {…})` | Runs when the script is stopped or run again |
| `Tonebox.version` | `1` |

- Tonebox picks up menu items, buttons, notices, colours and log lines about every 0.7 seconds,
  so a call shows up within a second.
- Labels are plain text.

### Spicetify calls known to work in Tonebox's engine

- `Spicetify.Player`:
  - `play()`, `pause()`, `togglePlay()`, `next()`, `back()`, `seek(ms)`, `setVolume(0..1)`,
    `toggleShuffle()`, `toggleRepeat()`, `isPlaying()`, `getProgress()`;
  - `Spicetify.Player.data.item`: `name`, `uri`, `artists[]`, `album`, `duration.milliseconds`;
  - `addEventListener("songchange" | "onplaypause", fn)` and `removeEventListener`.
- `Spicetify.addToQueue([{ uri }])`.
- `Spicetify.Platform.LibraryAPI`:
  - `getTracks({ limit, offset })`, which gives `{ items, totalLength }` (Liked Songs);
  - `contains(...uris)`, which gives an array of booleans;
  - `add({ uris })` and `remove({ uris })`.
- `Spicetify.Platform.LibraryAPI.getContents({ limit, offset })`: Your Library. Playlists you can
  add to have `canAddTo: true`.
- `Spicetify.Platform.PlaylistAPI`:
  - `getContents(uri, { limit })`, which gives `{ items }`, each with `uri` and `uid`;
  - `add(playlistUri, uris, { after: "end" })`;
  - `remove(playlistUri, [{ uri, uid }])`.
- `Spicetify.Platform.RootlistAPI`:
  - `createPlaylist(name, { before: "start" })`, which gives the new playlist's uri;
  - `remove([{ uri }])`, which deletes a playlist.
- `Spicetify.Platform.PlayHistoryAPI.getContents({})`: recently played. It ignores `limit`, so
  slice the items yourself.
- `Spicetify.Platform.ClipboardAPI.copy(text)`: the system clipboard.
  `navigator.clipboard` does **not** work, because the page is hidden.

**Don't rely on these:**
- `Spicetify.showNotification`, `Spicetify.PopupModal`, `Spicetify.ContextMenu`,
  `Spicetify.Topbar` and React components: they draw inside Spotify's hidden page, which nobody
  sees. Use `Tonebox.notify`, `addSongMenuItem` and `addButton` instead.
- `Spicetify.colorExtractor`: it returns nothing here.

Changes to the library or a playlist show in Tonebox's sidebar after it re-reads them, which
happens when the person opens the page again or uses Tonebox's own menus.

## Known working examples

### Theme: Midnight Rose (dark, pink accent)

```css
:root {
  --spice-main: #14111a;
  --spice-sidebar: #0b090f;
  --spice-main-elevated: #231d2e;
  --spice-highlight: #2a2236;
  --spice-highlight-elevated: #362b45;
  --spice-card: #1e1827;
  --spice-text: #f5eef8;
  --spice-subtext: #b9a9c4;
  --spice-accent: #ff4f9a;
  --spice-accent-active: #ff7ab5;
  --spice-button: #ff4f9a;
  --spice-button-active: #ff7ab5;
  --spice-notification: #8a3d6a;
  --spice-border-inactive: #3a3045;
}
```

### Theme: Deep Ocean (blue, larger text)

```css
:root {
  --spice-main: #0d1b2a;
  --spice-sidebar: #08121c;
  --spice-main-elevated: #1b2d42;
  --spice-highlight: #16283b;
  --spice-highlight-elevated: #203a55;
  --spice-card: #13243a;
  --spice-text: #e6f1ff;
  --spice-subtext: #9fb3c8;
  --spice-accent: #3fc1ff;
  --spice-button: #3fc1ff;
  --spice-button-active: #7fd6ff;
  --spice-notification: #1f6f9e;
  --tonebox-zoom: 1.15;
}
body {
  font-family: "Verdana", "Segoe UI", sans-serif;
}
```

### Theme: Spicetify class names (works the same way)

```css
.Root__main-view { background-color: rgb(24, 24, 28); }
.Root__now-playing-bar { background-color: #000; }
.main-card-card { background-color: rgba(255, 255, 255, 0.06); }
body { color: #fafafa; }
```

### Extension: copy a song's link from its menu

```js
Tonebox.addSongMenuItem("Copy song link", async (uri) => {
  const [kind, id] = uri.split(":").slice(1);
  await Spicetify.Platform.ClipboardAPI.copy(`https://open.spotify.com/${kind}/${id}`);
  Tonebox.notify("Link copied");
});
```

### Extension: sleep timer buttons

```js
let timer = null;
const startTimer = (minutes) => {
  clearTimeout(timer);
  timer = setTimeout(() => {
    Spicetify.Player.pause();
    Tonebox.notify("Sleep timer: paused");
  }, minutes * 60 * 1000);
  Tonebox.notify(`Pausing in ${minutes} minutes`);
};
Tonebox.addButton("Sleep in 15 min", () => startTimer(15));
Tonebox.addButton("Sleep in 30 min", () => startTimer(30));
Tonebox.addButton("Cancel sleep timer", () => {
  clearTimeout(timer);
  Tonebox.notify("Sleep timer off");
});
Tonebox.onUnload(() => clearTimeout(timer));
```

### Extension: log every song and count today's plays

```js
let count = 0;
const onSong = () => {
  const item = Spicetify.Player.data?.item;
  if (!item) return;
  count += 1;
  const artists = (item.artists || []).map((a) => a.name).join(", ");
  console.log(`#${count}: ${item.name} by ${artists}`);
};
Spicetify.Player.addEventListener("songchange", onSong);
Tonebox.onUnload(() => Spicetify.Player.removeEventListener("songchange", onSong));
Tonebox.addButton("How many songs so far?", () => Tonebox.notify(`${count} songs since the script started`));
```

### Extension: accent colour per time of day

```js
const paint = () => {
  const hour = new Date().getHours();
  const accent = hour < 6 ? "#7a6cff" : hour < 12 ? "#ffb347" : hour < 18 ? "#1ed760" : "#ff4f9a";
  Tonebox.setColor("accent", accent);
  Tonebox.setColor("button", accent);
};
paint();
const every = setInterval(paint, 10 * 60 * 1000);
Tonebox.onUnload(() => {
  clearInterval(every);
  Tonebox.resetColors();
});
```

### Extension: Liked Songs statistics (read-only)

```js
Tonebox.addButton("Liked Songs stats", async () => {
  const r = await Spicetify.Platform.LibraryAPI.getTracks({ limit: 1000, offset: 0 });
  const items = r.items || [];
  const ms = items.reduce((sum, t) => sum + (t.duration?.milliseconds || 0), 0);
  const artists = new Map();
  for (const t of items) for (const a of t.artists || []) artists.set(a.name, (artists.get(a.name) || 0) + 1);
  const top = [...artists.entries()].sort((a, b) => b[1] - a[1]).slice(0, 3).map(([n, c]) => `${n} (${c})`);
  Tonebox.notify(`${items.length} liked songs, ${Math.round(ms / 3600000)} hours`);
  console.log("Top artists:", top.join(", "));
});
```

## Checking your work

1. Save the file. Within 2 seconds Tonebox applies the CSS, or runs the script if it's switched on.
2. Ask the person to open the Customize page.
   - **CSS:** "Applied:" should list your colours, font and zoom, and there should be no
     "Not used" lines.
   - **JavaScript:** the status should say "Running: N menu item(s), M button(s)", and the output
     panel should be free of red lines.
3. Ask them to try every menu item and button once.
