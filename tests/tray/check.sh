#!/usr/bin/env bash
# Real AppIndicator clients, with no Ubuntu AppIndicators extension or session bus.
set -euo pipefail
cd "$(dirname "$0")/../.."
out=${1:-dist/tray}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
share=$tmp/share
extensions=$share/gnome-shell/extensions
mkdir -p "$tmp"/{home,run,config,cache,data,state} "$extensions" "$share/gnome-shell/modes"
chmod 700 "$tmp/run"
cp -R packages/a5os-desktop/usr/share/gnome-shell/extensions/{panel,controls,tray}@a5os "$extensions/"
glib-compile-schemas --strict "$extensions/panel@a5os/schemas"
mkdir "$extensions/controls@a5os/schemas"
cp packages/a5os-desktop/usr/share/glib-2.0/schemas/org.a5os.controls.gschema.xml "$extensions/controls@a5os/schemas/"
glib-compile-schemas --strict "$extensions/controls@a5os/schemas"
cp -R tests/tray/observer "$extensions/tray-test@local"
cp tests/panel/observer/window.js "$extensions/tray-test@local/"
cp -R tests/shell/start@local "$extensions/"
cp packages/a5os-desktop/usr/share/gnome-shell/extensions/overview@a5os/start.js "$extensions/start@local/"
cp tests/tray/legacy.py "$extensions/tray-test@local/"
install -m755 "${A5OS_TRAY:-${CARGO_TARGET_DIR:-desktop/target}/release/a5os-tray}" "$tmp/tray"
sed -i "s|/usr/lib/a5os/tray|$tmp/tray|" "$extensions/tray@a5os/extension.js"
jq '.enabledExtensions = ["start@local", "panel@a5os", "controls@a5os", "tray@a5os"]' packages/a5os-session/a5os.json >"$share/gnome-shell/modes/a5os.json"
failed=0
env -i FONTCONFIG_FILE="$PWD/tests/fonts.conf" HOME="$tmp/home" USER="$(id -un)" PATH=/usr/bin:/bin LANG=C.UTF-8 \
    XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" XDG_RUNTIME_DIR="$tmp/run" \
    XDG_STATE_HOME="$tmp/state" XDG_DATA_HOME="$tmp/data" XDG_CURRENT_DESKTOP=A5OS:GNOME \
    XDG_DATA_DIRS="$share:/usr/share" GSETTINGS_BACKEND=keyfile GTK_A11Y=none NO_AT_BRIDGE=1 \
    XDG_SESSION_TYPE=wayland WAYLAND_DISPLAY=a5os-tray-test LIBGL_ALWAYS_SOFTWARE=1 \
    timeout 55s dbus-run-session -- bash -eu >"$tmp/session.log" 2>&1 <<'SH' || failed=1
export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
dbus-update-activation-environment DBUS_SYSTEM_BUS_ADDRESS
gsettings set org.gnome.desktop.interface enable-hot-corners false
gsettings set org.gnome.shell enabled-extensions "['tray-test@local']"
gsettings set org.gnome.desktop.interface color-scheme prefer-dark
gsettings set org.gnome.desktop.interface font-name 'Geist 11'
gsettings set org.gnome.desktop.interface font-rendering manual
gsettings set org.gnome.desktop.interface font-antialiasing grayscale
gsettings set org.gnome.desktop.interface font-hinting none
gsettings set org.gnome.desktop.interface clock-show-weekday true
gsettings set org.gnome.desktop.notifications show-banners false
gsettings set org.gnome.desktop.background picture-uri-dark "file://$PWD/packages/a5os-desktop/usr/share/backgrounds/a5os/horizon-dusk.jpg"
python3 -I tests/tray/protocol.py "$(dirname "$HOME")/tray"
gnome-shell --mode=a5os --headless --force-animations --virtual-monitor 1280x720@60 --wayland-display="$WAYLAND_DISPLAY" &
shellpid=$!
trap 'kill "$shellpid" ${client:-} 2>/dev/null || true; wait || true' EXIT
gdbus wait --session --timeout 15 org.kde.StatusNotifierWatcher
python3 tests/tray/client.py &
client=$!
gdbus wait --session --timeout 43 org.a5os.TrayTest.Done
SH
mkdir -p "$out"
cp "$tmp/session.log" "$out/"
cp "$tmp/home/"*.png "$out/" 2>/dev/null || :
if [[ $failed == 1 ]] || ! grep -q '^TRAY PASS' "$tmp/session.log" ||
    grep -Eq 'JS ERROR|Gjs-CRITICAL|clutter_actor_event: runtime check failed|panicked at|A5OS Tray update failed' "$tmp/session.log"; then
    tail -65 "$tmp/session.log" >&2
    exit 1
fi
grep '^TRAY' "$tmp/session.log"
