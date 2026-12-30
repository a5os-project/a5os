#!/usr/bin/env bash
# Run as an ordinary user with private readable copies of a trusted Debian
# kernel and matching dracut initrd. Never attach a disk or a network interface.
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."
[[ $# == 2 && -r $1 && -r $2 && $EUID != 0 ]] || {
    echo 'Usage: bash tests/boot-preview.sh KERNEL INITRD (run as an ordinary user)' >&2
    exit 2
}
output=$PWD/dist/boot
mkdir -p "$output"
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
cp "$1" "$tmp/vmlinuz"
cp "$2" "$tmp/qinitrd"
cd "$tmp"
# Append a disposable unit requesting a blank test password prompt. The
# guest never reads a disk, unlocks a volume or reaches a desktop session.
mkdir -p fixture/etc/systemd/system/sysinit.target.wants
cat >fixture/etc/systemd/system/preview.service <<'UNIT'
[Unit]
Description=Preview the Plymouth unlock layout
DefaultDependencies=no
After=plymouth-start.service
[Service]
Type=simple
ExecStart=/bin/sh -c 'sleep 8; /usr/bin/plymouth ask-for-password --prompt="Unlock disk" >/dev/null'
UNIT
ln -sfn ../preview.service fixture/etc/systemd/system/sysinit.target.wants/preview.service
(cd fixture; find etc/systemd/system -mindepth 1 | 3cpio -c) > preview.cpio
truncate -s %4 qinitrd; cat preview.cpio >>qinitrd
cp /usr/share/OVMF/OVMF_VARS_4M.fd vars.fd
{
    sleep 7
    echo 'screendump boot.ppm'
    sleep 8
    echo 'screendump unlock.ppm'
    echo 'sendkey caps_lock'
    sleep 2
    echo 'screendump capslock.ppm'
    sleep 1
    echo quit
} | timeout 30 qemu-system-x86_64 -machine q35,accel=kvm -cpu host -smp 2 -m 2560 -net none -display none -vga std \
    -drive if=pflash,format=raw,unit=0,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
    -drive if=pflash,format=raw,unit=1,file=vars.fd -monitor stdio -no-reboot \
    -kernel vmlinuz -initrd qinitrd -append 'quiet splash root=/dev/disk/by-label/A5TEST rd.retry=35 rd.timeout=40' >/dev/null
for f in boot unlock capslock; do convert "$f.ppm" "$output/$f.png"; done
echo "Inspect boot.png, unlock.png and capslock.png in $output."
