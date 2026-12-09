#!/usr/bin/env bash
# Tonebox for Linux: builds Tonebox from its source code and installs it for your user only
# (no root needed for Tonebox itself).
#
#   ./install-linux.sh              build and install (or update)
#   ./install-linux.sh --uninstall  remove Tonebox (asks whether to keep your settings)
#   ./install-linux.sh --yes        don't ask; answer "yes" to installing missing tools
#
# Run it from the Tonebox source folder (the one with Cargo.toml), or from a folder next to a
# "source" folder. It puts:
#   ~/.local/bin/tonebox                                     the program
#   ~/.local/share/applications/tonebox.desktop              the menu entry
#   ~/.local/share/icons/hicolor/512x512/apps/tonebox.png    the icon
#
# Tonebox plays through Spotify's own Linux app with your own account (ads included on a free
# account), and reads the player through Spicetify. Both come from their own makers; this script
# only tells you how to get them.

set -euo pipefail

YES=0
ACTION=install
for arg in "$@"; do
  case "$arg" in
    --yes|-y) YES=1 ;;
    --uninstall) ACTION=uninstall ;;
    -h|--help) sed -n '2,17p' "$0"; exit 0 ;;
    *) echo "Unknown option: $arg (try --help)"; exit 2 ;;
  esac
done

BIN_DIR="${XDG_BIN_HOME:-$HOME/.local/bin}"
DATA_DIR="${XDG_DATA_HOME:-$HOME/.local/share}"
APP_FILE="$DATA_DIR/applications/tonebox.desktop"
ICON_FILE="$DATA_DIR/icons/hicolor/512x512/apps/tonebox.png"
CONFIG_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/tonebox"
CACHE_DIR="${XDG_CACHE_HOME:-$HOME/.cache}/tonebox"

bold() { printf '\033[1m%s\033[0m\n' "$*"; }
info() { printf '  %s\n' "$*"; }
ok()   { printf '  \033[32m✓\033[0m %s\n' "$*"; }
warn() { printf '  \033[33m!\033[0m %s\n' "$*"; }
fail() { printf '  \033[31m✗\033[0m %s\n' "$*" >&2; exit 1; }

ask() { # ask "question" default(y/n)
  local q="$1" def="${2:-y}" reply
  if [ "$YES" = 1 ]; then [ "$def" = y ] && return 0 || return 1; fi
  if [ ! -t 0 ]; then [ "$def" = y ] && return 0 || return 1; fi
  local hint="[Y/n]"; [ "$def" = n ] && hint="[y/N]"
  read -r -p "  $q $hint " reply || true
  reply="${reply:-$def}"
  [[ "$reply" =~ ^[Yy] ]]
}

refresh_menus() {
  command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$DATA_DIR/applications" >/dev/null 2>&1 || true
  command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -t "$DATA_DIR/icons/hicolor" >/dev/null 2>&1 || true
}

# ------------------------------------------------------------------------------------- uninstall
if [ "$ACTION" = uninstall ]; then
  bold "Removing Tonebox"
  pkill -x tonebox 2>/dev/null && info "Closed Tonebox." || true
  rm -f "$BIN_DIR/tonebox" "$APP_FILE" "$ICON_FILE"
  refresh_menus
  ok "Program, menu entry and icon removed."
  if ask "Also delete your Tonebox settings, themes, scripts and saved covers?" n; then
    rm -rf "$CONFIG_DIR" "$CACHE_DIR"
    ok "Settings deleted."
  else
    info "Your settings stay in $CONFIG_DIR"
  fi
  info "Spotify and Spicetify are still installed."
  exit 0
fi

# --------------------------------------------------------------------------------------- install
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
if [ -f "$HERE/Cargo.toml" ]; then SRC="$HERE"
elif [ -f "$HERE/../source/Cargo.toml" ]; then SRC="$(cd "$HERE/../source" && pwd)"
elif [ -f "$HERE/source/Cargo.toml" ]; then SRC="$HERE/source"
else fail "Tonebox's source code wasn't found. Run this script from the Tonebox source folder."
fi

bold "Tonebox for Linux"
info "Source: $SRC"
[ "$(uname -s)" = Linux ] || fail "This script is for Linux. On Windows, use Tonebox-Setup.exe."

# Package manager, for the build tools hint.
PM=""
for p in pacman apt-get dnf zypper; do command -v "$p" >/dev/null 2>&1 && { PM="$p"; break; }; done
install_pkgs() { # install_pkgs pkg...
  case "$PM" in
    pacman) sudo pacman -S --needed --noconfirm "$@" ;;
    apt-get) sudo apt-get update && sudo apt-get install -y "$@" ;;
    dnf) sudo dnf install -y "$@" ;;
    zypper) sudo zypper install -y "$@" ;;
    *) return 1 ;;
  esac
}

bold "1. Build tools"
if ! command -v cc >/dev/null 2>&1 || ! command -v make >/dev/null 2>&1; then
  case "$PM" in
    pacman) PKGS=(base-devel) ;;
    apt-get) PKGS=(build-essential pkg-config) ;;
    dnf) PKGS=(gcc gcc-c++ make pkgconf-pkg-config) ;;
    zypper) PKGS=(gcc gcc-c++ make pkg-config) ;;
    *) PKGS=() ;;
  esac
  if [ "${#PKGS[@]}" -gt 0 ] && ask "A C compiler is needed to build Tonebox. Install ${PKGS[*]} with $PM (uses sudo)?" y; then
    install_pkgs "${PKGS[@]}" || fail "Installing the build tools didn't work."
  else
    fail "Install a C compiler (gcc or clang) and make, then run this again."
  fi
fi
ok "C compiler: $(command -v cc)"

if ! command -v cargo >/dev/null 2>&1 && [ -x "$HOME/.cargo/bin/cargo" ]; then
  export PATH="$HOME/.cargo/bin:$PATH"
fi
if ! command -v cargo >/dev/null 2>&1; then
  if ask "Rust isn't installed. Install it for your user with rustup (from rustup.rs)?" y; then
    command -v curl >/dev/null 2>&1 || fail "curl is needed to install Rust."
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
    export PATH="$HOME/.cargo/bin:$PATH"
  else
    fail "Install Rust (https://rustup.rs), then run this again."
  fi
fi
ok "Rust: $(cargo --version)"

bold "2. Building Tonebox (this takes a few minutes the first time)"
(cd "$SRC" && cargo build --release --locked) || fail "Tonebox didn't build. The messages above say why."
ok "Built."

bold "3. Installing for $(id -un)"
pkill -x tonebox 2>/dev/null && info "Closed the running Tonebox." || true
mkdir -p "$BIN_DIR" "$(dirname "$APP_FILE")" "$(dirname "$ICON_FILE")"
install -m 755 "$SRC/target/release/tonebox" "$BIN_DIR/tonebox"
install -m 644 "$SRC/assets/tonebox-512.png" "$ICON_FILE"
cat > "$APP_FILE" <<EOF
[Desktop Entry]
Type=Application
Name=Tonebox
GenericName=Music player
Comment=A light, fast music player that plays through Spotify's own app
Exec=$BIN_DIR/tonebox
Icon=tonebox
Terminal=false
Categories=AudioVideo;Audio;Player;
Keywords=music;spotify;player;
StartupWMClass=tonebox
EOF
refresh_menus
ok "Program:    $BIN_DIR/tonebox"
ok "Menu entry: $APP_FILE"
case ":$PATH:" in *":$BIN_DIR:"*) ;; *) warn "$BIN_DIR isn't on your PATH; start Tonebox from your app menu, or add it." ;; esac

bold "4. Spotify and Spicetify"
SPOTIFY=""
for p in /opt/spotify/spotify /usr/share/spotify/spotify /usr/lib/spotify/spotify /snap/spotify/current/usr/share/spotify/spotify; do
  [ -x "$p" ] && { SPOTIFY="$p"; break; }
done
[ -z "$SPOTIFY" ] && command -v spotify >/dev/null 2>&1 && SPOTIFY="$(command -v spotify)"
if [ -z "$SPOTIFY" ] && command -v flatpak >/dev/null 2>&1 && flatpak info com.spotify.Client >/dev/null 2>&1; then SPOTIFY="flatpak com.spotify.Client"; fi
if [ -n "$SPOTIFY" ]; then
  ok "Spotify: $SPOTIFY"
else
  warn "Spotify isn't installed. Install it from your distribution:"
  case "$PM" in
    pacman) info "  the 'spotify' package from the AUR (e.g. yay -S spotify), or 'spotify-launcher'" ;;
    apt-get) info "  see https://www.spotify.com/download/linux/ (apt repository), or: sudo snap install spotify" ;;
    *) info "  Flatpak: flatpak install flathub com.spotify.Client   or Snap: sudo snap install spotify" ;;
  esac
fi
if command -v spicetify >/dev/null 2>&1 || [ -x "$HOME/.spicetify/spicetify" ]; then
  ok "Spicetify is installed. If Tonebox can't read the player, run: spicetify backup apply"
else
  warn "Spicetify isn't installed. Tonebox needs it to read the player:"
  info "  curl -fsSL https://raw.githubusercontent.com/spicetify/cli/main/install.sh | sh"
  info "  then: spicetify backup apply   (see https://spicetify.app/docs/getting-started)"
fi

echo
bold "Done. Open Tonebox from your app menu, or run: $BIN_DIR/tonebox"
info "To remove it: $0 --uninstall"
