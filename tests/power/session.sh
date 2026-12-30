#!/usr/bin/env bash
# Stage the extension with recording actions on a disposable Wayland desktop.
set -euo pipefail
cd "$(dirname "$0")/../.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
mkdir -m 700 "$tmp"/{home,run,config,cache,data,state,schemas}
share="$PWD/packages/a5os-desktop/usr/share"
extensions="$tmp/data/gnome-shell/extensions"
mkdir -p "$extensions/power-test@local" "$tmp/share/gnome-shell/modes"
cp -R tests/shell/start@local "$extensions/"
cp packages/a5os-desktop/usr/share/gnome-shell/extensions/overview@a5os/start.js "$extensions/start@local/"
cp -R "$share/gnome-shell/extensions/power@a5os" "$extensions/"
cp "$share/glib-2.0/schemas/org.a5os.power.gschema.xml" "$tmp/schemas/"
cp /usr/share/glib-2.0/schemas/org.gnome.SessionManager.gschema.xml \
    "$share/glib-2.0/schemas/90_a5os.gschema.override" "$tmp/schemas/"
glib-compile-schemas --strict "$tmp/schemas"
cp tests/power/actions.js "$extensions/power@a5os/"
sed -i 's|resource:///org/gnome/shell/misc/systemActions.js|./actions.js|' "$extensions/power@a5os/extension.js"
grep -q "import \* as SystemActions from './actions.js'" "$extensions/power@a5os/extension.js"
cp tests/power/observer.js "$extensions/power-test@local/extension.js"
echo '{"uuid":"power-test@local","name":"Power test","description":"Observer","shell-version":["51"]}' \
  > "$extensions/power-test@local/metadata.json"
# Use the A5OS theme without loading the workstation's session extensions.
python3 -I - "$tmp/share/gnome-shell/modes/a5os.json" <<'PY'
import json, sys
from pathlib import Path
mode = json.loads(Path('packages/a5os-session/a5os.json').read_text())
mode['enabledExtensions'] = []
Path(sys.argv[1]).write_text(json.dumps(mode))
PY
# Expand the outer bus address only inside the first private session.
# shellcheck disable=SC2016
if ! env -i HOME="$tmp/home" USER="$(id -un)" PATH=/usr/bin:/bin LANG=C.UTF-8 \
    XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" XDG_RUNTIME_DIR="$tmp/run" \
    XDG_DATA_HOME="$tmp/data" XDG_DATA_DIRS="$tmp/share:/usr/share" XDG_STATE_HOME="$tmp/state" \
    GSETTINGS_SCHEMA_DIR="$tmp/schemas" GSETTINGS_BACKEND=keyfile \
    XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=A5OS:GNOME WAYLAND_DISPLAY=lumen-test \
    LIBGL_ALWAYS_SOFTWARE=1 PYTHONDONTWRITEBYTECODE=1 PYTHONPATH="$PWD/lumen/tests/gnome" \
    timeout 60s dbus-run-session -- bash -ec '
        export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
        exec dbus-run-session -- bash -eu -s -- "$@"
    ' bash "$share" "${A5OS_POWER_SIZE:-1280x720}" >"$tmp/session.log" 2>&1 <<'SH'
# Test the scoped default and a saved preference without ending a real session.
[[ $(gsettings get org.gnome.SessionManager logout-prompt) == false ]]
[[ $(XDG_CURRENT_DESKTOP=GNOME gsettings get org.gnome.SessionManager logout-prompt) == true ]]
gsettings set org.gnome.SessionManager logout-prompt true
[[ $(gsettings get org.gnome.SessionManager logout-prompt) == true ]]
gsettings reset org.gnome.SessionManager logout-prompt
[[ $(gsettings get org.gnome.SessionManager logout-prompt) == false ]]
echo 'Power prompt default, personal override and reset passed.'
gsettings set org.gnome.mutter.wayland.keybindings restore-shortcuts "['<Super><Ctrl>Escape']"
gsettings set org.gnome.desktop.notifications show-banners false
gsettings set org.gnome.shell enabled-extensions "['start@local','power@a5os','power-test@local']"
gsettings set org.gnome.desktop.interface color-scheme prefer-dark
gsettings set org.gnome.desktop.background picture-uri "file://$1/backgrounds/a5os/horizon-day.jpg"
gsettings set org.gnome.desktop.background picture-uri-dark "file://$1/backgrounds/a5os/horizon-dusk.jpg"
gnome-shell --mode=a5os --headless --no-x11 --virtual-monitor "$2@60" \
    --wayland-display="$WAYLAND_DISPLAY" > "$HOME/shell.log" 2>&1 &
shellpid=$!
trap 'kill "$shellpid" 2>/dev/null || true; wait "$shellpid" || true' EXIT
gdbus wait --session --timeout 15 org.a5os.TestDesktop
python3 tests/power/session.py
SH
then
  tail -50 "$tmp/home/shell.log" >&2
  tail -80 "$tmp/session.log" >&2
  exit 1
fi
mkdir -p dist/power
cp "$tmp/home"/power-*.png dist/power/
grep '^Power' "$tmp/session.log"
if grep -A8 'JS ERROR' "$tmp/home/shell.log"; then exit 1; fi
