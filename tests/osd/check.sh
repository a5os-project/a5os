#!/usr/bin/env bash
# Stage just these extensions under a private home on a virtual output.
set -euo pipefail
cd "$(dirname "$0")/../.."
share="$PWD/packages/a5os-desktop/usr/share"
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
mkdir -m 700 "$tmp"/{home,run,config,cache,data,state,schemas,shots}
cp "$share/glib-2.0/schemas/org.a5os.osd.gschema.xml" "$tmp/schemas/"
glib-compile-schemas --strict "$tmp/schemas"
mkdir -p "$tmp/share/gnome-shell/modes"
cp -R "$share/icons" "$tmp/share/"
/usr/bin/python3 -I packages/a5os-desktop/icons/build.py "$tmp/share/icons/A5OS"
jq '.enabledExtensions = []' packages/a5os-session/a5os.json >"$tmp/share/gnome-shell/modes/a5os.json"
extensions="$tmp/data/gnome-shell/extensions"
mkdir -p "$extensions/osd-test@local"
cp -R tests/shell/start@local "$extensions/"
cp packages/a5os-desktop/usr/share/gnome-shell/extensions/overview@a5os/start.js "$extensions/start@local/"
cp -R "$share/gnome-shell/extensions/osd@a5os" "$extensions/"
cp tests/osd/observer.js "$extensions/osd-test@local/extension.js"
cat > "$extensions/osd-test@local/metadata.json" <<'JSON'
{"uuid":"osd-test@local","name":"OSD test","description":"Private test","shell-version":["51"],"version":1}
JSON

for size in 1280x720 360x640; do
    if ! env -i FONTCONFIG_FILE="$PWD/tests/fonts.conf" HOME="$tmp/home" USER="$(id -un)" PATH=/usr/bin:/bin LANG=C.UTF-8 \
        XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" XDG_RUNTIME_DIR="$tmp/run" \
        XDG_DATA_HOME="$tmp/data" XDG_STATE_HOME="$tmp/state" GSETTINGS_BACKEND=keyfile \
        GSETTINGS_SCHEMA_DIR="$tmp/schemas" XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=A5OS:GNOME \
        XDG_DATA_DIRS="$tmp/share:/usr/share/a5os:/usr/share/gnome:/usr/share" \
        WAYLAND_DISPLAY=osd-test LIBGL_ALWAYS_SOFTWARE=1 GDK_BACKEND=wayland \
        PULSE_SERVER="unix:$tmp/run/no-audio" OSD_TEST="$tmp/shots/$size" \
        timeout 35s dbus-run-session -- bash -eu -s -- "$share" "$size" >"$tmp/session.log" 2>&1 <<'SH'
export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
dbus-update-activation-environment DBUS_SYSTEM_BUS_ADDRESS
gsettings set org.gnome.desktop.interface color-scheme prefer-dark
gsettings set org.gnome.desktop.interface icon-theme A5OS
gsettings set org.gnome.desktop.interface accent-color orange
gsettings set org.gnome.desktop.interface font-name 'Geist 11'
gsettings set org.gnome.desktop.interface font-rendering manual
gsettings set org.gnome.desktop.interface font-antialiasing grayscale
gsettings set org.gnome.desktop.interface font-hinting none
gsettings set org.gnome.desktop.notifications show-banners false
gsettings set org.gnome.desktop.a11y.interface high-contrast false
gsettings set org.gnome.desktop.background picture-uri-dark "file://$1/backgrounds/a5os/horizon-dusk.jpg"
gsettings set org.gnome.desktop.background picture-uri "file://$1/backgrounds/a5os/horizon-day.jpg"
gsettings set org.gnome.shell enabled-extensions "['start@local','osd-test@local','osd@a5os']"
gnome-shell --mode=a5os --headless --no-x11 --virtual-monitor "$2@60" --wayland-display="$WAYLAND_DISPLAY" &
shellpid=$!
trap 'kill "$shellpid" 2>/dev/null || true; wait "$shellpid" || true' EXIT
gdbus wait --session --timeout 28 org.a5os.OsdTest.Done
SH
    then
        tail -65 "$tmp/session.log" >&2
        exit 1
    fi
    if ! grep -q '^OSD PASS' "$tmp/session.log" ||
        grep -Eq 'osd@a5os.*Error|/osd@a5os/extension.js' "$tmp/session.log"; then
        tail -65 "$tmp/session.log" >&2
        exit 1
    fi
    grep '^OSD ' "$tmp/session.log"
    if [[ -n ${1:-} ]]; then
        mkdir -p "$1"
        cp "$tmp/shots/$size"-*.png "$1/"
    fi
done
