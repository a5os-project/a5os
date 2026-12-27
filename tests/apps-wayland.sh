#!/usr/bin/env bash
# The session bus and desktop are private. Screenshot pixels prove that a
# playing video actually reaches Mutter, including on OpenGL ES displays.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
version=$(<VERSION)
arch=$(dpkg --print-architecture)
for pkg in "apps_${version}_${arch}" "desktop_${version}_all" "lumen_${version}_${arch}" "screen-capture_${version}_${arch}"; do
  dpkg-deb -x "dist/a5os-$pkg.deb" "$tmp"
done
share="$tmp/usr/share"
cp -R lumen/tests/gnome/observer "$share/gnome-shell/extensions/lumen-test-observer@local"
mkdir -p "$tmp"/{home/Desktop,run,config,cache,data,state} "$share/dbus-1/services" "$share/gnome-shell/modes"
chmod 700 "$tmp/run"
cp --update=none /usr/share/glib-2.0/schemas/*.{xml,override} "$share/glib-2.0/schemas/"
glib-compile-schemas --strict "$share/glib-2.0/schemas"
update-desktop-database "$share/applications"
sed "s|/usr/bin/gnome-control-center |$tmp/usr/bin/a5os-settings |" /usr/share/dbus-1/services/org.gnome.Settings.service > "$share/dbus-1/services/org.gnome.Settings.service"
sed -i "s|/usr/bin/a5os-dock|$tmp/usr/bin/a5os-dock|g" "$share/gnome-shell/extensions/dock@a5os/extension.js"
sed -i "s|/usr/bin/a5os-screen-capture|$tmp/usr/bin/a5os-screen-capture|g" "$share/gnome-shell/extensions/screen-capture@a5os/extension.js"
sed -i "s|^Exec=/usr/bin/lumen |Exec=$tmp/usr/bin/lumen |" "$share/dbus-1/services/io.github.lumen.Launcher.service"
python3 -I - "$share" <<'PY'
import json, runpy, sys
from pathlib import Path
share = Path(sys.argv[1])
dock = runpy.run_path(str(share / 'a5os/dock.py'))
mode = dock['session'](dock['MODE'])
mode['enabledExtensions'].append('lumen-test-observer@local')
(share / 'gnome-shell/modes/ubuntu.json').write_text(json.dumps(mode))
PY
cp "$share/backgrounds/a5os/horizon-day.jpg" "$tmp/home/Horizon.jpg"
echo '# A5OS' > "$tmp/home/Trial.md"
ffmpeg -v error -f lavfi -i color=c=orange:s=640x360:r=24 -t 25 -threads 2 -c:v mpeg4 "$tmp/home/Movie.mp4"
if ! env -i HOME="$tmp/home" USER="$(id -un)" PATH="$tmp/usr/bin:/usr/bin:/bin" LANG=C.UTF-8 \
  XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" XDG_RUNTIME_DIR="$tmp/run" \
  XDG_STATE_HOME="$tmp/state" XDG_DATA_HOME="$tmp/data" XDG_CURRENT_DESKTOP=ubuntu:GNOME \
  XDG_DATA_DIRS="$share/ubuntu:$share:/usr/share/ubuntu:/usr/share/gnome:/usr/share" \
  XDG_SESSION_TYPE=wayland GSETTINGS_BACKEND=keyfile GSETTINGS_SCHEMA_DIR="$share/glib-2.0/schemas" \
  GDK_BACKEND=wayland GSK_RENDERER=cairo WAYLAND_DISPLAY=a5os-apps-test \
  LD_LIBRARY_PATH="${LD_LIBRARY_PATH:-}" tmp="$tmp" \
  A5OS_DOCK_TEST=1 GTK_A11Y=atspi LIBGL_ALWAYS_SOFTWARE=1 timeout 50s dbus-run-session -- bash -eu -o pipefail >"$tmp/session.log" 2>&1 <<'SH'
export AT_SPI_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
dbus-update-activation-environment AT_SPI_BUS_ADDRESS
/usr/libexec/at-spi2-registryd >"$tmp/reg.log" 2>&1 &
gnome-shell --mode=ubuntu --headless --no-x11 --virtual-monitor 1440x900@60 --wayland-display="$WAYLAND_DISPLAY" > "$tmp/shell.log" 2>&1 &
shellpid=$!
trap 'kill "$shellpid" 2>/dev/null || true; wait "$shellpid" || true' EXIT
gdbus wait --session --timeout 15 org.gnome.Shell
sleep 1
gdbus call --session --dest org.gnome.Settings --object-path /org/gnome/Settings --method org.gtk.Actions.Activate launch-panel "[<('ubuntu', @av [])>]" '{}'
gio open "$HOME/Trial.md"
gio open "$HOME/Horizon.jpg"
sleep 1
GSK_RENDERER=gl gio open "$HOME/Movie.mp4"
gdbus wait --session --timeout 8 org.mpris.MediaPlayer2.a5osPlayer
sleep 4
gdbus call --session --dest org.mpris.MediaPlayer2.a5osPlayer --object-path /org/mpris/MediaPlayer2 --method org.freedesktop.DBus.Properties.Get org.mpris.MediaPlayer2.Player PlaybackStatus | grep Playing
gdbus call --session --dest org.gnome.Shell --object-path /org/a5os/DockTest --method org.a5os.DockTest.Capture media
magick "$HOME/media.png" -gravity center -crop 128x80+0+0 -format '%[fx:mean.r] %[fx:mean.g] %[fx:mean.b]' info: |
  awk '{exit !($1 > .92 && $2 > .55 && $2 < .75 && $3 < .08)}'
python3 -I - <<'PY'
import gi
gi.require_version("Atspi","2.0")
from gi.repository import Atspi, Gio, GLib
Atspi.init()
names=[a.get_id() for a in Gio.AppInfo.get_all() if a.get_name()=="Settings" and a.should_show()]
assert names==["org.a5os.Settings.desktop"], names
def visit(n, depth=0):
    if n is None or depth>35: return
    yield n.get_name()
    for i in range(n.get_child_count()):
        yield from visit(n.get_child_at_index(i),depth+1)
root=Atspi.get_desktop(0)
allnames=set()
for i in range(root.get_child_count()):
    app=root.get_child_at_index(i)
    if not app or app.get_name() in ("gnome-shell", "gnome-shell-wayland"): continue
    try:
        allnames.update(visit(app))
    except GLib.Error: pass
for label in ["Trial.md — Editor","Horizon.jpg — Preview", "Player", "Position on Screen"]:
    assert label in allnames,label
PY
gdbus call --session --dest org.mpris.MediaPlayer2.a5osPlayer --object-path /org/mpris/MediaPlayer2 --method org.mpris.MediaPlayer2.Quit
SH
then
  tail -40 "$tmp/session.log" >&2
  exit 1
fi
echo 'Wayland verified native Settings activation, Editor, Preview, dock and rendered Player frames.'
