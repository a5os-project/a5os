#!/bin/bash
# Runs inside the image builder container for vm.sh. Assembles a small guest
# from the finished Debian roots: the real console, kernel, GRUB, shim and
# account tools, with a miniature desktop payload in place of the full one.
set -euo pipefail
console=/work/roots/console
desktop_root=/work/roots/desktop
source=/source/installer
version=$(basename "$console"/usr/lib/modules/*)
tmp=/out
ram=$tmp/initramfs
live=$tmp/live
desktop=$tmp/desktop
iso=$tmp/iso
mkdir -p "$ram"/{dev,proc,sys,rw,medium,lower,new,bin} "$iso"/{live,a5os,.disk}

# The console exactly as the image builder stages it.
cp -a "$console" "$live"
ln -s ../lib/snapd/snapd "$live/usr/bin/snap"
if "$source/stage.sh" "$live" /work/target/release/a5os-installer 2>"$tmp/rejection"; then exit 1; fi
grep -q 'Found /usr/bin/snap' "$tmp/rejection"
rm "$live/usr/bin/snap"
"$source/stage.sh" "$live" /work/target/release/a5os-installer
for layout in us dk; do test -s "$live/usr/lib/a5os-installer/keymaps/$layout.kmap"; done
[[ $(cat "$live/usr/lib/a5os-installer/keymaps/us.dead") == '' ]]
[[ $(cat "$live/usr/lib/a5os-installer/keymaps/dk.dead") == '^`~' ]]
# Power off is the wizard's last step. The guest still has checks to run.
printf '#!/bin/sh\nexit 0\n' >"$live/usr/bin/systemctl.fixture"
chmod 755 "$live/usr/bin/systemctl.fixture"
mv "$live/usr/bin/systemctl.fixture" "$live/usr/bin/systemctl"
if [[ $ENCRYPTED == true ]]; then
    touch "$live/encrypted"
    # Setup holds both secrets whenever it starts this tool. Keep what every
    # process shows to others at that moment, and look for them afterwards.
    mv "$live/usr/sbin/cryptsetup" "$live/usr/sbin/cryptsetup.real"
    cat >"$live/usr/sbin/cryptsetup" <<'WATCH'
#!/bin/sh
for process in /proc/[0-9]*; do
    # Only this test's own shell has the passphrase in its script.
    grep -qa A5OS_GUEST_OK "$process/cmdline" || cat "$process/cmdline" "$process/environ"
done >>/run/visible 2>/dev/null
exec /usr/sbin/cryptsetup.real "$@"
WATCH
    # The first filesystem goes away right after encryption. The recovery key has
    # to be gone from setup's memory by then, long before the closing page.
    mv "$live/usr/bin/umount" "$live/usr/bin/umount.real"
    cat >"$live/usr/bin/umount" <<'MEMORY'
#!/bin/sh
if grep -qa a5os-installer/wizard "/proc/$PPID/cmdline" && test ! -e /run/memory; then
    while read -r range mode _; do
        case $mode in rw*) ;; *) continue ;; esac
        from=$((0x${range%-*} / 4096))
        dd if="/proc/$PPID/mem" bs=4096 skip="$from" count="$((0x${range#*-} / 4096 - from))"
    done <"/proc/$PPID/maps" >/run/memory 2>/dev/null
fi
exec /usr/bin/umount.real "$@"
MEMORY
    chmod 755 "$live/usr/sbin/cryptsetup" "$live/usr/bin/umount"
fi
if [[ -n $CANDIDATE ]]; then touch "$live/benchmark"; fi
console_image() {
    mksquashfs "$live" "$iso/live/filesystem.squashfs" -noappend -quiet -no-progress -comp zstd -Xcompression-level 3
}

# A tiny initramfs mounts that console the way live-boot does. The full ISO
# test covers live-boot itself. Number the modules in their loading order.
cp "$console/usr/bin/busybox" "$ram/bin/"
ln -s busybox "$ram/bin/sh"
# Debian links BusyBox dynamically. Check here that its shell can start.
chroot "$console" ldd /usr/bin/busybox | awk '/=> \// {print $3} /ld-linux/ {print $1}' |
    while read -r lib; do install -Dm755 "$console$lib" "$ram$lib"; done
chroot "$ram" /bin/sh -c 'exec busybox true'
n=10
declare -A added
for module in virtio_pci virtio_blk isofs loop squashfs overlay; do
    while read -r kind path _; do
        [[ $kind == insmod && -z ${added[$path]:-} ]] || continue
        added[$path]=1
        file=$ram/$((n++))-$(basename "$path")
        case $path in
            *.xz) xz -dc "$path" >"${file%.xz}" ;;
            *.zst) zstd -qdc "$path" >"${file%.zst}" ;;
            *) cp "$path" "$file" ;;
        esac
    done < <(modprobe -d "$console" -S "$version" --show-depends "$module")
done
cat >"$ram/modprobe" <<'MODPROBE'
#!/bin/sh
exec /bin/busybox chroot /new /usr/sbin/modprobe "$@"
MODPROBE
cat >"$ram/init" <<'INIT'
#!/bin/sh
export PATH=/usr/sbin:/usr/bin:/sbin:/bin TERM=linux LANG=C.UTF-8
busybox mount -t devtmpfs devtmpfs /dev
exec </dev/ttyS0 >/dev/ttyS0 2>&1
busybox mount -t proc proc /proc
busybox mount -t sysfs sys /sys
for file in /*.ko; do busybox insmod "$file"; done
echo /modprobe >/proc/sys/kernel/modprobe
busybox sleep 1
find_medium() {
    # The label sits at a fixed place in the ISO volume descriptor.
    for dev in /dev/vd?; do
        label=$(busybox dd if="$dev" bs=1 skip=32808 count=32 2>/dev/null | busybox tr -d ' ')
        if [ "$label" = "$1" ]; then echo "$dev"; return; fi
    done
}
busybox mount -t iso9660 -o ro "$(find_medium A5OS_TEST)" /medium
busybox mount -t squashfs -o loop,ro /medium/live/filesystem.squashfs /lower
busybox mount -t tmpfs tmpfs /rw
busybox mkdir /rw/upper /rw/work
busybox mount -t overlay overlay -o lowerdir=/lower,upperdir=/rw/upper,workdir=/rw/work /new
for fs in dev proc sys; do busybox mount --bind "/$fs" "/new/$fs"; done
busybox mount -t tmpfs tmpfs /new/run
export SYSTEMD_IN_CHROOT=0 GOOD="$(find_medium A5OS_TEST)" BAD="$(find_medium A5OS_BAD)"
busybox mkdir -p /new/run/live/medium
busybox mount -t iso9660 -o ro "$GOOD" /new/run/live/medium
busybox stty cols 90 rows 28
busybox chroot /new /bin/sh -ec '
# Udev can miss that a tool wrote to a disk, if it reads the disk at that moment.
# Here it always does, so setup has to ask wherever it needs a new name. Like its
# service, setup has no network, and there it cannot hear what udev announces.
echo "SUBSYSTEM==\"block\", OPTIONS+=\"nowatch\"" >/etc/udev/rules.d/99-a5os-test.rules
/usr/lib/systemd/systemd-udevd --daemon
udevadm trigger --action=add --subsystem-match=block
udevadm settle
medium=/run/live/medium
unshare --net /usr/lib/a5os-installer/wizard --install
test ! -e /run/a5os-installer
for part in /dev/vd?1; do test ! -e "$part"; done
echo A5OS_CANCEL_OK
umount $medium
mount -t iso9660 -o ro "$BAD" $medium
if unshare --net /usr/lib/a5os-installer/wizard --install; then exit 1; fi
test ! -e /run/a5os-installer
for part in /dev/vd?1; do test ! -e "$part"; done
echo A5OS_CORRUPTION_OK
umount $medium
mount -t iso9660 -o ro "$GOOD" $medium
unshare --net /usr/lib/a5os-installer/wizard --install
test ! -e /dev/mapper/a5os-root
if test -e /encrypted; then
    set -- /dev/vd?3
    test "$#" = 1 && test -b "$1"
    disk=${1%3}
    test "$(blkid -p -s TYPE -o value "$1")" = crypto_LUKS
    cryptsetup luksDump "$1" | grep -q "argon2id"
    cryptsetup luksDump "$1" | grep -q "allow-discards"
    echo A5OS_NEEDS_RECOVERY
    read -r recovery
    test "${#recovery}" = 39
    # The passphrase has the slow slot. Both work without the other one.
    cryptsetup luksDump "$1" | grep -A8 "^  0: luks2" | grep -q "argon2id"
    cryptsetup luksDump "$1" | grep -A8 "^  1: luks2" | grep -q "pbkdf2"
    cryptsetup luksDump "$1" | grep -A1 "0: systemd-recovery" | grep -Eq "Keyslot: +1$"
    test "$(cryptsetup luksDump "$1" | grep -c "^  [0-9]*: luks2")" = 2
    printf %s "$recovery" | cryptsetup open --test-passphrase --key-slot=1 --key-file=- "$1"
    printf %s "vault-fixture-pass" | cryptsetup open --test-passphrase --key-slot=0 --key-file=- "$1"
    for wrong in "${recovery}x" "${recovery%?}" "$recovery vault-fixture-pass"; do
        if printf %s "$wrong" | cryptsetup open --test-passphrase --key-file=- "$1"; then exit 1; fi
    done
    grep -Eq "Discarded /dev/vd[a-z] before|cannot discard" /run/a5os-installer/install.log
    if printf %s "vault-fixture-passx" | cryptsetup open --key-file=- "$1" test; then exit 1; fi
    printf %s "vault-fixture-pass" | cryptsetup open --key-file=- "$1" test
    root=/dev/mapper/test
    mount -t btrfs -o subvol=/@ $root /tmp
    # The kernel belongs on /boot alone, with no copy left underneath it.
    test -z "$(ls -A /tmp/boot)"
    mount "${disk}2" /tmp/boot
    test -s /tmp/boot/vmlinuz-KERNEL && test -s /tmp/boot/initrd.img-KERNEL
    id=$(blkid -p -s UUID -o value "$1")
    test "$(cat /tmp/etc/crypttab)" = "a5os-root UUID=$id none luks,discard"
    grep -q "rd.luks.name=$id=a5os-root splash" /tmp/boot/grub/grub.cfg
    grep -q "^UUID=$(blkid -p -s UUID -o value "${disk}2") /boot ext4" /tmp/etc/fstab
    # Neither secret in the log or in a process list. The target follows below.
    grep -qa "luksAddKey" /run/visible
    half=${recovery%-*-*-*-*}
    test "${#half}" = 19
    for secret in "vault-fixture" "$half" "${recovery#"$half-"}"; do
        if grep -qaF -e "$secret" /run/a5os-installer/install.log /run/visible; then exit 1; fi
    done
    grep -qa "a5os-root" /run/memory
    for secret in "$half" "${recovery#"$half-"}"; do
        if grep -qaF -e "$secret" /run/memory; then exit 1; fi
    done
else
    set -- /dev/vd?2
    test "$#" = 1 && test -b "$1"
    disk=${1%2}
    test ! -e "${disk}3"
    root=$1
    mount -t btrfs -o subvol=/@ $root /tmp
    test ! -e /tmp/etc/crypttab
fi
id=$(blkid -p -s UUID -o value $root)
# Everything that belongs to another subvolume leaves an empty place in @.
for place in home var/log var/lib/flatpak .snapshots; do
    test -d /tmp/$place && test -z "$(ls -A /tmp/$place)"
done
while read -r name place; do
    echo "UUID=$id $place btrfs noatime,compress=zstd:1,subvol=/$name 0 0"
done >/run/layout <<LAYOUT
@ /
@home /home
@log /var/log
@flatpak /var/lib/flatpak
@snapshots /.snapshots
LAYOUT
grep " btrfs " /tmp/etc/fstab | cmp - /run/layout
while read -r _ place _ options _; do
    test "$place" = / || mount -t btrfs -o "$options" $root "/tmp$place"
done </run/layout
if test -e /tmp/etc/crypttab; then
    # Search every subvolume, so only now. The logs and home folders have their own.
    for secret in "vault-fixture" "$half" "${recovery#"$half-"}"; do
        if grep -rqaF -e "$secret" /tmp; then exit 1; fi
    done
fi
test -d /tmp/home/mira && test -e /tmp/var/lib/flatpak/repo/config
test "$(stat -c "%a %u %g" /tmp/.snapshots)" = "700 0 0" && test -z "$(ls -A /tmp/.snapshots)"
btrfs subvolume list /tmp | cut -d" " -f5- | sort >/run/found
printf "top level 5 path %s\n" @ @flatpak @home @log @snapshots | cmp - /run/found
btrfs subvolume get-default /tmp | grep -q "^ID 5 "
# Setup grew the image to the whole partition, down to a multiple of 4 KiB.
bytes=$(blockdev --getsize64 $root)
btrfs inspect-internal dump-super $root | grep -q "^total_bytes[[:space:]]*$((bytes / 4096 * 4096))$"
udevadm info --query=property --name "$disk" | grep -q "TEST-0001"
grep -q "^UUID=.* /boot/efi vfat" /tmp/etc/fstab
grep "^[[:space:]]*linux[[:space:]]" /tmp/boot/grub/grub.cfg | grep -q "rootflags=subvol=@ "
grep -q "^mira:" /tmp/etc/passwd
grep -q "^mira:[$]6[$]" /tmp/etc/shadow
grep -q "forky-security" /tmp/etc/apt/sources.list.d/debian.sources
test "$(cat /tmp/etc/locale.gen)" = "en_US.UTF-8 UTF-8"
test ! -e /tmp/etc/timezone && test "$(readlink /tmp/etc/localtime)" = /usr/share/zoneinfo/UTC
test -s /tmp/boot/grub/grub.cfg
mount "${disk}1" /tmp/boot/efi
# Firmware starts the fallback path. fbx64 then restores the named entry.
for file in debian/shimx64.efi debian/grubx64.efi debian/mmx64.efi debian/grub.cfg debian/BOOTX64.CSV \
            BOOT/BOOTX64.EFI BOOT/fbx64.efi; do
    test -s "/tmp/boot/efi/EFI/$file" || { echo "Missing $file"; ls -R /tmp/boot/efi; exit 1; }
done
if test ! -e /encrypted; then grep -q "^set prefix=.*/@/boot/grub" /tmp/boot/efi/EFI/debian/grub.cfg; fi
tr -d "\000" </tmp/boot/efi/EFI/debian/BOOTX64.CSV | grep -q "^shimx64.efi,A5OS,,"
cmp /tmp/boot/efi/EFI/BOOT/BOOTX64.EFI /tmp/usr/lib/shim/shimx64.efi.signed
cmp /tmp/boot/efi/EFI/debian/grubx64.efi /tmp/usr/lib/grub/x86_64-efi-signed/grubx64.efi.signed
umount /tmp/boot/efi
if test ! -e /benchmark; then
    test /tmp/etc/login.defs -ef /tmp/etc/login.copy
    test "$(stat -c %a /tmp/etc/login.copy)" = 640
    test ! -e /tmp/rebuilt-initrd
    test -f /tmp/opted-out
fi
if grep -q "tinykey" /run/a5os-installer/install.log; then exit 1; fi
if test -e /encrypted; then umount /tmp/boot; fi
umount /tmp/.snapshots /tmp/var/lib/flatpak /tmp/var/log /tmp/home /tmp
btrfs check --readonly --check-data-csum $root
if test -d /usr/lib/a5os-installer/desktop; then
    # A new identity. The one from the image stays inside, and no copy of the
    # superblock is left from the filesystem that used the partition before.
    template=a5050000-0000-4000-8000-000000000000
    test "$id" != $template
    btrfs inspect-internal dump-super -a $root >/run/supers
    test "$(grep -c "^superblock: bytenr=" /run/supers)" = 3
    test "$(grep -c "^fsid[[:space:]]*$id" /run/supers)" = 3
    test "$(grep -c "^metadata_uuid[[:space:]]*$template" /run/supers)" = 3
fi
if test -e /encrypted; then cryptsetup close test; fi
echo A5OS_GUEST_OK
' || { busybox echo A5OS_GUEST_FAILED; busybox tail -n 40 /new/run/a5os-installer/install.log
    busybox chroot /new /bin/sh -c 'blkid -p /dev/vd*; busybox tail -n 12 /proc/filesystems; busybox head -n 12 /proc/modules'
    busybox dmesg | busybox tail -n 12; }
busybox poweroff -f
INIT
sed -i "s/KERNEL/$version/g" "$ram/init"
chmod 755 "$ram/init" "$ram/modprobe"
(cd "$ram" && find . -print0 | cpio --quiet --null -o -H newc --owner=0:0 | zstd -q -3) >"$tmp/initrd"
cp /work/boot/vmlinuz "$tmp/vmlinuz"

echo A5OS >"$iso/.disk/a5os-installer"
payload=$iso/a5os/a5os.squashfs
if [[ $PACKED == true ]]; then payload=$iso/a5os/a5os.btrfs.zst; fi
echo "version: 2
sources: [{default: true, id: a5os, type: fsimage, path: ${payload##*/}, variant: desktop}]" >"$iso/a5os/install-sources.yaml"
make_iso() { xorriso -as mkisofs -follow-links -iso-level 3 -quiet -R -V "$1" -o "$2" "$iso"; }
if [[ $PACKED == false ]]; then
    console_image
    echo corrupt >"$payload"
    printf '%064d\n' 0 >"$payload.sha256"
    make_iso A5OS_BAD "$tmp/bad.iso"
    rm "$payload" "$payload.sha256"
fi
if [[ -n $CANDIDATE ]]; then
    ln -s /candidate/desktop "$payload"
    cp /candidate/checksum "$payload.sha256"
    make_iso A5OS_TEST "$tmp/live.iso"
    exit
fi

# Real Debian loader and account tools with a few configuration files.
binaries() {
    local file
    for file in "$@"; do
        (cd "$desktop_root" && cp -L --parents ".$file" "$desktop")
        # A script has no libraries of its own.
        { chroot "$desktop_root" ldd "$file" 2>/dev/null || true; } |
            awk '/=> \// {print $3} /ld-linux/ {print $1}'
    done | sort -u | while read -r lib; do install -Dm755 "$desktop_root$lib" "$desktop$lib"; done
}
mkdir -p "$desktop"/{etc/{default,apt/sources.list.d},run,tmp,usr/{bin,sbin,lib},sys,dev,proc,home,boot/efi,var/lib}
for name in bin sbin lib; do ln -s "usr/$name" "$desktop/$name"; done
if [[ -L $desktop_root/lib64 ]]; then ln -s "$(readlink "$desktop_root/lib64")" "$desktop/lib64"; fi
mkdir -p "$desktop/usr/lib64"
binaries /usr/sbin/{grub-install,grub-probe,useradd,chpasswd} /usr/bin/{bash,cat,cut,grub-mkrelpath,true}
ln -s bash "$desktop/usr/bin/sh"
(cd "$desktop_root" && cp -a --parents usr/lib/grub/{x86_64-efi,x86_64-efi-signed} usr/lib/shim usr/share/zoneinfo/Etc/UTC \
    usr/share/zoneinfo/UTC etc/login.defs etc/apt/sources.list.d/debian.sources etc/apt/sources.list.d/a5os.sources \
    usr/share/a5os/stable.sources usr/bin/systemd-cryptsetup "$desktop")
ln -s /proc/mounts "$desktop/etc/mtab"
echo 'root:x:0:0:root:/root:/bin/bash' >"$desktop/etc/passwd"
printf '%s\n' 'root:x:0:' 'adm:x:4:' 'sudo:x:27:' >"$desktop/etc/group"
echo 'root:!:19000:0:99999:7:::' >"$desktop/etc/shadow"
mkdir -p "$desktop"/{usr/lib/a5os-greeter,usr/share/{a5os,applications},var/lib/flatpak/repo,usr/lib/modules}
mkdir "$desktop/usr/lib/modules/$version"
touch "$desktop"/usr/bin/{harbor,flatpak,a5os-software,gnome-firmware} "$desktop"/usr/share/a5os/{browser,updates}.py \
    "$desktop/usr/share/applications/org.chromium.Chromium.desktop" "$desktop/var/lib/flatpak/repo/config"
chmod 640 "$desktop/etc/login.defs"
ln "$desktop/etc/login.defs" "$desktop/etc/login.copy"
echo fixture >"$desktop/usr/lib/modules/$version/modules.dep"
echo fixture >"$desktop/boot/vmlinuz-$version"
echo fixture >"$desktop/boot/initrd.img-$version"
(cd "$desktop" && sha256sum "boot/vmlinuz-$version" "boot/initrd.img-$version" >usr/share/a5os/generic-initramfs.sha256)
stub() { printf '#!/bin/sh\n%s\n' "$2" >"$desktop/$1"; chmod 755 "$desktop/$1"; }
for file in usr/bin/dracut usr/sbin/update-initramfs; do stub "$file" 'echo unexpected >/rebuilt-initrd'; done
for file in usr/bin/{systemctl,apt-get} usr/sbin/{locale-gen,update-locale} usr/lib/a5os-greeter/select; do stub "$file" 'exit 0'; done
stub usr/bin/localedef 'echo en_US.utf8'
stub usr/bin/python3 'if [ "$*" = "-I /usr/share/a5os/updates.py set stable off" ]; then echo yes >/opted-out; fi'
cat >"$desktop/usr/sbin/update-grub" <<'GRUB'
#!/bin/sh
GRUB_CMDLINE_LINUX=
for file in /etc/default/grub.d/*.cfg; do if [ -e "$file" ]; then . "$file"; fi; done
echo "# $GRUB_CMDLINE_LINUX" >/boot/grub/grub.cfg
# The words that Debian's 10_linux writes for a Btrfs root.
root=$(grub-probe --target=fs_uuid /)
echo "menuentry A5OS {
    linux $(grub-mkrelpath /boot)/vmlinuz root=UUID=$root ro rootflags=subvol=$(grub-mkrelpath / | cut -c2-) $GRUB_CMDLINE_LINUX quiet
}" >>/boot/grub/grub.cfg
cat >>/boot/grub/grub.cfg <<'CFG'
serial --speed=115200
terminal_output serial
echo A5OS_GRUB_OK
echo LOCKDOWN-$lockdown
halt
CFG
GRUB
chmod 755 "$desktop/usr/sbin/update-grub"
if [[ $PACKED == true ]]; then
    # The same steps as pack-desktop.sh, on a root small enough to split by hand.
    layout=$tmp/layout
    mkdir -p "$layout" "$desktop/var/log"
    mkdir -m 700 "$layout/@snapshots"
    for part in @home:home @log:var/log @flatpak:var/lib/flatpak; do
        mv "$desktop/${part#*:}" "$layout/${part%%:*}"
        mkdir "$desktop/${part#*:}"
    done
    mv "$desktop" "$layout/@"
    "$source/image/filesystem" "$layout" "$tmp/root.btrfs"
    checks=$live/usr/lib/a5os-installer/desktop
    mkdir -p "$checks"/{etc,usr/share/a5os}
    for file in etc/passwd etc/group usr/share/a5os/generic-initramfs.sha256; do
        cp "$layout/@/$file" "$checks/$file"
    done
    /work/target/release/examples/pack "$tmp/root.btrfs" "$payload"
    "$source/image/digests.py" "$payload" "$checks"
    console_image
    make_iso A5OS_TEST "$tmp/live.iso"
    # Damage one byte in the middle. The digests on the medium stay as they are.
    middle=$(($(stat -c %s "$payload") / 2))
    byte=$(od -An -tu1 -j "$middle" -N 1 "$payload")
    printf '%b' "\\x$(printf %02x $((byte ^ 1)))" | dd of="$payload" bs=1 seek="$middle" conv=notrunc status=none
    make_iso A5OS_BAD "$tmp/bad.iso"
    # An older, larger Btrfs filesystem in the place of the new partition.
    # Its three superblocks lie at fixed distances from the start.
    truncate -s 298G "$tmp/older"
    mkfs.btrfs --quiet "$tmp/older"
    for offset in 65536 67108864 274877906944; do
        dd if="$tmp/older" bs=4096 skip=$((offset / 4096)) count=1 status=none
    done >"$tmp/older-superblocks"
    rm "$tmp/older"
    exit
fi
mksquashfs "$desktop" "$payload" -comp zstd -b 1M -noappend -all-root -quiet -no-progress
sha256sum "$payload" | cut -d' ' -f1 >"$payload.sha256"
make_iso A5OS_TEST "$tmp/live.iso"
