#!/usr/bin/env bash
# The session bus and desktop are private. Screenshot pixels prove that a
# playing video actually reaches Mutter, including on OpenGL ES displays.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
version=$(./a5os version --public)
arch=$(dpkg --print-architecture)
for pkg in "greeter_${version}_${arch}" "apps_${version}_${arch}" "desktop_${version}_all" "session_${version}_${arch}" "lumen_${version}_${arch}" \
  "harbor_${version}_${arch}" "screen-capture_${version}_${arch}"; do
  dpkg-deb -x "dist/a5os-$pkg.deb" "$tmp"
done
share="$tmp/usr/share"
cat >"$tmp/fonts.conf" <<EOF
<fontconfig>
  <dir>$share/fonts</dir>
  <include>$tmp/etc/fonts/conf.d/09-a5os-geist.conf</include>
  <include>/etc/fonts/fonts.conf</include>
</fontconfig>
EOF
(
  export FONTCONFIG_FILE="$tmp/fonts.conf" XDG_CACHE_HOME="$tmp/cache"
  [[ $(fc-match -f '%{family[0]} %{hintstyle[0]} %{rgba[0]}' 'sans\-serif') == 'Geist 0 5' ]]
  [[ $(fc-match -f '%{style[0]}' 'Geist:style=SemiBold') == SemiBold ]]
  [[ $(fc-match -f '%{style[0]}' 'Geist:slant=italic') == Italic ]]
  [[ $(fc-match -f '%{hintstyle[0]}' 'Geist:hintstyle=1') == 1 ]]
)
units="$tmp/usr/lib/systemd/user"
test "$(readlink "$units/gnome-session.target.wants/a5os-wallpaper.service")" = ../a5os-wallpaper.service
grep -Fxq 'ExecStart=/usr/bin/a5os-settings wallpaper --prepare' "$units/a5os-wallpaper.service"
lib="$tmp/usr/lib/$(dpkg-architecture -qDEB_HOST_MULTIARCH)"
cp -R lumen/tests/gnome/observer "$share/gnome-shell/extensions/lumen-test-observer@local"
probe="$share/gnome-shell/extensions/shell-test@local"
mkdir "$probe"
cp tests/shell/observer.js "$probe/extension.js"
echo '{"uuid":"shell-test@local","shell-version":["51"],"name":"Menu probe","description":"Private test only"}' > "$probe/metadata.json"
mkdir -p "$tmp"/{home,run,config,cache,data,state} "$share/dbus-1/services" "$share/gnome-shell/modes"
chmod 700 "$tmp/run"
test -r "$share/themes/A5OS/gtk-3.0/gtk-dark.css"
cp --update=none /usr/share/glib-2.0/schemas/*.{xml,override} "$share/glib-2.0/schemas/"
# GTK merges same-named themes across all data roots. Isolate this package's
# theme from obsolete overrides on machines still running a previous release.
mv "$share/icons/A5OS" "$share/icons/A5OS-Test"
sed -Ei "s/^(icon|cursor)-theme='A5OS'$/\1-theme='A5OS-Test'/" "$share/glib-2.0/schemas/90_a5os.gschema.override"
sed -i "s|/usr/share/backgrounds/a5os/|$share/backgrounds/a5os/|g" "$share/glib-2.0/schemas/90_a5os.gschema.override"
glib-compile-schemas --strict "$share/glib-2.0/schemas"
GSETTINGS_SCHEMA_DIR="$share/glib-2.0/schemas" GSETTINGS_BACKEND=memory XDG_CURRENT_DESKTOP=A5OS:GNOME \
  python3 -I tests/shell/bindings.py
id=io.github.andershfranzen.Harbor
sed -i "s|/usr/bin/harbor|$tmp/usr/bin/harbor|g" \
  "$share/applications/$id.desktop" "$share/dbus-1/services/$id.service" \
  "$share/a5os/dbus-1/services/org.freedesktop.FileManager1.service"
# Stage only recording actions, even if a test sends an unexpected key.
power="$share/gnome-shell/extensions/power@a5os"
cp tests/power/actions.js "$power/"
sed -i 's|resource:///org/gnome/shell/misc/systemActions.js|./actions.js|' "$power/extension.js"
grep -q "import \* as SystemActions from './actions.js'" "$power/extension.js"
update-desktop-database "$share/applications"
sed "s|/usr/bin/gnome-control-center |$tmp/usr/bin/a5os-settings |" /usr/share/dbus-1/services/org.gnome.Settings.service > "$share/dbus-1/services/org.gnome.Settings.service"
sed -i "s|/usr/lib/a5os/tray|$tmp/usr/lib/a5os/tray|g" "$share/gnome-shell/extensions/tray@a5os/extension.js"
sed -i "s|/usr/lib/a5os/tray|$tmp/usr/lib/a5os/tray|g" "$share/gnome-shell/extensions/panel@a5os/privacy.js"
sed -i "s|/usr/lib/a5os/dictation|$tmp/usr/lib/a5os/dictation|g" "$share/gnome-shell/extensions/dictation@a5os/extension.js"
sed -i "s|/usr/bin/a5os-dock|$tmp/usr/bin/a5os-dock|g" "$share/gnome-shell/extensions/dock@a5os/extension.js"
sed -i "s|/usr/bin/a5os-settings|$tmp/usr/bin/a5os-settings|g" "$share/gnome-shell/extensions/"{controls,shortcuts}@a5os/extension.js
sed -i "s|/usr/bin/a5os-monitor|$tmp/usr/bin/a5os-monitor|g" "$share/gnome-shell/extensions/controls@a5os/extension.js"
sed -i "s|/usr/bin/a5os-settings|$tmp/usr/bin/a5os-settings|g" "$share/gnome-shell/extensions/system@a5os/desktop.js"
sed -i "s|/usr/bin/a5snap|$tmp/usr/bin/a5snap|g" "$share/gnome-shell/extensions/screen-capture@a5os/extension.js"
sed -i "s|^Exec=/usr/bin/lumen |Exec=$tmp/usr/bin/lumen |" "$share/dbus-1/services/io.github.lumen.Launcher.service"
python3 -I - "$share" <<'PY'
import json, subprocess, sys
from pathlib import Path
share = Path(sys.argv[1])
installed = share / 'gnome-shell/modes/a5os.json'
subprocess.run([share.parent / 'lib/a5os/session', 'verify', share / 'gnome-shell'], check=True)
mode = json.loads(installed.read_text())
mode['enabledExtensions'].extend(['lumen-test-observer@local', 'shell-test@local'])
installed.write_text(json.dumps(mode))
PY
cp "$share/backgrounds/a5os/horizon-day.jpg" "$tmp/home/Horizon.jpg"
echo '# A5OS' > "$tmp/home/Trial.md"
ffmpeg -v error -f lavfi -i color=c=orange:s=640x360:r=24 -t 90 -threads 2 -c:v mpeg4 "$tmp/home/Movie.mp4"
if ! env -i HARBOR_DISABLE_TAILSCALE=1 FONTCONFIG_FILE="$tmp/fonts.conf" HOME="$tmp/home" USER="$(id -un)" PATH="$tmp/usr/bin:/usr/bin:/bin" LANG=C.UTF-8 \
  XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" XDG_RUNTIME_DIR="$tmp/run" \
  XDG_STATE_HOME="$tmp/state" XDG_DATA_HOME="$tmp/data" XDG_CURRENT_DESKTOP=A5OS:GNOME \
  XDG_DATA_DIRS="$share/a5os:$share:/usr/share/a5os:/usr/share/gnome:/usr/share:/var/lib/flatpak/exports/share" \
  XDG_SESSION_TYPE=wayland GSETTINGS_BACKEND=keyfile GSETTINGS_SCHEMA_DIR="$share/glib-2.0/schemas" \
  XCURSOR_PATH="$share/icons" GDK_BACKEND=wayland GSK_RENDERER=cairo WAYLAND_DISPLAY=lumen-test \
  GI_TYPELIB_PATH="$lib/girepository-1.0" LD_LIBRARY_PATH="$lib" tmp="$tmp" A5OS_SHELL_BENCH="${A5OS_SHELL_BENCH:-0}" \
  A5OS_DOCK_TEST=1 GTK_A11Y=atspi LIBGL_ALWAYS_SOFTWARE=1 timeout 150s dbus-run-session -- bash -eu -o pipefail >"$tmp/session.log" 2>&1 <<'SH'
export AT_SPI_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
# No access to physical network, Bluetooth or power devices from Shell.
export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
dbus-update-activation-environment AT_SPI_BUS_ADDRESS DBUS_SYSTEM_BUS_ADDRESS
/usr/libexec/at-spi2-registryd >"$tmp/reg.log" 2>&1 &
overlays="/org/gnome/shell/ui/dateMenu.js=$tmp/usr/lib/a5os-greeter/dateMenu.js"
G_RESOURCE_OVERLAYS="$overlays:/org/gnome/shell/ui/background.js=$tmp/usr/lib/a5os-greeter/background.js" \
  gnome-shell --mode=a5os --force-animations --headless --no-x11 --virtual-monitor 1440x900@60 --wayland-display="$WAYLAND_DISPLAY" > "$tmp/shell.log" 2>&1 &
shellpid=$!
trap 'kill "$shellpid" 2>/dev/null || true; wait "$shellpid" || true' EXIT
gdbus wait --session --timeout 20 org.a5os.TestDesktop
trap 'echo "Failed in line $LINENO: $BASH_COMMAND"' ERR
test "$(gsettings get org.gnome.desktop.interface gtk-theme)" = "'A5OS'"
test "$(gsettings get org.gnome.desktop.interface font-name)" = "'Geist 11'"
test "$(gsettings get org.gnome.desktop.interface font-hinting)" = "'none'"
test "$(gsettings get org.gnome.desktop.interface font-antialiasing)" = "'grayscale'"
/usr/bin/python3 -I tests/shell/icons.py
PYTHONDONTWRITEBYTECODE=1 PYTHONPATH="$PWD/lumen/tests/gnome" /usr/bin/python3 tests/shell/session.py
gdbus call --session --dest org.gnome.Settings --object-path /org/gnome/Settings --method org.gtk.Actions.Activate launch-panel "[<('dock', @av [])>]" '{}'
gio open "$HOME/Trial.md"
gio open "$HOME/Horizon.jpg"
sleep 1
GSK_RENDERER=gl gio open "$HOME/Movie.mp4"
gdbus wait --session --timeout 25 org.mpris.MediaPlayer2.a5osPlayer
# A busy machine needs longer for the first video frame. Wait for the picture
# itself, since the pixels are what this step has to prove.
playing() {
  gdbus call --session --dest org.mpris.MediaPlayer2.a5osPlayer --object-path /org/mpris/MediaPlayer2 --method org.freedesktop.DBus.Properties.Get org.mpris.MediaPlayer2.Player PlaybackStatus | grep -q Playing &&
    gdbus call --session --dest org.gnome.Shell --object-path /org/a5os/DockTest --method org.a5os.DockTest.Capture media >/dev/null &&
    magick "$HOME/media.png" -gravity center -crop 128x80+0+0 -format '%[fx:mean.r] %[fx:mean.g] %[fx:mean.b]' info: |
    awk '{exit !($1 > .92 && $2 > .55 && $2 < .75 && $3 < .08)}'
}
for _ in {1..20}; do
  if playing; then break; fi
  sleep 1
done
playing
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
  grep -Ei "JS ERROR|extension.*error|error:|failed to grab" "$tmp/shell.log" | tail -n 20 >&2 || true
  tail -n 40 "$tmp/session.log" "$tmp/shell.log" >&2
  exit 1
fi
if grep -E 'Theme parser error|Theme parsing error|Error loading theme' "$tmp/session.log"; then exit 1; fi
if grep -E '^POWER request|JS ERROR|Extension .*@a5os:|Could not open A5OS power controls' "$tmp/shell.log"; then exit 1; fi
mkdir -p dist/shell
cp "$tmp/home/"{desktop,controls,calendar,light,dark,shortcuts,power,overview,actions,context,confirm,windows}.png dist/shell/
grep 'first visible frame' "$tmp/session.log" > dist/shell/frames.txt
echo 'Super+3, Control Center and calendar shortcuts passed, including disable and recovery.'
bash tests/shell/displays.sh "$tmp/usr/bin/a5os-settings"
echo 'Wayland verified native Settings activation, Editor, Preview, dock and rendered Player frames.'
