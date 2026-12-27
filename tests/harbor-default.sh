#!/usr/bin/env bash
# Verify packaged Harbor in a new, disposable Ubuntu GNOME Wayland session.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(<VERSION)
arch=$(dpkg --print-architecture)
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
for package in "desktop_${version}_all" "harbor_${version}_${arch}"; do
  dpkg-deb -x "dist/a5os-$package.deb" "$tmp"
done
id=io.github.andershfranzen.Harbor
share=$tmp/usr/share
schemas=$share/glib-2.0/schemas
cp --update=none /usr/share/glib-2.0/schemas/*.{xml,override} "$schemas/"
glib-compile-schemas --strict "$schemas"
# Only relocate the executable. Discover the service and default via XDG.
sed -i "s|/usr/bin/harbor|$tmp/usr/bin/harbor|g" \
  "$share/applications/$id.desktop" "$share/dbus-1/services/$id.service" \
  "$share/ubuntu/dbus-1/services/org.freedesktop.FileManager1.service"
update-desktop-database "$share/applications"
mkdir -p "$tmp"/{home/Documents,home/Downloads,run,config,cache,data,state}
chmod 700 "$tmp/run"
echo "Harbor" > "$tmp/home/Documents/Beacon.txt"
touch "$tmp/home/Harbor-Lighthouse"
if ! env -i HOME="$tmp/home" USER="$(id -un)" PATH=/usr/bin:/bin LANG=C.UTF-8 \
  XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" XDG_RUNTIME_DIR="$tmp/run" \
  XDG_STATE_HOME="$tmp/state" XDG_DATA_HOME="$tmp/data" XDG_CURRENT_DESKTOP=ubuntu:GNOME \
  XDG_DATA_DIRS="$share/ubuntu:$share:/usr/share/ubuntu:/usr/share/gnome:/usr/share" \
  XDG_SESSION_TYPE=wayland GSETTINGS_BACKEND=keyfile GSETTINGS_SCHEMA_DIR="$schemas" \
  GDK_BACKEND=wayland GSK_RENDERER=cairo WAYLAND_DISPLAY=harbor-test \
  GTK_A11Y=atspi LIBGL_ALWAYS_SOFTWARE=1 id="$id" tmp="$tmp" \
  timeout 55s dbus-run-session -- bash -eu >"$tmp/session.log" 2>&1 <<'SESSION'
export AT_SPI_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
dbus-update-activation-environment AT_SPI_BUS_ADDRESS
/usr/libexec/at-spi2-registryd >"$tmp/atspi.log" 2>&1 &
gnome-shell --mode=ubuntu --headless --no-x11 --virtual-monitor 1280x800@60 \
    --wayland-display="$WAYLAND_DISPLAY" > "$tmp/shell.log" 2>&1 &
shellpid=$!
trap 'kill "$shellpid" 2>/dev/null || true; wait "$shellpid" || true' EXIT
gdbus wait --session --timeout 15 org.gnome.Shell
sleep 1
[[ $(gsettings get org.gnome.shell favorite-apps) == *"$id.desktop"* ]]
[[ $(gsettings get org.gnome.desktop.search-providers disabled) != *"$id.desktop"* ]]
[[ $(gsettings get org.gnome.desktop.search-providers disabled) == *org.gnome.Nautilus.desktop* ]]
[[ $(xdg-mime query default inode/directory) == "$id.desktop" ]]
fm(){ gdbus call --session --dest org.freedesktop.FileManager1 --object-path /org/freedesktop/FileManager1 --method "$@"; }
fm org.freedesktop.FileManager1.ShowItems "['file://$HOME/Documents/Beacon.txt']" ''
gio open "$HOME/Downloads"
fm org.freedesktop.FileManager1.ShowItemProperties "['file://$HOME/Documents/Beacon.txt']" ''
gdbus call --session --dest "$id" --object-path /io/github/andershfranzen/Harbor/SearchProvider \
    --method org.gnome.Shell.SearchProvider2.GetInitialResultSet "['Lighthouse']" | grep -q Harbor-Lighthouse
/usr/bin/python3 - <<'PY'
import gi
import time
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, GLib
Atspi.init()
def names(node, depth=0):
    if node is None or depth>40:
        return
    yield node.get_name()
    for i in range(node.get_child_count()):
        yield from names(node.get_child_at_index(i),depth+1)
for _ in range(60):
    time.sleep(.2)
    root=Atspi.get_desktop(0)
    for i in range(root.get_child_count()):
        app=root.get_child_at_index(i)
        if app and 'harbor' in (app.get_name() or '').lower():
            try:
                visible = set(names(app))
            except GLib.Error:
                continue
            if ({'Documents — Harbor','Downloads — Harbor','Beacon.txt',
                 'Properties','Size','Location','Permissions'} <= visible
                    and any((label or '').startswith('Beacon.txt selected') for label in visible)):
                raise SystemExit(0)
print(visible if 'visible' in globals() else 'No accessible Harbor application')
raise SystemExit("Packaged Harbor did not open the fixture folders and file")
PY
"$tmp/usr/bin/harbor" --quit
# User choices must win over the default, even with the A5OS data path first.
mkdir -p "$XDG_DATA_HOME/applications"
cat > "$XDG_DATA_HOME/applications/fixture.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Test Folder Handler
Exec=/usr/bin/true %U
MimeType=inode/directory;
DESKTOP
update-desktop-database "$XDG_DATA_HOME/applications"
printf '[Default Applications]\ninode/directory=fixture.desktop;\n' > "$XDG_CONFIG_HOME/mimeapps.list"
[[ $(xdg-mime query default inode/directory) == fixture.desktop ]]
SESSION
then
  grep -Ei "Harbor|atspi|error:|failed assertion" "$tmp/session.log" | tail -n 25 >&2 || true
  tail -n 6 "$tmp"/{session,shell}.log >&2
  exit 1
fi
echo 'A5OS Wayland checked the dock, folder handler, file selection, properties, accessibility, search and user override.'
