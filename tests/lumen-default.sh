#!/usr/bin/env bash
# Verify the packaged login defaults before changing any user preferences.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(./a5os version --public)
arch=$(dpkg --print-architecture)
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
for package in "desktop_${version}_all" "session_${version}_${arch}" "apps_${version}_${arch}" "lumen_${version}_${arch}" "screen-capture_${version}_${arch}"; do
  dpkg-deb -x "dist/a5os-$package.deb" "$tmp"
done
share="$tmp/usr/share"
# Use the terminal from the same package set, also when none is installed.
dpkg-deb -x "dist/ghostty_$(sed -n 1p packages/ghostty/VERSION)_$arch.deb" "$tmp"
sed -i "s|/usr/bin/ghostty|$tmp/usr/bin/ghostty|g" "$share/applications/com.mitchellh.ghostty.desktop" \
  "$share/dbus-1/services/com.mitchellh.ghostty.service" "$share/gnome-shell/extensions/terminal@a5os/extension.js"
schemas="$share/glib-2.0/schemas"
# Test the packaged settings before adding any schemas from the host.
glib-compile-schemas --strict "$schemas"
env -i HOME="$tmp" PATH=/usr/bin:/bin LANG=C.UTF-8 GIO_USE_VFS=local XDG_CURRENT_DESKTOP=A5OS:GNOME \
  /usr/bin/python3 -I tests/dock-schema.py "$schemas"
cp --update=none /usr/share/glib-2.0/schemas/*.{xml,override} "$schemas/"
mkdir -p "$share/gnome-shell/modes"
# The observer only records events. Loading it via the session mode keeps
# the user's enabled-extensions key unset for the first launch.
cp -R lumen/tests/gnome/observer "$share/gnome-shell/extensions/lumen-test-observer@local"
python3 -I - "$share" <<'PY'
import json, sys
from pathlib import Path
share = Path(sys.argv[1])
mode = json.loads(Path('packages/a5os-session/a5os.json').read_text())
# This focused fixture extracts only some desktop packages.
mode['enabledExtensions'] = [uuid for uuid in mode['enabledExtensions']
                             if (share / 'gnome-shell/extensions' / uuid).is_dir()]
mode['enabledExtensions'].append('lumen-test-observer@local')
(share / 'gnome-shell/modes/a5os.json').write_text(json.dumps(mode))
PY
glib-compile-schemas --strict "$schemas"
# Resolve the service from the staged package in lieu of installing to /usr.
sed -i "s|^Exec=/usr/bin/lumen |Exec=$tmp/usr/bin/lumen |" \
  "$share/dbus-1/services/io.github.lumen.Launcher.service"
sed -i "s|/usr/bin/a5os-dock|$tmp/usr/bin/a5os-dock|g" \
  "$share/gnome-shell/extensions/dock@a5os/extension.js"
mkdir -p "$tmp"/{home/Desktop,run,config,cache,data/applications,base}
# GSettings also searches XDG_DATA_DIRS. Keep the host's schema cache and
# Shell extensions out of the session while retaining desktop resources.
ln -s /usr/share/{applications,dbus-1,glycin-loaders,icons,mime,themes} "$tmp/base/"
chmod 700 "$tmp/run"
# Retain the stable P2 pin when Chromium also exports the X web app.
mkdir -p "$tmp/p2"
ln -s /usr/bin/true "$tmp/p2/x-launch"
app=chrome-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-Default.desktop
printf '[Desktop Entry]\nType=Application\nName=X\nExec=/usr/bin/true\n' > "$tmp/data/applications/$app"
search_x() {
  env -i PATH=/usr/bin:/bin HOME="$tmp/home" XDG_DATA_HOME="$tmp/data" XDG_DATA_DIRS="$tmp/empty" \
    "$tmp/usr/bin/lumen" search --why X | cut -f1
}
[[ $(search_x) == "$app" ]]
printf '[Desktop Entry]\nType=Application\nName=X\nExec="%s/p2/x-launch"\n' "$tmp" > "$tmp/data/applications/p2-x.desktop"
[[ $(search_x) == p2-x.desktop ]]
rm "$tmp/data/applications/"{p2-x.desktop,"$app"}
lib="$tmp/usr/lib/$(dpkg-architecture -qDEB_HOST_MULTIARCH)"
for component in tray dictation; do
  sed -i "s|/usr/lib/a5os/$component|$tmp/usr/lib/a5os/$component|g" "$share/gnome-shell/extensions/$component@a5os/extension.js"
done
if ! env -i GI_TYPELIB_PATH="$lib/girepository-1.0" LD_LIBRARY_PATH="$lib" \
  HOME="$tmp/home" USER="$(id -un)" PATH=/usr/bin:/bin LANG=C.UTF-8 \
  XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" XDG_RUNTIME_DIR="$tmp/run" \
  XDG_DATA_HOME="$tmp/data" XDG_DATA_DIRS="$share:/usr/share/a5os:/usr/share/gnome:$tmp/base" \
  XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=A5OS:GNOME GSETTINGS_BACKEND=keyfile \
  GSETTINGS_SCHEMA_DIR="$schemas" LIBGL_ALWAYS_SOFTWARE=1 WAYLAND_DISPLAY=lumen-test \
  PYTHONDONTWRITEBYTECODE=1 PYTHONPATH="$PWD/lumen/tests/gnome" \
  A5OS_START_BENCH="${A5OS_START_BENCH:-0}" GTK_A11Y=none A5OS_DOCK_TEST=1 GSK_RENDERER=cairo timeout 105s dbus-run-session -- bash -eu 2>"$tmp/errors" <<'SESSION'
# No access to the host's system services from Shell.
export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
dbus-update-activation-environment DBUS_SYSTEM_BUS_ADDRESS
# Only the harmless fixtures should be launchable during the input test.
IFS=: read -ra data_dirs <<< "$XDG_DATA_DIRS"
for dir in "${data_dirs[@]}"; do
  for app in "$dir"/applications/*.desktop; do
    [[ -f $app ]] || continue
    printf '[Desktop Entry]\nHidden=true\n' > "$XDG_DATA_HOME/applications/${app##*/}"
  done
done
lumen/tests/gnome/fixture.sh
lumen/tests/gnome/window-fixture.sh
mkdir -p "$HOME"/{Downloads,Documents,Pictures}
printf 'XDG_%s_DIR="$HOME/%s"\n' DOWNLOAD Downloads DOCUMENTS Documents PICTURES Pictures > "$XDG_CONFIG_HOME/user-dirs.dirs"
gsettings set org.gnome.desktop.background picture-uri-dark "file://$HOME/../usr/share/backgrounds/a5os/horizon-dusk.jpg"
[[ $("$HOME/../usr/bin/lumen" list | cut -f1) == $'lumen-proof.desktop\nio.github.lumen.Paperclip.desktop' ]]
# Give the dock one real fixture favorite for insertion and cancellation.
gsettings set org.gnome.shell favorite-apps "['io.github.lumen.Paperclip.desktop']"
gnome-shell --mode=a5os --force-animations --headless --no-x11 --virtual-monitor 1280x720@60 \
  --wayland-display lumen-test > "$HOME/shell.log" 2>&1 &
shellpid=$!
finish() {
  if [[ $? -ne 0 ]]; then tail -60 "$HOME/shell.log" >&2; fi
  kill "$shellpid" 2>/dev/null || true
  wait "$shellpid" || true
}
trap finish EXIT
gdbus wait --session --timeout 20 org.a5os.TestDesktop
/usr/bin/python3 - <<'PY'
from gi.repository import Gio
from keys import Keys
from launch import measure
from pinning import check_pinning, check_dock
from pathlib import Path
import os
from selector import check_shortcuts
from start import benchmark, check_start, check_favorites, leave_overview
from stock import until
from windows import check_windows, Gtk
import subprocess
import time

settings = Gio.Settings.new('org.gnome.shell')
assert settings.get_user_value('enabled-extensions') is None
assert 'lumen@local' in settings.get_strv('enabled-extensions')
info = subprocess.check_output(['gnome-extensions', 'info', 'lumen@local'], text=True)
print(info)
assert 'State: ACTIVE' in info
active = subprocess.check_output(['gnome-extensions', 'list', '--active'], text=True).splitlines()
assert 'dock@a5os' in active and 'terminal@a5os' in active, active
assert Gio.Settings.new('org.a5os.dock').get_string('dock-position') == 'LEFT'
assert not Gio.Settings.new('org.gnome.shell.keybindings').get_strv('toggle-application-view')
print('A5OS Dock is active alongside Lumen without Show Apps.')
keys = Keys()
try:
    with (Path.home() / 'shell.log').open() as log:
        if os.environ['A5OS_START_BENCH'] == '1':
            benchmark(keys, log)
        else:
            leave_overview(keys, log)
            measure(keys, log, stock=False, fast=False)
            print('Fresh A5OS session opened packaged Lumen with Super and launched the fixture.')
            check_shortcuts(keys, log, grid=False)
            check_start(keys, log)
            check_favorites(keys, log, settings)
            check_pinning(keys, log)
            app = Gtk.Application(application_id='io.github.lumen.Paperclip')
            app.register(None)
            check_dock(keys, app)
            check_windows(keys, log, Path.home().parent / 'usr/bin/lumen', app)
            # Re-enable the real terminal after the launcher search fixtures.
            (Path.home().parent / 'data/applications/com.mitchellh.ghostty.desktop').unlink(missing_ok=True)
            keys.send(keys.SUPER, True)
            keys.tap(keys.ENTER)
            keys.send(keys.SUPER, False)
            until(log, 'ghostty')
            f12 = 0xffc9
            keys.tap(f12)
            _, first = until(log, 'quick-terminal')
            keys.tap(f12)
            until(log, 'ghostty')
            keys.tap(f12)
            _, restored = until(log, 'quick-terminal')
            assert restored == first
            print('Super+Return opened Ghostty and F12 restored the same quick terminal.')
finally:
    keys.stop()
events = (Path.home() / 'shell.log').read_text()
assert 'JS ERROR' not in events, events[-4000:]
assert not any('a5os-dock:' in line and 'Gtk-WARNING' in line for line in events.splitlines()), events[-4000:]
assert 'menu-scaled' not in events, 'The menu changed size during a fade'
assert 'standalone-entry' not in events, 'Shell painted the search bar before Start'
PY
SESSION
then
  mkdir -p dist/dock dist/lumen
  shopt -s nullglob
  captures=("$tmp/home"/start-*.png)
  if (( ${#captures[@]} )); then cp "${captures[@]}" dist/lumen/; fi
  cp "$tmp/home"/dock-*.png "$tmp/home/shell.log" "$tmp/errors" dist/dock/
  grep -A8 Traceback "$tmp/errors" >&2 || true
  tail -100 "$tmp/errors" >&2
  exit 1
fi
if [[ ${A5OS_START_BENCH:-0} == 1 ]]; then exit 0; fi
mkdir -p dist/dock dist/lumen
cp "$tmp/home"/start-*.png dist/lumen/
cp "$tmp/home"/dock-*.png dist/dock/
