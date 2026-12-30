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
shellcheck scripts/* packaging/cage packaging/base/{select,after-update,postinst} tests/*.sh tests/vm-init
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
packaging/session --freeze "$tmp/frozen"
diff -r "$tmp/frozen" "$pkg/usr/lib/a5os-greeter/reviewed"
cmp /usr/share/doc/gnome-shell/copyright "$pkg/usr/share/doc/a5os-greeter/gnome-shell-copyright"
packaging/session --date-menu "$tmp/dateMenu.js"
cmp "$tmp/dateMenu.js" "$pkg/usr/lib/a5os-greeter/dateMenu.js"
packaging/session --layout "$tmp/layout.js"
cmp "$tmp/layout.js" "$pkg/usr/lib/a5os-greeter/layout.js"
cmp packaging/unlock.js "$pkg/usr/lib/a5os-greeter/unlock.js"
cmp src/lock.svg "$pkg/usr/lib/a5os-greeter/lock.svg"
diff -r ../packages/a5os-desktop/usr/share/backgrounds/a5os/wordmarks "$pkg/usr/lib/a5os-greeter/wordmarks"
for service in a5os-greetd a5os-unlock; do
  cmp "packaging/$service" "$pkg/etc/pam.d/$service"
  grep -Fxq "/etc/pam.d/$service" "$pkg/DEBIAN/conffiles"
done
test -x "$pkg/usr/bin/a5os-greeter"
[[ $(dpkg-deb -f "$tmp/$file" Conflicts) == gdm3 ]]
# Debian supports PAM services only in /etc. Nothing else belongs there.
[[ $(cd "$pkg" && find etc -type f | LC_ALL=C sort) == $'etc/pam.d/a5os-greetd\netc/pam.d/a5os-unlock' ]]
test ! -e "$pkg/usr/lib/pam.d"
test ! -e "$pkg/usr/lib/systemd/system"
cmp packaging/50-a5os-greeter.conf \
  "$pkg/usr/lib/systemd/user/org.gnome.Shell@a5os.service.d/50-a5os-greeter.conf"
test "$(ls -A "$pkg/DEBIAN")" = $'conffiles\ncontrol\nmd5sums'
cmp packaging/greetd.toml "$pkg/usr/share/doc/a5os-greeter/examples/greetd.toml"
../packages/a5os-session/build-deb "$tmp" "$(cat ../VERSION)"
grep -Fxq 'Exec=/usr/bin/gnome-session --session=a5os' ../packages/a5os-session/a5os.desktop
# Resolve the standalone package without an older version-locked session base.
touch "$tmp/empty-status"
apt-get --simulate --no-remove --no-install-recommends -o "Dir::State::status=$tmp/empty-status" \
  install "$tmp/$file" "$tmp"/a5os-session_*.deb > "$tmp/plan"
if grep -q '^Inst greetd ' "$tmp/plan"; then
  echo 'Unexpected activation dependency on greetd' >&2
  exit 1
fi
GREETER_BIN="$pkg/usr/bin/a5os-greeter" scripts/preview
if command -v cage >/dev/null && command -v wlr-randr >/dev/null; then
  GREETER_BIN="$pkg/usr/bin/a5os-greeter" bash tests/cursor.sh
else
  echo 'Skipping Wayland pointer checks (requires cage and wlr-randr)' >&2
fi
