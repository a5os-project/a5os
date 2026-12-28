#!/usr/bin/env bash
# Local diskless UEFI preview. Never ship this fixture as installation media.
set -euo pipefail
umask 022
cd "$(dirname "$(realpath "$0")")"/..
cargo build --release --locked
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
kernel=$(uname -r)
(
    cd "$tmp"
    apt-get download "linux-image-$kernel" mtools genisoimage
    for package in *.deb; do dpkg-deb -x "$package" tools; done
)
export PATH="$tmp/tools/usr/bin:$PATH"
ram=$tmp/initramfs
iso=$tmp/iso
mkdir -p "$ram"/{dev,proc,sys,tmp,etc,usr/bin} "$iso/boot/grub"
ln -s usr/bin "$ram/bin"
ln -s busybox "$ram/bin/sh"
install -m755 target/release/a5os-installer "$ram/bin/wizard"
bins=(/usr/bin/{busybox,setfont,gzip})
cp -L --parents "${bins[@]}" /usr/share/i18n/SUPPORTED /usr/share/X11/xkb/rules/base.lst \
    /usr/share/zoneinfo/{zone.tab,iso3166.tab} /usr/share/iso-codes/json/iso_639-2.json \
    /usr/share/consolefonts/Lat15-{Terminus12x6,TerminusBold16,TerminusBold20x10,TerminusBold24x12,TerminusBold28x14,TerminusBold32x16,DejaVu36x20,DejaVu43x24,DejaVu51x28,DejaVu59x32}.psf.gz "$ram"
ldd "${bins[@]}" "$ram/bin/wizard" | awk '/=> \// {print $3} /ld-linux/ {print $1}' | sort -u |
    while read -r lib; do install -Dm755 "$lib" "$ram$lib"; done
cat >"$ram/init" <<'INIT'
#!/bin/sh
export PATH=/bin TERM=linux LANG=C.UTF-8
busybox mount -t devtmpfs devtmpfs /dev
exec </dev/tty1 >/dev/tty1 2>&1
busybox mount -t proc proc /proc
busybox mount -t sysfs sysfs /sys
busybox setsid -c /bin/wizard --preview
busybox sleep 2
busybox poweroff -f
INIT
chmod 755 "$ram/init"
(cd "$ram" && find . -print0 | busybox cpio -0 -o -H newc -R 0:0 |
    zstd -q -T2 -6 -c >"$iso/boot/initrd")
cp "$tmp/tools/boot/vmlinuz-$kernel" "$iso/boot/vmlinuz"
cat >"$iso/boot/grub/grub.cfg" <<'GRUB'
terminal_output console
clear
echo A5OS
linux /boot/vmlinuz a5os.preview=1 quiet logo.nologo console=tty1 rdinit=/init panic=-1
initrd /boot/initrd
boot
GRUB
truncate -s 8M "$iso/efi.img"
mkfs.fat -n A5OS_BOOT "$iso/efi.img" >/dev/null
mmd -i "$iso/efi.img" ::/EFI ::/EFI/BOOT
mcopy -i "$iso/efi.img" /usr/lib/shim/shimx64.efi.signed ::/EFI/BOOT/BOOTX64.EFI
mcopy -i "$iso/efi.img" /usr/lib/grub/x86_64-efi-signed/gcdx64.efi.signed ::/EFI/BOOT/grubx64.efi
genisoimage -quiet -r -J -V A5OS_PREVIEW -e efi.img -no-emul-boot -o "$tmp/preview.iso" "$iso"
mkdir -p ../dist
install -m644 "$tmp/preview.iso" ../dist/a5os-preview-amd64.iso
(cd ../dist && sha256sum a5os-preview-amd64.iso)
