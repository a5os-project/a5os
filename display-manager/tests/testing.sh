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
# Test the files the session actually sees, including the original 4K set.
dpkg-deb -x "$setdir/a5os-desktop_${version}_all.deb" "$tmp/desktop"
/usr/bin/python3 -I - "$tmp/desktop/usr/share" <<'PY'
from pathlib import Path
import sys
import xml.etree.ElementTree as ET

import gi
gi.require_version("GdkPixbuf", "2.0")
from gi.repository import GdkPixbuf

share = Path(sys.argv[1])
catalog = ET.parse(share / "gnome-background-properties/a5os.xml")
for wallpaper in catalog.findall("wallpaper"):
    for tag in ("filename", "filename-dark"):
        original = share / Path(wallpaper.findtext(tag)).relative_to("/usr/share")
        for height in (720, 1080, 1440, 2160):
            path = original if height == 2160 else original.parent / str(height) / original.name
            info, width, actual = GdkPixbuf.Pixbuf.get_file_info(str(path))
            assert info and (width, actual) == (height * 16 // 9, height), path
PY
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
assert data["Provides"] == "packagekit-installer"
assert "kdump-tools" in data["Suggests"].split(", ")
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
        expected -= {"kdump-tools", "gnome-calculator", "gnome-disk-utility", "gnome-text-editor", "loupe", "papers",
                    "firefox", "snapd", "ptyxis", "gnome-initial-setup", "sysprof", "ubuntu-docs", "ubuntu-insights"}
    assert expected == actual, expected ^ actual
PY
# Avoid the developer machine's installed package versions influencing
# resolution. Use a disposable empty status file with Ubuntu's APT indexes.
touch "$tmp/status"
# Test the actual cleanup exclusions against an empty dpkg database as well
# as a package-only install. Missing recommendations can change APT's choice
# of desktop, even when a minimal install resolves to the correct packages.
printf 'Dir::State::status "%s/status";\n' "$tmp" >"$tmp/apt.conf"
APT_CONFIG="$tmp/apt.conf" GSETTINGS_BACKEND=memory /usr/bin/python3 -I \
    ../packages/a5os-desktop/usr/share/a5os/cleanup.py apt >"$tmp/exclusions"
mapfile -t exclusions <"$tmp/exclusions"
grep -Fxq 'snapd-' "$tmp/exclusions"
for mode in minimal recommended image; do
    case "$mode" in
        minimal) options=(--no-install-recommends) ;;
        recommended) options=(gdm3-) ;;
        image) options=(gdm3- "${exclusions[@]}") ;;
    esac
    apt-get -s --no-remove -o "Dir::State::status=$tmp/status" \
        install "${packages[@]}" "${options[@]}" >"$tmp/plan"
    if grep -E '^Inst (snapd|snapd-seed-glue|snapd-installation-monitor|gnome-software-plugin-snap|firefox|thunderbird|chromium-browser|kdump-tools|nautilus|nautilus-data|nautilus-sendto|gdm3|ubuntu-desktop|ubuntu-desktop-minimal|ubuntu-budgie-desktop-minimal|budgie-desktop|sddm|nemo|gnome-calculator|gnome-disk-utility) ' "$tmp/plan"; then exit 1; fi
    if [[ $mode == image ]] && grep -E '^Inst (papers|loupe|gnome-text-editor) ' "$tmp/plan"; then exit 1; fi
    for name in flatpak gnome-software gnome-software-plugin-flatpak gnome-firmware a5os-apps ubuntu-session gnome-shell xdg-desktop-portal-gnome xdg-desktop-portal-gtk ubuntu-release-upgrader-gtk greetd gnome-keyring libpam-gnome-keyring a5os-desktop; do
        grep -q "^Inst $name " "$tmp/plan"
    done
done
echo "Verified ten A5OS packages and GDM-free dependency resolution."
