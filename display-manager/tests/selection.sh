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
mv "$lib/desktop" /tmp/desktop
printf '#!/bin/sh\ntouch /tmp/started\n' >"$lib/desktop"
chmod 755 "$lib/desktop"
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
chmod -x "$lib/desktop"
invalid
chmod 755 "$lib/desktop"
"$lib/session"
test -e /tmp/started
mv /tmp/desktop "$lib/desktop"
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
