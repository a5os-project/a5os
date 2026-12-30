#!/usr/bin/env bash
# Drive the actual Settings window against a private, dual-monitor Mutter.
set -euo pipefail
cd "$(dirname "$0")/../.."
binary=$(realpath "${1:-apps/target/release/a5os-settings}")
test -x "$binary"
tmp=$(mktemp -d)
# Helpers of the private session can still write while it ends.
trap 'rm -rf -- "$tmp" 2>/dev/null || { sleep 2; rm -rf -- "$tmp"; }' EXIT
mkdir -m 700 "$tmp"/{home,run,config,cache,data,state}
mkdir -p "$tmp/data/gnome-shell/extensions"
cp -R tests/shell/start@local "$tmp/data/gnome-shell/extensions/"
cp packages/a5os-desktop/usr/share/gnome-shell/extensions/overview@a5os/start.js "$tmp/data/gnome-shell/extensions/start@local/"
if ! env -i HOME="$tmp/home" USER="$(id -un)" PATH=/usr/bin:/bin LANG=C.UTF-8 \
    XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" XDG_RUNTIME_DIR="$tmp/run" \
    XDG_DATA_HOME="$tmp/data" XDG_STATE_HOME="$tmp/state" GSETTINGS_BACKEND=keyfile \
    XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=GNOME WAYLAND_DISPLAY=a5os-screens \
    GTK_A11Y=atspi GSK_RENDERER=cairo LIBGL_ALWAYS_SOFTWARE=1 GDK_BACKEND=wayland \
    timeout 60s dbus-run-session -- bash -eu -s -- "$binary" >"$tmp/session.log" 2>&1 <<'SH'
export AT_SPI_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS" DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
dbus-update-activation-environment AT_SPI_BUS_ADDRESS DBUS_SYSTEM_BUS_ADDRESS
/usr/libexec/at-spi2-registryd &
registry=$!
gsettings set org.gnome.shell enabled-extensions "['start@local']"
gnome-shell --mode=user --headless --no-x11 --virtual-monitor 1440x900@60 \
    --virtual-monitor 1280x800@60 --wayland-display="$WAYLAND_DISPLAY" &
shellpid=$!
trap 'kill "$shellpid" "$registry" 2>/dev/null || true; wait "$shellpid" || true' EXIT
gdbus wait --session --timeout 20 org.a5os.TestDesktop
gdctl set -L -M Meta-0 --primary -L -M Meta-1 --right-of Meta-0
"$1" display &
python3 -I tests/shell/displays.py
SH
then
  tail -45 "$tmp/session.log" >&2
  exit 1
fi
grep '^Displays' "$tmp/session.log"
