## What is new

**A device button, so playback can move to your phone, the TV or another computer**
- A new button sits in the player bar next to the lyrics button. It opens the same list Spotify's own app shows: first the devices **in this network**, then the ones **on other networks**.
- Every row has an icon for its type (phone, computer, TV, speaker), the name, the model, a **Google Cast** badge when Spotify can reach it over Cast, and a green mark on the device that plays now.
- The list is read when the panel opens and refreshed every five seconds. It closes with Escape or a click beside it. When nothing is found, the panel says so.
- One click moves the music: Tonebox makes the same call Spotify's own list makes, inside the hidden engine, so there is no second Spotify window. The panel then says **"Connected to \<name\>."**, or shows Spotify's own words when a device refuses.

**The lyrics button shows up when Spotify can show lyrics**
- The microphone in the player bar was hidden on a free account without a lyrics extension. It now appears as soon as a Spicetify lyrics extension is enabled and its file is on disk, and it is still there for Premium.
- The page itself is unchanged: it shows the song's lyrics, or Spotify's own reason when it has none.

## Testing

- `cargo test`: 44 tests, all green (Windows).
- Real app on this PC: the panel listed four devices in two groups, with the Cast badge on the TV and the green mark on the device that played; a click moved playback to the TV (`Spotify accepted the transfer`), and a second click moved it back to the phone.
- Escape and a click beside the panel both close it.
- The lyrics button was checked with the Spicetify `popupLyrics` extension enabled: the page opens and says "Spotify has no lyrics for this song" for a song without lyrics.

## Installing

Download `Tonebox-Setup-0.1.10.exe` below and start it. The SHA-256 is in the `.sha256` file next to it. On Linux: `./install-linux.sh` (see `docs/linux.md`).
