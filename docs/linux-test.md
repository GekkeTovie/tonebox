# Linux: testuitslag per distro

Op 10 december 2026 is Tonebox (`feat/linux-support`) in drie containers gebouwd en getest:
**Ubuntu 24.04**, **Debian 12** en **Arch Linux**. De containers draaiden met Docker op een aparte
Ubuntu-machine, met de broncode uit deze tak en `cargo`/`rustc` 1.100.1 (rustup).

Gebouwd met de pakketten uit [linux.md](linux.md), plus `xvfb` en `xdotool` om het venster zonder
beeldscherm te starten.

## Uitslag

| Distributie | Image | `cargo build` | `cargo test` | Venster |
| --- | --- | --- | --- | --- |
| Ubuntu 24.04.5 LTS | `ubuntu:24.04` | ok, 32m24s | 39 passed, 0 failed | niet gedraaid (tijd) |
| Debian 12 (bookworm) | `debian:12` | ok, 31m03s | 39 passed, 0 failed | ja, met de Extensions-pagina |
| Arch Linux (rolling) | `archlinux` | ok, 48m34s | 39 passed, 0 failed | ja, met de Extensions-pagina |

De volledige uitvoer staat naast dit bestand: `ubuntu-24.04-build.log`, `ubuntu-24.04-test.log`,
`debian-12-build.log`, `debian-12-test.log`.

## Ubuntu 24.04

```
=== ubuntu: Ubuntu 24.04.5 LTS ===
rustc: rustc 1.100.1 (20ddd0171 2026-11-25)  cargo: cargo 1.100.1 (3acc79c0c 2026-11-05)
=== cargo build ===
warning: `tonebox` (bin "tonebox") generated 5 warnings
    Finished `dev` profile [optimized + debuginfo] target(s) in 32m 24s
BUILD_EXIT=0
=== cargo test ===
test result: ok. 39 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.49s
TEST_EXIT=0
```

## Debian 12

```
=== debian: Debian GNU/Linux 12 (bookworm) ===
rustc: rustc 1.100.1 (20ddd0171 2026-11-25)  cargo: cargo 1.100.1 (3acc79c0c 2026-11-05)
=== cargo build ===
warning: `tonebox` (bin "tonebox") generated 5 warnings
    Finished `dev` profile [optimized + debuginfo] target(s) in 31m 03s
BUILD_EXIT=0
=== cargo test ===
test result: ok. 39 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.99s
TEST_EXIT=0
```

### Het venster op Debian

Onder Xvfb (1440x900) gestart met `--screenshot … --page extensions`:

```
=== screenshot run ===
RUN_EXIT=0
-rw-r--r-- 1 root root 387361 /out/debian-ui-page.png
```

![Extensions-pagina op Debian 12](linux/debian-12-extensions.png)

Het venster toont de Extensions-pagina met wat Tonebox in `~/.config/spicetify` vond: **2 on in
Spotify** (adblock.js en tovie-lean.js, allebei met een bestand in `Extensions/` en in de lijst van
`config-xpui.ini`), **0 installed, off** en **1 not installed** (WebNowPlaying, nog geen bestand).

### Installeren en `spicetify apply` op Debian

Daarna is met `xdotool` op **Install** van de WebNowPlaying-rij geklikt. De `spicetify` in die
container was een klein script dat zijn argumenten naar een log schreef, zodat te zien is wat
Tonebox echt aanroept:

```
--- spicetify calls (in order) ---
config extensions webnowplaying.js -q
apply -q
--- tonebox.log ---
[INFO] notice: Installing webnowplaying.js…
[INFO] webnowplaying.js installed into /root/.config/spicetify/Extensions
[INFO] notice: Adding webnowplaying.js to Spotify…
[INFO] spicetify apply: done
[INFO] notice: Adding webnowplaying.js to Spotify: done
--- Extensions folder after ---
-rw-r--r-- 1 root root 9908 webnowplaying.js
```

![Na de klik: WebNowPlaying staat aan](linux/debian-12-install-click.png)

Na de klik staat de teller op **3 on in Spotify, 0 installed, off, 0 not installed**: het bestand
staat in `~/.config/spicetify/Extensions/`, de config noemt het, en `spicetify apply` is gedraaid.

## Arch Linux

```
=== arch: Arch Linux ===
rustc: rustc 1.100.1 (20ddd0171 2026-11-25)  cargo: cargo 1.100.1 (3acc79c0c 2026-11-05)
=== cargo build ===
warning: `tonebox` (bin "tonebox") generated 5 warnings
    Finished `dev` profile [optimized + debuginfo] target(s) in 48m 34s
BUILD_EXIT=0
=== cargo test ===
test result: ok. 39 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.15s
TEST_EXIT=0
=== screenshot run ===
RUN_EXIT=0
-rw-r--r-- 1 root root 389696 /out/arch-page.png
```

![Extensions-pagina op Arch Linux](linux/arch-extensions.png)

Op Arch staat dezelfde pagina met dezelfde twee rijen. De eerste poging stopte meteen: `pacman`
kent geen `libx11-xcb` (dat zit in `libx11`). Zonder die bibliotheken bouwt Tonebox wel, maar start
het venster niet: `libxkbcommon-x11` moet er zijn. Beide staan nu in [linux.md](linux.md).

## Wat deze test niet dekt

* Er is geen echte Spotify- en Spicetify-installatie met een account gebruikt: het pad, de config en
  de extensiemap waren nagebootst in de echte Linux-vorm (`~/.config/spicetify/config-xpui.ini`,
  `~/.config/spicetify/Extensions/`, `~/.spicetify/spicetify`).
* Geen Wayland-sessie: de containers gebruikten X11 onder Xvfb.
* Geen echte `spicetify` uitvoer: de CLI was een script dat de oproepen vastlegde (het `apply`-deel
  zelf is Spicetify's werk, niet van Tonebox).
* Geen pakketbeheerder: er is niet getest met een `.deb`, `.rpm` of AUR-pakket van Tonebox zelf; wel
  met `cargo build` en de losse bibliotheken uit `linux.md`.
