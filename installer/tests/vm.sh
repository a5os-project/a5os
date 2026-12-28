#!/usr/bin/env bash
# Exercise real partitioning, image deployment and signed GRUB using only
# disposable guest disks. A small fixture stands in for the desktop payload.
set -euo pipefail
umask 022
cd "$(dirname "$(realpath "$0")")"/..
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
cargo build --locked --release
kernel=$(uname -r)
(
    cd "$tmp"
    apt-get download cpio genisoimage "linux-image-$kernel"
    for package in *.deb; do dpkg-deb -x "$package" tools; done
)
ram=$tmp/initramfs
live=$ram/image
desktop=$tmp/desktop
iso=$tmp/iso
mkdir -p "$ram"/{dev,proc,sys,new,rw} "$iso"/{casper,.disk}
binaries() {
    local root=$1
    shift
    cp -L --parents "$@" "$root"
    ldd "$@" | awk '/=> \// {print $3} /ld-linux/ {print $1}' | sort -u |
        while read -r lib; do install -Dm755 "$lib" "$root$lib"; done
}
for tree in "$ram" "$live" "$desktop"; do
    mkdir -p "$tree"/{etc,run,tmp,usr/bin,usr/sbin,sys,dev,proc}
    ln -s usr/bin "$tree/bin"
    ln -s usr/sbin "$tree/sbin"
    binaries "$tree" /usr/bin/busybox
    ln -s busybox "$tree/bin/sh"
done
binaries "$live" /usr/bin/{mount,umount,lsblk,findmnt,udevadm,rsync,sha256sum,du,sync,chroot} \
    /usr/sbin/{blkid,mkfs.fat,mkfs.ext4,sfdisk}
cp -L --parents /usr/share/i18n/SUPPORTED /usr/share/X11/xkb/rules/base.lst /usr/share/zoneinfo/zone.tab \
    /usr/lib/udev/rules.d/60-persistent-storage.rules /etc/mke2fs.conf "$live"
ln -s udevadm "$live/bin/systemd-udevd"
ln -s busybox "$live/bin/id"
ln -s busybox "$live/bin/true"
printf '#!/bin/sh\nexit 0\n' >"$live/bin/systemctl"
chmod 755 "$live/bin/systemctl"
ln -s /proc/mounts "$live/etc/mtab"
mkdir -p "$live"/{cdrom,root}
touch "$live/.a5os-installer-root"
ln -s ../lib/snapd/snapd "$live/usr/bin/snap"
if ./stage.sh "$live" 2>"$tmp/rejection"; then exit 1; fi
grep -q 'Found /usr/bin/snap' "$tmp/rejection"
rm "$live/usr/bin/snap"
./stage.sh "$live"
for module in overlay isofs nls_iso8859-1 nls_utf8; do
    zstd -qd "$(modinfo -n "$module")" -o "$ram/$module.ko"
done
cat >"$ram/init" <<'INIT'
#!/bin/sh
export PATH=/usr/sbin:/usr/bin TERM=linux
busybox mount -t devtmpfs devtmpfs /dev
exec </dev/ttyS0 >/dev/ttyS0 2>&1
busybox mount -t proc proc /proc
busybox mount -t sysfs sys /sys
for file in /*.ko; do busybox insmod "$file"; done
busybox mount -t tmpfs tmpfs /rw
busybox mkdir /rw/upper /rw/work
busybox mount -t overlay overlay -o lowerdir=/image,upperdir=/rw/upper,workdir=/rw/work /new
for fs in dev proc sys; do busybox mount --bind "/$fs" "/new/$fs"; done
busybox mount -t tmpfs tmpfs /new/run
export SYSTEMD_IN_CHROOT=0

busybox mount -t iso9660 -o ro "$(busybox chroot /new blkid -L A5OS_TEST)" /new/cdrom
busybox stty cols 90 rows 28
busybox chroot /new /bin/sh -ec '
systemd-udevd --daemon
udevadm trigger --action=add --subsystem-match=block
udevadm settle

/usr/lib/a5os-installer/wizard --install
test ! -e /run/a5os-installer
for part in /dev/vd?1; do test ! -e "$part"; done
echo A5OS_CANCEL_OK
/usr/lib/a5os-installer/wizard --install
set -- /dev/vd?2
test "$#" = 1 && test -b "$1"
udevadm info --query=property --name "${1%2}" | busybox grep -q "TEST-0001"
mount "$1" /tmp
busybox grep -q "^UUID=.* /boot/efi vfat" /tmp/etc/fstab
busybox grep -q "^mira:" /tmp/etc/passwd
busybox grep -q "^mira:[$]6[$]" /tmp/etc/shadow
test -s /tmp/boot/grub/grub.cfg
! busybox grep -q "test-password" /run/a5os-installer/install.log || exit 1
umount /tmp
echo A5OS_GUEST_OK
' || busybox cat /new/run/a5os-installer/install.log
busybox poweroff -f
INIT
chmod 755 "$ram/init"
# Real Ubuntu loader and shadow tools. Keep firmware, PAM and account data
# from the build machine out of the guest.
binaries "$desktop" /usr/sbin/{grub-install,grub-probe,useradd,chpasswd} /usr/bin/{bash,cat}
mkdir -p "$desktop/usr/lib/grub"
cp -r /usr/lib/grub/{x86_64-efi,x86_64-efi-signed} "$desktop/usr/lib/grub/"
cp -L --parents /usr/lib/shim/{BOOTX64.CSV,fbx64.efi,shimx64.efi.signed,mmx64.efi} \
    /usr/share/zoneinfo/UTC /etc/login.defs "$desktop"
mkdir -p "$desktop"/{boot/efi,etc/default,home,usr/lib/a5os-greeter,usr/share/a5os,var/lib/flatpak/exports/share/applications}
ln -s /proc/mounts "$desktop/etc/mtab"
echo 'root:x:0:0:root:/root:/bin/bash' >"$desktop/etc/passwd"
printf '%s\n' 'root:x:0:' 'adm:x:4:' 'sudo:x:27:' >"$desktop/etc/group"
echo 'root:!:19000:0:99999:7:::' >"$desktop/etc/shadow"
touch "$desktop"/usr/bin/{harbor,flatpak,gnome-software,gnome-firmware} "$desktop"/usr/share/a5os/{cleanup,browser,snap_migration}.py \
    "$desktop/var/lib/flatpak/exports/share/applications/org.chromium.Chromium.desktop"
echo fixture >"$desktop/boot/vmlinuz-fixture"
echo fixture >"$desktop/boot/initrd.img-fixture"
for file in usr/bin/{python3,systemctl,apt-get} usr/sbin/{locale-gen,update-locale,update-initramfs} usr/lib/a5os-greeter/select; do
    printf '#!/bin/sh\nexit 0\n' >"$desktop/$file"
    chmod 755 "$desktop/$file"
done
cat >"$desktop/usr/sbin/update-grub" <<'GRUB'
#!/bin/sh
cat >/boot/grub/grub.cfg <<'CFG'
serial --speed=115200
terminal_output serial
echo A5OS_GRUB_OK
halt
CFG
GRUB
chmod 755 "$desktop/usr/sbin/update-grub"
echo A5OS >"$iso/.disk/a5os-installer"
echo 'version: 2
sources: [{default: true, id: a5os, type: fsimage, path: a5os.squashfs, variant: desktop}]' >"$iso/casper/install-sources.yaml"
mksquashfs "$desktop" "$iso/casper/a5os.squashfs" -noappend -all-root -quiet -no-progress -processors 2
sha256sum "$iso/casper/a5os.squashfs" | cut -d' ' -f1 >"$iso/casper/a5os.squashfs.sha256"
"$tmp/tools/usr/bin/genisoimage" -quiet -R -V A5OS_TEST -o "$tmp/live.iso" "$iso"
(cd "$ram" && find . -print0 | "$tmp/tools/usr/bin/cpio" --quiet --null -o -H newc --owner=0:0 >"$tmp/initrd")
cp /usr/share/OVMF/OVMF_VARS_4M.fd "$tmp/vars.fd"
truncate -s 40G "$tmp/disk" "$tmp/other"
# shellcheck disable=SC2054
vm=(qemu-system-x86_64 -machine q35,accel=kvm -cpu host -smp 2 -m 2048 -no-reboot -display none -nic none -serial stdio
    -drive if=pflash,format=raw,unit=0,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd
    -drive if=pflash,format=raw,unit=1,file="$tmp/vars.fd"
    -drive if=none,id=os,format=raw,file="$tmp/disk" -device virtio-blk-pci,drive=os,serial=TEST-0001)
python3 - "${vm[@]}" -kernel "$tmp/tools/boot/vmlinuz-$kernel" -initrd "$tmp/initrd" \
    -append 'console=ttyS0 quiet panic=-1 boot=casper a5os.install=1 systemd.unit=a5os-installer.target' \
    -drive if=virtio,readonly=on,format=raw,file="$tmp/live.iso" \
    -drive if=none,id=other,format=raw,file="$tmp/other" -device virtio-blk-pci,drive=other,serial=TEST-0002 <<'PY'
import pexpect
import re
import sys
import tty
with pexpect.spawn(sys.argv[1], sys.argv[2:], timeout=60, encoding='utf8', codec_errors='replace') as guest:
    tty.setraw(guest.child_fd)
    try:
        guest.expect('Install A5OS')
        guest.send('\r\x03')
        guest.expect('A5OS_CANCEL_OK')
        guest.expect('Install A5OS')
        guest.send('\r')
        guest.expect('Disk 1 of 2')
        disks = re.findall(r'(/dev/vd[a-z]) +40.0 GiB +#EST-000([12])', guest.before)
        assert len(disks) == 2, guest.before[-1200:]
        if disks[0][1] == '2':
            guest.send('\x1b[B')
        target = next(path for path, number in disks if number == '1')
        guest.send(f'\r\r\r\rmira\r\r\rtest-password\rtest-password\rERASE {target}\r')
        guest.expect('A5OS_GUEST_OK')
        guest.expect(pexpect.EOF)
    except (pexpect.TIMEOUT, pexpect.EOF):
        sys.exit(guest.before[-2400:])
PY
[[ $(stat -c %b "$tmp/other") == 0 ]]
timeout 40 "${vm[@]}" >"$tmp/boot.log" || { tail -c 1000 "$tmp/boot.log"; exit 1; }
grep -q A5OS_GRUB_OK "$tmp/boot.log"
echo 'Verified cancellation, two-disk UEFI deployment and boot to the GRUB fixture.'
