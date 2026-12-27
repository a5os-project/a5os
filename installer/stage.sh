#!/bin/sh
# Stage only in a freshly extracted installer root. Never run on the target.
set -eu
root=$(realpath -e "${1:?Usage: stage.sh /absolute/path/to/installer-root}")
cd "$(dirname "$(realpath "$0")")"
test -d "$root/usr" && test -d "$root/etc" && ! test "$root" -ef / &&
    test -f "$root/.a5os-installer-root" || { echo 'Expected a marked, extracted installer root' >&2; exit 1; }
for dir in usr/lib/a5os-installer usr/lib/systemd/system etc/systemd/system; do
    test "$(realpath -m "$root/$dir")" = "$root/$dir" || exit 1
done
install -Dm755 target/release/a5os-installer "$root/usr/lib/a5os-installer/wizard"
install -Dm644 units/a5os-* -t "$root/usr/lib/systemd/system"
install -d "$root/etc/systemd/system"
ln -sfn /usr/lib/systemd/system/a5os-installer.target "$root/etc/systemd/system/default.target"
for name in subiquity-server subiquity-service; do
    install -Dm644 units/installer-only.conf "$root/etc/systemd/system/snap.subiquity.$name.service.d/10-a5os.conf"
done
for unit in getty@tty1.service display-manager.service gdm.service gdm3.service greetd.service; do
    ln -sfn /dev/null "$root/etc/systemd/system/$unit"
done
rm "$root/.a5os-installer-root"
