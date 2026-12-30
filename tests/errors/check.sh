#!/usr/bin/env bash
# Stage just Errors and a test-only probe in a private Wayland session.
set -euo pipefail
cd "$(dirname "$0")/../.."
usr="$PWD/packages/a5os-desktop/usr"
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
mkdir -m 700 "$tmp"/{home,run,config,cache,data,state,shots}
XDG_RUNTIME_DIR="$tmp/run" SYSTEMD_UNIT_PATH="$usr/lib/systemd/user:/usr/lib/systemd/user" \
    systemd-analyze --user --man=no --recursive-errors=no verify a5os-crash.service a5os-crash.path
/usr/bin/python3 -I tests/crash.py "$usr/share/a5os/crash-dialog.py"
mkdir -p "$tmp/share/gnome-shell/modes"
echo '{"parentMode":"user","enabledExtensions":["start@local","error-test@local"]}' >"$tmp/share/gnome-shell/modes/a5os.json"
ext="$tmp/share/gnome-shell/extensions"
mkdir -p "$ext"/{system@a5os,error-test@local}
cp "$usr/share/gnome-shell/extensions/system@a5os/"{crash,errors}.js "$ext/system@a5os/"
cp "$usr/share/gnome-shell/extensions/system@a5os/"*.css "$ext/system@a5os/"
cat > "$ext/system@a5os/extension.js" <<'JS'
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import {Crash} from './crash.js';
import {Errors} from './errors.js';
export default class Test extends Extension {
    enable() { this.parts = [new Errors(), new Crash()]; for (const part of this.parts) part.enable(); }
    disable() { for (const part of this.parts) part.disable(); }
}
JS
cp tests/errors/observer.js "$ext/error-test@local/extension.js"
cp -R tests/shell/start@local "$ext/"
cp "$usr/share/gnome-shell/extensions/overview@a5os/start.js" "$ext/start@local/"
for uuid in system@a5os error-test@local; do
    echo "{\"uuid\":\"$uuid\",\"name\":\"Errors test\",\"description\":\"Fixture\",\"shell-version\":[\"51\"]}" >"$ext/$uuid/metadata.json"
done
cp -R "$usr/share/themes" "$usr/share/icons" "$tmp/share/"
/usr/bin/python3 -I packages/a5os-desktop/icons/build.py "$tmp/share/icons/A5OS"
for size in 1280x720 360x640; do
    if ! env -i FONTCONFIG_FILE="$PWD/tests/fonts.conf" HOME="$tmp/home" USER="$(id -un)" PATH=/usr/bin:/bin LANG=C.UTF-8 \
        XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" XDG_RUNTIME_DIR="$tmp/run" \
        XDG_DATA_HOME="$tmp/data" XDG_DATA_DIRS="$tmp/share:/usr/share" XDG_STATE_HOME="$tmp/state" \
        GSETTINGS_BACKEND=keyfile XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=A5OS:GNOME \
        WAYLAND_DISPLAY=lumen-test LIBGL_ALWAYS_SOFTWARE=1 GDK_BACKEND=wayland \
        PULSE_SERVER="unix:$tmp/run/no-audio" \
        PYTHONPATH="$PWD/lumen/tests/gnome" PYTHONDONTWRITEBYTECODE=1 ERROR_SHOTS="$tmp/shots/$size" \
        timeout 40s dbus-run-session -- bash -eu -s -- "$usr" "$size" >"$tmp/session.log" 2>&1 <<'SH'
export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
dbus-update-activation-environment DBUS_SYSTEM_BUS_ADDRESS
gsettings set org.gnome.desktop.interface color-scheme prefer-dark
gsettings set org.gnome.desktop.interface gtk-theme A5OS
gsettings set org.gnome.desktop.interface icon-theme A5OS
gsettings set org.gnome.desktop.interface font-name 'Geist 11'
gsettings set org.gnome.desktop.interface font-rendering manual
gsettings set org.gnome.desktop.interface font-antialiasing grayscale
gsettings set org.gnome.desktop.interface font-hinting none
gsettings set org.gnome.desktop.interface enable-animations false
gsettings set org.gnome.desktop.a11y.interface high-contrast false
gsettings set org.gnome.desktop.notifications show-banners false
gsettings set org.gnome.desktop.background picture-uri-dark "file://$1/share/backgrounds/a5os/horizon-dusk.jpg"
gsettings set org.gnome.shell enabled-extensions "[]"
gnome-shell --mode=a5os --headless --no-x11 --virtual-monitor "$2@60" --wayland-display="$WAYLAND_DISPLAY" &
shellpid=$!
trap 'kill "$shellpid" 2>/dev/null || true; wait "$shellpid" || true' EXIT
gdbus wait --session --timeout 20 org.a5os.TestDesktop
gnome-extensions enable system@a5os
sleep 0.4
python3 tests/errors/session.py
python3 tests/errors/window.py "$1/share/a5os/crash-dialog.py"
SH
    then
        tail -80 "$tmp/session.log" >&2
        if [[ -n ${1:-} ]]; then mkdir -p "$1"; cp "$tmp"/shots/*.png "$1/" || true; fi
        exit 1
    fi
    if grep -A6 -E 'JS ERROR|errors.js:|Traceback|PRIVATE_TEST' "$tmp/session.log"; then exit 1; fi
    grep '^Errors PASS' "$tmp/session.log"
    if [[ -n ${1:-} ]]; then
        mkdir -p "$1"
        cp "$tmp/shots/$size"-*.png "$1/"
    fi
done
