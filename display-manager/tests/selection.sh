#!/usr/bin/env bash
# Check the installed sign-in files in a private root, with no system bus or host /etc.
set -euo pipefail
cd "$(dirname "$(realpath "$0")")"/../..
version=$(./a5os version --public)
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
(cd "$tmp" && apt-get download greetd cage kbd)
for deb in dist/a5os-{greeter,session-base}_"$version"_amd64.deb "$tmp"/*.deb; do
    dpkg-deb -x "$deb" "$tmp/root"
done
mkdir -p "$tmp/root"/{usr/share/gnome-shell/modes,dev,sys,run,proc,tmp,etc/systemd/system,var/cache/debconf}
ln -s usr/bin usr/lib usr/lib64 usr/sbin "$tmp/root/"
cp /etc/debconf.conf "$tmp/root/etc/"
printf '%s\n' 'root:x:0:0:root:/root:/bin/sh' '_greetd:x:975:975:Greeter:/var/lib/greetd:/usr/sbin/nologin' >"$tmp/root/etc/passwd"
# Fill only missing system files with references to a read-only /usr mount.
# The writable test tree and its /etc are entirely disposable.
/usr/bin/python3 -I - "$tmp/root/usr" <<'PYTHON'
from pathlib import Path
import sys


def populate(source, dest):
    for item in source.iterdir():
        target = dest / item.name
        if not target.exists() and not target.is_symlink():
            target.symlink_to(Path('/stock') / item.relative_to('/usr'))
        elif target.is_dir() and not target.is_symlink() and item.is_dir():
            populate(item, target)


populate(Path('/usr'), Path(sys.argv[1]))
PYTHON
podman run --rm -i --network=none --volume /usr:/stock:ro \
    --rootfs "$tmp/root" /bin/bash -eu <<'SANDBOX'
test -f /run/.containerenv
export DEBCONF_SYSTEMRC=/etc/debconf.conf
selector=/usr/lib/a5os-greeter/select
manager=/etc/X11/default-display-manager
alias=/etc/systemd/system/display-manager.service
# As left by Debian's greetd package.
ln -s /usr/lib/systemd/system/greetd.service "$alias"
"$selector" --verify
mkdir -p "${manager%/*}"
for other in /usr/sbin/gdm3 /usr/sbin/greetd; do
    echo "$other" >"$manager"
    if "$selector" --verify; then test "$other" = /usr/sbin/greetd; else test "$other" != /usr/sbin/greetd; fi
done
for target in /usr/lib/systemd/system/gdm.service /dev/null; do
    ln -sfT "$target" "$alias"
    if "$selector" --verify; then exit 1; fi
done
ln -sfT /usr/lib/systemd/system/greetd.service "$alias"
touch /usr/lib/a5os-greeter/shell/ui/unreviewed
if "$selector" --verify; then exit 1; fi
rm /usr/lib/a5os-greeter/shell/ui/unreviewed
if "$selector" --apply; then exit 1; fi
# Exercise the packaged checker on the same files a real handoff will use.
lib=/usr/lib/a5os-greeter
# Simulate a package change between the preflight and the desktop handoff.
# The private root provides a fake user manager and GNOME session. Never
# write through the symlinks to /stock, which is mounted read-only.
mkdir -p /run/systemd/seats /run/user/1000
export XDG_RUNTIME_DIR=/run/user/1000
rm /usr/bin/systemctl /usr/bin/gnome-session
cat >/usr/bin/systemctl <<'SERVICE'
#!/bin/sh
[ "$*" != '--user daemon-reload' ] || { touch /tmp/reloaded; exit 0; }
[ "$*" = '--user show org.gnome.Shell@a5os.service --property=EnvironmentFiles,ExecStartPre,ExecStartPost' ] || exit 1
[ "${PROBE_HOOK:-}" = missing ] || echo "EnvironmentFiles=$XDG_RUNTIME_DIR/a5os-greeter/shell.env (ignore_errors=yes)"
command() { echo "$1={ path=/usr/lib/a5os-greeter/session ; argv[]=/usr/lib/a5os-greeter/session $2 ; ignore_errors=${3:-no} ; pid=0 }"; }
[ "${PROBE_HOOK:-}" = before ] || command ExecStartPre --before-shell
if [ "${PROBE_HOOK:-}" = ignored ]; then command ExecStartPost --after-shell yes
elif [ "${PROBE_HOOK:-}" != after ]; then command ExecStartPost --after-shell; fi
exit "${PROBE_STATUS:-0}"
SERVICE
cat >/usr/bin/gnome-session <<'GNOME'
#!/bin/sh
set -eu
[ "$#" = 1 ] && [ "$1" = --session=a5os ] && [ "$XDG_SESSION_CLASS" = user ] || exit 1
dir="$XDG_RUNTIME_DIR/a5os-greeter"
test "$(stat -c %a "$dir")" = 700
test "$(ls -A "$dir")" = shell.env
expected='G_RESOURCE_OVERLAYS=/org/gnome/shell=/usr/lib/a5os-greeter/shell'
if [ -n "${UNREVIEWED:-}" ]; then
    expected="$expected:/org/gnome/shell=/usr/lib/a5os-greeter/reviewed"
fi
if [ -z "${STOCK_BACKGROUND:-}" ]; then
    expected="$expected:/org/gnome/shell/ui/background.js=/usr/lib/a5os-greeter/background.js"
fi
if [ -z "${STOCK_DATE_MENU:-}" ]; then
    expected="$expected:/org/gnome/shell/ui/dateMenu.js=/usr/lib/a5os-greeter/dateMenu.js"
fi
if [ -z "${STOCK_LAYOUT:-}" ]; then
    expected="$expected:/org/gnome/shell/ui/layout.js=/usr/lib/a5os-greeter/layout.js"
fi
test "$(cat "$dir/shell.env")" = "$expected"
# The child inherits the lock even if the parent is interrupted.
test -n "$(find /proc/$$/fd -lname "$dir.lock")"
touch /tmp/started
# What systemd runs around the real Shell, with the file the launcher wrote.
if [ -n "${PROBE_GUARD:-}" ]; then
    . /tmp/guard
fi
exit "${PROBE_EXIT:-0}"
GNOME
chmod 755 /usr/bin/systemctl /usr/bin/gnome-session
"$lib/session" --health
test ! -e /tmp/started
# Without an answer from the login service, a request to lock could get lost
# while GNOME starts. So nothing starts, and the reason is given.
if "$lib/session" 2>/tmp/notice; then exit 1; fi
grep -q 'The login service could not be reached' /tmp/notice
test ! -e /tmp/started
test ! -e "$XDG_RUNTIME_DIR/a5os-greeter"
rm "$XDG_RUNTIME_DIR/a5os-greeter.lock"
export DBUS_SYSTEM_BUS_ADDRESS=unix:path=/run/test-bus DBUS_SESSION_BUS_ADDRESS=unix:path=/run/test-bus
export XDG_SESSION_ID=1
dbus-daemon --session --fork --address="$DBUS_SYSTEM_BUS_ADDRESS"
/usr/bin/python3 -I - >/tmp/logind 2>&1 <<'PYTHON' &
from gi.repository import Gio, GLib

node = Gio.DBusNodeInfo.new_for_xml("""<node><interface name='org.freedesktop.login1.Manager'>
<method name='GetSession'><arg type='s' direction='in'/><arg type='o' direction='out'/></method>
<property name='PreparingForSleep' type='b' access='read'/></interface></node>""")
bus = Gio.bus_get_sync(Gio.BusType.SYSTEM)
bus.register_object('/org/freedesktop/login1', node.interfaces[0],
                    lambda *call: call[-1].return_value(GLib.Variant('(o)', ('/org/freedesktop/login1/session/_31',))),
                    lambda *_: GLib.Variant('b', False), None)
Gio.bus_own_name_on_connection(bus, 'org.freedesktop.login1', Gio.BusNameOwnerFlags.NONE,
                               lambda *_: print('ready', flush=True), None)
GLib.MainLoop().run()
PYTHON
logind=$!
trap 'kill "$logind"' EXIT
timeout 10 sh -c 'until grep -q ready /tmp/logind; do sleep .05; done'
invalid() {
    if "$lib/session" --health; then echo "Accepted invalid adapter" >&2; exit 1; fi
    if "$lib/session"; then echo "Accepted invalid handoff" >&2; exit 1; fi
    test ! -e /tmp/started
}
shield="$lib/shell/ui/screenShield.js"
mv "$shield" /tmp/shield
invalid
mv /tmp/shield "$shield"
dialog="$lib/shell/ui/unlockDialog.js"
mv "$dialog" /tmp/original
invalid
ln -s /tmp/original "$dialog"
invalid
rm "$dialog"
echo changed > "$dialog"
invalid
mv /tmp/original "$dialog"
mv "$lib/shell/ui" /tmp/ui
ln -s /tmp/ui "$lib/shell/ui"
invalid
rm "$lib/shell/ui"
mv /tmp/ui "$lib/shell/ui"
prompt="$lib/reviewed/gdm/authPrompt.js"
mv "$prompt" /tmp/original
invalid
echo changed > "$prompt"
invalid
mv /tmp/original "$prompt"
# PAM continues with its permissive "other" service if one of these is gone.
for service in a5os-greetd a5os-unlock; do
    mv "/etc/pam.d/$service" /tmp/service
    invalid
    mv /tmp/service "/etc/pam.d/$service"
done
# Shell ignores requests to lock in a mode without an unlock dialog.
mode=/usr/share/gnome-shell/modes/a5os.json
mv "$mode" /tmp/mode.json 2>/dev/null || true
"$lib/session" --health
echo '{"enabledExtensions": []}' >"$mode"
invalid
echo '{"parentMode": "user"}' >"$mode"
"$lib/session" --health
chmod -x "$lib/a5os-unlock"
invalid
chmod 755 "$lib/a5os-unlock"
dir="$XDG_RUNTIME_DIR/a5os-greeter"
# A failed lookup or a missing part of the Shell hook must stop before creating
# state, after one reload for a user manager that predates an update.
for hook in missing before after ignored; do
    rm -f /tmp/reloaded
    if PROBE_HOOK=$hook "$lib/session"; then exit 1; fi
    test -e /tmp/reloaded
done
if PROBE_STATUS=1 "$lib/session"; then exit 1; fi
test ! -e "$dir.lock"
test ! -e /tmp/started
mkdir /tmp/other
touch /tmp/other/untouched
ln -s /tmp/other "$dir"
if "$lib/session"; then exit 1; fi
test -e /tmp/other/untouched
test -L "$dir"
rm "$dir"
# A simultaneous login must leave the existing session untouched.
mkdir "$dir"
touch "$dir/stale"
if flock "$dir.lock" "$lib/session"; then exit 1; fi
test -e "$dir/stale"
test ! -e /tmp/started
rm "$dir.lock"
ln -s /tmp/not-a-lock "$dir.lock"
if "$lib/session"; then exit 1; fi
test ! -e /tmp/not-a-lock
test -e "$dir/stale"
rm "$dir.lock"
"$lib/session"
test -e /tmp/started
test ! -e "$dir"
# A mismatch in one optional overlay must leave the others active.
mv "$lib/layout.js" /tmp/layout.js
STOCK_LAYOUT=1 "$lib/session"
echo changed > "$lib/layout.js"
STOCK_LAYOUT=1 "$lib/session"
"$lib/session" --health
mv /tmp/layout.js "$lib/layout.js"
mv "$lib/dateMenu.js" /tmp/dateMenu.js
STOCK_DATE_MENU=1 "$lib/session"
echo changed > "$lib/dateMenu.js"
STOCK_DATE_MENU=1 "$lib/session"
mv /tmp/dateMenu.js "$lib/dateMenu.js"
mv "$lib/background.js" /tmp/background.js
STOCK_BACKGROUND=1 "$lib/session"
echo changed > "$lib/background.js"
STOCK_BACKGROUND=1 "$lib/session"
ln -sf /tmp/background.js "$lib/background.js"
STOCK_BACKGROUND=1 "$lib/session"
mv -f /tmp/background.js "$lib/background.js"
# A Debian update with an unknown lock module must still reach a desktop,
# using every reviewed module instead of a mixture. Change a few bytes in the
# uncompressed resource, which keeps its length and the container format.
library=/usr/lib/gnome-shell/libshell-51.so
cp --remove-destination "$(readlink -f "$library")" /tmp/libshell
change() {
    /usr/bin/python3 -I - /tmp/libshell "$1" "$2" <<'PYTHON'
from pathlib import Path
import sys

path = Path(sys.argv[1])
known, other = (text.encode() for text in sys.argv[2:])
data = path.read_bytes()
assert data.count(known) == 1 and len(known) == len(other)
path.write_bytes(data.replace(known, other))
PYTHON
}
# An unknown optional module concerns nobody. GNOME's own file is used and
# neither the health check nor the lock changes.
change '// Force an update of the regions before' '// FORCE an update of the regions before'
mkdir /tmp/shell-lib
for file in "$(readlink -f /usr/lib/gnome-shell)"/*; do ln -s "$file" /tmp/shell-lib/; done
ln -sf /tmp/libshell /tmp/shell-lib/libshell-51.so
if [ -L /usr/lib/gnome-shell ]; then
    stock=$(readlink /usr/lib/gnome-shell)
    ln -sfT /tmp/shell-lib /usr/lib/gnome-shell
else
    stock=$(readlink "$library")
    ln -sf /tmp/libshell "$library"
fi
"$lib/session" --health 2>/tmp/notice
test ! -s /tmp/notice
rm /tmp/started
STOCK_LAYOUT=1 "$lib/session"
test -e /tmp/started
change 'export const AuthPromptStatus = {' 'export  let  AuthPromptStatus = {'
"$lib/session" --health 2>/tmp/notice
grep -q 'Unreviewed GNOME Shell module gdm/authPrompt.js' /tmp/notice
rm /tmp/started
UNREVIEWED=1 STOCK_LAYOUT=1 "$lib/session"
test -e /tmp/started
if [ -L /usr/lib/gnome-shell ]; then ln -sfT "$stock" /usr/lib/gnome-shell; else ln -sf "$stock" "$library"; fi
"$lib/session" --health 2>/tmp/notice
test ! -s /tmp/notice
result=0
PROBE_EXIT=42 "$lib/session" || result=$?
test "$result" = 42
test ! -e "$dir"
"$lib/session" --health
# GNOME has no lock without GDM or our overlay. Whatever is wrong with the file
# that selects it, the check must fail, and not with 1, which the unit accepts.
locks='G_RESOURCE_OVERLAYS=/org/gnome/shell=/usr/lib/a5os-greeter/shell'
menu=/org/gnome/shell/ui/dateMenu.js=/usr/lib/a5os-greeter/dateMenu.js
layout=/org/gnome/shell/ui/layout.js=/usr/lib/a5os-greeter/layout.js
good="$locks:/org/gnome/shell/ui/background.js=/usr/lib/a5os-greeter/background.js:$menu:$layout"
mkdir "$dir"
refused() {
    rm -f "$dir/refused"
    result=0
    env -u G_RESOURCE_OVERLAYS "$@" "$lib/session" --before-shell 2>/tmp/notice || result=$?
    test "$result" = 78
    grep -q 'A5OS stopped this session' /tmp/notice
    test -s "$dir/refused"
    test ! -e "$dir/checked"
}
refused                                                          # no file, or an empty one
refused G_RESOURCE_OVERLAYS=
refused G_RESOURCE_OVERLAYS=/org/gnome/shell=/tmp
refused "$good:/org/gnome/shell/ui/screenShield.js=/tmp/other"   # more than the reviewed set
refused "$locks:/org/gnome/shell/ui/layout.js=/tmp/layout.js"    # an optional module from elsewhere
refused "G_RESOURCE_OVERLAYS=/org/gnome/shell=/tmp:${good#*=}"   # something else first
refused "G_RESOURCE_OVERLAYS=$layout:${locks#*=}"
refused "G_RESOURCE_OVERLAYS=$layout"                            # optional modules without the lock
mv "$dialog" /tmp/original
refused "$good"
mv /tmp/original "$dialog"
rm "$dir/refused"
accepted() {
    rm -f "$dir/checked"
    env "$@" "$lib/session" --before-shell
    test -s "$dir/checked" && test ! -e "$dir/refused"
}
accepted "$good"
# The optional modules have no say, whether they are absent or change meanwhile.
accepted "$locks"
accepted "$locks:$menu:$layout"
mv "$lib/layout.js" /tmp/layout.js
accepted "$good"
echo changed >"$lib/layout.js"
accepted "$good"
mv /tmp/layout.js "$lib/layout.js"
# A Shell that runs but owns no lock, or that started from other files.
for environment in "$good" G_RESOURCE_OVERLAYS=; do
    env "$environment" sleep 30 &
    result=0
    MAINPID=$! DBUS_SESSION_BUS_ADDRESS=unix:path=/nonexistent "$lib/session" --after-shell 2>/tmp/notice || result=$?
    kill $!
    test "$result" = 78
done
grep -q 'screen lock is not loaded' /tmp/notice
rm -r "$dir"
# Started without the greeter there is no session directory at all.
result=0
env "$good" "$lib/session" --before-shell 2>/dev/null || result=$?
test "$result" = 78
test ! -e "$dir"
# The launcher passes a refusal on instead of ending quietly.
echo 'echo "Reason from the check" >"$dir/refused"; exit 0' >/tmp/guard
result=0
PROBE_GUARD=1 "$lib/session" 2>/tmp/notice || result=$?
test "$result" = 1
grep -q 'Reason from the check' /tmp/notice
test ! -e "$dir"
# Use the container's private /run and disposable package files. Exercise
# both real launcher modes against a journal socket with noisy stand-ins.
/usr/bin/python3 -I - <<'PYTHON'
from pathlib import Path
import socket
import subprocess

lib = Path('/usr/lib/a5os-greeter')
endpoint = Path('/run/systemd/journal/stdout')
endpoint.parent.mkdir(parents=True, exist_ok=True)
with socket.socket(socket.AF_UNIX) as journal:
    journal.bind(str(endpoint))
    journal.listen()
    journal.settimeout(2)
    for mode, name, tag in [
            ([], 'cage', b'a5os-greeter'),
            (['desktop'], 'session', b'a5os-session')]:
        # Replace the program. Its file can stay busy for a moment after it ends.
        (lib / name).unlink()
        (lib / name).touch(mode=0o755)
        (lib / name).write_text('#!/bin/sh\necho output\necho warning >&2\nexit 42\n')
        result = subprocess.run([lib / 'launch', *mode], capture_output=True, timeout=3)
        assert result.returncode == 42 and not result.stdout and not result.stderr
        for priority, message in [(b'6', b'output'), (b'4', b'warning')]:
            connection, _ = journal.accept()
            with connection, connection.makefile('rb') as stream:
                connection.settimeout(2)
                lines = stream.read().splitlines()
                assert lines[0] == tag and lines[2] == priority and lines[-1] == message
PYTHON
SANDBOX
echo 'Installed sign-in checks passed.'
