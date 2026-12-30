#!/usr/bin/env bash
# Debian 14 amd64. No host disks, networking, package installs or sudo.
set -euo pipefail
umask 022
cd "$(dirname "$(realpath "$0")")"/..
deb=target/dist/a5os-greeter_$(<../VERSION)_amd64.deb
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
root=$tmp/guest
mkdir -p "$root"/{dev,proc,sys,tmp,run,etc/pam.d,home/mira,var/lib/greetd,usr/bin,usr/sbin}
(
  cd "$tmp"
  apt-get download greetd cage wlr-randr libwlroots-0.20 libseat1 libliftoff0 libxcb-render-util0 \
    libxcb-xinput0 libxcb-composite0 libxcb-ewmh2 libxcb-icccm4 libxcb-errors0 cpio \
    "linux-binary-${KERNEL:-$(uname -r)}"
  for archive in *.deb; do dpkg-deb -x "$archive" tools; done
)
dpkg-deb -x "$deb" "$root"
cp "$tmp/tools/usr/sbin/greetd" "$root/usr/sbin/"
cp "$tmp/tools/usr/bin/"{cage,wlr-randr} "$root/usr/bin/"
libs=/usr/lib/x86_64-linux-gnu
bins=(/usr/sbin/unix_chkpwd /usr/bin/{Xvfb,xkbcomp,xdotool,busybox,dbus-run-session,dbus-daemon} "$libs"/security/{pam_unix,pam_env}.so)
cp -L --parents /usr/lib/gnome-shell/libshell-51.so "${bins[@]}" "$root"
LD_LIBRARY_PATH="$tmp/tools$libs" ldd "${bins[@]}" "$root"/usr/{bin/{cage,wlr-randr,a5os-greeter},lib/a5os-greeter/{launch,session},sbin/greetd} |
  awk '/=> \// {print $3} /ld-linux/ {print $1}' | sort -u |
  while read -r lib; do install -Dm755 "$lib" "$root${lib#"$tmp/tools"}"; done
tar -C / -cf - usr/share/{X11/xkb,xkeyboard-config-2,dbus-1/session.conf,glib-2.0/schemas/gschemas.compiled} | tar -C "$root" -xf -
install -Dm644 -t "$root/usr/share/fonts/truetype/a5os-geist" ../packages/a5os-session/fonts/*.ttf
ln -s usr/bin "$root/bin"
ln -s busybox "$root/bin/sh"
echo '<fontconfig><dir>/usr/share/fonts</dir><cachedir>/tmp/fonts</cachedir></fontconfig>' > "$root/etc/fonts.conf"
sed 's|command = .*|command = "/nested"|' \
  "$root/usr/share/doc/a5os-greeter/examples/greetd.toml" > "$root/etc/greetd.toml"
install -m755 tests/vm-init "$root/init"
(
  cd "$root"
  find . -print0 | "$tmp/tools/usr/bin/cpio" --quiet --null -o -H newc --owner=0:0 > "$tmp/ramfs"
)
timeout 60 qemu-system-x86_64 -accel kvm -cpu host -m 1024 -smp 2 -nodefaults -no-reboot \
  -display none -device VGA -nic none -serial stdio -kernel "$tmp"/tools/usr/lib/modules/*/vmlinuz \
  -initrd "$tmp/ramfs" -append 'console=ttyS0 quiet panic=-1' | tee "$tmp/log"
grep -q 'pam_authenticate: AUTH_ERR' "$tmp/log"
grep -q '^A5OS_LAYOUT_OK' "$tmp/log"
grep -q '^A5OS_VT_QUIET' "$tmp/log"
grep -q '^A5OS_VM_OK' "$tmp/log"
