## What is new

**The lyrics button and the device button sit with the play controls**
- Both buttons moved out of the far right corner of the player bar. They now stand in the same row as shuffle, previous, play, next and repeat.
- The order is: shuffle, previous, play, next, repeat, **lyrics**, **device**. The right corner keeps only the now playing view, the queue and the volume, which is what 0.1.10 looked like.
- Why: the two buttons were easy to miss in the corner, next to the volume. They are now in view with the other things you use for every song, and the bar looks the same at every width.

**The lyrics button still follows what Spotify can do**
- The button is there when a Spicetify lyrics extension is on and its file is on disk, and it stays for a Premium account.
- A click opens the lyrics page for the song that plays, as before.

## Testing

- `cargo test`: 44 tests, all green (Windows).
- Real app on this PC: the lyrics button and the device button were clicked in the player bar. The device panel opened with three devices and the Cast badge, and the lyrics page opened for the song that played.
- The bar was checked at 1440, 1200, 1000, 860 and 720 pixels wide: both buttons stayed in view.

## Installing

Download `Tonebox-Setup-0.1.11.exe` below and start it. The SHA-256 is in the `.sha256` file next to it. On Linux: `./install-linux.sh` (see `docs/linux.md`).
