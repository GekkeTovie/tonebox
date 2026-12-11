## What is new

**The lyrics page has a look of its own**
- The line that plays is large and heavy, with a little more room between its letters. The lines around it are smaller and quieter, and fade a touch with distance. No borders, no boxes.
- A soft glow in the accent colour sits behind that line, with a light band under the words. It breathes slowly with the music instead of blinking.
- Each song brings its own background: a strongly blurred, darkened copy of its cover, fading to dark at the bottom. A song without a cover gets a plain dark page.
- On top: the title, the artist, and a thin bar of the song, so the page says where it is without a clock.

**The list glides, and the line stays in the middle**
- The list moves to the next line with a short, soft glide instead of a jump, and it keeps the line that plays around the middle of the page rather than against an edge.
- A short scroll with the mouse wheel is left alone: the glide only steps in when the song moves on.

**The window is just as good, and fits when it is narrow**
- The window of its own has the same look. The words shrink and wrap with the width, so a narrow window still reads well.

**Less motion is respected**
- When Windows is set to animation effects off (Settings > Accessibility > Visual effects), the list does not glide and the glow does not breathe. The line that plays is still brought into view, without the movement.

Nothing that worked before is changed: the lit line, the following list, a click to jump and lyrics without timestamps behave as they did.

Everything is built in Tonebox itself, on the app's own lyrics and its own cover. No code from others, and no new dependency.

## Testing

- `cargo test`: 47 tests, all green (Windows). No new warnings: the same 9 that were there before.
- The glide was measured in the running app: after a jump the list moved in small steps (431, 540, 640, 727, 807, 864, 910, 954, 986, 1015, 1039, …) instead of one jump, and came to rest with the line in the middle.
- Click to jump, with a real mouse click on a line of "Never Gonna Give You Up": the log says `lyrics: jump from 82243 ms to 77980 ms`, and the player was at 86 616 ms a moment later.
- Two songs with different covers, in the main window and in the window of its own: "Never Gonna Give You Up" (58 timed lines, blue cover) and "Lucky (I'm So Lucky Lucky) – Remix" (46 timed lines, dark cover). Both light the right line and keep it in the middle.
- A narrow window of 360 x 700: the words wrap to two lines and stay centred.
- The window was closed with its own close button (`lyrics window: closed`, and the choice is saved as off), and opened again with the button on the page (`lyrics window: opened`).

## Installing

Download `Tonebox-Setup-0.1.13.exe` below and start it. The SHA-256 is in the `.sha256` file next to it. On Linux: `./install-linux.sh` (see `docs/linux.md`).
