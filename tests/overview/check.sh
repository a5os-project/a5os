#!/usr/bin/env bash
# GNOME Shell with private home, Wayland display, settings and buses.
set -euo pipefail
cd "$(dirname "$0")/../.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
share=$PWD/packages/a5os-desktop/usr/share
extensions=$tmp/data/gnome-shell/extensions
mkdir -m 700 "$tmp"/{home,run,config,cache,data,state,schemas}
mkdir -p "$extensions/overview-test@local"
cp -R "$share"/gnome-shell/extensions/{overview,panel}@a5os "$extensions/"
glib-compile-schemas --strict "$extensions/panel@a5os/schemas"
cp "$share/glib-2.0/schemas/org.a5os.overview.gschema.xml" "$tmp/schemas/"
glib-compile-schemas --strict "$tmp/schemas"
cp tests/overview/observer.js "$extensions/overview-test@local/extension.js"
echo '{"uuid":"overview-test@local","name":"Overview test","description":"Private test","shell-version":["51"]}' \
    > "$extensions/overview-test@local/metadata.json"
if ! env -i HOME="$tmp/home" USER="$(id -un)" PATH=/usr/bin:/bin LANG=C.UTF-8 \
    XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" XDG_RUNTIME_DIR="$tmp/run" \
    XDG_DATA_HOME="$tmp/data" XDG_STATE_HOME="$tmp/state" GSETTINGS_BACKEND=keyfile \
    GSETTINGS_SCHEMA_DIR="$tmp/schemas" XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=GNOME \
    WAYLAND_DISPLAY=lumen-test GTK_A11Y=none GSK_RENDERER=cairo LIBGL_ALWAYS_SOFTWARE=1 \
    PYTHONDONTWRITEBYTECODE=1 PYTHONPATH="$PWD/lumen/tests/gnome" GDK_BACKEND=wayland \
    timeout 60s dbus-run-session -- bash -eu -s -- "$share" >"$tmp/session.log" 2>&1 <<'SH'
export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
dbus-update-activation-environment DBUS_SYSTEM_BUS_ADDRESS
gsettings set org.gnome.shell enabled-extensions "['overview-test@local','panel@a5os','overview@a5os']"
gsettings set org.gnome.shell disable-user-extensions false
gsettings set org.gnome.shell.keybindings shift-overview-up '[]'
gsettings set org.gnome.mutter dynamic-workspaces false
gsettings set org.gnome.mutter workspaces-only-on-primary true
gsettings set org.gnome.desktop.wm.keybindings move-to-monitor-right "['<Shift><Super>Right']"
gsettings set org.gnome.desktop.wm.preferences num-workspaces 5
gsettings set org.gnome.desktop.background picture-uri "file://$1/backgrounds/a5os/horizon-dusk.jpg"
gsettings set org.gnome.desktop.background picture-uri-dark "file://$1/backgrounds/a5os/horizon-dusk.jpg"
gnome-shell --mode=user --headless --no-x11 --virtual-monitor 1440x900@60 \
    --virtual-monitor 1024x768@60 --wayland-display="$WAYLAND_DISPLAY" > "$HOME/shell.log" 2>&1 &
shellpid=$!
trap 'kill "$shellpid" 2>/dev/null || true; wait "$shellpid" || true' EXIT
gdbus wait --session --timeout 20 org.a5os.TestDesktop
gdctl set -L -M Meta-0 --primary
sleep .5
gnome-extensions list --active
python3 -u tests/overview/session.py
if grep -E 'JS ERROR|Gjs-CRITICAL|Clutter-CRITICAL' "$HOME/shell.log"; then exit 1; fi
SH
then
    tail -n 65 "$tmp/home/shell.log" >&2
    tail -n 22 "$tmp/session.log" >&2
    exit 1
fi
grep '^Overview' "$tmp/session.log"
mkdir -p dist/overview
cp "$tmp/home"/overview-*.png dist/overview/
