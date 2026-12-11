## What is new

**The word that is sung glows**
- Spotify sends its lyrics with one moment per line and an empty `syllables` list for every track we can reach, so the page could only lift a whole line. Tonebox now asks a free lyrics service for moments per word: Better Lyrics (TTML) first, Karalyr (enhanced LRC) second. Karalyr is called with the `X-Karalyr-Client` header it asks for. Word moments from Spotify itself stay the first source, for if it ever sends them.
- The moments are measured against Spotify's own line moments. The middle difference is the shift, and every word moves by it, so the word that glows is the word that plays. On three songs of three to six minutes the shift was −863 ms, +33 ms and +218 ms; over a whole song the two clocks drifted 14 ms, 176 ms and 515 ms apart.
- A word glows only when the service's words line up one for one with the line. A line whose words do not line up keeps the look it had, and so does a song without word moments: only the line is lit. Nothing is guessed.
- Where the moments came from is said quietly under the artist: *Word times: Better Lyrics*.

**Fetched once, then read from disk**
- What a service sends is kept per track in `%LOCALAPPDATA%\tonebox\wordlyrics\<track id>.json` (Linux: `~/.cache/tonebox/wordlyrics/`). The next look at that song reads the file, and no request goes out.
- Nothing new is needed to build it: `ureq`, which was already there, and a small TTML/LRC reader of our own.

**Quiet when it cannot be had**
- A service that is down, slow or without the song is skipped without a word in the page. A request gives up after six seconds, and the page shows the lines it already had. Only the line lights up, as before.

## Measurements

Eight requests per song on 11 December 2026, with the album and the length in seconds:

| Song | Length | Better Lyrics | Word moments | Karalyr |
| --- | --- | --- | --- | --- |
| Rick Astley – Never Gonna Give You Up | 214 s | 200, TTML | yes, 5 on the first line (`19.733 We're no strangers to love`) | 404 |
| Taylor Swift – Anti-Hero | 201 s | 200, TTML | yes, 12 on the first line (`5.347 I have this thing…`) | 404 |
| Queen – Bohemian Rhapsody | 354 s | 200, TTML | yes, 5 on the first line (`0.000 Is this the real life?`) | 404 |
| Brandon Nembhard – KEEPER | 160 s | 200, TTML | no (`<p>` without word spans) | 404 |
| Don Toliver – VOGUE | 188 s | 401 | no | 404 |
| Suzan & Freek – Blauwe Dag (Dutch) | 183 s | 401 | no | 404 |
| Robert Miles – Children (instrumental) | 247 s | 401 | no | 404 |
| A made-up artist and song | 200 s | 401 | no | 404 |

- Better Lyrics answered 4 of 7 real songs with TTML and 3 of those with moments per word. The three that answered 401 ask for a key on a cache miss; Tonebox has no key and asks for nothing more.
- VOGUE answered 200 earlier in the day with moments from `14.720 Do` on, and 401 at this measurement: what the service has cached changes. A miss is no error, only a song that keeps its old look.
- Karalyr answered 404 (`TrackNotFound`) to all seven songs and to its own documentation example, with and without album and length, and with the client header set. Its word timing is read and used when a song is found, but today it adds nothing.
- LiriQo answered "No matching lyrics found" for the three songs it was asked about, after three seconds each. Without one answer that shows its shape, it is not called from the app.

The order is therefore Better Lyrics first, Karalyr second, and LiriQo not at all.

## Testing

- `cargo test`: 58 tests, all green (Windows). Nine warnings, the same nine as before this change.
- The shift and the drift were measured against Spotify's own line moments with the app's own line matching (longest common run of lines):

| Song | Lines matched | Shift | First line | Last line | Drift over the song |
| --- | --- | --- | --- | --- | --- |
| Never Gonna Give You Up (3:28) | 48 of 58 | −863 ms | 18 870 vs 19 733 ms (−863) | 208 410 vs 209 259 ms (−849) | 14 ms |
| Anti-Hero (3:08) | 36 of 54 | +33 ms | 5 450 vs 5 347 ms (+103) | 188 150 vs 188 223 ms (−73) | 176 ms |
| Bohemian Rhapsody (5:43) | 19 of 55 | +218 ms | 75 360 vs 75 259 ms (+101) | 343 240 vs 342 624 ms (+616) | 515 ms |

  Nine in ten matched lines sit within 168 ms (Rick), 131 ms (Anti-Hero) and 1 200 ms (Bohemian) of the shift.
- In the running app, paused at 19 750 ms of Never Gonna Give You Up, the page picked word 2 of "We're no strangers to love": `strangers`, whose shifted moment is 19 515 ms. The word drew its glow, and the screenshot shows it.
- Cache: the first look logged `word times: Better Lyrics for Never Gonna Give You Up (48 lines, shift -863 ms)` and wrote `4PTG3Z6ehGkBFwjybzWkR8.json` (8 322 bytes). Every start after that logged `word times: Better Lyrics from the cache` with no request.
- Without a network (the app started with `HTTPS_PROXY` pointing at a closed port, so only its own service calls fail): `Better Lyrics has nothing`, `request failed (timeout: connect)`, `Karalyr has nothing`. The page kept its lines, lit only the line, showed no message and did not stall.
- Screenshots: `tonebox-wordtimes-0.1.15/` — Anti-Hero at 0:07 with *older* glowing (Better Lyrics), Never Gonna Give You Up at 0:19 with *strangers* glowing, Simple Lie at 0:26 without word moments (no source line), and Never Gonna Give You Up at 0:20 without a network.

## Installing

Download `Tonebox-Setup-0.1.15.exe` below and start it. The SHA-256 is in the `.sha256` file next to it. On Linux: `./install-linux.sh` (see `docs/linux.md`).
