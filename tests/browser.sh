#!/usr/bin/env bash
# Links, HTML files and the shortcut with and without a browser, on a private
# GNOME display. Run as root in a disposable container, which gets the files at
# their installed paths: tests/debian/run --root bash tests/browser.sh [OUTPUT]
set -euo pipefail
[[ -e /run/.containerenv && $EUID == 0 ]] || { echo 'Run this in a disposable container.' >&2; exit 1; }
cd "$(dirname "$0")/.."
shots=${1:-}
cp -R packages/a5os-desktop/usr/share/{a5os,applications,backgrounds,icons,themes} /usr/share/
cp packages/a5os-desktop/usr/share/glib-2.0/schemas/{90_a5os.gschema.override,org.a5os.{dock,shortcuts}.gschema.xml} /usr/share/glib-2.0/schemas/
/usr/bin/python3 -I packages/a5os-desktop/icons/build.py /usr/share/icons/A5OS >/dev/null
glib-compile-schemas /usr/share/glib-2.0/schemas 2>/dev/null
extensions=/usr/share/gnome-shell/extensions
mkdir -p "$extensions" /usr/share/gnome-shell/modes
cp -R packages/a5os-desktop"$extensions"/shortcuts@a5os tests/shell/start@local "$extensions/"
cp packages/a5os-desktop"$extensions"/overview@a5os/start.js "$extensions/start@local/"
jq '.enabledExtensions = ["start@local", "shortcuts@a5os"]' packages/a5os-session/a5os.json >/usr/share/gnome-shell/modes/a5os.json
# A private checkout has files that only its owner can read.
chmod -R a+rX "$extensions" /usr/share/{a5os,applications,backgrounds,icons,themes,glib-2.0/schemas,gnome-shell/modes}
install -Dm644 -t /usr/local/share/browser-test tests/browser.py lumen/tests/gnome/*.py
install -m755 tests/flatpak-fixture /usr/bin/flatpak
# Debian's desktop brings a browser. The A5OS image has none.
grep -l '^Categories=.*WebBrowser' /usr/share/applications/*.desktop | grep -v org.chromium.Chromium | xargs -r rm --
mkdir -p /var/lib/flatpak/exports/share/applications
chown -R mira /var/lib/flatpak
install -d -o mira -m700 /tmp/session /tmp/session/{home,run}
if ! runuser -u mira -- env -i HOME=/tmp/session/home USER=mira PATH=/usr/bin:/bin LANG=C.UTF-8 \
    XDG_RUNTIME_DIR=/tmp/session/run XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=A5OS:GNOME \
    XDG_DATA_DIRS=/usr/share/a5os:/var/lib/flatpak/exports/share:/usr/local/share:/usr/share \
    A5OS_FIXTURE_LOG=/tmp/session/opened GSETTINGS_BACKEND=keyfile LIBGL_ALWAYS_SOFTWARE=1 GSK_RENDERER=cairo \
    WAYLAND_DISPLAY=lumen-test PYTHONDONTWRITEBYTECODE=1 PYTHONPATH=/usr/local/share/browser-test \
    timeout 90 env --chdir=/ dbus-run-session -- bash -eu >/tmp/session/log 2>&1 <<'SESSION'
# No access to the container's system services from Shell.
export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
dbus-update-activation-environment --all
gnome-shell --mode=a5os --unsafe-mode --headless --no-x11 --virtual-monitor 1280x800@60 --wayland-display lumen-test &
shell=$!
trap 'kill "$shell" 2>/dev/null || true; wait "$shell" || true' EXIT
gdbus wait --session --timeout 20 org.gnome.Shell
/usr/bin/python3 /usr/local/share/browser-test/browser.py
SESSION
then
    grep -v 'GLib-GIO\|libEGL' /tmp/session/log | tail -40 >&2
    exit 1
fi
if grep 'JS ERROR' /tmp/session/log >&2; then exit 1; fi
if [[ -n $shots ]]; then cp /tmp/session/home/*.png "$shots/"; fi
grep '^PASS' /tmp/session/log
