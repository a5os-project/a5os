#!/usr/bin/env bash
# Exercise real Ghostty, Mutter and the source extension on a private bus.
set -euo pipefail
cd "$(dirname "$0")/../.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
mkdir -m 700 "$tmp"/{home,run,config,cache,data,state,schemas}
extensions=$tmp/data/gnome-shell/extensions
share=$PWD/packages/a5os-desktop/usr/share
mkdir -p "$tmp/config/xdg-desktop-portal"
printf '[preferred]\ndefault=none\norg.freedesktop.impl.portal.Settings=gnome;gtk;\n' > "$tmp/config/xdg-desktop-portal/portals.conf"
mkdir -p "$extensions/terminal-test@local" "$tmp/config/ghostty"
cp -r "$share/gnome-shell/extensions/terminal@a5os" "$extensions"
cp tests/terminal/observer.js "$extensions/terminal-test@local/extension.js"
echo '{"uuid":"terminal-test@local","name":"Observer","description":"Private test","shell-version":["51"]}' > "$extensions/terminal-test@local/metadata.json"
cp "$share/glib-2.0/schemas/org.a5os.terminal.gschema.xml" "$tmp/schemas"
glib-compile-schemas --strict "$tmp/schemas"
sed "s|/usr/share/a5os/terminal/|$share/a5os/terminal/|g" "$share/a5os/terminal/config.ghostty" > "$tmp/config/ghostty/config.ghostty"
cp "$share/ubuntu/xdg-terminal-exec/ubuntu-xdg-terminals.list" "$tmp/config/xdg-terminals.list"
if ! env -i HOME="$tmp/home" USER="$(id -un)" PATH=/usr/bin:/bin LANG=C.UTF-8 SHELL=/bin/bash \
    XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" XDG_RUNTIME_DIR="$tmp/run" \
    XDG_DATA_HOME="$tmp/data" XDG_STATE_HOME="$tmp/state" GSETTINGS_BACKEND=keyfile \
    GSETTINGS_SCHEMA_DIR="$tmp/schemas" XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=GNOME \
    WAYLAND_DISPLAY=lumen-test GSK_RENDERER=cairo LIBGL_ALWAYS_SOFTWARE=1 GDK_BACKEND=wayland \
    PYTHONDONTWRITEBYTECODE=1 PYTHONPATH="$PWD/lumen/tests/gnome" \
    timeout 60s dbus-run-session -- bash -eu -s -- "$share" >>"$tmp/session.log" 2>&1 <<'SH'
export AT_SPI_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS" DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
dbus-update-activation-environment AT_SPI_BUS_ADDRESS DBUS_SYSTEM_BUS_ADDRESS
/usr/libexec/at-spi2-registryd &
registry=$!
mkdir -p "$HOME/Projects/atlas/src"
(
    cd "$HOME/Projects/atlas"
    git init -q -b main
    printf '# Atlas\n' > README.md
    printf '[package]\nname = "atlas"\nversion = "0.1.0"\n' > Cargo.toml
    printf 'fn main() {\n    println!("Hello");\n}\n' > src/main.rs
    git add .
    git -c user.name=Tester -c user.email=test@example.org commit -qm Initial
    sed -i 's/Hello/Hello, Atlas!/' src/main.rs
    touch notes.md
    prompt=$(STARSHIP_CONFIG="$1/a5os/terminal/starship.toml" TERM=xterm-256color starship prompt --status=42)
    for label in '1 modified' '1 untracked' 'exit 42'; do
        [[ $prompt == *"$label"* ]] || { echo "Terminal prompt missing $label"; exit 1; }
    done
)
printf 'cd "$HOME/Projects/atlas"\nsource %q\n' "$1/a5os/terminal/bashrc" > "$HOME/.bashrc"
cat >> "$HOME/.bashrc" <<'RC'
echo "$$" >> "$HOME/shells"
checkdir() { [[ $PWD == "$HOME/Projects/atlas/src" ]] && touch "$HOME/continued"; }
RC
gsettings set org.gnome.desktop.wm.keybindings switch-to-workspace-2 "['<Super>2']"
gsettings set org.gnome.shell enabled-extensions "['terminal@a5os','terminal-test@local']"
gsettings set org.gnome.desktop.interface enable-hot-corners false
gsettings set org.gnome.shell.keybindings switch-to-application-2 '[]'
gsettings set org.gnome.desktop.interface color-scheme prefer-dark
gsettings set org.gnome.desktop.notifications show-banners false
gsettings set org.gnome.desktop.background picture-uri-dark "file://$1/backgrounds/a5os/horizon-dusk.jpg"
gsettings set org.gnome.mutter dynamic-workspaces false
gsettings set org.gnome.mutter workspaces-only-on-primary false
gsettings set org.gnome.desktop.wm.preferences num-workspaces 5
gnome-shell --mode=user --headless --no-x11 --virtual-monitor 1440x900@60 \
    --virtual-monitor 1280x800@60 --wayland-display="$WAYLAND_DISPLAY" &
shellpid=$!
trap 'kill "$shellpid" "$registry" 2>/dev/null || true; wait "$shellpid" || true' EXIT
gdbus wait --session --timeout 15 org.gnome.Shell
sleep 1
gdctl set -L -M Meta-0 --primary -L -M Meta-1 --right-of Meta-0
gnome-extensions info terminal@a5os | grep -F "Path: $XDG_DATA_HOME/gnome-shell/extensions/terminal@a5os"
ghostty +validate-config
python3 -u tests/terminal/session.py
SH
then
    grep -aE '^Terminal|Error|Traceback|Exception|^error|assert|session.py|JS ERROR|Gjs-CRITICAL' "$tmp/session.log" | tail -40
    exit 1
fi
if grep -aE 'JS ERROR|JS WARNING|Gjs-CRITICAL' "$tmp/session.log"; then
    grep -a '^Terminal' "$tmp/session.log"
    exit 1
fi
grep -a '^Terminal' "$tmp/session.log"
if [[ -n ${1:-} ]]; then
    convert "$tmp/home/terminal.png" -crop 1440x900+0+0 +repage "$1"
fi
