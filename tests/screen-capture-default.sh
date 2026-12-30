#!/usr/bin/env bash
# Press Print in an isolated GNOME Wayland session. Never use the host clipboard.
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

schemas="$share/glib-2.0/schemas"
cp --update=none /usr/share/glib-2.0/schemas/*.{xml,override} "$schemas/"
glib-compile-schemas --strict "$schemas"
mkdir -p "$tmp"/{home/Desktop,run,config,cache,data} "$share/gnome-shell/modes"
chmod 700 "$tmp/run"
python3 -I - "$share" <<'PY'
import json, sys
from pathlib import Path
share = Path(sys.argv[1])
mode = json.loads(Path('packages/a5os-session/a5os.json').read_text())
# This focused fixture extracts only some desktop packages.
mode['enabledExtensions'] = [uuid for uuid in mode['enabledExtensions']
                             if (share / 'gnome-shell/extensions' / uuid).is_dir()]
assert 'screen-capture@a5os' in mode['enabledExtensions']
(share / 'gnome-shell/modes/a5os.json').write_text(json.dumps(mode))
PY
sed -i "s|/usr/bin/a5os-dock|$tmp/usr/bin/a5os-dock|g" "$share/gnome-shell/extensions/dock@a5os/extension.js"
sed -i "s|/usr/bin/a5snap|$tmp/usr/bin/a5snap|g" "$share/gnome-shell/extensions/screen-capture@a5os/extension.js"
lib="$tmp/usr/lib/$(dpkg-architecture -qDEB_HOST_MULTIARCH)"
for component in tray dictation; do
  sed -i "s|/usr/lib/a5os/$component|$tmp/usr/lib/a5os/$component|g" "$share/gnome-shell/extensions/$component@a5os/extension.js"
done
monitor=1280x720@60
if [[ -n ${A5OS_CAPTURE_DRAG_TEST:-} ]]; then
  monitor=$A5OS_CAPTURE_DRAG_TEST
  [[ $monitor =~ ^[0-9]+x[0-9]+@[0-9]+$ ]] || exit 2
  # The observer only runs in this temporary copy of the packaged extension.
  sed -i '/session.pid = Number(session.child.get_identifier());/r tests/screen-capture-frames.js' \
    "$share/gnome-shell/extensions/screen-capture@a5os/extension.js"
else
  sed -i '/source.addNotification(notice);/r tests/screen-capture-banner.js' \
    "$share/gnome-shell/extensions/screen-capture@a5os/extension.js"
fi
if ! env -i MONITOR="$monitor" A5OS_CAPTURE_DRAG_TEST="${A5OS_CAPTURE_DRAG_TEST:-}" \
  GI_TYPELIB_PATH="$lib/girepository-1.0" LD_LIBRARY_PATH="$lib" \
  HOME="$tmp/home" USER="$(id -un)" PATH="$tmp/usr/bin:/usr/bin:/bin" GTK_A11Y=none LANG=C.UTF-8 \
  GSK_RENDERER=cairo XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" XDG_RUNTIME_DIR="$tmp/run" \
  XDG_DATA_HOME="$tmp/data" XDG_DATA_DIRS="$share:/usr/share/a5os:/usr/share/gnome:/usr/share" \
  XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=A5OS:GNOME GSETTINGS_BACKEND=keyfile \
  LIBGL_ALWAYS_SOFTWARE=1 WAYLAND_DISPLAY=lumen-test PYTHONDONTWRITEBYTECODE=1 \
  PYTHONPATH="$PWD/lumen/tests/gnome" timeout 60s dbus-run-session -- bash -eu >"$tmp/session.log" 2>&1 <<'SESSION'
# No access to the host's system services from Shell.
export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
dbus-update-activation-environment DBUS_SYSTEM_BUS_ADDRESS
gnome-shell --mode=a5os --headless --no-x11 --virtual-monitor "$MONITOR" \
  --wayland-display "$WAYLAND_DISPLAY" > "$HOME/shell.log" 2>&1 &
shellpid=$!
trap 'kill "$shellpid" 2>/dev/null || true; wait "$shellpid" || true' EXIT
gdbus wait --session --timeout 12 org.gnome.Shell
for attempt in {1..40}; do
  if gnome-extensions list --active | grep -Fx screen-capture@a5os; then break; fi
  if (( attempt == 40 )); then gnome-extensions info screen-capture@a5os; exit 1; fi
  sleep .25
done
sleep 1
/usr/bin/python3 tests/screen-capture.py "$shellpid"
SESSION
then
  tail -80 "$tmp/home/shell.log" >&2
  tail -65 "$tmp/session.log" >&2
  exit 1
fi
if [[ -n ${A5OS_CAPTURE_DRAG_TEST:-} ]]; then
  grep '^Drag ' "$tmp/session.log"
fi
echo 'a5snap passed in a private A5OS Wayland session.'
