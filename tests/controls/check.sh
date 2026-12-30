#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
share=$tmp/share
extensions=$share/gnome-shell/extensions
mkdir -p "$extensions" "$share/gnome-shell/modes" "$tmp"/{home,run,config,cache,data,state}
chmod 700 "$tmp/run"
cp -R packages/a5os-desktop/usr/share/gnome-shell/extensions/{panel,calendar,controls,power,system}@a5os "$extensions/"
glib-compile-schemas --strict "$extensions/panel@a5os/schemas"
cp -R packages/a5os-desktop/usr/share/icons "$share/"
/usr/bin/python3 -I packages/a5os-desktop/icons/build.py "$share/icons/A5OS"
mkdir "$tmp/schemas" "$extensions/controls@a5os/schemas"
cp packages/a5os-desktop/usr/share/glib-2.0/schemas/org.a5os.power.gschema.xml "$tmp/schemas/"
cp packages/a5os-desktop/usr/share/glib-2.0/schemas/org.a5os.controls.gschema.xml "$extensions/controls@a5os/schemas/"
glib-compile-schemas --strict "$extensions/controls@a5os/schemas"
glib-compile-schemas --strict "$tmp/schemas"
cp tests/power/actions.js "$extensions/power@a5os/"
sed -i 's|resource:///org/gnome/shell/misc/systemActions.js|./actions.js|' "$extensions/power@a5os/extension.js"
grep -q "import \* as SystemActions from './actions.js'" "$extensions/power@a5os/extension.js"
# Record the route, optionally forwarding to a test build of A5OS Settings.
cat > "$tmp/settings" <<'STUB'
#!/usr/bin/env bash
echo "$1" > "$HOME/route"
if [[ -n $CONTROLS_SETTINGS ]]; then exec "$CONTROLS_SETTINGS" "$@"; fi
STUB
chmod +x "$tmp/settings"
sed -i "s|/usr/bin/a5os-settings|$tmp/settings|" "$extensions/controls@a5os/extension.js"
cat > "$tmp/record" <<'STUB'
#!/usr/bin/env bash
case "${0##*/}" in
    record) echo "$*" ;;
    *) echo "${0##*/}" ;;
esac > "$HOME/action"
STUB
chmod +x "$tmp/record"
ln -s record "$tmp/monitor"
ln -s record "$tmp/terminal"
sed -i "s|/usr/bin/a5os-monitor|$tmp/monitor|" "$extensions/controls@a5os/extension.js"
sed -i "s|/usr/bin/a5os-settings|$tmp/record|;s|/usr/bin/ghostty|$tmp/terminal|" "$extensions/system@a5os/desktop.js"
# Route just our idle requests to the fixture, leaving Shell session registration alone.
sed -i "s/const MANAGER = 'org.gnome.SessionManager'/const MANAGER = 'org.a5os.TestSession'/" "$extensions/controls@a5os/awake.js"
cp -R tests/controls/probe "$extensions/controls-test@local"
cp -R tests/shell/start@local "$extensions/"
cp packages/a5os-desktop/usr/share/gnome-shell/extensions/overview@a5os/start.js "$extensions/start@local/"
python3 - "$share" <<'PY'
from pathlib import Path
import json, sys
mode = json.loads(Path('packages/a5os-session/a5os.json').read_text())
mode['enabledExtensions'] = ['start@local', 'panel@a5os', 'calendar@a5os', 'power@a5os', 'system@a5os']
(Path(sys.argv[1]) / 'gnome-shell/modes/a5os.json').write_text(json.dumps(mode))
PY
env -i FONTCONFIG_FILE="$PWD/tests/fonts.conf" HOME="$tmp/home" USER="$(id -un)" PATH=/usr/bin:/bin LANG=C.UTF-8 \
    XDG_RUNTIME_DIR="$tmp/run" XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" \
    XDG_DATA_HOME="$tmp/data" XDG_STATE_HOME="$tmp/state" XDG_DATA_DIRS="$share:/usr/share" \
    XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=A5OS:GNOME GSETTINGS_SCHEMA_DIR="$tmp/schemas" GSETTINGS_BACKEND=keyfile \
    GIO_USE_VFS=local GIO_USE_VOLUME_MONITOR=unix LIBGL_ALWAYS_SOFTWARE=1 WAYLAND_DISPLAY=lumen-test A5OS_CONTROLS_TEST=1 GTK_A11Y=none \
    MONITOR="${CONTROLS_MONITOR:-1280x720}" CONTROLS_SETTINGS="${CONTROLS_SETTINGS:-}" \
    timeout 120s dbus-run-session -- bash -eu <<'SESSION'
export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
dbus-update-activation-environment DBUS_SYSTEM_BUS_ADDRESS
gsettings set org.gnome.mutter.wayland.keybindings restore-shortcuts "['<Super><Control>Escape']"
gsettings set org.gnome.desktop.notifications show-banners false
gsettings set org.gnome.desktop.interface enable-hot-corners false
gsettings set org.gnome.shell enabled-extensions "['controls-test@local', 'controls@a5os']"
gsettings set org.gnome.desktop.interface icon-theme A5OS
gsettings set org.gnome.desktop.interface gtk-theme A5OS
gsettings set org.gnome.desktop.interface color-scheme prefer-dark
gsettings set org.gnome.desktop.interface accent-color orange
gsettings set org.gnome.desktop.interface font-name 'Geist 11'
gsettings set org.gnome.desktop.interface font-rendering manual
gsettings set org.gnome.desktop.interface font-antialiasing grayscale
gsettings set org.gnome.desktop.interface font-hinting none
gsettings set org.gnome.desktop.background picture-uri-dark "file://$PWD/packages/a5os-desktop/usr/share/backgrounds/a5os/horizon-dusk.jpg"
pipewire >"$HOME/pipewire.log" 2>&1 &
# The policy-only profile leaves all hardware monitors disabled.
wireplumber -p policy >"$HOME/wp.log" 2>&1 &
pipewire-pulse >"$HOME/pulse.log" 2>&1 &
gnome-shell --mode=a5os --headless --no-x11 --virtual-monitor "${MONITOR}@60" \
    --wayland-display lumen-test >"$HOME/shell.log" 2>&1 &
shellpid=$!
finish() {
    if [[ $? -ne 0 ]]; then tail -80 "$HOME/shell.log" >&2; fi
    kill "$shellpid" 2>/dev/null || true
    wait "$shellpid" || true
    jobs -p | xargs -r kill 2>/dev/null || true
    wait || true
}
trap finish EXIT
gdbus wait --session --timeout 12 org.a5os.TestDesktop
gnome-extensions list --active
wpctl set-volume @DEFAULT_AUDIO_SINK@ 0.64
python3 tests/controls/services.py idle &
gdbus wait --session --timeout 5 org.a5os.TestSession
PYTHONDONTWRITEBYTECODE=1 PYTHONPATH="$PWD/lumen/tests/gnome" python3 tests/controls/session.py
mkdir -p dist/controls
cp "$HOME"/*.png "$HOME/shell.log" dist/controls
if grep -E 'JS ERROR|controls@a5os/|could not attach|^POWER request' "$HOME/shell.log"; then exit 1; fi
SESSION
