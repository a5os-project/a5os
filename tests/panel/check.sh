#!/usr/bin/env bash
# Optional argument retains the single-monitor, mixed-scale and restored views.
set -euo pipefail
cd "$(dirname "$0")/../.."
out=${1:-}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
share="$tmp/share"
mkdir -p "$tmp"/{home/Desktop,run,config,cache,data,state} "$share"/gnome-shell/{extensions,modes}
chmod 700 "$tmp/run"
cp -R packages/a5os-desktop/usr/share/gnome-shell/extensions/panel@a5os "$share/gnome-shell/extensions/"
glib-compile-schemas --strict "$share/gnome-shell/extensions/panel@a5os/schemas"
mkdir -p "$share/glib-2.0/schemas"
cp packages/a5os-desktop/usr/share/glib-2.0/schemas/org.a5os.backdrop.gschema.xml "$share/glib-2.0/schemas/"
glib-compile-schemas --strict "$share/glib-2.0/schemas"
cat >"$tmp/clients" <<'SH'
#!/bin/sh
case "$1" in
    --camera-clients) echo '["Studio"]' ;;
    --microphone-clients) echo '[]' ;;
esac
SH
chmod +x "$tmp/clients"
sed -i "s|/usr/lib/a5os/tray|$tmp/clients|" "$share/gnome-shell/extensions/panel@a5os/privacy.js"
cp -R packages/a5os-desktop/usr/share/icons "$share/"
/usr/bin/python3 -I packages/a5os-desktop/icons/build.py "$share/icons/A5OS"
cp -R tests/panel/observer "$share/gnome-shell/extensions/panel-test@local"
cp -R tests/shell/start@local "$share/gnome-shell/extensions/"
cp packages/a5os-desktop/usr/share/gnome-shell/extensions/overview@a5os/start.js "$share/gnome-shell/extensions/start@local/"
jq '.enabledExtensions = ["start@local", "panel@a5os"]' packages/a5os-session/a5os.json >"$share/gnome-shell/modes/a5os.json"
cp packages/a5os-desktop/usr/share/backgrounds/a5os/horizon-dusk.jpg "$tmp/home/dusk.jpg"
# Only the center 96 pixels of this wide image are visible at 1440x900.
# The bright third row comes under the panel when text gets larger.
python3 -I - "$tmp/home/wide.png" <<'PY'
from PIL import Image
import sys
image = Image.new("RGB", (160, 60), "white")
image.paste("black", (20, 0, 140, 2))
image.save(sys.argv[1])
PY
failed=0
env -i FONTCONFIG_FILE="$PWD/tests/fonts.conf" HOME="$tmp/home" USER="$(id -un)" PATH=/usr/bin:/bin LANG=C.UTF-8 \
    XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" XDG_RUNTIME_DIR="$tmp/run" \
    XDG_STATE_HOME="$tmp/state" XDG_DATA_HOME="$tmp/data" XDG_CURRENT_DESKTOP=A5OS:GNOME \
    XDG_DATA_DIRS="$share:/usr/share/a5os:/usr/share/gnome:/usr/share" \
    XDG_SESSION_TYPE=wayland GSETTINGS_BACKEND=keyfile WAYLAND_DISPLAY=a5os-panel-test \
    LIBGL_ALWAYS_SOFTWARE=1 timeout 70s dbus-run-session -- bash -eu -o pipefail >"$tmp/session.log" 2>&1 <<'SH' || failed=1
export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS" AT_SPI_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
dbus-update-activation-environment AT_SPI_BUS_ADDRESS DBUS_SYSTEM_BUS_ADDRESS
/usr/libexec/at-spi2-registryd &
registry=$!
gsettings set org.gnome.shell enabled-extensions "['panel-test@local']"
gsettings set org.gnome.desktop.wm.preferences num-workspaces 5
gsettings set org.gnome.mutter dynamic-workspaces false
gsettings set org.gnome.desktop.interface enable-animations true
gsettings set org.gnome.desktop.interface icon-theme A5OS
gsettings set org.gnome.desktop.interface font-name 'Geist 11'
gsettings set org.gnome.desktop.interface font-rendering manual
gsettings set org.gnome.desktop.interface font-antialiasing grayscale
gsettings set org.gnome.desktop.interface font-hinting none
gsettings set org.gnome.desktop.interface clock-show-weekday true
gsettings set org.gnome.desktop.interface color-scheme prefer-dark
gsettings set org.gnome.desktop.interface accent-color orange
gsettings set org.gnome.desktop.background picture-uri-dark "file://$HOME/dusk.jpg"
gsettings set org.gnome.desktop.background picture-uri "file://$HOME/dusk.jpg"
gnome-shell --mode=a5os --force-animations --headless --no-x11 \
    --virtual-monitor 1440x900@60 --virtual-monitor 1600x1200@60 --wayland-display="$WAYLAND_DISPLAY" &
shellpid=$!
trap 'kill "$shellpid" "$registry" 2>/dev/null || true; wait "$shellpid" || true' EXIT
gdbus wait --session --timeout 15 org.gnome.Shell
gdbus wait --session --timeout 52 org.a5os.PanelTest.Done
SH
if [[ $failed == 1 ]] || ! grep -q '^PANEL PASS' "$tmp/session.log" ||
    grep -Eq 'panel@a5os.*Error|/panel@a5os/extension.js' "$tmp/session.log"; then
  grep -E 'panel@|panel-test@|PANEL|JS ERROR|Error:|TypeError' "$tmp/session.log" >&2 ||
    tail -30 "$tmp/session.log" >&2
  exit 1
fi
grep -E 'CRITICAL|JS (ERROR|WARNING)|panel@|panel-test@' "$tmp/session.log" | head -15 || :
# Compare the 24px bar away from the clock, which can tick between frames.
python3 -I - "$tmp/home" <<'PYTHON'
from pathlib import Path
import sys
from PIL import Image, ImageChops

def changes(before, after, left):
    def bar(name):
        with Image.open(Path(sys.argv[1]) / f'{name}.png') as image:
            return image.crop((left, 0, 1200, 24)).convert('RGB')
    return ImageChops.difference(bar(before), bar(after))

# Allow a faint window shadow at the bottom edge.
assert max(high for _, high in changes('focused', 'near-panel', 400).getextrema()) <= 3, 'window tinted panel'
assert changes('occupied', 'hover', 80).getbbox() is None, 'hover changed the rest of the panel'
PYTHON
grep '^PANEL' "$tmp/session.log"
if [[ -n $out ]]; then
  mkdir -p "$out"
  cp "$tmp/home/"*.png "$out/"
fi
