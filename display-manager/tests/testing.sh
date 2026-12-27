#!/usr/bin/env bash
# Validate local package relationships and content without installing anything.
set -euo pipefail
cd "$(dirname "$(realpath "$0")")"/..
version="$(<../VERSION)+$(<packaging/testing/REVISION)"
setdir="$PWD/target/testing/$version"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
(cd "$setdir" && sha256sum --check SHA256SUMS && [[ $(wc -l <SHA256SUMS) == 8 ]])
packages=( "$setdir"/*.deb )
[[ ${#packages[@]} == 8 ]]
for package in desktop greeter session-base harbor lumen screen-capture; do
    [[ $(dpkg-deb -f "$setdir/a5os-${package}_"*.deb Version) == "$version" ]]
done
for package in flow-torrent a5os-sculta; do
    [[ $(dpkg-deb -f "$setdir/${package}_"*.deb Package) == "$package" ]]
done
desktop=$(dpkg-deb -f "$setdir"/a5os-desktop_*.deb Depends)
[[ $desktop == *"a5os-session-base (= $version)"* && $desktop != *ubuntu-desktop-minimal* ]]
base=$tmp/base
dpkg-deb -R "$setdir"/a5os-session-base_*.deb "$base"
(cd "$base" && md5sum --check DEBIAN/md5sums)
cmp packaging/greetd.toml "$base/usr/share/a5os-greeter/greetd.toml"
cmp packaging/testing/50-a5os.conf "$base/usr/lib/systemd/system/greetd.service.d/50-a5os.conf"
for unit in a5os-shell-check.path a5os-shell-check.service; do
    cmp "packaging/testing/$unit" "$base/usr/lib/systemd/system/$unit"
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
        expected.update(map(str.strip, candidate.record[field].split(",")))
    expected -= {"gdm3", "ubuntu-desktop-minimal"}
    if field == "Depends":
        expected.update({"a5os-greeter (= " + sys.argv[2] + ")", "greetd (>= 0.10.3)"})
    else:
        expected.discard("firefox")
    assert expected == actual, expected ^ actual
PY
# Avoid the developer machine's installed package versions influencing
# resolution. Use a disposable empty status file with Ubuntu's APT indexes.
touch "$tmp/status"
apt-get -s --no-install-recommends --no-remove -o "Dir::State::status=$tmp/status" \
    install "${packages[@]}" >"$tmp/plan"
if grep -E '^Inst (gdm3|ubuntu-desktop|ubuntu-desktop-minimal) ' "$tmp/plan"; then exit 1; fi
grep -q '^Inst greetd ' "$tmp/plan"
grep -q '^Inst gnome-keyring ' "$tmp/plan"
grep -q '^Inst libpam-gnome-keyring ' "$tmp/plan"
grep -q '^Inst a5os-desktop ' "$tmp/plan"
echo "Verified eight testing packages and GDM-free dependency resolution."
