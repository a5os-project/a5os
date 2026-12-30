#!/usr/bin/env bash
# Validate local package relationships and content without installing anything.
set -euo pipefail
cd "$(dirname "$(realpath "$0")")"/..
version=$(<../VERSION)
public=$(../a5os version --public)
setdir="$PWD/../dist"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
(cd "$setdir" && sha256sum --check SHA256SUMS)
mapfile -t packages < <(awk -v path="$setdir/" '{print path $2}' "$setdir/SHA256SUMS")
[[ $(printf '%s\n' "${packages[@]##*/}" | LC_ALL=C sort) == "$(../a5os filename | LC_ALL=C sort)" ]]
for package in desktop greeter session-base session harbor lumen screen-capture apps; do
    [[ $(dpkg-deb -f "$setdir/a5os-${package}_${public}_"*.deb Version) == "$version" ]]
done
for package in flow-torrent a5os-sculta xdg-desktop-portal-gnome; do
    revision=$(<"../packages/${package#a5os-}/VERSION")
    file="$setdir/$(../a5os filename "$package")"
    [[ $(dpkg-deb -f "$file" Package) == "$package" && $(dpkg-deb -f "$file" Version) == "$revision" ]]
done
desktop=$(dpkg-deb -f "$setdir"/a5os-desktop_"${public}"_*.deb Depends)
[[ $desktop == *"a5os-session-base (= $version)"* ]]
[[ $desktop == *"a5os-sculta (>= $(<../packages/sculta/VERSION)) | sculta,"* ]]
# Test the files the session actually sees, including both native sizes.
dpkg-deb -x "$setdir/a5os-desktop_${public}_all.deb" "$tmp/desktop"
/usr/bin/python3 -I - "$tmp/desktop/usr/share" <<'PY'
from pathlib import Path
import sys
import xml.etree.ElementTree as ET

import gi
gi.require_version("GdkPixbuf", "2.0")
from gi.repository import GdkPixbuf

share = Path(sys.argv[1])
catalog = ET.parse(share / "gnome-background-properties/a5os.xml")
listed = {Path(w.findtext(tag)).name for w in catalog.findall("wallpaper") for tag in ("filename", "filename-dark")}
assert listed == {p.name for p in (share / "backgrounds/a5os").glob("horizon-*.jpg")}
for wallpaper in catalog.findall("wallpaper"):
    for tag in ("filename", "filename-dark"):
        original = share / Path(wallpaper.findtext(tag)).relative_to("/usr/share")
        wide = original.parent / "3440x1440" / original.name
        info, width, height = GdkPixbuf.Pixbuf.get_file_info(str(wide))
        assert info and (width, height) == (3440, 1440), wide
        for height in (720, 1080, 1440, 2160):
            path = original if height == 2160 else original.parent / str(height) / original.name
            info, width, actual = GdkPixbuf.Pixbuf.get_file_info(str(path))
            assert info and (width, actual) == (height * 16 // 9, height), path
PY
base=$tmp/base
dpkg-deb -R "$setdir"/a5os-session-base_"${public}"_*.deb "$base"
(cd "$base" && md5sum --check DEBIAN/md5sums)
cmp packaging/base/select "$base/usr/lib/a5os-greeter/select"
test -x "$base/usr/lib/a5os-greeter/select"
cmp packaging/greetd.toml "$base/usr/share/a5os-greeter/greetd.toml"
cmp packaging/base/50-a5os.conf "$base/usr/lib/systemd/system/greetd.service.d/50-a5os.conf"
cmp packaging/base/50-a5os-recovery.conf "$base/usr/lib/systemd/system/getty@tty7.service.d/50-a5os-recovery.conf"
cmp packaging/base/recovery.issue "$base/usr/share/a5os-greeter/recovery.issue"
for unit in a5os-shell-check.path a5os-shell-check.service; do
    cmp "packaging/base/$unit" "$base/usr/lib/systemd/system/$unit"
done
cmp packaging/base/after-update "$base/usr/lib/a5os-greeter/after-update"
cmp packaging/base/postinst "$base/DEBIAN/postinst"
test -x "$base/usr/lib/a5os-greeter/after-update" && test -x "$base/DEBIAN/postinst"
test ! -e "$base/etc"
[[ $(ls -A "$base/DEBIAN") == $'control\nmd5sums\npostinst' ]]
/usr/bin/python3 -I tests/base.py "$base/DEBIAN/control" "$version"
# No package may ask for GDM or claim to be it.
for package in "${packages[@]}"; do
    for field in Provides Pre-Depends Depends Recommends Suggests; do
        if dpkg-deb -f "$package" "$field" | grep -Ew 'gdm3|gnome-core'; then exit 1; fi
    done
done
[[ $(dpkg-deb -f "$setdir"/a5os-greeter_"${public}"_*.deb Conflicts) == gdm3 ]]
# Use Debian's indexes without the builder's installed packages. GNOME Shell
# recommends GDM, so resolve with recommendations as well.
touch "$tmp/status"
printf '%s\n' "Dir::State::status \"$tmp/status\";" 'Dir::Etc::preferences "/dev/null";' \
    'Dir::Etc::preferencesparts "/dev/null";' >"$tmp/apt.conf"
export APT_CONFIG="$tmp/apt.conf"
for recommends in false true; do
    apt-get -s --no-remove -o APT::Install-Recommends=$recommends install "${packages[@]}" >"$tmp/plan"
    if grep -E '^Inst (gdm3|lightdm|sddm|gnome-core|gnome|gnome-session|nautilus|gnome-sushi|firefox-esr|snapd|gnome-calculator|gnome-disk-utility|gnome-text-editor|loupe|papers|ptyxis|resources|showtime) ' "$tmp/plan"; then exit 1; fi
    for name in flatpak gnome-software gnome-software-plugin-flatpak gnome-firmware a5os-apps a5os-session gnome-session-bin gnome-shell xdg-desktop-portal-gnome xdg-desktop-portal-gtk greetd accountsservice polkitd libpam-systemd gnome-keyring libpam-gnome-keyring a5os-desktop; do
        grep -q "^Inst $name " "$tmp/plan"
    done
done
echo "Verified ${#packages[@]} A5OS packages and GNOME resolution without GDM."
