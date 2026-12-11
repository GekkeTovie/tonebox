# Tonebox op Linux

Tonebox draait op Linux met dezelfde onderdelen als op Windows: de gewone Spotify-client, Spicetify
en de patch die Spicetify op Spotify zet. Het verschil zit in de paden en in hoe Spotify start.

Getest op **Ubuntu 24.04**, **Debian 12** en **Arch Linux** (CachyOS, EndeavourOS en Omarchy
gebruiken dezelfde pakketten als Arch). Zie [Getest](#getest) onderaan voor de uitslag per distro.

## Pakketten

Tonebox is een egui-programma: het bouwt tegen de X11- en Wayland-bibliotheken en tegen OpenGL. Om
te bouwen zijn de ontwikkelpakketten nodig; om te starten ook de gewone bibliotheekbestanden
(`libxkbcommon-x11` en `libx11-xcb`), die op een gewone desktop al aanwezig zijn.

Ubuntu 24.04, Debian 12 en andere `apt`-distributies:

```bash
sudo apt install build-essential pkg-config curl ca-certificates \
  libx11-dev libxcursor-dev libxrandr-dev libxi-dev libgl1-mesa-dev \
  libxkbcommon-dev libwayland-dev \
  libxkbcommon-x11-0 libx11-xcb1
```

Arch, CachyOS, EndeavourOS en Omarchy:

```bash
sudo pacman -S --needed base-devel pkgconf curl ca-certificates \
  libx11 libxcursor libxrandr libxi mesa libxkbcommon wayland \
  libxkbcommon-x11 libx11-xcb
```

Ontbreekt `libxkbcommon-x11` bij het starten, dan stopt Tonebox met "Library libxkbcommon-x11.so
could not be loaded" in het log.

Rust zelf: `rustup` (aanbevolen, altijd actueel) of het pakket van de distributie.

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

## Bouwen en starten

Vanuit de map met `Cargo.toml`:

```bash
cargo build --release        # of: cargo build, voor een debug-build
./target/release/tonebox
```

Of laat het installatiescript het doen: het bouwt Tonebox en zet het programma, de menu-entry en het
pictogram in je eigen map (geen root nodig voor Tonebox zelf).

```bash
./install-linux.sh           # --uninstall om het weer weg te halen
```

Daarna start je Tonebox uit je programmamenu of met `tonebox` (als `~/.local/bin` in je `PATH`
staat). De eerste start maakt `~/.config/tonebox/` aan met de instellingen en het log
(`~/.config/tonebox/tonebox.log`).

## Spotify

Tonebox start Spotify zelf, met `--remote-debugging-port=9222`, en leest de speler daarna via die
poort. Waar Spotify staat, haalt Tonebox uit `spotify_path` in Spicetify's config; staat daar niets,
dan zoekt het op de bekende plekken:

| Bron | Map met het programma |
| --- | --- |
| deb/rpm en de AUR (`spotify`) | `/opt/spotify`, soms `/usr/share/spotify` of `/usr/lib/spotify` |
| `spotify-launcher` (Arch) | `~/.local/share/spotify-launcher/install/usr/share/spotify` |
| Flatpak | `/var/lib/flatpak/app/com.spotify.Client/.../files/extra/share/spotify` of dezelfde map onder `~/.local/share/flatpak` |
| Snap | `/snap/spotify/current/usr/share/spotify` (zie de beperkingen) |

Een Flatpak- of Snap-kopie start Tonebox via `flatpak run com.spotify.Client` of `snap run spotify`,
want het bestand binnen die sandbox kun je niet los starten.

## Spicetify

Tonebox gebruikt Spicetify's eigen bestanden, zonder eigen kopieën:

| Wat | Pad op Linux |
| --- | --- |
| Spicetify's commando | `~/.spicetify/spicetify` (of `spicetify` in je `PATH`) |
| Config | `~/.config/spicetify/config-xpui.ini` (`$XDG_CONFIG_HOME/spicetify/...`) |
| Thema's | `~/.config/spicetify/Themes/` |
| Extensies | `~/.config/spicetify/Extensions/` |
| Marketplace | `~/.config/spicetify/CustomApps/marketplace/` |

Installeren en klaarzetten:

```bash
curl -fsSL https://spicetify.co/install.sh | sh     # zet ~/.spicetify/spicetify neer
# Zet ~/.spicetify in je PATH (bash: ~/.bashrc, zsh: ~/.zshrc, fish: config.fish).

# Alleen bij de AUR-versie van Spotify: Spicetify moet in Spotify's map kunnen schrijven.
sudo chmod a+wr /opt/spotify
sudo chmod a+wr /opt/spotify/Apps -R

# Het pad naar Spotify, altijd volledig en zonder ~:
spicetify config spotify_path "/opt/spotify"
spicetify backup apply
```

Start Spotify daarna één keer met je account en sluit het weer: Spotify schrijft dan zijn `prefs`,
en die heeft Spicetify nodig.

De Extensions-pagina van Tonebox leest en schrijft precies deze bestanden: de lijst in
`[AdditionalOptions] extensions` van `config-xpui.ini` plus de `.js`-bestanden in
`~/.config/spicetify/Extensions/`. Elke actie eindigt met `spicetify apply`, en een stap die mislukt
zet zijn reden in het log (`~/.config/tonebox/tonebox.log`), net als op Windows.

## Wat werkt, en wat nog niet

Werkt op Linux:

* Bouwen en starten op X11 en Wayland (egui bouwt met beide mee).
* Spotify herkennen (deb/AUR, `spotify-launcher`, Flatpak) en starten met de debugging-vlaggen.
* Spicetify herkennen, `spicetify apply` na elke actie, en de Extensions-pagina met dezelfde status
  en knoppen als op Windows.
* RAM-cijfers van de engine en van Tonebox zelf (uit `/proc/<pid>/status`).
* Eén Tonebox tegelijk: een tweede start stopt met de melding dat Tonebox al draait.
* "Open folder" opent de bestandsbeheerder met `xdg-open`.
* Alle mislukte stappen noemen hun reden in het log.

Nog niet op Linux:

* **Spotify's eigen venster verbergen.** Op Windows zet Tonebox dat venster weg; Linux heeft daar
  geen algemene manier voor. Het vinkje heet daarom op Linux "Keep Spotify's own window hidden
  (Windows only)" en doet niets.
* **Snap-Spotify.** Spicetify kan een Snap-kopie niet aanpassen (die sandbox is ontoegankelijk), dus
  zonder patch kan Tonebox de speler daar niet lezen. Gebruik de deb/AUR-versie of Flatpak.
* **Automatisch installeren van Spotify en Spicetify.** De knop "Set up the player" verwijst op
  Linux naar je pakketbeheerder in plaats van zelf iets te downloaden.
* **Geheugen trimmen** (`trim`, `trim_self`) en de job-objecten die de engine met Tonebox laten
  stoppen: dat zijn Windows-API's zonder Linux-equivalent. De engine blijft dus staan tot Spotify
  zelf sluit, en zijn RAM zakt niet vanzelf.
* **Geen tray.** Tonebox heeft er ook op Windows geen.

## Getest

Zie `docs/linux-test.md` voor de uitvoer per distro.
