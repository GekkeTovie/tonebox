## What is new

**The source moves to this computer again**
- The device panel now moves the music to the computer Tonebox runs on. Spotify treats that computer differently from the rest: a request to *transfer* to it is answered, but nothing moves. Spotify's own device list asks the computer to *pull* the playback instead. Tonebox asked for a transfer, so the music stayed where it was.
- Tonebox now asks this computer to pull the playback, with the same call Spotify's own list makes (`pullToLocalDevice` with `move-playback`).
- A move to another device still uses Spotify's own transfer.

**Tonebox says it when a move did not happen**
- After every move Tonebox waits up to five seconds for Spotify to name that device as the one that plays. If that does not happen, the device panel says so in red and names the device the music is still on. It no longer says "Verbonden met …" when nothing moved.
- A move to another device can be refused on a free account; the message says Premium is needed for that.

## Testing

- `cargo test`: 47 tests, all green (Windows). No new warnings.
- The device panel on this PC listed six devices: TOVIELAPTOP (PC laptop), S24 FE van Slim (phone), Slaapkamer victor (speaker, Google Cast) and The gnomes are listening (Google Home Mini) in this network, and DIW7022-2EFF38 (TV) and DESKTOP-9GPI2BJ (PC desktop) on another network, with the green mark on the desktop.
- With the music playing on the desktop, a click on TOVIELAPTOP in the panel logged `devices: Spotify accepted the transfer to TOVIELAPTOP`. Spotify then named TOVIELAPTOP as the active device, the panel put the green mark next to it and said "Verbonden met TOVIELAPTOP.", and the player's own position ran from 146 703 ms to 150 887 ms in four seconds while that device played.
- Measured on the same PC before this change: the same click sent `transferPlayback("local_device")`, Spotify answered `{"status":1}` and the desktop kept playing.

## Installing

Download `Tonebox-Setup-0.1.14.exe` below and start it. The SHA-256 is in the `.sha256` file next to it. On Linux: `./install-linux.sh` (see `docs/linux.md`).
