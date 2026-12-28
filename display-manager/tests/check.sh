#!/usr/bin/env bash
# Runs unprivileged from a source checkout. The VM is a separate, optional run.
set -euo pipefail
cd "$(dirname "$(realpath "$0")")"/..
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
/usr/bin/python3 -I tests/session.py
shellcheck scripts/* packaging/cage packaging/base/select tests/*.sh tests/vm-init
bash tests/layout.sh
scripts/build-deb
scripts/build-deb "$tmp"
file="a5os-greeter_$(<../VERSION)_$(dpkg --print-architecture).deb"
(cd target/dist && sha256sum --check SHA256SUMS)
cmp "target/dist/$file" "$tmp/$file"
pkg="$tmp/stage"
dpkg-deb --raw-extract "$tmp/$file" "$pkg"
(cd "$pkg" && md5sum --check DEBIAN/md5sums)
test -x "$pkg/usr/lib/a5os-greeter/launch"
cmp packaging/cage "$pkg/usr/lib/a5os-greeter/cage"
test -x "$pkg/usr/lib/a5os-greeter/session"
test ! -e "$pkg/usr/lib/a5os-greeter/desktop"
test -x "$pkg/usr/lib/a5os-greeter/a5os-unlock"
test ! -u "$pkg/usr/lib/a5os-greeter/a5os-unlock"
packaging/session --stage "$tmp/expected"
packaging/session --wallpaper "$tmp/background.js"
cmp "$tmp/background.js" "$pkg/usr/lib/a5os-greeter/background.js"
diff -r "$tmp/expected" "$pkg/usr/lib/a5os-greeter/shell"
cmp /usr/share/doc/gnome-shell/copyright "$pkg/usr/share/doc/a5os-greeter/gnome-shell-copyright"
packaging/session --date-menu "$tmp/dateMenu.js"
cmp "$tmp/dateMenu.js" "$pkg/usr/lib/a5os-greeter/dateMenu.js"
cmp packaging/unlock.js "$pkg/usr/lib/a5os-greeter/unlock.js"
cmp src/lock.svg "$pkg/usr/lib/a5os-greeter/lock.svg"
cmp ../packages/a5os-desktop/usr/share/backgrounds/a5os/wordmark.svg "$pkg/usr/lib/a5os-greeter/wordmark.svg"
for service in a5os-greetd a5os-unlock; do
  cmp "packaging/$service" "$pkg/usr/lib/pam.d/$service"
done
test -x "$pkg/usr/bin/a5os-greeter"
test ! -e "$pkg/etc"
test ! -e "$pkg/usr/lib/systemd/system"
cmp packaging/50-a5os-greeter.conf \
  "$pkg/usr/lib/systemd/user/org.gnome.Shell@ubuntu.service.d/50-a5os-greeter.conf"
test "$(ls -A "$pkg/DEBIAN")" = $'control\nmd5sums'
cmp packaging/greetd.toml "$pkg/usr/share/doc/a5os-greeter/examples/greetd.toml"
grep -Fxq 'Exec=/usr/bin/gnome-session --session=ubuntu' /usr/share/wayland-sessions/ubuntu.desktop
# Resolve the standalone package without an older version-locked session base.
touch "$tmp/empty-status"
apt-get --simulate --no-remove --no-install-recommends -o "Dir::State::status=$tmp/empty-status" \
  install "$tmp/$file" > "$tmp/plan"
if grep -q '^Inst greetd ' "$tmp/plan"; then
  echo 'Unexpected activation dependency on greetd' >&2
  exit 1
fi
GREETER_BIN="$pkg/usr/bin/a5os-greeter" scripts/preview
