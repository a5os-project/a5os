#!/usr/bin/env bash
# A firmware/kernel regression test with no disks, desktop or display manager.
set -euo pipefail
umask 022
here=$(dirname "$(realpath "$0")")
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"
apt-get download cpio "linux-binary-${KERNEL:-$(uname -r)}"
for deb in *.deb; do dpkg-deb -x "$deb" tools; done
mkdir -p root/{bin,dev,sys,proc}
cp /usr/bin/busybox root/bin/
ln -s busybox root/bin/sh
ldd /usr/bin/busybox | awk '/=> \// {print $3} /ld-linux/ {print $1}' |
    xargs cp -L --parents -t root
cat >root/init <<'INIT'
#!/bin/sh
set -eu
[ "$$" = 1 ]
export PATH=/bin
/bin/busybox --install -s /bin
mount -t proc proc /proc
mount -t sysfs sys /sys
mount -t devtmpfs dev /dev
echo deep >/sys/power/mem_sleep
grep -F '[deep]' /sys/power/mem_sleep
echo mem >/sys/power/state
echo A5OS_RESUMED
sleep 1
poweroff -f
INIT
chmod 755 root/init
(cd root && find . -print0 | ../tools/usr/bin/cpio --quiet --null -o -H newc --owner=0:0 >../power.cpio)
cp /usr/share/OVMF/OVMF_VARS_4M.fd vars.fd
/usr/bin/python3 -I "$here/power.py" tools/usr/lib/modules/*/vmlinuz
