#!/usr/bin/env bash
# Press Print in an isolated GNOME Wayland session. Never use the host clipboard.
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
glib-compile-schemas --strict "$schemas"
mkdir -p "$tmp"/{home/Desktop,run,config,cache,data} "$share/gnome-shell/modes"
chmod 700 "$tmp/run"
python3 -I - "$share" <<'PY'
import json, runpy, sys
from pathlib import Path
share = Path(sys.argv[1])
dock = runpy.run_path(str(share / 'a5os/dock.py'))
mode = dock['session'](dock['MODE'])
assert 'screen-capture@a5os' in mode['enabledExtensions']
(share / 'gnome-shell/modes/ubuntu.json').write_text(json.dumps(mode))
PY
sed -i "s|/usr/bin/a5os-dock|$tmp/usr/bin/a5os-dock|g" "$share/gnome-shell/extensions/dock@a5os/extension.js"
sed -i "s|/usr/bin/a5os-screen-capture|$tmp/usr/bin/a5os-screen-capture|g" "$share/gnome-shell/extensions/screen-capture@a5os/extension.js"
if ! env -i HOME="$tmp/home" USER="$(id -un)" PATH="$tmp/usr/bin:/usr/bin:/bin" GTK_A11Y=none LANG=C.UTF-8 \
  GSK_RENDERER=cairo XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" XDG_RUNTIME_DIR="$tmp/run" \
  XDG_DATA_HOME="$tmp/data" XDG_DATA_DIRS="$share:/usr/share/ubuntu:/usr/share/gnome:/usr/share" \
  XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=ubuntu:GNOME GSETTINGS_BACKEND=keyfile \
  LIBGL_ALWAYS_SOFTWARE=1 WAYLAND_DISPLAY=lumen-test PYTHONDONTWRITEBYTECODE=1 \
  PYTHONPATH="$PWD/lumen/tests/gnome" timeout 60s dbus-run-session -- bash -eu >"$tmp/session.log" 2>&1 <<'SESSION'
gnome-shell --mode=ubuntu --headless --no-x11 --virtual-monitor 1280x720@60 \
  --wayland-display "$WAYLAND_DISPLAY" > "$HOME/shell.log" 2>&1 &
shellpid=$!
trap 'kill "$shellpid" 2>/dev/null || true; wait "$shellpid" || true' EXIT
gdbus wait --session --timeout 12 org.gnome.Shell
sleep 2
gnome-extensions list --active | grep -Fx screen-capture@a5os
/usr/bin/python3 tests/screen-capture.py "$shellpid"
SESSION
then
  tail -80 "$tmp/home/shell.log" >&2
  tail -65 "$tmp/session.log" >&2
  exit 1
fi
echo 'Screen Capture passed in a private Ubuntu Wayland session.'
