#!/usr/bin/env bash
# Runs unprivileged from a source checkout. The VM is a separate, optional run.
set -euo pipefail
cd "$(dirname "$(realpath "$0")")"/..
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
shellcheck scripts/* packaging/launch tests/*.sh tests/vm-init
scripts/build-deb
scripts/build-deb "$tmp"
file="a5os-greeter_$(<../VERSION)_$(dpkg --print-architecture).deb"
(cd target/dist && sha256sum --check SHA256SUMS)
cmp "target/dist/$file" "$tmp/$file"
pkg="$tmp/stage"
dpkg-deb --raw-extract "$tmp/$file" "$pkg"
(cd "$pkg" && md5sum --check DEBIAN/md5sums)
test -x "$pkg/usr/lib/a5os-greeter/launch"
test -x "$pkg/usr/bin/a5os-greeter"
test ! -e "$pkg/etc"
test ! -e "$pkg/usr/lib/systemd"
test "$(ls -A "$pkg/DEBIAN")" = $'control\nmd5sums'
cmp packaging/greetd.toml "$pkg/usr/share/doc/a5os-greeter/examples/greetd.toml"
grep -Fxq 'Exec=/usr/bin/gnome-session --session=ubuntu' /usr/share/wayland-sessions/ubuntu.desktop
apt-get --simulate --no-remove install "$tmp/$file" > "$tmp/plan"
if grep -q '^Inst greetd ' "$tmp/plan"; then
  echo 'Unexpected activation dependency on greetd' >&2
  exit 1
fi
GREETER_BIN="$pkg/usr/bin/a5os-greeter" scripts/preview
