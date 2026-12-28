#!/usr/bin/env bash
# Inspect next-boot changes in a private root, with no system bus or host /etc.
set -euo pipefail
cd "$(dirname "$(realpath "$0")")"/../..
version=$(<VERSION)
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
(cd "$tmp" && apt-get download greetd cage)
for deb in dist/a5os-{greeter,session-base}_"$version"_amd64.deb "$tmp"/*.deb; do
    dpkg-deb -x "$deb" "$tmp/root"
done
mkdir -p "$tmp/root"/{usr,dev,sys,run,proc,tmp,etc/systemd/system,var/cache/debconf}
ln -s usr/bin usr/lib usr/lib64 usr/sbin "$tmp/root/"
cp /etc/debconf.conf "$tmp/root/etc/"
touch "$tmp/root/usr/lib/systemd/system/gdm.service"
echo '_greetd:x:975:975:Greeter:/var/lib/greetd:/usr/sbin/nologin' >"$tmp/root/etc/passwd"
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
# Exercise a fresh target before the first account exists.
"$selector" --apply
"$selector" --verify
"$selector" --apply
test "$(cat "$manager")" = /usr/sbin/greetd
test "$(readlink -f "$alias")" = /usr/lib/systemd/system/greetd.service
echo 'GET shared/default-x-display-manager' | DEBIAN_FRONTEND=noninteractive debconf-communicate greetd | grep -Fx '0 greetd'
# A broken lock adapter must leave the previous manager selected.
echo /usr/sbin/gdm3 >"$manager"
ln -sfT /usr/lib/systemd/system/gdm.service "$alias"
touch /usr/lib/a5os-greeter/shell/ui/unreviewed
if "$selector" --apply; then exit 1; fi
test "$(cat "$manager")" = /usr/sbin/gdm3
test "$(readlink "$alias")" = /usr/lib/systemd/system/gdm.service
rm /usr/lib/a5os-greeter/shell/ui/unreviewed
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
[ "$*" = '--user show org.gnome.Shell@ubuntu.service --property=EnvironmentFiles --value' ] || exit 1
if [ "${PROBE_HOOK:-}" = missing ]; then exit 0; fi
echo "$XDG_RUNTIME_DIR/a5os-greeter/shell.env (ignore_errors=yes)"
exit "${PROBE_STATUS:-0}"
SERVICE
cat >/usr/bin/gnome-session <<'GNOME'
#!/bin/sh
set -eu
[ "$#" = 1 ] && [ "$1" = --session=ubuntu ] && [ "$XDG_SESSION_CLASS" = user ] || exit 1
dir="$XDG_RUNTIME_DIR/a5os-greeter"
test "$(stat -c %a "$dir")" = 700
test "$(ls -A "$dir")" = shell.env
expected='G_RESOURCE_OVERLAYS=/org/gnome/shell=/usr/lib/a5os-greeter/shell'
if [ -z "${STOCK_BACKGROUND:-}" ]; then
    expected="$expected:/org/gnome/shell/ui/background.js=/usr/lib/a5os-greeter/background.js"
fi
if [ -z "${STOCK_DATE_MENU:-}" ]; then
    expected="$expected:/org/gnome/shell/ui/dateMenu.js=/usr/lib/a5os-greeter/dateMenu.js"
fi
test "$(cat "$dir/shell.env")" = "$expected"
# The child inherits the lock even if the parent is interrupted.
test -n "$(find /proc/$$/fd -lname "$dir.lock")"
touch /tmp/started
exit "${PROBE_EXIT:-0}"
GNOME
chmod 755 /usr/bin/systemctl /usr/bin/gnome-session
"$lib/session" --health
test ! -e /tmp/started
invalid() {
    if "$lib/session" --health; then echo "Accepted invalid adapter" >&2; exit 1; fi
    if "$lib/session"; then echo "Accepted invalid handoff" >&2; exit 1; fi
    test ! -e /tmp/started
}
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
chmod -x "$lib/a5os-unlock"
invalid
chmod 755 "$lib/a5os-unlock"
dir="$XDG_RUNTIME_DIR/a5os-greeter"
# A failed lookup or an absent Shell hook must stop before creating state.
if PROBE_HOOK=missing "$lib/session"; then exit 1; fi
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
# A mismatch in one optional overlay must leave the other active.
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
result=0
PROBE_EXIT=42 "$lib/session" || result=$?
test "$result" = 42
test ! -e "$dir"
"$lib/session" --health
ln -sfT /dev/null "$alias"
if "$selector" --apply; then exit 1; fi
test "$(readlink "$alias")" = /dev/null
test "$(cat "$manager")" = /usr/sbin/gdm3
ln -sfT /usr/lib/systemd/system/gdm.service "$alias"
"$selector" --apply
"$selector" --verify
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
echo 'Display manager selection checks passed.'
