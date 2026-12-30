#!/usr/bin/env bash
# End private A5OS sessions while windows are open, as signing out does. GNOME
# Shell must exit cleanly. Without system@a5os it crashes almost every time.
# Usage: bash tests/shell/exit.sh [COUNT]
set -euo pipefail
cd "$(dirname "$0")/../.."
tmp=$(mktemp -d)
# Helpers of the private session can still write while it ends.
trap 'rm -rf -- "$tmp" 2>/dev/null || { sleep 2; rm -rf -- "$tmp"; }' EXIT
mkdir -p "$tmp"/{home,config,cache,data,state,schemas} "$tmp/share/gnome-shell/modes"
usr=$PWD/packages/a5os-desktop/usr/share
ln -s "$usr/gnome-shell/extensions" "$tmp/share/gnome-shell/extensions"
cp /usr/share/glib-2.0/schemas/*.xml "$tmp/schemas/"
# A computer that already runs A5OS has older copies of these.
cp "$usr/glib-2.0/schemas/"*.xml "$tmp/schemas/"
glib-compile-schemas "$tmp/schemas"
jq '.enabledExtensions = ["overview@a5os", "system@a5os"]' packages/a5os-session/a5os.json >"$tmp/share/gnome-shell/modes/a5os.json"
cat >"$tmp/windows.py" <<'PY'
import gi
gi.require_version('Gtk', '4.0')
from gi.repository import Gio, Gtk

app = Gtk.Application(application_id='org.a5os.ExitTest')
waiting = set()


def drawn(widget, clock):
    # The compositor has answered the first frame, so the window is on screen.
    if clock.get_frame_counter() < 2:
        return True
    waiting.discard(widget)
    if not waiting:
        Gio.bus_own_name(Gio.BusType.SESSION, 'org.a5os.ExitTest.Shown', 0, None, None, None)
    return False


def activate(app):
    for number in range(3):
        window = Gtk.ApplicationWindow(application=app, title=f'Window {number}')
        waiting.add(window)
        window.add_tick_callback(drawn)
        window.present()


app.connect('activate', activate)
app.run([])
PY
for run in $(seq "${1:-3}"); do
    rm -rf -- "$tmp/run"
    mkdir -m700 "$tmp/run"
    env -i HOME="$tmp/home" PATH=/usr/bin:/bin LANG=C.UTF-8 XDG_RUNTIME_DIR="$tmp/run" XDG_CONFIG_HOME="$tmp/config" \
        XDG_CACHE_HOME="$tmp/cache" XDG_DATA_HOME="$tmp/data" XDG_STATE_HOME="$tmp/state" XDG_DATA_DIRS="$tmp/share:/usr/share" \
        GSETTINGS_SCHEMA_DIR="$tmp/schemas" GSETTINGS_BACKEND=memory GIO_USE_VFS=local XDG_SESSION_TYPE=wayland \
        XDG_CURRENT_DESKTOP=A5OS:GNOME LIBGL_ALWAYS_SOFTWARE=1 WAYLAND_DISPLAY=a5os-exit-test \
        timeout 70 dbus-run-session -- bash -eu -s -- "$tmp" >"$tmp/log" 2>&1 <<'SESSION' || true
export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
gnome-shell --mode=a5os --headless --no-x11 --virtual-monitor 1280x720@60 --wayland-display="$WAYLAND_DISPLAY" &
shell=$!
gdbus wait --session --timeout 25 org.gnome.Shell
GDK_BACKEND=wayland GSK_RENDERER=cairo GTK_A11Y=none /usr/bin/python3 "$1/windows.py" &
gdbus wait --session --timeout 25 org.a5os.ExitTest.Shown
sleep 1
kill -TERM "$shell"
status=0
wait "$shell" || status=$?
echo "EXIT STATUS $status"
SESSION
    if ! grep -Fxq 'EXIT STATUS 0' "$tmp/log" || grep -q "shell_global_get: assertion" "$tmp/log"; then
        grep -E 'EXIT STATUS|assertion|Segmentation|system@a5os' "$tmp/log" >&2 || tail -30 "$tmp/log" >&2
        echo "GNOME Shell did not exit cleanly in run $run" >&2
        exit 1
    fi
done
echo "GNOME Shell exited cleanly ${1:-3} times with open windows."
