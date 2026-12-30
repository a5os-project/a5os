#!/usr/bin/env bash
# A private GNOME 51 session, publisher and D-Bus. No audio devices.
set -euo pipefail
cd "$(dirname "$0")/../.."
if [[ -z ${A5OS_DICTATION_BINARY:-} ]]; then
    cargo build --locked --manifest-path desktop/Cargo.toml -p a5os-dictation
    A5OS_DICTATION_BINARY="${CARGO_TARGET_DIR:-desktop/target}/debug/a5os-dictation"
fi
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
mkdir -m 700 "$tmp"/{home,run,config,cache,data,state,shots}
share="$tmp/share/gnome-shell"
extensions="$tmp/data/gnome-shell/extensions"
mkdir -p "$share/modes" "$extensions/dictation-test@local"
jq '.enabledExtensions = []' packages/a5os-session/a5os.json >"$share/modes/a5os.json"
cp -R packages/a5os-desktop/usr/share/gnome-shell/extensions/dictation@a5os "$extensions/"
ln -s "$(realpath "$A5OS_DICTATION_BINARY")" "$tmp/dictation"
sed -i "s|/usr/lib/a5os/dictation|$tmp/dictation|" "$extensions/dictation@a5os/extension.js"
cp tests/dictation/observer.js "$extensions/dictation-test@local/extension.js"
cat > "$extensions/dictation-test@local/metadata.json" <<'JSON'
{"uuid":"dictation-test@local","name":"Indicator fixture","description":"Private test","shell-version":["51"],"session-modes":["user","unlock-dialog"]}
JSON

for size in 1280x720 360x640; do
    if ! env -i HOME="$tmp/home" USER="$(id -un)" PATH=/usr/bin:/bin LANG=C.UTF-8 \
        XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" XDG_RUNTIME_DIR="$tmp/run" \
        XDG_DATA_HOME="$tmp/data" XDG_STATE_HOME="$tmp/state" GSETTINGS_BACKEND=keyfile \
        XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=A5OS:GNOME \
        XDG_DATA_DIRS="$tmp/share:/usr/share/a5os:/usr/share/gnome:/usr/share" \
        WAYLAND_DISPLAY=dictation-test LIBGL_ALWAYS_SOFTWARE=1 GDK_BACKEND=wayland \
        PULSE_SERVER="unix:$tmp/run/no-audio" DICTATION_TEST="$tmp/shots/$size" \
        timeout 55s dbus-run-session -- bash -eu -s -- "$size" >"$tmp/session.log" 2>&1 <<'SH'
export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
dbus-update-activation-environment DBUS_SYSTEM_BUS_ADDRESS
gsettings set org.gnome.desktop.notifications show-banners false
gsettings set org.gnome.desktop.interface enable-animations true
gsettings set org.gnome.shell enabled-extensions "['dictation-test@local','dictation@a5os']"
gsettings set org.gnome.shell disabled-extensions '[]'
gnome-shell --mode=a5os --headless --no-x11 --virtual-monitor "$1@60" --wayland-display="$WAYLAND_DISPLAY" &
pid=$!
trap 'kill "$pid" 2>/dev/null || true; wait "$pid" || true' EXIT
gdbus wait --session --timeout 45 org.a5os.DictationTest.Done
SH
    then
        tail -65 "$tmp/session.log" >&2
        exit 1
    fi
    if [[ -n ${1:-} ]] && compgen -G "$tmp/shots/$size-*.png" >/dev/null; then
        mkdir -p "$1"
        cp "$tmp/shots/$size"-*.png "$1/"
    fi
    if ! grep -q '^DICTATION PASS' "$tmp/session.log" ||
        grep -Eq 'dictation@a5os.*Error|/dictation@a5os/extension.js|panicked at' "$tmp/session.log"; then
        tail -65 "$tmp/session.log" >&2
        exit 1
    fi
    grep '^DICTATION ' "$tmp/session.log"
done
