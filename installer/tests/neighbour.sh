#!/bin/bash
# Runs inside the image builder container for beside.py. Creates a disk with
# another bootable system and free space at the end. The neighbour's own
# signed loader and kernel come from /neighbour. They are test inputs only
# and never touch the A5OS image.
# Usage: neighbour.sh DISK_BYTES ESP_BYTES ROOT_START_SECTOR ROOT_SECTORS
set -euo pipefail
bytes=$1 esp_bytes=$2 root_start=$3 root_sectors=$4
disk=/out/disk
tmp=$(mktemp -d)
truncate -s "$bytes" "$disk"
sfdisk -q "$disk" <<TABLE
label: gpt
first-lba: 34
start=2048, size=$((esp_bytes / 512)), type=U, name="EFI System Partition"
start=$root_start, size=$root_sectors, type=L
TABLE

# A minimal system that proves it started from its own files, reports the
# firmware entries and powers off. It never writes to the disk.
ram=$tmp/ram
mkdir -p "$ram"/{bin,dev,proc,sys,root}
cp /work/roots/console/usr/bin/busybox "$ram/bin/"
ln -s busybox "$ram/bin/sh"
# Debian links BusyBox dynamically. Check here that its shell can start.
chroot /work/roots/console ldd /usr/bin/busybox | awk '/=> \// {print $3} /ld-linux/ {print $1}' |
    while read -r lib; do install -Dm755 "/work/roots/console$lib" "$ram$lib"; done
chroot "$ram" /bin/sh -c 'exec busybox true'
cp /neighbour/modules/*.ko "$ram/" 2>/dev/null || true
cat >"$ram/init" <<'INIT'
#!/bin/sh
export PATH=/bin
busybox mount -t devtmpfs devtmpfs /dev
exec </dev/console >/dev/console 2>&1
busybox mount -t proc proc /proc
busybox mount -t sysfs sys /sys
for file in /*.ko; do [ ! -e "$file" ] || busybox insmod "$file"; done
vars=/sys/firmware/efi/efivars
busybox mount -t efivarfs efivarfs $vars
busybox sleep 1
for try in 1 2 3 4 5; do [ -b /dev/vda2 ] && break; busybox sleep 1; done
# Plain read-only mounting would still replay the journal.
busybox mount -t ext4 -o ro,noload /dev/vda2 /root || echo NEIGHBOUR-ROOT-FAILED
if (cd /root/home && busybox sha256sum -c -s /root/etc/files.sha256); then echo NEIGHBOUR-FILES-OK; else echo NEIGHBOUR-FILES-DAMAGED; fi
guid=8be4df61-93ca-11d2-aa0d-00e098032b8c
echo "NEIGHBOUR-ORDER $(busybox tail -c +5 $vars/BootOrder-$guid | busybox hexdump -v -e '1/2 "%04X "')"
for file in $vars/Boot0*-$guid; do
    name=${file##*/}
    label=$(busybox tail -c +11 "$file" | busybox head -c 60 | busybox tr -d '\000' | busybox tr -c 'A-Za-z0-9 ' '\n' | busybox head -n 1)
    echo "NEIGHBOUR-ENTRY ${name%%-*} $label"
    case $label in 'A5OS 2') number=${name#Boot}; number=${number%%-*} ;; esac
done
if [ "$(busybox cat /sys/firmware/qemu_fw_cfg/by_name/opt/a5os/next/raw 2>/dev/null)" = 1 ] && [ -n "$number" ]; then
    # What "efibootmgr --bootnext" or the firmware's startup menu does.
    printf "\\007\\000\\000\\000\\x${number#??}\\x${number%??}" >$vars/BootNext-$guid
    echo "NEIGHBOUR-NEXT $number"
fi
echo NEIGHBOUR-STARTED
busybox sleep 1
if [ -n "$number" ] && [ -e $vars/BootNext-$guid ]; then busybox reboot -f; fi
busybox poweroff -f
INIT
chmod 755 "$ram/init"
root=$tmp/root
mkdir -p "$root"/{boot/grub,etc,home/user}
# Optionally keep the installer on this disk, for a PC without a USB stick.
if [[ -f /installer.iso ]]; then cp /installer.iso "$root/boot/a5os.iso"; fi
head -c 24M /dev/urandom >"$root/home/user/photo"
echo 'Keep me' >"$root/home/user/letter"
(cd "$root/home" && sha256sum user/* >"$root/etc/files.sha256")
cp /neighbour/vmlinuz "$root/boot/vmlinuz"
(cd "$ram" && find . -print0 | cpio --quiet --null -o -H newc --owner=0:0 | gzip -1) >"$root/boot/initrd"
uuid=$(cat /proc/sys/kernel/random/uuid)
cat >"$root/boot/grub/grub.cfg" <<GRUB
# As on the real computer: a hidden menu without a countdown, and an entry
# that was chosen for one start only.
set timeout=0
set timeout_style=hidden
if [ -s \$prefix/grubenv ]; then load_env; fi
if [ "\${next_entry}" ]; then
    set default="\${next_entry}"
    set next_entry=
    save_env next_entry
fi
menuentry 'Neighbour' {
    search --no-floppy --fs-uuid --set=root $uuid
    linux /boot/vmlinuz console=tty0 console=ttyS0 quiet panic=5
    initrd /boot/initrd
}
GRUB
if [[ -f /installer.iso ]]; then
    # The same file that the guide creates, read the same way.
    "$(dirname "$0")/../image/disk-entry" "$uuid" /boot/a5os.iso >"$root/boot/grub/custom.cfg"
    # shellcheck disable=SC2016 # GRUB expands the prefix at boot.
    echo 'source $prefix/custom.cfg' >>"$root/boot/grub/grub.cfg"
fi
# A menu from the real computer's own grub-mkconfig, with @UUID@ for its disk.
if [[ -f /neighbour/grub.cfg ]]; then
    grep -q "^menuentry 'Neighbour'" /neighbour/grub.cfg
    sed "s/@UUID@/$uuid/g" /neighbour/grub.cfg >"$root/boot/grub/grub.cfg"
    install -Dm644 /neighbour/unicode.pf2 "$root/boot/grub/fonts/unicode.pf2"
fi
grub-editenv "$root/boot/grub/grubenv" create
# Leave the inode tables sparse, as on a new disk.
mkfs.ext4 -q -F -U "$uuid" -L neighbour -d "$root" \
    -E "offset=$((root_start * 512)),lazy_itable_init=1,lazy_journal_init=1" "$disk" "$((root_sectors / 2))k"

esp=$disk@@$((2048 * 512))
mformat -i "$esp" -F -T $((esp_bytes / 512)) -v NEIGHBOUR ::
mmd -i "$esp" ::/EFI ::/EFI/ubuntu ::/EFI/BOOT
# shellcheck disable=SC2016 # GRUB expands the root and prefix at boot.
printf 'search.fs_uuid %s root\nset prefix=($root)/boot/grub\nconfigfile $prefix/grub.cfg\n' "$uuid" >"$tmp/grub.cfg"
# The real computer's other system calls its firmware entry A5OS as well.
{ printf '\xff\xfe'; printf 'shimx64.efi,A5OS,,The other system\n' | iconv -t UTF-16LE; } >"$tmp/BOOTX64.CSV"
mcopy -i "$esp" /neighbour/shimx64.efi /neighbour/grubx64.efi /neighbour/mmx64.efi "$tmp/BOOTX64.CSV" "$tmp/grub.cfg" ::/EFI/ubuntu/
mcopy -i "$esp" /neighbour/shimx64.efi ::/EFI/BOOT/BOOTX64.EFI
mcopy -i "$esp" /neighbour/fbx64.efi /neighbour/mmx64.efi ::/EFI/BOOT/
sfdisk --json "$disk" >/out/table.json
