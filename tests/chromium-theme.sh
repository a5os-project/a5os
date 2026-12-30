#!/usr/bin/env bash
# Run the real system Flatpak offline on an isolated GNOME Wayland display.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
dpkg-deb -x "dist/$(./a5os filename a5os-desktop)" "$tmp"
share="$tmp/usr/share"
extension=extension/org.gtk.Gtk3theme.A5OS/x86_64/3.22
theme=$(readlink "$tmp/var/lib/flatpak/$extension")
[[ $theme == /usr/share/themes/A5OS/gtk-3.0 ]]
# Redirect the package's absolute link to the extracted tree in a private
# Flatpak installation, leaving the workstation's installation untouched.
mkdir -m700 "$tmp"/{home,run,config,cache,data,state}
mkdir -p "$tmp/data/flatpak/${extension%/*}"
ln -s "$tmp$theme" "$tmp/data/flatpak/$extension"
schemas="$share/glib-2.0/schemas"
cp --update=none /usr/share/glib-2.0/schemas/*.{xml,override} "$schemas/"
glib-compile-schemas --strict "$schemas"
mkdir -p "$share/gnome-shell/modes"
cp -R lumen/tests/gnome/observer "$share/gnome-shell/extensions/lumen-test-observer@local"
echo '{"parentMode":"user","enabledExtensions":["lumen-test-observer@local"]}' >"$share/gnome-shell/modes/a5os.json"

if ! env -i HOME="$tmp/home" USER="$(id -un)" PATH=/usr/bin:/bin LANG=C.UTF-8 \
    XDG_RUNTIME_DIR="$tmp/run" XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" \
    XDG_DATA_HOME="$tmp/data" XDG_STATE_HOME="$tmp/state" XDG_DATA_DIRS="$share:/usr/share" \
    XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=A5OS:GNOME GSETTINGS_BACKEND=keyfile \
    GSETTINGS_SCHEMA_DIR="$schemas" WAYLAND_DISPLAY=lumen-test GDK_BACKEND=wayland \
    LIBGL_ALWAYS_SOFTWARE=1 GSK_RENDERER=cairo GTK_A11Y=none A5OS_DOCK_TEST=1 \
    PYTHONDONTWRITEBYTECODE=1 PYTHONPATH="$PWD/lumen/tests/gnome" \
    timeout 45 dbus-run-session -- bash -eu >"$tmp/session.log" 2>&1 <<'SESSION'
export DBUS_SYSTEM_BUS_ADDRESS=$DBUS_SESSION_BUS_ADDRESS
dbus-update-activation-environment DBUS_SYSTEM_BUS_ADDRESS
gsettings set org.gnome.desktop.interface enable-animations false
gsettings set org.gnome.desktop.notifications show-banners false
gsettings set org.gnome.shell enabled-extensions '[]'
gnome-shell --mode=a5os --headless --no-x11 --virtual-monitor 1120x720@60 --wayland-display=lumen-test &
shellpid=$!
trap 'kill "$shellpid" 2>/dev/null || true; wait "$shellpid" || true' EXIT
gdbus wait --session --timeout 15 org.gnome.Shell
gdbus wait --session --activate --timeout 15 org.freedesktop.portal.Desktop
# The disposable offline profile has no login keyring to unlock.
flatpak run --system --nofilesystem=home --unshare=network org.chromium.Chromium//stable \
    --no-first-run --no-default-browser-check --disable-sync --password-store=basic \
    --start-maximized --user-data-dir="$HOME/.var/app/org.chromium.Chromium/cache/test-profile" &
browser=$!
python3 - <<'PY'
from pathlib import Path
import time
from gi.repository import Gio, GLib
from PIL import Image, ImageColor
from keys import Keys

prefs = Gio.Settings.new('org.gnome.desktop.interface')
assert prefs.get_string('gtk-theme') == 'A5OS'
assert prefs.get_string('color-scheme') == 'prefer-dark'
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
for label in ('dark', 'light', 'dark-again'):
    light = label == 'light'
    if label != 'dark':
        prefs.set_string('color-scheme', 'prefer-light' if light else 'prefer-dark')
        Gio.Settings.sync()
    # Both the tab strip and the active tab/toolbar must repaint.
    palette = ('#e6e6ec', '#f7f7fa') if light else ('#17171f', '#24242e')
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline:
        time.sleep(.25)
        bus.call_sync('org.gnome.Shell', '/org/a5os/DockTest', 'org.a5os.DockTest',
                      'Capture', GLib.Variant('(s)', (label,)), None, 0, 3000, None)
        with Image.open(Path.home() / (label + '.png')) as shot:
            top = shot.crop((0, 32, shot.width, 120)).convert('RGB')
            colors = {rgb: count for count, rgb in top.getcolors(top.width * top.height)}
        if all(colors.get(ImageColor.getrgb(color), 0) > 5000 for color in palette):
            break
    else:
        raise AssertionError(f'Chromium did not show {palette} in {label}')
keys = Keys()
keys.send(0xffe9, True)  # Alt+F4
keys.tap(0xffc1)
keys.send(0xffe9, False)
keys.stop()
PY
wait "$browser"
SESSION
then
    tail -70 "$tmp/session.log" >&2
    exit 1
fi
mkdir -p dist/chromium
cp "$tmp"/home/{dark,light,dark-again}.png dist/chromium/
echo 'Chromium followed dark → light → dark in one window.'
