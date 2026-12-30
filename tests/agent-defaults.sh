#!/usr/bin/env bash
# No sudo, system-wide writes or existing tmux/display connections.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
usr=$PWD/packages/a5os-desktop/usr
bin=$usr/bin
shellcheck "$bin/a5os-agent" "$usr/lib/a5os/agent-chromium" tests/agent-{defaults,view,browser}.sh
systemd-analyze verify "$usr/lib/systemd/system/a5os-agent-limits.service"
systemd-analyze --user verify "$usr/lib/systemd/user/a5osagents.slice"
tmp=$(mktemp -d)
export HOME=$tmp/home XDG_RUNTIME_DIR=$tmp/run TMUX_TMPDIR=$tmp
unset TMUX DISPLAY WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS XAUTHORITY SSH_AUTH_SOCK AGENT_WORKSPACE
mkdir -m700 "$HOME" "$XDG_RUNTIME_DIR"
mux=(tmux -L a5os-check)
cleanup() {
  "${mux[@]}" kill-server 2>/dev/null || true
  if [[ -n ${pid:-} ]]; then wait "$pid" || true; fi
  if [[ -n ${sentinel:-} ]]; then kill "$sentinel" 2>/dev/null || true; fi
  rm -rf --one-file-system -- "$tmp"
}
trap cleanup EXIT
reject() {
  if "$@" >/dev/null 2>&1; then echo "Unexpected success: $*" >&2; exit 1; fi
}

check_budget() {
  local unit=$1 memory=$2 setting
  for setting in CPUWeight=10 IOWeight=10 CPUQuota=800% CPUQuotaPeriodSec=20ms "MemoryHigh=$memory"; do
    grep -Fxq "$setting" "$unit"
  done
  reject grep -q '^MemoryMax=' "$unit"
}
check_budget "$usr/lib/systemd/user/a5osagents.slice" 40%
# Rootless Podman uses an implicit slice in the account's manager.
container_policy=user.slice.d/50-a5os-containers.conf
check_budget "$usr/lib/systemd/user/$container_policy" 40%
test ! -e "$usr/lib/systemd/system/$container_policy"
printf '[Slice]\n' > "$tmp/user.slice"
SYSTEMD_UNIT_PATH="$tmp:$usr/lib/systemd/user:" systemd-analyze --user verify "$tmp/user.slice"
for name in job run start desktop attach list stop status worktree browser doctor clean guide tools screen mcp view playwright state actions sandbox; do
  [[ $(readlink "$bin/agent-$name") == a5os-agent ]]
done
reject "$bin/agent-start" '../bad'
reject "$bin/agent-stop" 'invalid*'
reject "$bin/agent-browser" 'file:///etc/hosts'
reject "$bin/agent-worktree" '-bad'
reject "$bin/agent-screen" missing screenshot
reject "$bin/agent-screen" '../bad' click 50 50
reject "$bin/agent-view" check --public
reject "$bin/agent-tools" install codex latest
reject "$bin/agent-tools" install unrelated 1.0.0
reject "$bin/agent-playwright" does-not-exist.py
"$bin/agent-guide" | grep 'agent-screen'
mkdir -p "$tmp/fake"
cat > "$tmp/fake/npm" <<'STUB'
#!/usr/bin/env bash
printf '%s\n' "$@"
STUB
chmod +x "$tmp/fake/npm"
ln -s npm "$tmp/fake/cargo"
ln -s npm "$tmp/fake/systemctl"
# Query the packaged launcher without connecting to the user's service manager.
PATH="$tmp/fake:/usr/bin:/bin" bash "$bin/agent-status" > "$tmp/status"
for field in CPUQuotaPerSecUSec EffectiveMemoryHigh MemorySwapCurrent CPUWeight IOWeight; do
  grep -Fxq "$field" "$tmp/status"
done
PATH="$tmp/fake:/usr/bin:/bin" "$bin/agent-tools" install fnm 1.39.0 > "$tmp/install"
grep -Fx '=1.39.0' "$tmp/install"
PATH="$tmp/fake:/usr/bin:/bin" "$bin/agent-tools" install opencode 1.2.3 > "$tmp/install"
grep -Fx "$HOME/.local/share/a5os/agent-tools" "$tmp/install"
grep -Fx 'opencode-ai@1.2.3' "$tmp/install"
# shellcheck disable=SC2016
DISPLAY=:99 WAYLAND_DISPLAY=wayland-0 "$bin/agent-job" bash -c \
  '[[ ! -v DISPLAY && ! -v WAYLAND_DISPLAY && $1 == "\$HOME" ]]' test '$HOME'
python3 -I - "$usr/share/a5os/agent-limits.py" "$tmp/sys" <<'PY'
from pathlib import Path
import runpy
import sys
limits = runpy.run_path(sys.argv[1])
root = Path(sys.argv[2])
for initial in (1, 2000000):
    for key in limits['FLOORS']:
        path = root / key
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(str(initial))
    limits['apply_minimums'](root)
    for key, floor in limits['FLOORS'].items():
        assert int((root / key).read_text()) == max(initial, floor)
# Swapping is tuned for compressed memory only, and not over someone's own value.
zram, disk = '/dev/zram0 partition 8 0 100\n', '/swapfile file 8 0 -2\n'
for swaps, before, after in ((zram, (60, 3), (150, 0)), (zram, (10, 2), (10, 2)), (zram + disk, (60, 3), (60, 3)), ('', (60, 3), (60, 3))):
    paths = [root / 'sys' / key for key in limits['ZRAM']]
    (root / 'swaps').write_text('Filename Type Size Used Priority\n' + swaps)
    for path, value in zip(paths, before):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(str(value))
    limits['tune_zram'](root)
    assert tuple(int(path.read_text()) for path in paths) == after, swaps
PY
grep -Fxq systemd-zram-generator installer/image/desktop.packages
# systemd takes MemorySwapMax=N% of the memory, not of the swap. Both groups together
# must leave the desktop a fifth of the memory's size on any computer.
python3 -I - "$usr" <<'PY'
from pathlib import Path
import re
import sys
usr = Path(sys.argv[1])
size = re.search(r'^zram-size = (.+)$', (usr / 'share/a5os/zram.conf').read_text(), re.M)[1]
units = [usr / 'lib/systemd/user' / name for name in ('a5osagents.slice', 'user.slice.d/50-a5os-containers.conf')]
shares = [int(re.search(r'^MemorySwapMax=(\d+)%$', unit.read_text(), re.M)[1]) for unit in units]
for gigabytes in (2, 4, 8, 12, 16, 24, 32, 48, 64, 128):
    ram = gigabytes * 1024
    swap = eval(size, {'__builtins__': {}, 'min': min, 'max': max, 'ram': ram})
    limits = sum(ram * share // 100 for share in shares)
    assert ram / 2 <= swap <= ram, f'{gigabytes} GB: {swap} MB of swap'
    assert swap - limits >= ram / 5, f'{gigabytes} GB: {swap} MB of swap, {limits} MB for agents and containers'
PY
cd "$tmp"
git init -q -b main demo
cd demo
git -c user.name=Fixture -c user.email=agent@example.invalid commit -qm fixture --allow-empty
touch untracked
tree=$("$bin/agent-worktree" one)
test "$(git -C "$tree" branch --show-current)" = agent/one
test ! -e "$tree/untracked"
reject "$bin/agent-worktree" one
"$bin/agent-clean"
test -e untracked
git worktree remove "$tree"
# Stand in for the login session's document portal and accessibility socket.
mkdir -p "$XDG_RUNTIME_DIR"/{doc,at-spi}
touch "$XDG_RUNTIME_DIR/doc/sentinel"
python3 -I - "$XDG_RUNTIME_DIR/at-spi/bus" <<'PY' &
import socket
import sys
server = socket.socket(socket.AF_UNIX)
server.bind(sys.argv[1])
server.listen()
while True:
    server.accept()[0].sendall(b'login')
PY
sentinel=$!
# Exercise the exact server payload with its own X server and user bus.
serve() {
  local i
  mkdir -m700 "$tmp/$1"
  RUNTIME_DIRECTORY=$tmp/$1 "$bin/a5os-agent" server check "$1" >"$tmp/session.log" 2>&1 &
  pid=$!
  for ((i=0; i<100; i++)); do
    if ! kill -0 "$pid"; then cat "$tmp/session.log"; exit 1; fi
    if "${mux[@]}" has-session -t work 2>/dev/null; then return; fi
    sleep .1
  done
  exit 1
}
# Start the services that once replaced the login session's own, then change a
# setting while an app is running. dconf signals through the runtime directory.
check_services() {
  local i
  cat > "$tmp/services.py" <<'PY'
from pathlib import Path
import os
import subprocess
import sys
from gi.repository import Gio, GLib
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
def call(name, path, interface, method):
    return bus.call_sync(name, path, interface, method, None, None, 0, 10000, None).unpack()[0]
private = os.environ['RUNTIME_DIRECTORY']
mount = bytes(call('org.freedesktop.portal.Documents', '/org/freedesktop/portal/documents',
                   'org.freedesktop.portal.Documents', 'GetMountPoint')).rstrip(b'\0').decode()
assert mount == private + '/doc' and os.path.ismount(mount), mount
address = call('org.a11y.Bus', '/org/a11y/bus', 'org.a11y.Bus', 'GetAddress')
assert private + '/at-spi/' in address, address
assert Path(os.environ['XDG_RUNTIME_DIR'], 'doc/sentinel').exists()
prefs = Gio.Settings.new('org.gnome.desktop.interface')
loop = GLib.MainLoop()
prefs.connect('changed::cursor-size', lambda *_: loop.quit())
GLib.timeout_add_seconds(5, loop.quit)
prefs.get_int('cursor-size')
subprocess.run(['gsettings', 'set', 'org.gnome.desktop.interface', 'cursor-size', '52'], check=True)
loop.run()
assert prefs.get_int('cursor-size') == 52, prefs.get_int('cursor-size')
Path(sys.argv[1]).touch()
PY
  "${mux[@]}" send-keys -t work "python3 -I '$tmp/services.py' '$tmp/services-ok'" Enter
  for ((i=0; i<150; i++)); do
    if [[ -e $tmp/services-ok ]]; then break; fi
    sleep .1
  done
  if [[ ! -e $tmp/services-ok ]]; then "${mux[@]}" capture-pane -pt work >&2; exit 1; fi
  rm "$tmp/services-ok"
}
login_untouched() {
  test -e "$XDG_RUNTIME_DIR/doc/sentinel"
  python3 -I - "$XDG_RUNTIME_DIR/at-spi/bus" <<'PY'
import socket
import sys
client = socket.socket(socket.AF_UNIX)
client.connect(sys.argv[1])
assert client.recv(5) == b'login'
PY
}
stop_check() {
  "${mux[@]}" kill-server
  wait "$pid"
  unset pid
}
serve start
check_services
login_untouched
stop_check
login_untouched
serve desktop
# The window manager is ready before the desktop says so.
screen_id=$("${mux[@]}" show-environment -g A5OS_SCREEN)
screen_id=${screen_id#*=check}
DISPLAY=:$(cut -d: -f2 <<< "$screen_id") XAUTHORITY=$(cut -d: -f3 <<< "$screen_id") \
  xprop -root _NET_SUPPORTING_WM_CHECK | grep -q 'window id'
check_services
login_untouched
# shellcheck disable=SC2016
"${mux[@]}" send-keys -t work 'xdotool getdisplaygeometry > "$HOME/geometry"' Enter
for ((i=0; i<100; i++)); do
  if [[ -s $HOME/geometry ]]; then break; fi
  sleep .1
done
grep -qx '1920 1080' "$HOME/geometry"
screen=("$bin/agent-screen" check)
DISPLAY=:0 WAYLAND_DISPLAY=wayland-0 "${screen[@]}" info | grep -Fx '1920 1080'
reject "${screen[@]}" open file:///etc/hosts
reject "${screen[@]}" click 4 -9
reject "${screen[@]}" scroll 1 1 4 1000
reject "${screen[@]}" key 'Return exec'
reject "${screen[@]}" launch
reject "${screen[@]}" crop 0 0 0 10
reject "${screen[@]}" focus '1 2'
# Desktop state, executable names and literal arguments must survive tmux.
cat > "$tmp/check-app" <<'APP'
#!/bin/bash
set -eu
[[ $XDG_STATE_HOME == "$HOME/Agents/workspaces/check/state" ]]
[[ $HISTFILE == "$XDG_STATE_HOME/bash_history" && $TMPDIR == "$XDG_CACHE_HOME/tmp" ]]
[[ $1 == '$(touch injected)' && $2 == 'two words' ]]
command -v fd bat python > "$HOME/aliases"
exec xmessage -title 'Agent test window' -default Done -buttons 'Done:0' 'Private desktop'
APP
chmod +x "$tmp/check-app"
# shellcheck disable=SC2016
launched=$("${screen[@]}" launch "$tmp/check-app" '$(touch injected)' 'two words')
for ((i=0; i<50; i++)); do
    if "${screen[@]}" windows | grep -Fx 'Agent test window'; then break; fi
    sleep .1
done
"${screen[@]}" windows | grep -Fx 'Agent test window'
kill -0 "$launched"
test ! -e injected
test "$(wc -l < "$HOME/aliases")" -eq 3
"${screen[@]}" move 10 20
"${screen[@]}" drag 10 20 30 40
"${screen[@]}" click 100 200
"${screen[@]}" scroll 100 200 5 1
"${screen[@]}" type 'test words'
"${screen[@]}" key Tab
shot=$("${screen[@]}" screenshot)
test "$(magick identify -format '%wx%h' "$shot")" = 1920x1080
test "$(stat -c '%a' "$shot")" = 600
"${screen[@]}" crop 100 50 300 200 > "$tmp/crop.png"
test "$(magick identify -format '%wx%h' "$tmp/crop.png")" = 300x200
place=$("${screen[@]}" places | grep 'Agent test window$')
"${screen[@]}" focus "${place%% *}"
# A program on the private desktop registers for accessibility by itself, and
# its window is where the X server says it is.
"${screen[@]}" launch python3 -I -c '
import gi
gi.require_version("Gtk", "4.0")
from gi.repository import Gtk
app = Gtk.Application(application_id="org.a5os.Fixture")
app.connect("activate", lambda app: Gtk.ApplicationWindow(
    application=app, title="Accessible window", default_width=320, default_height=240).present())
app.run([])
' >/dev/null
mapfile -t bus < <("${screen[@]}" bus)
test "${bus[1]}" = "$tmp/desktop/control"
python3 -I - "${bus[0]}" <<'PY'
import sys
import time
from gi.repository import Gio
flags = Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION
def connect(address):
    return Gio.DBusConnection.new_for_address_sync(address, flags, None, None)
address = connect(sys.argv[1]).call_sync('org.a11y.Bus', '/org/a11y/bus', 'org.a11y.Bus', 'GetAddress',
                                         None, None, 0, 5000, None).unpack()[0]
bus = connect(address)
def children(name, path):
    return bus.call_sync(name, path, 'org.a11y.atspi.Accessible', 'GetChildren', None, None, 0, 5000, None).unpack()[0]
for _ in range(100):
    apps = children('org.a11y.atspi.Registry', '/org/a11y/atspi/accessible/root')
    if any(children(*app) for app in apps):
        break
    time.sleep(.1)
else:
    raise AssertionError('No window registered for accessibility')
PY
"${screen[@]}" places | grep -E '^[0-9]+ [1-9][0-9]* [0-9]+ [0-9]+ 320 240 Accessible window$'
# A person who takes control blocks input, but not looking.
flock "${bus[1]}" sleep 20 &
holder=$!
for ((i=0; i<50; i++)); do
  if ! flock -sn "${bus[1]}" true; then break; fi
  sleep .1
done
for action in 'click 1 1' 'move 1 1' 'drag 1 1 2 2' 'scroll 1 1 5 1' 'key a' 'type a' "focus ${place%% *}"; do
  read -ra words <<< "$action"
  if "${screen[@]}" "${words[@]}" 2> "$tmp/held"; then echo "Input was not blocked: $action" >&2; exit 1; fi
  grep -q 'A person is controlling this desktop' "$tmp/held"
done
"${screen[@]}" screenshot >/dev/null
pkill -P "$holder"
wait "$holder" || true
"${screen[@]}" move 1 1
if command -v X0tigervnc >/dev/null && command -v xtigervncviewer >/dev/null; then
    xvfb-run -a -s '-screen 0 1920x1080x24 -nolisten tcp' dbus-run-session -- \
        timeout 25 bash "$root/tests/agent-view.sh" "$bin"
fi
# The caller's display must never be used after the private screen disappears.
"${mux[@]}" set-environment -gu A5OS_SCREEN
reject "${screen[@]}" screenshot
stop_check
login_untouched
echo 'Agent defaults passed.'
