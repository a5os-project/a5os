#!/usr/bin/env bash
# Real broker, Harbor chooser and document portal, on a private X display and bus.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
dpkg-deb -x "dist/xdg-desktop-portal-gnome_$(cat packages/xdg-desktop-portal-gnome/VERSION)_amd64.deb" "$tmp"
dpkg-deb -x "dist/a5os-harbor_$(cat VERSION)_$(dpkg --print-architecture).deb" "$tmp"
dpkg-deb -x "dist/a5os-desktop_$(cat VERSION)_all.deb" "$tmp"
# A local asset is subject to the same checksum gate as a download.
if LC_ALL=C A5OS_PORTAL_DEB=/dev/null packages/xdg-desktop-portal-gnome/build-deb "$tmp" >"$tmp/rejected" 2>&1; then
    echo 'Accepted a corrupt GNOME portal package' >&2
    exit 1
fi
grep -q FAILED "$tmp/rejected"
share="$tmp/usr/share"
portal="$share/xdg-desktop-portal"
for interface in AppChooser ScreenCast Screenshot; do
    grep -Fq "org.freedesktop.impl.portal.$interface;" "$portal/portals/gnome.portal"
done
if grep -q FileChooser "$portal/portals/gnome.portal"; then exit 1; fi
# The broker's test directory combines backend descriptors and preferences.
ln -s ../ubuntu-portals.conf "$portal/portals/ubuntu-portals.conf"
sed -i "s|Exec=/usr/libexec/|Exec=$tmp/usr/libexec/|" "$share/dbus-1/services/org.freedesktop.impl.portal.desktop.gnome.service"
service="$share/dbus-1/services/org.freedesktop.impl.portal.desktop.harbor.service"
grep -Fxq 'Exec=/usr/bin/harbor --portal' "$service"
sed -i "s|/usr/bin/harbor|$tmp/usr/bin/harbor|" "$service"
cp /usr/share/xdg-desktop-portal/portals/gtk.portal "$portal/portals/"
mkdir -m700 "$tmp"/{home,run,config,cache,data,state}
# Exercise the packaged chooser theme and its real Ubuntu base resources.
ln -s /usr/share/themes/Yaru "$share/themes/Yaru"
ln -s "$share/themes" "$tmp/data/themes"
mkdir -p "$tmp/config/gtk-3.0" "$tmp/config/gtk-4.0"
printf '[Settings]\ngtk-icon-theme-name=A5OS\ngtk-font-name=Inter 11\n' >"$tmp/config/gtk-4.0/settings.ini"
printf '[Settings]\ngtk-theme-name=A5OS\ngtk-icon-theme-name=A5OS\ngtk-font-name=Inter 11\ngtk-dialogs-use-header=1\n' >"$tmp/config/gtk-3.0/settings.ini"
scheme=prefer-light
if [[ ${1:-} == --dark ]]; then
    scheme=prefer-dark
    echo 'gtk-application-prefer-dark-theme=1' >> "$tmp/config/gtk-3.0/settings.ini"
fi
test -r "$share/themes/A5OS/gtk-3.0/gtk.gresource"
printf '[Application]\nname=org.a5os.ChooserTest\n[Instance]\ninstance-id=1234\n' >"$tmp/info"
root=$PWD
cd "$tmp/home"
if ! env -i root="$root" HOME="$tmp/home" PATH=/usr/bin:/bin LANG=C.UTF-8 tmp="$tmp" \
    ADW_DEBUG_COLOR_SCHEME="$scheme" XDG_RUNTIME_DIR="$tmp/run" XDG_CONFIG_HOME="$tmp/config" XDG_DATA_HOME="$tmp/data" \
    XDG_STATE_HOME="$tmp/state" XDG_CACHE_HOME="$tmp/cache" XDG_CURRENT_DESKTOP=ubuntu:GNOME \
    XDG_DATA_DIRS="$share:/usr/share" XDG_DESKTOP_PORTAL_DIR="$portal/portals" \
    HARBOR_DISABLE_TAILSCALE=1 GIO_USE_VOLUME_MONITOR=unix GIO_USE_VFS=local GSETTINGS_BACKEND=memory NO_AT_BRIDGE=1 GTK_A11Y=none GSK_RENDERER=cairo \
    timeout 60s xvfb-run -a dbus-run-session -- bash -eu >"$tmp/log" 2>&1 <<'SESSION'
export DBUS_SYSTEM_BUS_ADDRESS=$DBUS_SESSION_BUS_ADDRESS
dbus-update-activation-environment DBUS_SYSTEM_BUS_ADDRESS
/usr/bin/python3 -I "$tmp/usr/share/a5os/user-dirs.py"
xdg-user-dirs-update
test ! -e "$HOME/Desktop"
openbox >/dev/null 2>&1 &
/usr/libexec/xdg-desktop-portal -v &
broker=$!
trap 'kill "$broker" 2>/dev/null || true' EXIT
gdbus wait --session --timeout 20 org.freedesktop.portal.Desktop
printf opened >"$HOME/Itinerary.md"
request() {
    local method=$1 title=$2 file=$3
    shift 3
    "$@" "$method" "$title" "$file" &
    client=$!
    window=$(timeout 8s xdotool search --onlyvisible --sync --name "^$title$" | head -1)
    test -n "$window"
    xdotool windowactivate --sync "$window"
    # Check the serving process, including for a native GtkFileDialog request.
    pid=$(xdotool getwindowpid "$window")
    test "$(readlink "/proc/$pid/exe")" = "$tmp/usr/bin/harbor"
    if [[ $title == "Open File" ]]; then
        sleep .3
        import -window "$window" "$tmp/chooser.png"
    elif [[ $title == Save ]]; then
        sleep .3
        import -window "$window" "$tmp/save.png"
    fi
    if [[ $title == Cancel ]]; then
        xdotool key Escape
    else
        xdotool key ctrl+l
        xdotool type --delay 1 "$file"
        sleep .4
        xdotool key Return
    fi
    wait "$client"
}
native() { /usr/bin/python3 -I "$root/tests/file-portal.py" "$@"; }
request OpenFile "Open File" "$HOME/Itinerary.md" native
request OpenFile "Attach" "$HOME/Itinerary.md" /usr/bin/python3 -I "$root/tests/file-gtk.py"
request SaveFile Save "$HOME/output" native
test "$(cat "$HOME/output")" = saved
request OpenFile Cancel "$HOME/Itinerary.md" native
# Give a sandboxed client a private root, a Flatpak identity, the session
# socket and the exported document mount. It cannot see the original file.
socket=${DBUS_SESSION_BUS_ADDRESS#unix:path=}
socket=${socket%%,*}
mkdir -p "$XDG_RUNTIME_DIR/.flatpak/1234"
sandbox() {
    bwrap --info-fd 3 --ro-bind /usr /usr --symlink usr/lib /lib \
        --symlink usr/lib64 /lib64 --proc /proc --dev /dev --ro-bind "$tmp/info" /.flatpak-info \
        --ro-bind "$root/tests/file-portal.py" /client.py \
        --bind "$XDG_RUNTIME_DIR/doc/by-app/org.a5os.ChooserTest" "$XDG_RUNTIME_DIR/doc" \
        --ro-bind "$socket" "$socket" -- /usr/bin/python3 -I /client.py "$@" 3>"$XDG_RUNTIME_DIR/.flatpak/1234/bwrapinfo.json"
}
request OpenFile Sandbox "$HOME/Itinerary.md" sandbox
request SaveFile SandboxSave "$HOME/new" sandbox
test "$(cat "$HOME/new")" = saved
SESSION
then
  tail -70 "$tmp/log" >&2
  exit 1
fi
if grep -E 'Theme parsing error|Theme parser error|Error loading theme' "$tmp/log"; then exit 1; fi
cd "$root"
output=dist/portal
if [[ $scheme == prefer-dark ]]; then output+=/dark; fi
mkdir -p "$output"
cp "$tmp/chooser.png" "$tmp/save.png" "$output/"
grep -F 'Using harbor.portal for org.freedesktop.impl.portal.FileChooser (interface specific config)' "$tmp/log"
grep -E '^(Open File|Save|Sandbox|SandboxSave) ' "$tmp/log"
