#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
base=$(realpath ../..)/dist/greeter
src=$(realpath ../../packages/a5os-desktop/usr/share)
[[ ${1:-view} =~ ^[a-zA-Z0-9_-]+$ ]] || exit 1
output=$base/${1:-view}
mkdir -p "$output"
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
mkdir -p "$tmp"/{home,run,config,cache,data/applications,share/gnome-shell/extensions/aa-fixture@local}
chmod 700 "$tmp/run"
mkdir "$tmp/schemas"
cp /usr/share/glib-2.0/schemas/*.{xml,override} "$tmp/schemas/"
cp "$src"/glib-2.0/schemas/90_a5os.gschema.override "$tmp/schemas/"
sed -i "s|/usr/share/backgrounds/a5os/|$src/backgrounds/a5os/|g" "$tmp/schemas/90_a5os.gschema.override"
glib-compile-schemas --strict "$tmp/schemas"
target="$tmp/share/gnome-shell/extensions"
cp -R "$src/icons" "$tmp/share/"
/usr/bin/python3 -I ../../packages/a5os-desktop/icons/build.py "$tmp/share/icons/A5OS"
cp -r "$src/gnome-shell/extensions/greeter@a5os" "$target/"
cp fixture.js "$target/aa-fixture@local/extension.js"
echo '{"name":"Preview","description":"Fake login services","shell-version":["51"],"uuid":"aa-fixture@local","session-modes":["gdm"]}' > "$target/aa-fixture@local/metadata.json"
env -i HOME="$tmp/home" USER="$(id -un)" PATH=/usr/bin:/bin LANG=C.UTF-8 OUT="$output" MULTI="${3:-0}" SIZE="${2:-1440x900}" SRC="$src" \
 XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" XDG_RUNTIME_DIR="$tmp/run" \
 XDG_DATA_HOME="$tmp/data" XDG_DATA_DIRS="$tmp/share:/usr/share/gnome:/usr/share" \
 XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=GNOME-Greeter GSETTINGS_BACKEND=keyfile GSETTINGS_SCHEMA_DIR="$tmp/schemas" \
 LIBGL_ALWAYS_SOFTWARE=1 GDM_GREETER_TEST=1 WAYLAND_DISPLAY=a5os-private-preview \
 timeout 16s dbus-run-session -- bash -eu >"$output/session.log" 2>&1 <<'RUN'
export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
test "$(gsettings get org.gnome.desktop.interface icon-theme)" = "'A5OS'"
gsettings get org.gnome.shell enabled-extensions |grep -F greeter@a5os
test "$(gsettings get org.gnome.shell disable-user-extensions)" = false
gsettings set org.gnome.shell enabled-extensions "['aa-fixture@local','greeter@a5os']"
python3 -I mock.py > "$OUT/mock.log" 2>&1 &
mock=$!
gdbus wait --session --timeout 2 org.gnome.DisplayManager
gnome-shell --mode=gdm --headless --no-x11 --virtual-monitor "${SIZE}@60" --wayland-display "$WAYLAND_DISPLAY" > "$OUT/shell.log" 2>&1 &
shellpid=$!
trap 'kill "$shellpid" "$mock" 2>/dev/null || true; wait || true' EXIT
for i in {1..100}; do
    if grep -q 'PREVIEW failed' "$OUT/shell.log"; then exit 1; fi
    if grep -q 'PREVIEW done' "$OUT/shell.log"; then exit 0; fi
    if ! kill -0 "$shellpid" 2>/dev/null; then exit 1; fi
    sleep .1
done
exit 1
RUN
