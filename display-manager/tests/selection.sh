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
ln -sfT /dev/null "$alias"
if "$selector" --apply; then exit 1; fi
test "$(readlink "$alias")" = /dev/null
test "$(cat "$manager")" = /usr/sbin/gdm3
ln -sfT /usr/lib/systemd/system/gdm.service "$alias"
"$selector" --apply
"$selector" --verify
SANDBOX
echo 'Display manager selection checks passed.'
