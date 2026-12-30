#!/usr/bin/env bash
# Start private sessions in which overview@a5os loads before, during and after
# Shell's startup animation, with animations on and off. Each must finish its
# start and show the desktop, not the overview.
# Usage: bash tests/overview/startup.sh [DELAY_MS...]
set -euo pipefail
cd "$(dirname "$0")/../.."
usr=$PWD/packages/a5os-desktop/usr/share
run() {
    local delay=$1 animations=$2 tmp ext schemas uuid
    tmp=$(mktemp -d)
    ext=$tmp/share/gnome-shell/extensions
    mkdir -p "$ext"/{late,start-test}@local "$tmp"/{home,config,cache,data,state} "$tmp/share/gnome-shell/modes"
    mkdir -m700 "$tmp/run"
    mkdir -p "$tmp/config/glib-2.0/settings"
    printf '[org/gnome/desktop/interface]\nenable-animations=%s\n' "$animations" >"$tmp/config/glib-2.0/settings/keyfile"
    cp -R "$usr/gnome-shell/extensions/overview@a5os" "$ext/"
    schemas=$ext/overview@a5os/schemas
    mkdir -p "$schemas"
    cp "$usr/glib-2.0/schemas/org.a5os.overview.gschema.xml" "$schemas/"
    glib-compile-schemas --strict "$schemas"
    cp tests/overview/startup/observer.js "$ext/start-test@local/extension.js"
    # Shell awaits each module and starts with the one that lists the most
    # session modes. This one holds back all others.
    cat >"$ext/late@local/extension.js" <<JS
import GLib from 'gi://GLib';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
await new Promise(resolve => GLib.timeout_add_once(GLib.PRIORITY_DEFAULT, $delay, resolve));
export default class Late extends Extension { enable() {} disable() {} }
JS
    for uuid in late@local start-test@local; do
        jq -n --arg uuid "$uuid" '{uuid: $uuid, name: "Start test", description: "Fixture", "shell-version": ["51"]} +
            (if $uuid == "late@local" then {"session-modes": ["user", "a5os", "test"]} else {} end)' >"$ext/$uuid/metadata.json"
    done
    jq '.enabledExtensions = ["overview@a5os", "late@local", "start-test@local"]' packages/a5os-session/a5os.json \
        >"$tmp/share/gnome-shell/modes/a5os.json"
    env -i HOME="$tmp/home" PATH=/usr/bin:/bin LANG=C.UTF-8 XDG_RUNTIME_DIR="$tmp/run" XDG_CONFIG_HOME="$tmp/config" \
        XDG_CACHE_HOME="$tmp/cache" XDG_DATA_HOME="$tmp/data" XDG_STATE_HOME="$tmp/state" XDG_DATA_DIRS="$tmp/share:/usr/share" \
        GIO_USE_VFS=local XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=A5OS:GNOME GSETTINGS_BACKEND=keyfile LIBGL_ALWAYS_SOFTWARE=1 \
        timeout 60 dbus-run-session -- bash -eu >"$tmp/log" 2>&1 <<'SESSION' || true
export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
gnome-shell --mode=a5os --headless --no-x11 --virtual-monitor 1280x720@60 --wayland-display=a5os-start-test &
shell=$!
trap 'kill "$shell" || true; wait "$shell" || true' EXIT
gdbus wait --session --timeout 45 org.a5os.StartTest.Done
SESSION
    if grep -q '^START PASS' "$tmp/log" && ! grep 'overview@a5os/' "$tmp/log"; then
        echo "Loaded after $delay ms, animations $animations: the desktop opens. $(grep -o 'starting [a-z]*' "$tmp/log")"
        rm -rf -- "$tmp"
    else
        grep '^START' "$tmp/log" >&2 || tail -30 "$tmp/log" >&2
        echo "FAIL with a delay of $delay ms, animations $animations" >&2
        rm -rf -- "$tmp"
        return 1
    fi
}
(( $# )) || set -- 0 250 700 1500 6000
for animations in true false; do
    for delay in "$@"; do run "$delay" "$animations"; done
done
