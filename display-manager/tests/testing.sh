#!/usr/bin/env bash
# Validate local package relationships and content without installing anything.
set -euo pipefail
cd "$(dirname "$(realpath "$0")")"/..
version=$(<../VERSION)
setdir="$PWD/../dist"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
(cd "$setdir" && sha256sum --check SHA256SUMS && [[ $(wc -l <SHA256SUMS) == 10 ]])
mapfile -t packages < <(awk -v path="$setdir/" '{print path $2}' "$setdir/SHA256SUMS")
[[ ${#packages[@]} == 10 ]]
for package in desktop greeter session-base harbor lumen screen-capture apps; do
    [[ $(dpkg-deb -f "$setdir/a5os-${package}_${version}_"*.deb Version) == "$version" ]]
done
for package in flow-torrent a5os-sculta xdg-desktop-portal-gnome; do
    [[ $(dpkg-deb -f "$setdir/${package}_"*.deb Package) == "$package" ]]
done
desktop=$(dpkg-deb -f "$setdir"/a5os-desktop_"${version}"_*.deb Depends)
[[ $desktop == *"a5os-session-base (= $version)"* && $desktop != *ubuntu-desktop-minimal* ]]
base=$tmp/base
dpkg-deb -R "$setdir"/a5os-session-base_"${version}"_*.deb "$base"
(cd "$base" && md5sum --check DEBIAN/md5sums)
cmp packaging/base/select "$base/usr/lib/a5os-greeter/select"
test -x "$base/usr/lib/a5os-greeter/select"
cmp packaging/greetd.toml "$base/usr/share/a5os-greeter/greetd.toml"
cmp packaging/base/50-a5os.conf "$base/usr/lib/systemd/system/greetd.service.d/50-a5os.conf"
for unit in a5os-shell-check.path a5os-shell-check.service; do
    cmp "packaging/base/$unit" "$base/usr/lib/systemd/system/$unit"
done
test ! -e "$base/etc"
[[ $(ls -A "$base/DEBIAN") == $'control\nmd5sums' ]]
/usr/bin/python3 -I - "$base/DEBIAN/control" "$version" <<'PY'
import apt
import apt_pkg
from pathlib import Path
import sys

cache = apt.Cache()
data = apt_pkg.TagSection(Path(sys.argv[1]).read_text())
for field in ("Depends", "Recommends"):
    actual = set(map(str.strip, data[field].split(",")))
    assert not any("gdm3" in p or "ubuntu-desktop-minimal" in p for p in actual)
    expected = set()
    for package in ("ubuntu-desktop", "ubuntu-desktop-minimal"):
        candidate = cache[package].candidate
        assert data["X-" + package + "-Version"] == candidate.version
        if field == "Depends" or package == "ubuntu-desktop-minimal":
            expected.update(map(str.strip, candidate.record[field].split(",")))
    expected -= {"gdm3", "ubuntu-desktop-minimal", "nautilus", "nautilus-sendto"}
    if field == "Depends":
        version = Path("../packages/xdg-desktop-portal-gnome/VERSION").read_text().strip()
        expected.update({f"xdg-desktop-portal-gnome (= {version})", "xdg-desktop-portal-gtk"})
        expected.update({"a5os-greeter (= " + sys.argv[2] + ")", "greetd (>= 0.10.3)"})
    else:
        expected -= {"gnome-calculator", "gnome-disk-utility", "gnome-text-editor", "loupe", "papers",
                    "firefox", "ptyxis", "gnome-initial-setup", "sysprof", "ubuntu-docs", "ubuntu-insights"}
    assert expected == actual, expected ^ actual
PY
# Avoid the developer machine's installed package versions influencing
# resolution. Use a disposable empty status file with Ubuntu's APT indexes.
touch "$tmp/status"
# Exercise a minimal image and the transformation's normal recommendation
# policy. The latter excludes only gdm3 from the GNOME Shell recommendations.
for option in --no-install-recommends gdm3-; do
    apt-get -s --no-remove -o "Dir::State::status=$tmp/status" \
        install "${packages[@]}" "$option" >"$tmp/plan"
    if grep -E '^Inst (nautilus|nautilus-data|nautilus-sendto|gdm3|ubuntu-desktop|ubuntu-desktop-minimal) ' "$tmp/plan"; then exit 1; fi
    for name in a5os-apps ubuntu-session gnome-shell xdg-desktop-portal-gnome xdg-desktop-portal-gtk ubuntu-release-upgrader-gtk greetd gnome-keyring libpam-gnome-keyring a5os-desktop; do
        grep -q "^Inst $name " "$tmp/plan"
    done
done
echo "Verified ten A5OS packages and GDM-free dependency resolution."
