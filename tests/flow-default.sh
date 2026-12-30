#!/usr/bin/env bash
# Launch only the empty dashboard. No network, peers or personal desktop state.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
pkg="dist/flow-torrent_$(cat packages/flow-torrent/VERSION)_$(dpkg --print-architecture).deb"
dpkg-deb --extract "$pkg" "$tmp/flow"
share="$tmp/flow/usr/share"
desktop=packages/a5os-desktop/usr/share
test ! -e "$share/applications/mimeinfo.cache"
desktop-file-validate "$share/applications/io.flowtorrent.Flow.desktop"
update-desktop-database "$share/applications"
mkdir -p "$tmp/root"/{usr,etc,dev,proc,sys,tmp,var/tmp,run,root,flow}
cp "$desktop/applications/a5os-mimeapps.list" "$share/applications/"
ln -s usr/bin usr/lib usr/lib64 usr/sbin "$tmp/root/"
if ! podman run --rm -i --network=none --read-only --userns=keep-id --user "$(id -u):$(id -g)" \
  --volume /usr:/usr:ro --volume /etc:/etc:ro --volume "$tmp/flow:/flow:ro" \
  --tmpfs /tmp:mode=1777 --rootfs "$tmp/root" /bin/bash -eu 2>"$tmp/launch.log" <<'SANDBOX'
export HOME=/tmp/user XDG_RUNTIME_DIR=/tmp/runtime PATH=/flow/usr/bin:/usr/bin:/bin
export XDG_DATA_DIRS=/flow/usr/share/a5os:/flow/usr/share:/usr/share/a5os:/usr/share/gnome:/usr/share
export XDG_CURRENT_DESKTOP=A5OS:GNOME GSETTINGS_BACKEND=memory LANG=C.UTF-8
export GDK_BACKEND=x11 GSK_RENDERER=cairo GTK_A11Y=none LIBGL_ALWAYS_SOFTWARE=1
mkdir -m 700 "$HOME" "$XDG_RUNTIME_DIR" /tmp/.X11-unix
check_defaults() {
    local expected=$1 mime
    for mime in application/x-bittorrent x-scheme-handler/magnet; do
        [[ $(xdg-mime query default "$mime") == "$expected" ]]
    done
    python3 -I - "$expected" <<'PYTHON'
import sys
from gi.repository import Gio
for content_type in ('application/x-bittorrent', 'x-scheme-handler/magnet'):
    handler = Gio.AppInfo.get_default_for_type(content_type, False)
    assert handler and handler.get_id() == sys.argv[1], content_type
PYTHON
}
check_defaults io.flowtorrent.Flow.desktop
mkdir -p "$HOME/.local/share/applications" "$HOME/.config"
cat > "$HOME/.local/share/applications/fixture.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Previous client
Exec=/usr/bin/true %U
MimeType=application/x-bittorrent;x-scheme-handler/magnet;
DESKTOP
update-desktop-database "$HOME/.local/share/applications"
printf '[Default Applications]\napplication/x-bittorrent=fixture.desktop;\nx-scheme-handler/magnet=fixture.desktop;\n' > "$HOME/.config/mimeapps.list"
check_defaults fixture.desktop
mv "$HOME/.config/mimeapps.list" "$HOME/.config/previous-handler"
check_defaults io.flowtorrent.Flow.desktop
timeout 15s xvfb-run -a -s '-screen 0 1600x960x24 -extension GLX -nolisten tcp' \
    dbus-run-session -- bash -eu <<'SESSION'
gio launch /flow/usr/share/applications/io.flowtorrent.Flow.desktop
id=$(timeout 10s xdotool search --sync --onlyvisible --name '^Flow$' | head -n 1)
test -n "$id"
xdotool getwindowgeometry "$id"
SESSION
echo 'Flow opens offline and handles both torrent and magnet defaults.'
SANDBOX
then
  tail -40 "$tmp/launch.log" >&2
  exit 1
fi
