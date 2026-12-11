## What is new

**An update shows one window, and only that window**

- **No terminal.** Every helper Tonebox and Tonebox Setup start (`spicetify`, its backup and apply, the
  Spotify installer, PowerShell) now starts without a console window. Before, Windows gave each of
  them a visible console: the window watcher saw
  `C:\Users\…\spicetify\spicetify.exe | WindowsTerminal` on screen for 3.0 s in the middle of an
  update, started by the `spicetify apply` step.
- **Spotify does not start itself.** `spicetify apply` restarts Spotify when it is done, which put a
  Spotify window in front of the person for 2.5 s and again for 0.8 s. Tonebox now passes
  `-n` (`--no-restart`) and starts the player itself afterwards — on its own invisible desktop, the
  way it does on any start. After an update Tonebox runs that same apply with `-n` on its first
  start, and then starts the player hidden.
- **The setup window stays and says what it does.** While it works, the window is kept above other
  windows, so nothing can hide it. The working page stays at least 8 s, even when the work is done
  in one: a fast update no longer flashes past. Under the progress bar is one calm line:
  *Tonebox werkt de Spotify-weergave bij. Dit duurt ongeveer twintig seconden.* The done page says
  *Tonebox is bijgewerkt* and stays until the person closes it.
- **In the person's language.** When Windows speaks Dutch (LANGID 0x0413), the setup window speaks
  Dutch throughout: the tag (*BIJWERKEN*), the title (*Even geduld…*), the step list, the line above,
  the done page and its button (*Sluiten*). Windows' own language is the measure; Tonebox has no
  language setting of its own.
- The Tonebox window a person opened is never hidden: hiding is only for the helpers and for
  Spotify, which Tonebox runs as its engine.

## Measurements

Window watcher on the primary screen, every 50 ms, with the time each window came and went
(11 December 2026). Before: an update with the Marketplace missing, so the prep work ran.
After: four updates of the same build, run by hand.

| Window | Before | After (4 runs) |
| --- | --- | --- |
| `Tonebox Setup` | 15:51:02.098 → end | 16:09:53.897 → end (10.2 s before Tonebox opened) |
| Spotify (from `spicetify apply`) | 15:51:04.625 → 15:51:07.457 (2.5 s) | not seen |
| Spotify (second restart) | 15:51:14.228 → 15:51:15.075 (0.8 s) | not seen |
| `spicetify.exe` console | 15:51:09.830 → 15:51:12.784 (3.0 s) | not seen |
| Tonebox itself | 15:51:15.627 | 16:10:04 (launched by the window, as asked) |

The `spicetify apply` line stays the same work: the log of the run after the fix reads
`Tonebox updated 0.1.15 -> 0.1.16`, `notice: spicetify apply…`, `spicetify apply: done` — and the
same output was there before, only now without a console window.

## Testing

- `cargo test`: 58 tests, all green (Windows). Nine warnings, the same nine as before this change.
- Four real updates on this computer, with the watcher and screenshots: the setup window in view,
  no terminal, no Spotify window.
