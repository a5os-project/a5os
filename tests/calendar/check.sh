#!/usr/bin/env bash
# Run with MONITOR=800x600 for the narrow layout. An optional output
# directory retains the synthetic session screenshots after cleanup.
set -euo pipefail
cd "$(dirname "$0")/../.."
tmp=$(mktemp -d)
# GVFS can finish writing metadata just after the private bus closes.
trap 'rm -rf -- "$tmp" 2>/dev/null || { sleep .5; rm -rf -- "$tmp"; }' EXIT
share=$tmp/share
extensions=$share/gnome-shell/extensions
mkdir -p "$extensions" "$share/gnome-shell/modes" "$tmp"/{home/Desktop,data,run,config,cache,state}
chmod 700 "$tmp/run"
desktop=packages/a5os-desktop/usr/share
display-manager/packaging/session --date-menu "$tmp/dateMenu.js"
cp -R "$desktop/gnome-shell/extensions/"{panel,controls,calendar}@a5os "$extensions"
glib-compile-schemas --strict "$extensions/panel@a5os/schemas"
schemas="$extensions/controls@a5os/schemas"
mkdir -p "$schemas"
cp "$desktop/glib-2.0/schemas/org.a5os.controls.gschema.xml" "$schemas/"
glib-compile-schemas --strict "$schemas"
cp -R "$desktop/icons" "$share"
/usr/bin/python3 -I packages/a5os-desktop/icons/build.py "$share/icons/A5OS"
# Evolution Data Server reads only this disposable local calendar.
mkdir -p "$tmp/data/evolution/calendar/system"
today=$(date +%Y%m%d)
cat > "$tmp/data/evolution/calendar/system/calendar.ics" <<CALENDAR
BEGIN:VCALENDAR
VERSION:2.0
PRODID:-//A5OS//Calendar test//EN
BEGIN:VEVENT
UID:design-review@local
DTSTAMP:${today}T090000Z
DTSTART:${today}T140000
DTEND:${today}T144500
SUMMARY:Design review
END:VEVENT
END:VCALENDAR
CALENDAR
cp -R tests/calendar/observer "$extensions/calendar-test@local"
cp -R tests/shell/start@local "$extensions/"
cp -R lumen/extension "$extensions/lumen@local"
cp packages/a5os-desktop/usr/share/gnome-shell/extensions/overview@a5os/start.js "$extensions/start@local/"
cp "$desktop/backgrounds/a5os/horizon-dusk.jpg" "$tmp/home/dusk.jpg"
cp "$desktop/backgrounds/a5os/horizon-day.jpg" "$tmp/home/day.jpg"
python3 -I - "$share/gnome-shell/modes/a5os.json" <<'PY'
import json, sys
mode = json.load(open('packages/a5os-session/a5os.json'))
mode['enabledExtensions'] = ["start@local", "panel@a5os", "controls@a5os", "calendar@a5os", "lumen@local"]
json.dump(mode, open(sys.argv[1], 'w'))
PY
if ! env -i FONTCONFIG_FILE="$PWD/tests/fonts.conf" HOME="$tmp/home" USER="$(id -un)" PATH=/usr/bin:/bin LANG=C.UTF-8 \
  XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" XDG_RUNTIME_DIR="$tmp/run" \
  XDG_STATE_HOME="$tmp/state" XDG_DATA_HOME="$tmp/data" XDG_CURRENT_DESKTOP=A5OS:GNOME \
  XDG_DATA_DIRS="$share:/usr/share/a5os:/usr/share/gnome:/usr/share" \
  XDG_SESSION_TYPE=wayland GSETTINGS_BACKEND=keyfile WAYLAND_DISPLAY=a5os-calendar-test \
  LIBGL_ALWAYS_SOFTWARE=1 monitor="${MONITOR:-1280x800}" timeout 120s dbus-run-session -- bash -eu -o pipefail >"$tmp/session.log" 2>&1 <<'SH'
export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
dbus-update-activation-environment DBUS_SYSTEM_BUS_ADDRESS
gsettings set org.gnome.shell enabled-extensions "['calendar-test@local']"
gsettings set org.gnome.desktop.interface color-scheme prefer-dark
gsettings set org.gnome.desktop.interface font-name 'Geist 11'
gsettings set org.gnome.desktop.interface clock-show-weekday true
gsettings set org.gnome.desktop.interface font-rendering manual
gsettings set org.gnome.desktop.interface font-antialiasing grayscale
gsettings set org.gnome.desktop.interface font-hinting none
gsettings set org.gnome.desktop.interface enable-hot-corners false
gsettings set org.gnome.desktop.interface icon-theme A5OS
gsettings set org.gnome.desktop.wm.preferences num-workspaces 5
gsettings set org.gnome.mutter dynamic-workspaces false
gsettings set org.gnome.desktop.interface accent-color orange
gsettings set org.gnome.desktop.background picture-uri "file://$HOME/day.jpg"
gsettings set org.gnome.desktop.background picture-uri-dark "file://$HOME/dusk.jpg"
G_RESOURCE_OVERLAYS="/org/gnome/shell/ui/dateMenu.js=$HOME/../dateMenu.js" \
  gnome-shell --mode=a5os --force-animations --headless --no-x11 --virtual-monitor "${monitor}@60" --wayland-display="$WAYLAND_DISPLAY" &
shellpid=$!
trap 'kill "$shellpid" 2>/dev/null || true; wait "$shellpid" || true' EXIT
gdbus wait --session --timeout 35 org.a5os.CalendarTest
probe() {
    gdbus call --session --dest org.a5os.CalendarTest --object-path /org/a5os/CalendarTest \
      --method "org.a5os.CalendarTest.$1" "$2"
}
probe Run start
sleep 1.2
probe Run seed
sleep 1.2
probe Capture center
for step in light contrast dark group dismiss collapse fold expand action snooze quiet toggle silence critical dismiss-banner \
  reopen keys close shortcut focus first-message tab right back advance leave return reenter invoke \
  stack open-stack close-stack clear empty open-empty empty-contrast empty-normal late \
  arrived scroll bottom clear-all empty-quiet private lock unlock disable restore enable verify normal; do
    echo "$step"
    probe Run "$step"
    sleep 0.5
    case "$step" in
        light|contrast|group|fold|expand|toggle|critical|right|clear|open-empty|empty-contrast|arrived|bottom) probe Capture "$step" ;;
    esac
done
probe Run launch
sleep .5
gdbus wait --session --timeout 10 org.gnome.Calendar
sleep 2
probe Run calendar
probe Capture calendar
SH
then
  grep -Ei 'JS ERROR|Gjs-|CRITICAL|calendar@|calendar-test|Error:|CalendarTest|^[-a-z]+$' "$tmp/session.log" >&2 || true
  tail -12 "$tmp/session.log" >&2
  exit 1
fi
# The private bus intentionally has no login manager.
if grep -E 'gnome-shell:.*(Gjs-(WARNING|CRITICAL)|Clutter-CRITICAL|GNOME Shell-CRITICAL|CRITICAL .*cogl_texture)|JS ERROR|Extension calendar@a5os:' "$tmp/session.log" |
    grep -vF 'The name org.freedesktop.login1 was not provided by any .service files' >&2; then
    exit 1
fi
# The two halves of the symbolic Start icon share the foreground even
# with a saturated accent on the workspace indicator.
python3 -I - "$tmp/home/center.png" "$tmp/home/light.png" <<'PY'
from PIL import Image
import sys
for path in sys.argv[1:]:
    with Image.open(path) as image:
        for x in (13, 26):
            mark = image.crop((x, 5, x + 9, 19)).convert('RGB')
            assert sum(count for count, rgb in mark.getcolors() if min(rgb) >= 245) >= 8, path
PY
if [[ -n ${1:-} ]]; then
    mkdir -p "$1"
    cp "$tmp"/home/*.png "$1/"
fi
echo "Floating notifications, scrolling, keyboard and pointer actions, DND, restoration and Calendar launch verified."
