#!/usr/bin/env bash
# Verify the packaged login defaults before changing any user preferences.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(<VERSION)
arch=$(dpkg --print-architecture)
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
for package in "desktop_${version}_all" "lumen_${version}_${arch}" "screen-capture_${version}_${arch}"; do
  dpkg-deb -x "dist/a5os-$package.deb" "$tmp"
done
share="$tmp/usr/share"
schemas="$share/glib-2.0/schemas"
cp --update=none /usr/share/glib-2.0/schemas/*.{xml,override} "$schemas/"
rm -f "$schemas/10_ubuntu-dock.gschema.override"
mkdir -p "$share/gnome-shell/modes"
# The observer only records events. Loading it via the session mode keeps
# the user's enabled-extensions key unset for the first launch.
cp -R lumen/tests/gnome/observer "$share/gnome-shell/extensions/lumen-test-observer@local"
python3 -I - "$share" <<'PY'
import json, runpy, sys
from pathlib import Path
share = Path(sys.argv[1])
dock = runpy.run_path(str(share / 'a5os/dock.py'))
mode = dock['session'](dock['MODE'])
mode['enabledExtensions'].append('lumen-test-observer@local')
(share / 'gnome-shell/modes/ubuntu.json').write_text(json.dumps(mode))
PY
glib-compile-schemas --strict "$schemas"
# Resolve the service from the staged package in lieu of installing to /usr.
sed -i "s|^Exec=/usr/bin/lumen |Exec=$tmp/usr/bin/lumen |" \
  "$share/dbus-1/services/io.github.lumen.Launcher.service"
mkdir -p "$tmp"/{home,run,config,cache,data/applications}
chmod 700 "$tmp/run"
if ! env -i HOME="$tmp/home" USER="$(id -un)" PATH=/usr/bin:/bin LANG=C.UTF-8 \
  XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" XDG_RUNTIME_DIR="$tmp/run" \
  XDG_DATA_HOME="$tmp/data" XDG_DATA_DIRS="$share:/usr/share/ubuntu:/usr/share/gnome:/usr/share" \
  XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=ubuntu:GNOME GSETTINGS_BACKEND=keyfile \
  GSETTINGS_SCHEMA_DIR="$schemas" LIBGL_ALWAYS_SOFTWARE=1 WAYLAND_DISPLAY=lumen-test \
  PYTHONDONTWRITEBYTECODE=1 PYTHONPATH="$PWD/lumen/tests/gnome" \
  timeout 50s dbus-run-session -- bash -eu 2>"$tmp/errors" <<'SESSION'
lumen/tests/gnome/fixture.sh
lumen/tests/gnome/window-fixture.sh
# Only the harmless fixtures should be launchable during the input test.
for app in "${XDG_DATA_DIRS%%:*}"/applications/*.desktop /usr/share/applications/*.desktop; do
  printf '[Desktop Entry]\nHidden=true\n' > "$XDG_DATA_HOME/applications/${app##*/}"
done
gnome-shell --mode=ubuntu --headless --no-x11 --virtual-monitor 1280x720@60 \
  --wayland-display lumen-test > "$HOME/shell.log" 2>&1 &
shellpid=$!
finish() {
  if [[ $? -ne 0 ]]; then tail -60 "$HOME/shell.log" >&2; fi
  kill "$shellpid" 2>/dev/null || true
  wait "$shellpid" || true
}
trap finish EXIT
gdbus wait --session --timeout 12 org.gnome.Shell
sleep 2
/usr/bin/python3 - <<'PY'
from gi.repository import Gio
from keys import Keys
from launch import measure
from pathlib import Path
from selector import check_shortcuts
from stock import until
from windows import check_windows
import subprocess
import time

settings = Gio.Settings.new('org.gnome.shell')
assert settings.get_user_value('enabled-extensions') is None
assert 'lumen@local' in settings.get_strv('enabled-extensions')
info = subprocess.check_output(['gnome-extensions', 'info', 'lumen@local'], text=True)
print(info)
assert 'State: ACTIVE' in info
active = subprocess.check_output(['gnome-extensions', 'list', '--active'], text=True).splitlines()
assert 'dash-to-dock@micxgx.gmail.com' in active and 'ubuntu-dock@ubuntu.com' not in active, active
print('Dash to Dock is active alongside Lumen.')
keys = Keys()
try:
    with (Path.home() / 'shell.log').open() as log:
        until(log, 'ready')
        keys.tap(keys.ESC)
        time.sleep(.5)
        measure(keys, log, stock=False, fast=False)
        print('Fresh Ubuntu session opened packaged Lumen with Super and launched the fixture.')
        check_shortcuts(keys, log)
        check_windows(keys, log, Path.home().parent / 'usr/bin/lumen')
finally:
    keys.stop()
PY
SESSION
then
  tail -100 "$tmp/errors" >&2
  exit 1
fi
