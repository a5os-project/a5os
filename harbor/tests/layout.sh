#!/usr/bin/env bash
# Verify layout selection through the accessibility tree of a private X server.
set -euo pipefail
unset DISPLAY WAYLAND_DISPLAY XAUTHORITY SESSION_MANAGER DBUS_SESSION_BUS_ADDRESS AT_SPI_BUS_ADDRESS
binary=$(realpath "${1:-target/debug/harbor}")
root=$(mktemp -d)
trap 'rm -rf -- "$root"' EXIT
mkdir -m700 "$root"/{home,run,config,data,cache,state}
mkdir "$root/home/Documents"
echo fixture > "$root/home/Documents/Beacon.txt"
echo wave > "$root/home/Documents/Waves.txt"
env -i HARBOR_DISABLE_TAILSCALE=1 HOME="$root/home" USER="$(id -un)" PATH=/usr/bin:/bin LANG=C.UTF-8 \
    XDG_RUNTIME_DIR="$root/run" XDG_CONFIG_HOME="$root/config" XDG_DATA_HOME="$root/data" \
    XDG_CACHE_HOME="$root/cache" XDG_STATE_HOME="$root/state" GDK_BACKEND=x11 GSK_RENDERER=cairo \
    GIO_USE_VFS=local GIO_USE_VOLUME_MONITOR=unix \
    GTK_A11Y=atspi GSETTINGS_BACKEND=memory binary="$binary" shots="${HARBOR_SCREENSHOTS:-}" \
    timeout 40s xvfb-run -a -s '-screen 0 1240x840x24 -nolisten tcp' dbus-run-session -- bash -eu <<'TEST'
export AT_SPI_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
/usr/libexec/at-spi2-registryd >"$HOME/atspi.log" 2>&1 &
openbox --sm-disable >"$HOME/wm.log" 2>&1 &
"$binary" "$HOME/Documents" >"$HOME/app.log" 2>&1 &
pid=$!
trap 'kill "$pid" 2>/dev/null || true; cat "$HOME/app.log"' EXIT
xdotool search --sync --onlyvisible --name 'Documents — Files' >/dev/null
python3 - <<'PY'
import json
import os
from pathlib import Path
import subprocess
import time
import gi
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, GLib

Atspi.init()
def snap(name):
    if os.environ["shots"]:
        path = Path(os.environ["shots"])
        path.mkdir(parents=True, exist_ok=True)
        subprocess.run(["import", "-window", "root", path / (name + ".png")], check=True)

def walk(node, depth=0):
    if node is None or depth > 40:
        return
    yield node
    for i in range(node.get_child_count()):
        yield from walk(node.get_child_at_index(i), depth + 1)

def find(role, name):
    for _ in range(25):
        time.sleep(.1)
        try:
            for node in walk(Atspi.get_desktop(0)):
                if node.get_role_name() == role and node.get_name() == name:
                    return node
        except GLib.Error:
            continue
    snap("layout-failure")
    raise AssertionError((role, name))

def verify(layout):
    time.sleep(.4)
    first, second = [find("table cell", f).get_extents(Atspi.CoordType.WINDOW)
                     for f in ("Beacon.txt", "Waves.txt")]
    if layout == "List":
        assert first.x == second.x and first.y < second.y
    else:
        assert first.y == second.y and first.x < second.x

def toggle(name):
    return find("toggle button", name)

def click(node):
    assert node.do_action(0)
    time.sleep(.4)

def switch(current, target):
    click(toggle("View Options (Layout, Sort and Zoom)"))
    assert toggle(current).get_state_set().contains(Atspi.StateType.PRESSED)
    assert not toggle(target).get_state_set().contains(Atspi.StateType.PRESSED)
    snap("layout-menu-" + current.lower())
    click(toggle(target))
    verify(target)
    settings = Path(os.environ["XDG_CONFIG_HOME"]) / "harbor" / "settings.json"
    assert json.loads(settings.read_text())["list"] == (target == "List")

def key(*keys):
    subprocess.run(["xdotool", "key", "--clearmodifiers", *keys], check=True)

verify("List")
snap("layout-list")
switch("List", "Grid")
snap("layout-grid")
switch("Grid", "List")
key("ctrl+1")
verify("Grid")
key("ctrl+2")
verify("List")
key("ctrl+w")
PY
wait "$pid"
! grep -Eq 'panicked|CRITICAL' "$HOME/app.log" || exit 1
echo 'Fresh list, menu selection, grid and both keyboard shortcuts passed'
TEST
