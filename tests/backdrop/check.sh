#!/usr/bin/env bash
# Live wallpaper in a GNOME Shell with private buses, profile and displays.
# Usage: check.sh [SIZE...], where SIZE is WIDTHxHEIGHT or dual.
#        check.sh --stills redraws the pictures that the wallpaper picker shows.
set -euo pipefail
cd "$(dirname "$0")/../.."
observer=observer.js
if [[ ${1-} == --stills ]]; then
    observer=stills.js
    set -- 1280x720
fi
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
share=$PWD/packages/a5os-desktop/usr/share
extensions=$tmp/data/gnome-shell/extensions
umask 077
mkdir -p "$tmp"/{home,run,config,cache,data/a5os,state,schemas,share/gnome-shell/modes} "$extensions/backdrop-test@local"
cp "$share/glib-2.0/schemas/org.a5os.backdrop.gschema.xml" "$tmp/schemas/"
glib-compile-schemas --strict "$tmp/schemas"
cp -R "$share/gnome-shell/extensions/backdrop@a5os" tests/shell/start@local "$extensions/"
cp -R "$share/a5os/live" "$tmp/data/a5os/"
cp "$share/gnome-shell/extensions/overview@a5os/start.js" "$extensions/start@local/"
cp "tests/backdrop/$observer" "$extensions/backdrop-test@local/extension.js"
echo '{"uuid":"backdrop-test@local","name":"Backdrop Test","description":"Private test","shell-version":["51"]}' > "$extensions/backdrop-test@local/metadata.json"
jq '.enabledExtensions = []' packages/a5os-session/a5os.json >"$tmp/share/gnome-shell/modes/a5os.json"
if (( ! $# )); then set -- 1280x720 2560x1440 720x1280 dual; fi
for size; do
    out=$PWD/dist/backdrop/$size
    mkdir -p "$out"
    if ! env -i HOME="$tmp/home" USER="$(id -un)" PATH=/usr/bin:/bin LANG=C.UTF-8 OUT="$out" SIZE="$size" \
        WINDOW="$PWD/tests/backdrop/window.py" XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" \
        XDG_RUNTIME_DIR="$tmp/run" XDG_DATA_HOME="$tmp/data" XDG_STATE_HOME="$tmp/state" GSETTINGS_BACKEND=keyfile \
        GSETTINGS_SCHEMA_DIR="$tmp/schemas" XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=A5OS:GNOME \
        XDG_DATA_DIRS="$tmp/share:/usr/share" LIBGL_ALWAYS_SOFTWARE=1 WAYLAND_DISPLAY="backdrop-$size" \
        timeout 105s dbus-run-session -- bash -eu -s -- "$share" >"$out/session.log" 2>&1 <<'SH'
export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
dbus-update-activation-environment DBUS_SYSTEM_BUS_ADDRESS
gsettings set org.gnome.desktop.interface color-scheme prefer-dark
gsettings set org.gnome.desktop.background picture-uri-dark "file://$1/backgrounds/a5os/horizon-dusk.jpg"
gsettings set org.gnome.shell disabled-extensions '[]'
gsettings set org.gnome.shell enabled-extensions "['start@local','backdrop@a5os','backdrop-test@local']"
gsettings reset-recursively org.a5os.backdrop
python3 -I tests/lock/mock.py &
mock=$!
trap 'kill "${pid:-}" "$mock" 2>/dev/null || true; wait || true' EXIT
gdbus wait --session --timeout 5 org.gnome.DisplayManager
outputs=(--virtual-monitor "$SIZE@60")
if [[ $SIZE == dual ]]; then
    outputs=(--virtual-monitor 1280x720@60 --virtual-monitor 640x480@60)
fi
# Shell otherwise inhibits animations under the software renderer used here.
gnome-shell --mode=a5os --force-animations --headless --no-x11 "${outputs[@]}" --wayland-display="$WAYLAND_DISPLAY" &
pid=$!
gdbus wait --session --timeout 90 org.a5os.BackdropTest.Done
SH
    then
        tail -60 "$out/session.log" >&2
        exit 1
    fi
    if ! grep '^BACKDROP PASS' "$out/session.log" || grep -EA6 'JS ERROR|Clutter-WARNING|Cogl-WARNING|shader|GNOME Shell-CRITICAL.*(TypeError|ReferenceError)' "$out/session.log"; then
        tail -60 "$out/session.log" >&2
        exit 1
    fi
done
if [[ $observer == stills.js ]]; then
    /usr/bin/python3 -I - "dist/backdrop/1280x720" "$share/a5os/live" <<'PY'
from pathlib import Path
import sys
import gi
gi.require_version("GdkPixbuf", "2.0")
from gi.repository import GdkPixbuf
source, live = map(Path, sys.argv[1:])
for scene in sorted(live.glob("*.glsl")):
    if scene.stem not in ("common", "finish"):
        image = GdkPixbuf.Pixbuf.new_from_file(str(source / f"{scene.stem}.png"))
        opaque = GdkPixbuf.Pixbuf.new(GdkPixbuf.Colorspace.RGB, False, 8, image.get_width(), image.get_height())
        image.copy_area(0, 0, image.get_width(), image.get_height(), opaque, 0, 0) if not image.get_has_alpha() else \
            image.composite(opaque, 0, 0, image.get_width(), image.get_height(), 0, 0, 1, 1, GdkPixbuf.InterpType.NEAREST, 255)
        opaque.savev(str(live / f"{scene.stem}.jpg"), "jpeg", ["quality"], ["92"])
PY
fi
