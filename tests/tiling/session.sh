#!/usr/bin/env bash
# Test only on a private Wayland display. No changes to the host session.
set -euo pipefail
cd "$(dirname "$0")/../.."
gjs -m tests/tiling/layout.js
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
mkdir -m 700 "$tmp"/{home,run,config,cache,data,state,schemas}
extensions=$tmp/data/gnome-shell/extensions
share=packages/a5os-desktop/usr/share
mkdir -p "$extensions/tiling-test@local"
cp -r "$share/gnome-shell/extensions/tiling@a5os" "$extensions"
cp tests/tiling/observer.js "$extensions/tiling-test@local/extension.js"
echo '{"uuid":"tiling-test@local","name":"Observer","description":"Private test","shell-version":["51"]}' > "$extensions/tiling-test@local/metadata.json"
cp "$share/glib-2.0/schemas/org.a5os.tiling.gschema.xml" "$tmp/schemas"
glib-compile-schemas --strict "$tmp/schemas"
if ! env -i HOME="$tmp/home" USER="$(id -un)" PATH=/usr/bin:/bin LANG=C.UTF-8 \
    XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" XDG_RUNTIME_DIR="$tmp/run" \
    XDG_DATA_HOME="$tmp/data" XDG_STATE_HOME="$tmp/state" GSETTINGS_BACKEND=keyfile \
    GSETTINGS_SCHEMA_DIR="$tmp/schemas" XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=GNOME \
    WAYLAND_DISPLAY=lumen-test GSK_RENDERER=cairo LIBGL_ALWAYS_SOFTWARE=1 GDK_BACKEND=wayland \
    PYTHONDONTWRITEBYTECODE=1 PYTHONPATH="$PWD/lumen/tests/gnome" \
    timeout 60s dbus-run-session -- bash -eu -s >"$tmp/session.log" 2>&1 <<'SH'
export AT_SPI_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS" DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
dbus-update-activation-environment AT_SPI_BUS_ADDRESS DBUS_SYSTEM_BUS_ADDRESS
/usr/libexec/at-spi2-registryd &
registry=$!
gsettings set org.gnome.shell enabled-extensions "['tiling@a5os','tiling-test@local']"
gsettings set org.gnome.desktop.interface color-scheme prefer-dark
gsettings set org.gnome.desktop.interface enable-hot-corners false
gsettings set org.gnome.desktop.notifications show-banners false
gsettings set org.gnome.desktop.interface enable-animations false
gsettings set org.gnome.desktop.background picture-uri-dark "file://$PWD/packages/a5os-desktop/usr/share/backgrounds/a5os/horizon-dusk.jpg"
gsettings set org.gnome.mutter edge-tiling false
gsettings set org.gnome.desktop.wm.preferences mouse-button-modifier '<Super>'
gsettings set org.gnome.desktop.wm.preferences resize-with-right-button true
for dir in left right up down; do
    gsettings set org.gnome.desktop.wm.keybindings move-to-monitor-$dir '[]'
done
for key in toggle-tiled-left toggle-tiled-right switch-monitor; do
    gsettings set org.gnome.mutter.keybindings "$key" '[]'
done
gnome-shell --mode=user --headless --no-x11 --virtual-monitor 1440x900@60 \
    --virtual-monitor 1280x800@60 --wayland-display="$WAYLAND_DISPLAY" &
shellpid=$!
trap 'kill "$shellpid" "$registry" 2>/dev/null || true; wait "$shellpid" || true' EXIT
gdbus wait --session --timeout 15 org.gnome.Shell
sleep 1
gdctl set -L -M Meta-0 --primary -L -M Meta-1 --right-of Meta-0
python3 -u tests/tiling/session.py
SH
then
    tail -65 "$tmp/session.log" >&2
    exit 1
fi
if grep -E 'JS ERROR|JS WARNING|CRITICAL' "$tmp/session.log" | grep -v "Could not get a proxy for user"; then
    tail -40 "$tmp/session.log"
    exit 1
fi
grep '^Tiling' "$tmp/session.log"
if [[ -n ${1:-} ]]; then
    mkdir -p "$1"
    for shot in "$tmp"/home/tiling-*.png; do
        convert "$shot" -crop 1440x900+0+0 +repage "$1/${shot##*/}"
    done
fi
