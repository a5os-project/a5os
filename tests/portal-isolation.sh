#!/usr/bin/env bash
# A second test bus must leave a running Wayland desktop's document portal intact.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
cleanup() {
    # Bus-activated services can still be releasing their FUSE mounts.
    for mount in "$tmp/run/doc" "$tmp/run/gvfs"; do
        if mountpoint -q "$mount"; then fusermount3 -uqz "$mount" || true; fi
    done
    rm -rf --one-file-system -- "$tmp"
}
trap cleanup EXIT
mkdir -m700 "$tmp"/{home,run,config,data,cache,state}
if ! env -i HOME="$tmp/home" USER="$(id -un)" PATH=/usr/bin:/bin LANG=C.UTF-8 \
    XDG_RUNTIME_DIR="$tmp/run" XDG_CONFIG_HOME="$tmp/config" XDG_DATA_HOME="$tmp/data" \
    XDG_CACHE_HOME="$tmp/cache" XDG_STATE_HOME="$tmp/state" GSETTINGS_BACKEND=memory \
    XDG_CURRENT_DESKTOP=GNOME XDG_SESSION_TYPE=wayland WAYLAND_DISPLAY=test-portal \
    LIBGL_ALWAYS_SOFTWARE=1 timeout 90 dbus-run-session -- bash -eu >"$tmp/session.log" 2>&1 <<'SESSION'
export DBUS_SYSTEM_BUS_ADDRESS=$DBUS_SESSION_BUS_ADDRESS
dbus-update-activation-environment DBUS_SYSTEM_BUS_ADDRESS
gnome-shell --mode=user --headless --no-x11 --virtual-monitor 1024x768 --wayland-display="$WAYLAND_DISPLAY" &
shell=$!
trap 'kill "$shell" 2>/dev/null || true; wait "$shell" || true' EXIT
gdbus wait --session --timeout 20 org.gnome.Shell
python3 -I - <<'PY'
import gi
gi.require_version('Gtk', '4.0')
from gi.repository import Gdk, Gtk
assert Gdk.Display.get_default() is not None
PY
portal=(gdbus call --session --dest org.freedesktop.portal.Documents
    --object-path /org/freedesktop/portal/documents --method org.freedesktop.portal.Documents.GetMountPoint)
"${portal[@]}"
app=$XDG_RUNTIME_DIR/doc/by-app/org.a5os.PortalTest
# Hold the old mount open like an existing Flatpak. A replaced portal can
# still answer D-Bus calls even though a new app can no longer bind its path.
exec 8<"$app"
check_mount() {
    test "$app" -ef /proc/self/fd/8 || { echo 'Test replaced the desktop portal' >&2; exit 1; }
}
# Deliberately reproduce the unsafe invocation inside this disposable desktop.
dbus-run-session -- /usr/bin/python3 -I tests/icons.py
check_mount
for status in 0 42; do
    result=0
    bash tests/private-session.sh bash -eu -c '
        status=$1; shift
        "$@"
        test -d "$XDG_RUNTIME_DIR/doc/by-app/org.a5os.PortalTest"
        exit "$status"
    ' test "$status" "${portal[@]}" || result=$?
    test "$result" = "$status"
    check_mount
done
SESSION
then
    cat "$tmp/session.log" >&2
    exit 1
fi
echo 'The original document portal survived the icon and private session tests.'
