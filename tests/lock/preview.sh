#!/usr/bin/env bash
# Exercise Shell's unlock-dialog mode without locking a session.
#
#   preview.sh                     The lock@a5os decoration on GNOME's lock screen
#   preview.sh --desktop [JS]      The A5OS prompt used with greetd. With the js
#                                  directory of a newer GNOME Shell release, run
#                                  the complete reviewed set inside that Shell, as
#                                  after an update that A5OS has not reviewed.
set -euo pipefail
newer=${2:+$(realpath -e "$2")}
cd "$(dirname "$0")/../.."
src=$PWD/packages/a5os-desktop/usr/share
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
share=$tmp/share
shell=$share/gnome-shell
mkdir -p "$tmp"/{home,run,config,cache,data,schemas} "$shell"/{extensions/lock-test@local,modes}
chmod 700 "$tmp/run"
cp /usr/share/glib-2.0/schemas/*.{xml,override} "$tmp/schemas/"
cp "$src/glib-2.0/schemas/"{90_a5os.gschema.override,org.a5os.screensaver.gschema.xml} "$tmp/schemas/"
sed -i "s|/usr/share/backgrounds/a5os/|$src/backgrounds/a5os/|g" "$tmp/schemas/90_a5os.gschema.override"
glib-compile-schemas --strict "$tmp/schemas"
ln -s "$src/backgrounds" "$share/backgrounds"
cp -R "$src/icons" "$share/"
/usr/bin/python3 -I packages/a5os-desktop/icons/build.py "$share/icons/A5OS"
echo '{"parentMode": "user", "colorScheme": "prefer-light", "enabledExtensions": []}' > "$shell/modes/a5os.json"
cp -R "$src/gnome-shell/extensions/"{lock,screensaver}@a5os "$shell/extensions/"
cp tests/lock/fixture.js "$shell/extensions/lock-test@local/extension.js"
cat > "$shell/extensions/lock-test@local/metadata.json" <<'JSON'
{"uuid":"lock-test@local","name":"Lock test","description":"Private preview","shell-version":["51"],"session-modes":["user","unlock-dialog"]}
JSON

sizes=(1440x900 640x720 800x480)
mode=lock
limit=25s
resources=
if [[ ${1:-} == --desktop ]]; then
    # Stage the same resource overlay used by greetd in a private Shell.
    mode=unlock
    limit=150s # The first size also asks for locks at many moments.
    sizes=(1280x720 360x480 3440x1440)
    fixture=$shell/extensions/lock-test@local
    display-manager/packaging/session --stage "$tmp/overlay"
    resources=/org/gnome/shell=$tmp/overlay
    if [[ $newer ]]; then
        mode=unlock-newer
        sizes=(1280x720)
        display-manager/packaging/session --freeze "$tmp/reviewed"
        resources+=:/org/gnome/shell=$tmp/reviewed:/org/gnome/shell=$newer
    else
        display-manager/packaging/session --date-menu "$tmp/overlay/ui/dateMenu.js"
    fi
    cp -R display-manager/src/lock.svg "$src/backgrounds/a5os/wordmarks" "$fixture/"
    sed "s|/usr/lib/a5os-greeter/|$fixture/|g" display-manager/packaging/unlock.js > "$fixture/unlock.js"
    sed -i "s|/usr/lib/a5os-greeter/unlock.js|$fixture/unlock.js|" "$tmp/overlay/ui/unlockDialog.js"
fi
for size in "${sizes[@]}"; do
    out=$PWD/dist/$mode/$size
    mkdir -p "$out"
    if ! env -i FONTCONFIG_FILE="$PWD/tests/fonts.conf" HOME="$tmp/home" USER="$(id -un)" PATH=/usr/bin:/bin LANG=C.UTF-8 OUT="$out" SIZE="$size" RESOURCES="$resources" \
        XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" XDG_RUNTIME_DIR="$tmp/run" \
        XDG_DATA_HOME="$tmp/data" XDG_DATA_DIRS="$share:/usr/share/gnome:/usr/share" \
        XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=A5OS:GNOME GSETTINGS_BACKEND=keyfile \
        GSETTINGS_SCHEMA_DIR="$tmp/schemas" LIBGL_ALWAYS_SOFTWARE=1 WAYLAND_DISPLAY=lock-test \
        timeout "$limit" dbus-run-session -- bash -eu >"$out/session.log" 2>&1 <<'RUN'
export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
gsettings set org.gnome.shell enabled-extensions "['lock-test@local','lock@a5os','screensaver@a5os']"
gsettings set org.gnome.shell disabled-extensions '[]'
gsettings set org.gnome.desktop.session idle-delay 0
python3 -I tests/lock/mock.py &
mock=$!
trap 'kill "${pid:-}" "$mock" 2>/dev/null || true; wait || true' EXIT
gdbus wait --session --timeout 3 org.gnome.DisplayManager
: > "$OUT/shell.log"
if [[ $RESOURCES ]]; then export G_RESOURCE_OVERLAYS=$RESOURCES; fi
gnome-shell --mode=a5os --headless --no-x11 --virtual-monitor "$SIZE@60" \
    --wayland-display "$WAYLAND_DISPLAY" > "$OUT/shell.log" 2>&1 &
pid=$!
while kill -0 "$pid" 2>/dev/null; do
    if grep -Eq '^LOCK FAIL|JS ERROR:|Expected the fictional account' "$OUT/shell.log"; then exit 1; fi
    if grep -q '^LOCK PASS' "$OUT/shell.log"; then exit 0; fi
    sleep .1
done
exit 1
RUN
    then
        tail -n 40 "$out/session.log" "$out/shell.log" >&2
        exit 1
    fi
    grep '^LOCK REQUEST' "$out/shell.log" || true
    echo "Lock preview passed at $size ($out)"
done
