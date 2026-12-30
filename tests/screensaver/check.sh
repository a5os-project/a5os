#!/usr/bin/env bash
# GNOME Shell with private buses, profile, login service and virtual input.
set -euo pipefail
cd "$(dirname "$0")/../.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
share=$PWD/packages/a5os-desktop/usr/share
extensions=$tmp/data/gnome-shell/extensions
umask 077
env -u G_RESOURCE_OVERLAYS gjs -m tests/screensaver/scenes.js
mkdir -p "$tmp"/{home,run,config,cache,data,state,schemas,share/gnome-shell/modes} "$extensions/saver-test@local"
cp "$share/glib-2.0/schemas"/org.a5os.{power,screensaver}.gschema.xml "$tmp/schemas/"
glib-compile-schemas --strict "$tmp/schemas"
cp -R "$share/gnome-shell/extensions"/{power,screensaver}@a5os tests/shell/start@local "$extensions/"
cp "$share/gnome-shell/extensions/overview@a5os/start.js" "$extensions/start@local/"
cp tests/power/actions.js "$extensions/power@a5os/"
sed -i 's|resource:///org/gnome/shell/misc/systemActions.js|./actions.js|' "$extensions/power@a5os/extension.js"
sed -i "s/const MANAGER = 'org.gnome.SessionManager'/const MANAGER = 'org.a5os.TestSession'/" "$extensions/screensaver@a5os/extension.js"
cp tests/screensaver/observer.js "$extensions/saver-test@local/extension.js"
echo '{"uuid":"saver-test@local","name":"Saver Test","description":"Private test","shell-version":["51"]}' > "$extensions/saver-test@local/metadata.json"
jq '.enabledExtensions = []' packages/a5os-session/a5os.json >"$tmp/share/gnome-shell/modes/a5os.json"
for size in 1280x720 360x640 dual; do
    out=$PWD/dist/screensaver/$size
    mkdir -p "$out"
    if ! env -i HOME="$tmp/home" USER="$(id -un)" PATH=/usr/bin:/bin LANG=C.UTF-8 OUT="$out" SIZE="$size" \
        XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" XDG_RUNTIME_DIR="$tmp/run" \
        XDG_DATA_HOME="$tmp/data" XDG_STATE_HOME="$tmp/state" GSETTINGS_BACKEND=keyfile \
        GSETTINGS_SCHEMA_DIR="$tmp/schemas" XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=A5OS:GNOME \
        XDG_DATA_DIRS="$tmp/share:/usr/share" LIBGL_ALWAYS_SOFTWARE=1 WAYLAND_DISPLAY=saver-test \
        timeout 35s dbus-run-session -- bash -eu -s -- "$share" >"$out/session.log" 2>&1 <<'SH'
export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
dbus-update-activation-environment DBUS_SYSTEM_BUS_ADDRESS
gsettings set org.gnome.desktop.interface color-scheme prefer-dark
gsettings set org.gnome.desktop.interface accent-color orange
gsettings set org.gnome.desktop.interface font-name 'Geist 11'
gsettings set org.gnome.desktop.notifications show-banners false
gsettings set org.gnome.mutter.wayland.keybindings restore-shortcuts "['<Super><Control>Escape']"
gsettings set org.gnome.desktop.background picture-uri-dark "file://$1/backgrounds/a5os/horizon-dusk.jpg"
gsettings set org.gnome.shell disabled-extensions '[]'
gsettings set org.gnome.shell enabled-extensions "['start@local','power@a5os','screensaver@a5os','saver-test@local']"
gsettings reset-recursively org.a5os.screensaver
gsettings set org.gnome.desktop.session idle-delay 300
python3 -I tests/lock/mock.py &
mock=$!
trap 'kill "${pid:-}" "$mock" 2>/dev/null || true; wait || true' EXIT
gdbus wait --session --timeout 5 org.gnome.DisplayManager
outputs=(--virtual-monitor "$SIZE@60")
if [[ $SIZE == dual ]]; then
    outputs=(--virtual-monitor 1600x900@60 --virtual-monitor 640x480@60)
fi
gnome-shell --mode=a5os --headless --no-x11 "${outputs[@]}" --wayland-display="$WAYLAND_DISPLAY" &
pid=$!
gdbus wait --session --timeout 30 org.a5os.SaverTest.Done
SH
    then
        tail -60 "$out/session.log" >&2
        exit 1
    fi
    if ! grep '^SAVER PASS' "$out/session.log" || grep -EA6 'JS ERROR|Clutter-WARNING|GNOME Shell-CRITICAL.*(TypeError|ReferenceError)' "$out/session.log"; then
        tail -60 "$out/session.log" >&2
        exit 1
    fi
done
