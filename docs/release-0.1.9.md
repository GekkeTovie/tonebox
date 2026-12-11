## Wat er nieuw is

**De updatecontrole vraagt GitHub niet meer om de API**
- GitHub's API geeft zonder token 60 verzoeken per uur per adres. Elke start en elke klik telde mee, dus bij een paar keer openen kreeg je "rate limit" en kon je niet meer controleren.
- Tonebox leest nu twee gewone GitHub-pagina's: `github.com/GekkeTovie/tonebox/releases/latest`, dat met een doorverwijzing de nieuwste tag noemt, en de releases-feed met de titel en de notities. Die vallen niet onder de 60-per-uur-limiet.
- De downloadbestanden worden uit de tag opgebouwd: `releases/download/<tag>/Tonebox-Setup-<versie>.exe` en het `.sha256`-bestand ernaast. Controleren en installeren werkt zoals eerst.

**Hooguit één controle per zes uur bij het starten**
- Een start controleert alleen als de vorige controle langer dan zes uur geleden is. Het tijdstip en de uitslag staan in de instellingen, dus na een herstart wacht Tonebox netjes.
- De knop **Check for updates** controleert altijd, ook binnen die zes uur.

**Geen limiettekst meer in beeld**
- Lukt een controle niet, dan zegt Tonebox alleen "Could not check for updates", en bij een klik "Could not check for updates. Try again later." De technische reden staat in het log, niet in het venster.
- Bij het starten gebeurt er niets zichtbaars als het niet lukt; de volgende start of klik probeert het gewoon weer.

## Testen

- `cargo test`: 44 tests, allemaal groen (Windows).
- Start met een recente uitslag: nul verzoeken, log zegt "not due … this start asks nothing".
- Eén controle: precies twee verzoeken (`/releases/latest` → 302, `/releases.atom` → 200), en de downloadadressen geven 200.
- Een 403 van een testserver: status "Could not check for updates.", melding zonder limiettekst, en Tonebox start gewoon door.
- De update zelf: een build met versienummer 0.1.7 zag 0.1.8 met de notities uit de feed en de knoppen **Download & Run Setup**, **Later**, **Skip version**, **GitHub**.

## Installeren

Download `Tonebox-Setup-0.1.9.exe` hieronder en start hem. De SHA-256 staat in het `.sha256`-bestand ernaast. Op Linux: `./install-linux.sh` (zie `docs/linux.md`).
