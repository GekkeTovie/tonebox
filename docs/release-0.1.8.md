## Wat er nieuw is

**Tonebox tekent zijn eigen titelbalk**
- De titelbalk van Windows is uit. Tonebox tekent hem zelf: links het logo met de naam, rechts **minimaliseren**, **maximaliseren of herstellen** en **sluiten**.
- De knoppen gebruiken dezelfde afgeronde hover-vlakjes als de rest van het programma: de twee vensterknoppen in het lichte grijs van het thema, sluiten in het rood van het thema.
- Slepen op het lege deel van de balk verplaatst het venster. Dubbelklikken maximaliseert of herstelt het. Minimaliseren minimaliseert echt.
- Het venster houdt zijn vier dunne randen en hoeken om aan te slepen.
- Beeld op deze pc: `docs/window-controls.png`.

**Tonebox draait op Linux**
- Dezelfde onderdelen als op Windows: de gewone Spotify-client, Spicetify en de patch die Spicetify op Spotify zet. Het verschil zit in de paden en in hoe Spotify start.
- Getest op **Ubuntu 24.04**, **Debian 12** en **Arch Linux**: gebouwd en `cargo test` groen op alle drie; op Debian en Arch is het venster ook echt gestart (met de Extensions-pagina). Uitslag per distro: `docs/linux-test.md`.
- `install-linux.sh` bouwt Tonebox en zet het programma, de menu-entry en het pictogram in je eigen map. Geen root nodig voor Tonebox zelf. `--uninstall` haalt het weer weg.
- Tonebox herkent Spotify uit de deb/AUR-pakketten, `spotify-launcher` en Flatpak, en start het met de debugging-vlaggen. Spicetify's eigen bestanden worden gebruikt, zonder eigen kopieën.
- Wat op Linux nog niet kan staat eerlijk in `docs/linux.md`: Spotify's eigen venster verbergen (Windows-only), Snap-Spotify, en het geheugen van de engine trimmen.

**Updates voor iedereen die Tonebox zelf heeft geïnstalleerd**
- Tonebox haalt bij het starten de nieuwste release van `GekkeTovie/tonebox` op en vergelijkt die met zijn eigen versie. Staat er iets nieuwers, dan opent een venster met de changelog, de knop **Download & Run Setup** en de link naar GitHub.
- Op de Customize-pagina staat **Check for updates**, met de uitslag ernaast: nieuwste versie gevonden, alles bij de tijd, of de reden dat het niet lukte.
- Geen netwerk bij het starten? Dan gebeurt er niets: geen pop-up, geen fout. Alleen als je zelf op de knop drukt, zie je de melding.
- Tonebox installeert nooit vanzelf. Je drukt zelf op de knop, het bestand wordt op SHA-256 gecontroleerd, en daarna start de gewone Tonebox Setup, zodat je instellingen blijven staan.
- Deze controle zat al sinds 0.1.1 in Tonebox. Wat er nu bij komt is de eerste nieuwe versie die hij vindt: 0.1.8.

## Testen

- `cargo test`: 40 tests, allemaal groen (Windows, na het samenvoegen van beide takken).
- Linux: 39 tests groen op Ubuntu 24.04, Debian 12 en Arch (`docs/linux-test.md`).
- De changelog in het updatevenster leest als platte tekst: koppen, vet en backticks worden weggehaald en een streepje wordt een punt.
- De updater is met de hand uitgeprobeerd: een build met versienummer 0.1.7 zag 0.1.8 staan en opende het updatevenster; een build op 0.1.8 meldde "alles bij de tijd"; zonder bereikbaar adres kwam er geen venster en startte Tonebox gewoon door.

## Installeren

Download `Tonebox-Setup-0.1.8.exe` hieronder en start hem. De SHA-256 staat in het `.sha256`-bestand ernaast.

Op Linux: pak de broncode en draai `./install-linux.sh` (zie `docs/linux.md`).
