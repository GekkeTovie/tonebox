## Wat er nieuw is

**Een eigen Extensions-pagina**
- De Spicetify-pagina houdt de thema's. Extensies hebben nu hun eigen pagina, met bovenaan hoeveel er aan staan, uit staan en nog geen bestand hebben.
- Elke extensie staat in een groep: **Needs a file**, **Update available**, **On in Spotify** of **Off**. Rijen waar iets moet gebeuren staan bovenaan.
- Per rij zie je de naam, waar hij vandaan komt (Spicetify, de Marketplace, Tovie of Tonebox), de staat, een schakelaar en één duidelijke knop: **Install**, **Update** of **Remove**.
- De pagina is bereikbaar vanaf de Spicetify-pagina en met `tonebox --page extensions`.

**Nederlandse uitleg per extensie**
- Alle veertien extensies die Tonebox kent hebben een korte uitleg in het Nederlands: wat hij doet, en wat hij met je Spotify verandert.
- Een Marketplace-extensie zoals een adblocker krijgt gewoon **Install**, net als elke andere. Tonebox levert die code niet mee en zet hem niet zelf aan: jij drukt op de knop, dus jij kiest. Zonder Marketplace-link op je pc zegt de knop dat je hem in de Marketplace van Spotify moet openen.
- Onder de uitleg van de adblocker staat een **Let op**-regel: hij hoort bij de Spicetify Marketplace, niet bij Tonebox, en jij beslist of je hem installeert.

**WebNowPlaying werkt weer**
- De versie die Spicetify meelevert heeft een reconnect-lus die op 0 ms blijft hangen, sluit de oude verbinding nooit, zoekt naar een percentage in plaats van milliseconden en stuurt bij het starten niets.
- Tonebox heeft een eigen kleine adapter (9,6 KB): hij wacht netjes tussen pogingen (1 s tot 30 s), houdt één timer alleen zolang er een verbinding is, en stuurt titel, artiest, album, hoes, duur, positie, volume, repeat, shuffle en rating meteen bij het verbinden.
- Getest met een echte WebNowPlaying-ontvanger: verbonden op de eerste poging, positie 50% kwam aan als 106.786 van 213.560 ms, en na een weggevallen ontvanger kwam hij vanzelf terug zonder te blijven hameren.

**`spicetify apply` loopt meteen**
- Na Install, Remove of een schakelaar draait Tonebox zelf `spicetify apply`. Je hoeft niets te doen.
- Na een update van Tonebox gebeurt hetzelfde bij de eerste start van de nieuwe versie.
- Het resultaat staat in het log: `spicetify apply: done`, of de fout met de reden erbij.

## Testen

- `cargo test`: 39 tests, allemaal groen.
- De Update-knop is echt ingedrukt op deze pc: het bestand werd geschreven, de config bijgewerkt en `spicetify apply` meldde done.
- Meting (release, engine uit): eerste frame 0,319 → 0,246 s; werkgeheugen in rust 8,3 MB; geen extra proces of thread.

## Installeren

Download `Tonebox-Setup-0.1.7.exe` hieronder en start hem. De SHA-256 staat in het `.sha256`-bestand ernaast.
