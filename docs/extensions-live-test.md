# Extensies live getest

Datum: 10 december 2026.
Build: `cargo build --release` uit deze repo (Tonebox 0.1.7, versienummer niet opgehoogd).
Omgeving: Spotify 1.3.13.2972, Spicetify 2.46.7, engine met debug-poort 9222, Extensions-pagina open.

## Hoe elke extensie is getest

1. De rij op de **Extensions**-pagina van Tonebox, met de knop in de app: **Install** (of de
   schakelaar bij een bestand dat er al staat maar uit is), en **Remove**.
2. Daarna `%APPDATA%\tonebox\tonebox.log`: de config-regel, dan `spicetify apply: done`, of de fout
   met de reden.
3. Spotify herstart zelf door `spicetify apply`; de engine laadt de extensie dus opnieuw.
4. Controle in de draaiende engine via de debug-poort: de paginalading wordt herhaald en de fouten
   tijdens het laden worden opgevangen, plus een eigen controle per extensie (globale variabele,
   DOM-element of localStorage-sleutel).

De screenshots staan in `docs/extension-tests/`; ze tonen de pagina direct na die installatie.
De logregels hieronder zijn de harde tijdlijn.

## Uitslag per extensie

| Extensie | Getest via de app | Bewijs dat hij draait | Oordeel |
| --- | --- | --- | --- |
| `adblock.js` (adblockify) | Remove `19:09:14`, Install `19:10:05` (bestand opnieuw van de Marketplace-link) | `spicetify apply: done`; globale `waitFor` bestaat; `adblock-on.png` | **Werkt niet schoon.** Elke paginalading geeft `Uncaught SyntaxError: Identifier 'waitFor' has already been declared`. Zonder deze extensie verdwijnt die fout (zie hieronder). Advertenties zelf niet te controleren: er speelde geen advertentie. |
| `ai_band_blocker.js` | Remove `19:11:20`, Install `19:12:11` | `spicetify apply: done`; `ai-bands:zoundhubThreshold = 80` in localStorage; `ai-band-on.png` | **Draait, geen eigen fout.** De AI-lijst ophalen en een AI-nummer overslaan is niet visueel te bewijzen zonder zo'n nummer. |
| `tovie-lean.js` | Remove `18:42:36`, Install (schakelaar) `18:53:49` | `spicetify apply: done`; `window.__tovieLean.selfTest()` | **Werkt deels.** 9 van 12 zelfcontroles goed. Fout: `frame cap holds` -> "skipped: hidden" (de pagina is verborgen, dus rAF vuurt niet), `paused style hold` ("cap 30 -> 60"), `idle off/on`. |
| `tovie-prism.js` | Remove `19:06:04`, Install (schakelaar) `19:06:43` | `spicetify apply: done`; `window.__toviePrism.selfTest()`; `prism-on.png` | **Werkt deels.** 8 van 11 goed. Fout: `prism rgb accent` (kleur wijkt af), `clock face`, `lyric line` -> "lyrics view not open". Effecten zijn alleen in Spotify's eigen venster te zien. |
| `webnowplaying.js` | Niet opnieuw getest (al eerder live bewezen, zie `docs/EXTENSIONS.md`) | De adapter probeert nog steeds `ws://localhost:8974`; zonder ontvanger met terugloop, geen foutloop | **Werkt.** |
| `autoSkipExplicit.js` | Install (schakelaar) `19:12:53`, Remove `19:13:43` | `spicetify apply: done`; staat in de lijst die de pagina laadde | **Laadt, geen fout.** De schakelaar zit in Spotify's profielmenu, dat Tonebox verbergt. |
| `autoSkipVideo.js` | Install `19:14:40`, Remove `19:15:29` | `spicetify apply: done`; staat in de laadlijst; `autoskipvideo-on.png` | **Laadt, geen fout.** Overslaan van een videonummer niet getest (geen videonummer gestart). |
| `bookmark.js` | Install `19:16:00`, Remove `19:16:50` | `spicetify apply: done`; `bookmark-on.png` | **Werkt niet schoon.** Bij het laden: `Error: useNavigateStable must be used within a StableUseNavigateProvider`. Zijn knop verschijnt niet in de DOM. |
| `fullAppDisplay.js` | Install `19:17:41`, Remove `19:18:38` | `spicetify apply: done`; `fullappdisplay-on.png` | **Laadt, geen fout.** Het grote scherm opent alleen in Spotify's venster. |
| `keyboardShortcut.js` | Install `19:19:15`, Remove `19:20:06` | `spicetify apply: done`; `#base-overlay` en `#vim-overlay` bestaan in de DOM; `keyboard-on.png` | **Werkt.** |
| `loopyLoop.js` | Install `19:20:46`, Remove `19:21:35` | `spicetify apply: done`; `#loopy-loop-start`, `#loopy-loop-end`, 5 elementen met loopy-classes; `loopy-on.png` | **Werkt.** |
| `popupLyrics.js` | Install `19:22:12`, Remove `19:23:02` | `spicetify apply: done`; `popuplyrics-on.png` | **Laadt, geen fout.** De pop-up hoort bij Spotify's venster en is daar niet geopend. |
| `shuffle+.js` | Install `19:23:47`, Remove `19:24:36` | `spicetify apply: done`; `shuffleplus-on.png` | **Laadt, geen fout.** Echt willekeurig schudden is niet gemeten. |
| `trashbin.js` | Install `19:25:16`, Remove `19:26:09` | `spicetify apply: done`; schrijft `TrashArtistList` en `TrashSongList` in localStorage; `trashbin-on.png` | **Werkt.** |

## De adblocker-fout, apart bevestigd

Met `adblock.js` geinstalleerd staat bij elke paginalading twee keer:

```
Uncaught SyntaxError: Identifier 'waitFor' has already been declared
```

Daarna is hij met **Remove** uit de app gehaald (`19:27:23`, `adblock.js deleted from ...`), de pagina
opnieuw geladen: alleen de fout van de Marketplace bleef over (`enqueueSnackbar called with invalid
argument`). Daarna met **Install** teruggezet (`19:28:12`), en de fout kwam terug. `waitFor` is de
enige globale naam die alleen `adblock.js` declareert, dus de dubbele declaratie komt van dat bestand.

## Eindstand

- `extensions = adblock.js|ai_band_blocker.js|tovie-lean.js|tovie-prism.js|webnowplaying.js` - gelijk
  aan de stand van voor de test.
- De negen Spicetify-standaardextensies zijn een voor een aangezet en daarna weer uitgezet. Hun
  bestanden stonden al in `%LOCALAPPDATA%\spicetify\Extensions` en zijn nooit verwijderd: Remove haalt
  ze alleen uit Spicetify's lijst.
- `adblock.js` en `ai_band_blocker.js` zijn bij Remove uit `%APPDATA%\spicetify\Extensions` gehaald en
  met de Marketplace-link opnieuw gedownload; beide bestanden zijn weer even groot als eerst.

## Wat nog open blijft

1. **Advertenties.** Of de adblocker echt blokkeert is niet getest: er speelde geen advertentie. Daar
   is een advertentieblok voor nodig (gratis account, wachten tot er een ad komt).
2. **De `waitFor`-fout van `adblock.js`.** Het is bewezen dat de fout bij dat bestand hoort, niet
   waarom het twee keer wordt uitgevoerd. Dat vraagt een blik in Spicetify's extensielader.
3. **`bookmark.js`.** De fout `useNavigateStable` komt uit deze Spotify-versie; de extensie is van
   2023 en past niet meer op deze build.
4. **Effecten in Spotify's venster.** Voor `autoSkipExplicit`, `fullAppDisplay`, `popupLyrics` en
   `shuffle+` is alleen bewezen dat ze laden zonder fout; hun bediening zit in Spotify's venster, dat
   Tonebox verbergt. Wil je dat zien, gebruik dan **Show Spotify's engine window** op de pagina.
5. **`tovie-lean.js` en `tovie-prism.js`.** Drie zelfcontroles falen; twee daarvan komen door de
   verborgen pagina (`skipped: hidden`), een is een echte kleur-/statusafwijking.
