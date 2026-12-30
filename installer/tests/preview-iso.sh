#!/usr/bin/env bash
# Local diskless UEFI preview. Never ship this fixture as installation media.
# Usage: preview-iso.sh IMAGE_BUILD_OUTPUT (needs the tools, wizard and console stages)
set -euo pipefail
umask 022
cd "$(dirname "$(realpath "$0")")"/..
if [[ ${1:-} != --inside ]]; then
    build=$(realpath -e "${1:?Usage: preview-iso.sh IMAGE_BUILD_OUTPUT}")
    mkdir -p ../dist
    exec podman run --rm --network=none --memory=4g --security-opt=label=disable -v "$build:/work:ro" \
        -v "$PWD/..:/source:ro" -v "$PWD/../dist:/out" \
        "$(image/build --image-name)" bash /source/installer/tests/preview-iso.sh --inside
fi
console=/work/roots/console
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
ram=$tmp/initramfs
iso=$tmp/iso
mkdir -p "$ram"/{dev,proc,sys,tmp,etc,usr/bin} "$iso/boot/grub"
ln -s usr/bin "$ram/bin"
ln -s busybox "$ram/bin/sh"
install -m755 /work/target/release/a5os-installer "$ram/bin/wizard"
bins=(usr/bin/{busybox,setfont,loadkeys,gzip})
(cd "$console" && cp -L --parents "${bins[@]}" usr/share/i18n/SUPPORTED usr/share/X11/xkb/rules/base.lst \
    usr/share/zoneinfo/{zone.tab,iso3166.tab} usr/share/iso-codes/json/iso_639-2.json \
    usr/share/consolefonts/Lat15-Terminus{12x6,Bold16,Bold20x10,Bold24x12,Bold28x14,Bold32x16}.psf.gz \
    usr/share/consolefonts/Lat15-DejaVu{36x20,43x24,51x28,59x32,74x40,89x48,118x64}.psf.gz "$ram")
{ for file in "${bins[@]}"; do chroot "$console" ldd "/$file" || true; done; ldd "$ram/bin/wizard"; } 2>/dev/null |
    awk '/=> \// {print $3} /ld-linux/ {print $1}' | sort -u |
    while read -r lib; do install -Dm755 "$console$lib" "$ram$lib"; done
mkdir -p "$ram/usr/lib/a5os-installer/keymaps"
python3 -I keymaps.py "$console/usr/share/X11/xkb/rules/base.lst" "$ram/usr/lib/a5os-installer/keymaps"
cat >"$ram/init" <<'INIT'
#!/bin/sh
export PATH=/bin TERM=linux LANG=C.UTF-8
busybox mount -t devtmpfs devtmpfs /dev
exec </dev/tty1 >/dev/tty1 2>&1
busybox mount -t proc proc /proc
busybox mount -t sysfs sysfs /sys
loadkeys --quiet /usr/lib/a5os-installer/keymaps/us.kmap
busybox setsid -c /bin/wizard --preview
busybox sleep 2
busybox poweroff -f
INIT
chmod 755 "$ram/init"
(cd "$ram" && find . -print0 | cpio --quiet --null -o -H newc --owner=0:0 | zstd -q -T2 -6 -c >"$iso/boot/initrd")
cp /work/boot/vmlinuz "$iso/boot/vmlinuz"
cat >"$iso/boot/grub/grub.cfg" <<'GRUB'
terminal_output console
clear
echo A5OS
linux /boot/vmlinuz a5os.preview=1 quiet logo.nologo console=tty1 rdinit=/init panic=-1
initrd /boot/initrd
boot
GRUB
truncate -s 8M "$iso/efi.img"
mformat -i "$iso/efi.img" -F -v A5OS_BOOT ::
mmd -i "$iso/efi.img" ::/EFI ::/EFI/BOOT
mcopy -i "$iso/efi.img" /usr/lib/shim/shimx64.efi.signed ::/EFI/BOOT/BOOTX64.EFI
mcopy -i "$iso/efi.img" /usr/lib/grub/x86_64-efi-signed/gcdx64.efi.signed ::/EFI/BOOT/grubx64.efi
# GRUB's built-in search looks for this file on the medium.
mkdir "$iso/.disk"
echo 'A5OS installer preview amd64' >"$iso/.disk/info"
xorriso -as mkisofs -quiet -r -J -V A5OS_PREVIEW -e efi.img -no-emul-boot -o "$tmp/preview.iso" "$iso"
install -m644 "$tmp/preview.iso" /out/a5os-preview-amd64.iso
(cd /out && sha256sum a5os-preview-amd64.iso)
