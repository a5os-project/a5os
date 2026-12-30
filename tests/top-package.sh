#!/usr/bin/env bash
# Run under podman unshare. Exercise real dpkg triggers in a disposable root.
set -euo pipefail
[[ $# == 1 && -f $1 && $EUID == 0 ]] || exit 2
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
root=$tmp/root
mkdir -p "$root"/{var/lib/dpkg/{info,updates,triggers},var/log,dev,usr/bin} "$tmp/stock"/{DEBIAN,usr/bin}
touch "$root/var/lib/dpkg/status" "$root/dev/null"
# Satisfy the GTK dependencies for trigger processing without installing a desktop.
dpkg-deb -f "$1" Depends | tr ',' '\n' | awk '{
    print "Package: " $1
    print "Version: 9999\nStatus: install ok installed\nArchitecture: amd64"
    print "Maintainer: Test <test@example.invalid>\nDescription: fixture\n"
}' > "$root/var/lib/dpkg/status"
ln -s usr/bin "$root/bin"
bins=(/usr/bin/{sh,dpkg-divert,dpkg-query,ln,readlink,rm})
libs=$(ldd "${bins[@]}" | awk '/=> \// {print $3} $1 ~ /^\// {print $1}' | grep -v ':$' | sort -u)
mapfile -t libraries <<<"$libs"
cp -L --parents "${bins[@]}" "${libraries[@]}" "$root/"
commands=(btop gh hyperfine)
for command in "${commands[@]}"; do echo original > "$tmp/stock/usr/bin/$command"; done
cat > "$tmp/stock/DEBIAN/control" <<CONTROL
Package: btop
Version: 1
Architecture: all
Maintainer: Test <test@example.invalid>
Description: fixture
CONTROL
dpkg-deb --build "$tmp/stock" "$tmp/btop.deb"
dpkg_fixture() {
  dpkg --log=/dev/null --root="$root" "$@" 2>"$tmp/errors" || { tail -12 "$tmp/errors"; exit 1; }
}
check_stock() {
  local name
  for name in "${commands[@]}"; do grep -q original "$root/usr/bin/$name"; done
}
check_links() {
  test "$(readlink "$root/usr/bin/btop")" = a5top
  for name in gh hyperfine; do
    test "$(readlink "$root/usr/bin/$name")" = "../lib/a5os/$name"
    test -x "$root/usr/bin/$name"
  done
}
dpkg_fixture -i "$tmp/btop.deb"
dpkg_fixture -i "$1"
check_stock
dpkg_fixture -P btop
check_links
dpkg_fixture -i "$1"
check_links
dpkg_fixture -P a5os-apps
for name in "${commands[@]}"; do test ! -L "$root/usr/bin/$name"; done
ln -s /opt/local/gh "$root/usr/bin/gh"
echo custom > "$root/usr/bin/hyperfine"
dpkg_fixture -i "$1"
dpkg_fixture -P a5os-apps
test "$(readlink "$root/usr/bin/gh")" = /opt/local/gh
grep -qx custom "$root/usr/bin/hyperfine"
rm "$root/usr/bin/"{gh,hyperfine}
dpkg_fixture -i "$1"
check_links
dpkg_fixture -i "$tmp/btop.deb"
check_stock
dpkg_fixture -P a5os-apps
check_stock
echo 'Verified both installation orders and purges'
