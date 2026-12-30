#!/usr/bin/env bash
# Exercise Debian's generator with synthetic devices in a disposable root.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ -z ${A5OS_TEST_CONTAINER-} ]]; then exec tests/debian/run --root bash tests/grub.sh; fi
test -e /run/.containerenv
export LC_ALL=C
mkdir -p /boot/grub /etc/default/grub.d /usr/share/a5os /usr/lib/a5os
cp packages/a5os-desktop/usr/share/a5os/grub{.cfg,-menu.py} /usr/share/a5os/
install -m755 packages/a5os-desktop/usr/lib/a5os/grub-{colors,snapshots} /usr/lib/a5os/
cp /usr/share/grub/default/grub /etc/default/
rm -f /etc/grub.d/{20,25,30,40,41}_*
cat >/usr/sbin/grub-probe <<'PROBE'
#!/bin/sh
case "$*" in
    *--target=device*) echo /dev/fixture ;;
    *--target=fs_uuid*) echo fixture-uuid ;;
    *--target=fs*) echo ext2 ;;
esac
PROBE
touch /boot/{vmlinuz,initrd.img}-7.3-test
entry=/etc/default/grub.d/00-a5os.cfg
menu=/boot/grub/grub.cfg
menu_defaults() { /usr/bin/python3 -I /usr/share/a5os/grub-menu.py "$1"; }
export grub_mkrelpath=/usr/bin/echo
update-grub
grep -Fq "menuentry 'Debian GNU/Linux' " "$menu"
cp "$menu" /tmp/original
# A failed generation must leave the previous links and menu available.
echo 'exit 1' > /etc/default/grub.d/broken.cfg
if menu_defaults configure 2>/tmp/errors; then exit 1; fi
test ! -L "$entry"
test ! -L /etc/grub.d/06_a5os
cmp /tmp/original "$menu"
rm /etc/default/grub.d/broken.cfg
menu_defaults configure
grep -Fq "menuentry 'A5OS GNU/Linux' " "$menu"
if grep -F Debian "$menu" || grep -F background_image "$menu"; then exit 1; fi
# The menu must not change with the A5OS os-release.
cp "$menu" /tmp/branded
stock=$(readlink -f /etc/os-release)
cp "$stock" /tmp/os-release
sed 's/@VERSION_ID@/0.19/' packages/a5os-desktop/usr/share/a5os/os-release.in > "$stock"
update-grub
cmp /tmp/branded "$menu"
grep -Fq "submenu 'Advanced options for A5OS GNU/Linux' " "$menu"
grep -Fq "menuentry 'A5OS GNU/Linux, with Linux 7.3-test (recovery mode)' " "$menu"
grep -Fq 'set menu_color_normal=white/black' "$menu"
grep -Fq 'set menu_color_highlight=black/light-gray' "$menu"
# Snapshots only appear with the Btrfs layout of A5OS, which findmnt describes here.
for number in 07 45; do test -L /etc/grub.d/${number}_a5os-snapshots; done
if grep -F menu.cfg "$menu"; then exit 1; fi
printf '#!/bin/sh\necho "btrfs /@"\n' >/usr/local/bin/findmnt
chmod 755 /usr/local/bin/findmnt
update-grub
if grep -F menu.cfg "$menu"; then exit 1; fi
mkdir /.snapshots
update-grub
grep -Fxq 'search --no-floppy --fs-uuid --set=a5os_snapshots fixture-uuid' "$menu"
# shellcheck disable=SC2016
grep -Fq 'configfile "($a5os_snapshots)/@snapshots/pending.cfg"' "$menu"
# A plan comes before the first system. The list comes after the last one, so that a
# number in GRUB_DEFAULT keeps its meaning.
where() { grep -n -F -m1 "$1" "$menu" | cut -d: -f1; }
(( $(where pending.cfg) < $(where 'menuentry ') ))
(( $(where menu.cfg) > $(grep -n 'menuentry ' "$menu" | tail -1 | cut -d: -f1) ))
rm -r /.snapshots /usr/local/bin/findmnt
update-grub
cmp /tmp/branded "$menu"
for file in /tmp/original "$menu"; do
    grep -E '^[[:space:]]+(linux|initrd)[[:space:]]' "$file" > "$file.commands"
done
# Normal starts get the splash. Recovery gets the text login, not Debian's root shell.
grep -E 'linux[[:space:]].* quiet splash$' "$menu.commands" >/dev/null
recovery='systemd.unit=multi-user.target nomodeset nosplash loglevel=4'
recovery_line() { grep -A12 "(recovery mode)' " "$menu" | grep -m1 -E '^[[:space:]]+linux[[:space:]]'; }
recovery_line | grep -E " ro $recovery( |\$)" >/dev/null
if recovery_line | grep -wE 'single|quiet|splash'; then exit 1; fi
sed "s/ quiet splash$/ quiet/; s/ $recovery/ single/" "$menu.commands" | cmp /tmp/original.commands -
# A change in Debian's own file wins.
cp /etc/default/grub /tmp/default-grub
sed -i 's/^GRUB_CMDLINE_LINUX_DEFAULT=.*/GRUB_CMDLINE_LINUX_DEFAULT="nomodeset"/' /etc/default/grub
update-grub
if grep -w splash "$menu"; then exit 1; fi
cp /tmp/default-grub /etc/default/grub
# So does an administrator's own recovery mode, before or after this file.
echo 'GRUB_CMDLINE_LINUX_RECOVERY=single' >>/etc/default/grub
update-grub
recovery_line | grep -w single >/dev/null
if grep -F multi-user.target "$menu"; then exit 1; fi
cp /tmp/default-grub /etc/default/grub
echo 'GRUB_CMDLINE_LINUX_RECOVERY=emergency' >/etc/default/grub.d/zz-local.cfg
update-grub
recovery_line | grep -w emergency >/dev/null
rm /etc/default/grub.d/zz-local.cfg
# The unlock settings of an encrypted disk ask for the splash in every entry.
# shellcheck disable=SC2016
echo 'GRUB_CMDLINE_LINUX="$GRUB_CMDLINE_LINUX rd.luks.name=x=a5os-root splash"' >/etc/default/grub.d/10-a5os-encryption.cfg
update-grub
recovery_line | grep -E "$recovery .*rd.luks.name=x=a5os-root" >/dev/null
rm /etc/default/grub.d/10-a5os-encryption.cfg
update-grub
grub-script-check "$menu"
# Debian's signed loaders look for their configuration in EFI/debian only.
# Package scripts and grub-install read the title through different shells.
loader_id() {
    # shellcheck disable=SC2016
    "$@" -c '. /etc/default/grub; for f in /etc/default/grub.d/*.cfg; do [ ! -e "$f" ] || . "$f"; done
        echo "$GRUB_DISTRIBUTOR"' | tr '[:upper:]' '[:lower:]' | cut -d' ' -f1
}
for name in sh grub-install shim-signed.postinst grub-efi-amd64.postinst; do
    ln -sf /bin/sh "/tmp/$name"
    test "$(loader_id "/tmp/$name")" = debian
done
# Without the override, the same scripts would choose a directory that fails.
mv "$entry" /tmp/entry
test "$(loader_id sh)" = a5os
mv /tmp/entry "$entry"
cp /tmp/os-release "$stock"
test "$(loader_id sh)" = debian
menu_defaults configure
update-grub
grep -Fq "menuentry 'A5OS GNU/Linux' " "$menu"
echo 'exit 1' > /etc/default/grub.d/broken.cfg
if menu_defaults restore 2>/tmp/errors; then exit 1; fi
test -s "$entry"
test -x /etc/grub.d/06_a5os
for number in 07 45; do test -x /etc/grub.d/${number}_a5os-snapshots; done
rm /etc/default/grub.d/broken.cfg
menu_defaults restore
test ! -L "$entry"
for number in 07 45; do test ! -L /etc/grub.d/${number}_a5os-snapshots; done
cmp /tmp/original "$menu"
# A disabled generator must not cause the installed kernels to disappear.
mv /etc/grub.d/10_linux /tmp/
menu_defaults configure
menu_defaults restore
cmp /tmp/original "$menu"
mv /tmp/10_linux /etc/grub.d/
# Prepare a desktop image before the installer creates the first menu.
rm "$menu"
menu_defaults configure
test ! -e "$menu"
cp /usr/share/grub/default/grub /etc/default/grub
echo 'GRUB_DISTRIBUTOR=Company' >>/etc/default/grub
update-grub
grep -Fq "menuentry 'Company GNU/Linux' " "$menu"
printf '%s\n' '# hand-written' '### BEGIN /etc/grub.d/10_linux ###' > "$menu"
rm "$entry"
echo '# administrator' > "$entry"
menu_defaults configure
menu_defaults restore
grep -Fxq '# administrator' "$entry"
grep -Fxq '# hand-written' "$menu"
echo 'GRUB menu, loader directory and rollback checks passed.'
