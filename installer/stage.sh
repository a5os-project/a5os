#!/bin/sh
# Stage only in a freshly extracted installer root. Never run on the target.
set -eu
root=$(realpath -e "${1:?Usage: stage.sh /absolute/path/to/installer-root [WIZARD]}")
# Name the executable built on Debian. One compiled elsewhere for tests can
# sit in the default place and would carry that system into the image.
wizard=$(realpath -e "${2:-$(dirname "$(realpath "$0")")/target/release/a5os-installer}")
cd "$(dirname "$(realpath "$0")")"
test -d "$root/usr" && test -d "$root/etc" && ! test "$root" -ef / &&
    test -f "$root/.a5os-installer-root" || { echo 'Expected a marked, extracted installer root' >&2; exit 1; }
for dir in usr/lib/a5os-installer usr/lib/systemd/system etc/systemd/system etc/udev/rules.d; do
    test "$(realpath -m "$root/$dir")" = "$root/$dir" || exit 1
done
for tool in bin/loadkeys bin/setfont bin/gzip bin/unsquashfs bin/mount bin/umount bin/efibootmgr sbin/chroot bin/udevadm bin/lsblk \
            bin/du bin/cp sbin/blkid sbin/sfdisk sbin/mkfs.fat sbin/mkfs.ext4 sbin/mkfs.btrfs bin/btrfs bin/btrfstune sbin/blockdev \
            sbin/cryptsetup sbin/dmsetup sbin/blkdiscard; do
    test -x "$root/usr/$tool" || { echo "Missing live installer tool /usr/$tool" >&2; exit 1; }
done
# Without these, cryptsetup waits forever for udev to announce the device.
for rule in 55-dm.rules 95-dm-notify.rules; do
    test -s "$root/usr/lib/udev/rules.d/$rule" || { echo "Missing device mapper rule $rule" >&2; exit 1; }
done
for data in i18n/SUPPORTED X11/xkb/rules/base.lst zoneinfo/zone.tab zoneinfo/iso3166.tab iso-codes/json/iso_639-2.json; do
    test -s "$root/usr/share/$data" || { echo "Missing regional data /usr/share/$data" >&2; exit 1; }
done
while IFS= read -r path; do
    if test -e "$root/$path" || test -L "$root/$path"; then
        echo "Build the console root without Ubuntu and Snap files. Found /$path" >&2
        exit 1
    fi
done < foreign-paths
install -Dm755 "$wizard" "$root/usr/lib/a5os-installer/wizard"
# One console map per layout in the wizard's catalog. A layout that cannot
# type every login and password character ships none, and setup stays on US.
maps=$(mktemp -d)
trap 'rm -rf -- "$maps"' EXIT
python3 -I keymaps.py "$root/usr/share/X11/xkb/rules/base.lst" "$maps"
test -s "$maps/us.kmap"
install -d "$root/usr/lib/a5os-installer/keymaps"
install -m644 "$maps"/*.kmap "$maps"/*.dead "$root/usr/lib/a5os-installer/keymaps/"
# Without these fonts the logo and progress bar show placeholder boxes.
install -d "$root/usr/lib/a5os-installer/fonts"
python3 -I fonts.py "$root/usr/share/consolefonts" "$root/usr/lib/a5os-installer/fonts"
chmod 644 "$root"/usr/lib/a5os-installer/fonts/*.psf
install -Dm644 units/a5os-* -t "$root/usr/lib/systemd/system"
# Only the live installer owns tty1. A late framebuffer event would
# otherwise reapply the cached 8x16 font over the wizard's chosen size.
install -d "$root/etc/udev/rules.d"
ln -sfn /dev/null "$root/etc/udev/rules.d/90-console-setup.rules"
install -d "$root/etc/systemd/system"
ln -sfn /usr/lib/systemd/system/a5os-installer.target "$root/etc/systemd/system/default.target"
for unit in getty@tty1.service display-manager.service gdm.service gdm3.service greetd.service; do
    ln -sfn /dev/null "$root/etc/systemd/system/$unit"
done
rm "$root/.a5os-installer-root"
