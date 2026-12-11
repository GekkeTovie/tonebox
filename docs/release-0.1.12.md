## What is new

**The lyrics in a window of their own**
- The lyrics page has a button, **Open in a window**. It opens the same lyrics in a second window, so you can put it on another screen while the rest of Tonebox stays where it is.
- That window has its own title bar and close button. It remembers its size and its spot, so the next start puts it back there.
- The lyrics page in the main window keeps working as before, with or without the window.

**The line that plays lights up, and the list follows it**
- The line that plays is drawn in the accent colour with a soft background. The list scrolls so that line stays in view. A line that is already in view is left alone, so the page does not jump about.
- The position comes from the player itself: while a lyrics page is open, Tonebox reads the player's own position four times a second. It is not a clock of its own that runs away. Pausing, resuming, seeking and a new song all put it back on the real position at once.

**Click a line to go there**
- A click on a line moves the song to that line's own moment. The line under the mouse shows a hand and says where it goes.
- Lyrics without timestamps (Spotify calls them unsynced) have no moment per line. Nothing lights up, nothing scrolls and no line can be clicked, because Tonebox does not guess a moment for a line.

## Testing

- `cargo test`: 47 tests, all green (Windows). Three are new: the line that plays, a click's moment, and lyrics without timestamps.
- Real app on this PC, with "Never Gonna Give You Up" (58 timed lines): at 57.7 s the line "Never gonna tell a lie and hurt you" was lit; at 89.4 s the line had moved on and the list had scrolled with it. The window opened at 2000,200 on the second screen, 520 x 720, and showed the same lit line.
- A click could not be given with the mouse on this PC: the pointer could not be moved in that session. The seek that a click makes was measured instead: the player went from 5 204 ms to exactly 137 030 ms, the moment of the line "We've known each other for so long".
- "Children" (39 lines, unsynced): no line lit, no scrolling, no line that can be clicked.

## Installing

Download `Tonebox-Setup-0.1.12.exe` below and start it. The SHA-256 is in the `.sha256` file next to it. On Linux: `./install-linux.sh` (see `docs/linux.md`).
