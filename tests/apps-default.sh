#!/usr/bin/env bash
# Open packaged apps through the session's launchers with disposable user data.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
version=$(./a5os version --public)
arch=$(dpkg --print-architecture)
for package in "desktop_${version}_all" "apps_${version}_${arch}" "lumen_${version}_${arch}" "harbor_${version}_${arch}"; do
  dpkg-deb -x "dist/a5os-$package.deb" "$tmp"
done
share="$tmp/usr/share"
sed -i "s|/usr/bin/harbor|$tmp/usr/bin/harbor|" "$share/applications/io.github.andershfranzen.Harbor.desktop"
desktop-file-validate "$share/a5os/applications/"org.gnome.{Settings,Calculator,DiskUtility,Resources,Software}.desktop
sed -i "s|/usr/bin/a5os-settings|$tmp/usr/bin/a5os-settings|" "$share/dbus-1/services/org.a5os.Settings.service"
update-desktop-database "$share/applications"
mkdir -m700 "$tmp"/{home,run,config,cache,data,state,media}
# The test works before libmpv has been installed on the development host.
if ! ldconfig -p | grep 'libmpv.so.2 ' >/dev/null; then
  (
    cd "$tmp/media"
    LC_ALL=C apt-get -s --no-install-recommends install libmpv2 > plan
    mapfile -t libs < <(awk '/^Inst / && $3 !~ /^\[/ {print $2}' plan)
    apt-get download "${libs[@]}"
    for deb in ./*.deb; do dpkg-deb -x "$deb" .; done
  )
fi
env -i HOME="$tmp/home" XDG_RUNTIME_DIR="$tmp/run" PATH="$tmp/usr/bin:/usr/bin:/bin" LANG=C.UTF-8 \
  XDG_CURRENT_DESKTOP=A5OS:GNOME XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" \
  XDG_DATA_HOME="$tmp/data" XDG_STATE_HOME="$tmp/state" GSETTINGS_BACKEND=memory \
  XDG_DATA_DIRS="$share/a5os:$share:/usr/share/a5os:/usr/share/gnome:/usr/share" \
  GDK_BACKEND=x11 GTK_A11Y=none GSK_RENDERER=cairo LIBGL_ALWAYS_SOFTWARE=1 \
  LD_LIBRARY_PATH="$tmp/media/usr/lib/$(dpkg-architecture -qDEB_HOST_MULTIARCH)" \
  ADW_DEBUG_COLOR_SCHEME=prefer-dark share="$share" \
  timeout 45s xvfb-run -a -s '-screen 0 1280x900x24 -nolisten tcp' dbus-run-session -- bash -eu <<'SESSION'
export DBUS_SYSTEM_BUS_ADDRESS=$DBUS_SESSION_BUS_ADDRESS
dbus-update-activation-environment DBUS_SYSTEM_BUS_ADDRESS
cd "$HOME"
python3 -I - "$share" <<'PY'
from gi.repository import Gio
from pathlib import Path
import runpy, subprocess, sys
share = Path(sys.argv[1])
runpy.run_path(str(share / "a5os/check-apps.py"))["verify"]()
for name, legacy in (("Calculator", "Calculator"), ("Disks", "DiskUtility"), ("Monitor", "Resources"), ("Software", "Software")):
    results = subprocess.check_output(["lumen", "search", "--why", name], text=True)
    ids = [row.split("\t", 1)[0] for row in results.splitlines()]
    assert ids and ids[0] == f"org.a5os.{name}.desktop", ids
    assert f"org.gnome.{legacy}.desktop" not in ids, ids
for line in (share / "applications/a5os-mimeapps.list").read_text().splitlines():
    mime, _, desktop = line.partition("=")
    if desktop.startswith(("org.a5os.", "io.github.andershfranzen.Harbor")):
        app = Gio.AppInfo.get_default_for_type(mime, False)
        assert app and app.get_id() == desktop.rstrip(";"), (mime, app)
        assert mime in app.get_supported_types(), (mime, "not advertised")
PY
printf '# Horizon\n\nA private test file.\n' > 'Notes for today.md'
cp "$share/backgrounds/a5os/horizon-day.jpg" Horizon.jpg
openbox >/dev/null 2>&1 &
wm=$!
trap 'kill "$wm" 2>/dev/null || true' EXIT
ffmpeg -nostdin -v error -f lavfi -i color=c=orange:s=640x360:r=24 -t 10 -threads 2 -c:v mpeg4 Horizon.mp4
# Exercise launcher redirects without a physical system bus or storage service.
for pair in Calculator:Calculator DiskUtility:Disks "Resources:System Monitor"; do
  gio launch "$share/a5os/applications/org.gnome.${pair%:*}.desktop"
  window=$(xdotool search --sync --onlyvisible --name "^${pair#*:}$" | head -1)
  xdotool windowactivate --sync "$window"
  xdotool key alt+F4
done
gio open 'Notes for today.md'
window=$(xdotool search --sync --onlyvisible --name 'Notes for today.md.*Editor' | head -1)
xdotool windowactivate --sync "$window"
sleep .4
xdotool key ctrl+End
xdotool type 'Saved by Editor'
xdotool key ctrl+s
for i in {1..50}; do grep -q 'Saved by Editor' 'Notes for today.md' && break; sleep .1; done
grep -q 'Saved by Editor' 'Notes for today.md'
gio open Horizon.jpg
xdotool search --sync --onlyvisible --name 'Horizon.jpg.*Preview' >/dev/null
# Without an account, an email link still starts a draft and a saved message opens.
gio open 'mailto:ada@example.invalid?subject=Horizon'
xdotool search --sync --onlyvisible --name '^New Message$' >/dev/null
printf 'From: Ada <ada@example.invalid>\r\nTo: you@example.invalid\r\nSubject: Saved at dusk\r\n\r\nHello.\r\n' > Saved.eml
gio open Saved.eml
xdotool search --sync --onlyvisible --name '^Saved at dusk$' >/dev/null
GSK_RENDERER=gl gio open Horizon.mp4
xdotool search --sync --onlyvisible --name 'Player' >/dev/null
# GNOME invokes this action from the notification, even with Settings closed.
gdbus call --session --dest org.a5os.Settings --object-path /org/a5os/Settings \
  --method org.freedesktop.Application.ActivateAction updates '[]' '{}'
xdotool search --sync --onlyvisible --name '^Settings$' >/dev/null
gio launch "$share/a5os/applications/org.gnome.Settings.desktop"
xdotool search --sync --onlyvisible --name '^Settings$' >/dev/null
a5os-settings applications
gdbus call --session --dest org.gnome.Settings --object-path /org/gnome/Settings \
  --method org.gtk.Actions.Activate launch-panel "[<('dock', @av [])>]" '{}'
[[ $(xdotool search --onlyvisible --name '^Settings$' | wc -l) == 1 ]]
# Explicit per-user choices must survive installation of the A5OS defaults.
mkdir -p "$XDG_DATA_HOME/applications"
cat > "$XDG_DATA_HOME/applications/local.desktop" <<'APP'
[Desktop Entry]
Type=Application
Name=Personal choice
Exec=/usr/bin/true %U
MimeType=text/plain;application/pdf;video/mp4;application/zip;x-scheme-handler/mailto;x-scheme-handler/appstream;application/vnd.flatpak.ref;
APP
printf '[Default Applications]\n' > "$XDG_CONFIG_HOME/mimeapps.list"
for mime in text/plain application/pdf video/mp4 application/zip x-scheme-handler/mailto x-scheme-handler/appstream application/vnd.flatpak.ref; do
  echo "$mime=local.desktop;" >> "$XDG_CONFIG_HOME/mimeapps.list"
done
python3 -I - <<'PY'
from gi.repository import Gio
for mime in ("text/plain", "application/pdf", "video/mp4", "application/zip", "x-scheme-handler/mailto", "x-scheme-handler/appstream", "application/vnd.flatpak.ref"):
    assert Gio.AppInfo.get_default_for_type(mime, False).get_id() == "local.desktop", mime
PY
echo 'Application activation, editing and personal handler overrides passed.'
SESSION
# Exercise the packaged media backend, including loss of the private session bus.
export LD_LIBRARY_PATH
LD_LIBRARY_PATH="$tmp/media/usr/lib/$(dpkg-architecture -qDEB_HOST_MULTIARCH)"
bash tests/apps-compact.sh "$tmp/usr/bin"
grep -Fxq 'Exec=a5os-software %u' "$share/applications/org.a5os.Software.desktop"
grep -Fxq 'Exec=a5os-software --mode=labs' "$share/applications/org.a5os.Software.desktop"
test -s "$share/icons/hicolor/scalable/apps/org.a5os.Software.svg"
test -s "$share/icons/hicolor/scalable/apps/org.a5os.Mail.svg"
for service in "$share/dbus-1/services/org.a5os.Software.service" "$share/a5os/software/dbus-1/services/org.gnome.Software.service"; do
  grep -Fxq 'Exec=/usr/bin/a5os-software --gapplication-service' "$service"
done
cmp apps/software/data/org.a5os.Software.conf "$share/dbus-1/session.d/org.a5os.Software.conf"
bash apps/software/tests/activation.sh "$tmp/usr/bin/a5os-software" "$PWD/dist/software"
bash apps/software/tests/ui.sh "$PWD/dist/software" "$tmp/usr/bin/a5os-software"
bash apps/calculator/tests/ui.sh "$PWD/dist/calculator" "$tmp/usr/bin/a5os-calculator"
/usr/bin/python3 -I apps/monitor/tests/top.py "$tmp/usr/bin/a5top"
bash apps/monitor/tests/ui.sh "$PWD/dist/monitor" "$tmp/usr/bin/a5os-monitor"
bash apps/disks/tests/ui.sh "$PWD/dist/disks" "$share"
bash apps/player/tests/playback.sh "$tmp/usr/bin/a5os-player"
bash tests/apps-wayland.sh
