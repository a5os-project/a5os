#!/usr/bin/env bash
# Check the bridge to windows, Settings and apps in private headless Shells.
# Usage: desktop.sh [bridge|typing|crash]..., by default all at the same time.
#   bridge   the test owns the broker's bus name and calls every method
#   typing   the real broker, and real keys while an agent uses each action
#   crash    the same while the window for a crashed app opens, which has its own
#            protection in system@a5os
# Settings is the built program. The other apps are fixtures.
set -euo pipefail
cd "$(dirname "$0")/../.."
work=$(mktemp -d)
# shellcheck disable=SC2329
cleanup() {
    # The document portal and gvfs leave their mounts behind.
    local mount
    for mount in "$work"/*/run/{doc,gvfs}; do fusermount3 -uqz "$mount" 2>/dev/null || true; done
    rm -rf --one-file-system -- "$work"
}
trap cleanup EXIT
target=$(realpath "${CARGO_TARGET_DIR:-apps/target}/${PROFILE:-debug}")
declare -A script=([bridge]=desktop.py [typing]=desktop-typing.py [crash]=desktop-typing.py)

# A menu entry that runs desktop-windows.py: FILE NAME TYPE [VAR=VALUE] ROLE ID
entry() {
    local file=$1 name=$2 type=$3
    shift 3
    printf '[Desktop Entry]\nType=Application\nName=%s\nStartupNotify=true\nExec=env %s %%f\nMimeType=%s;\n' \
        "$name" "$(printf '%s ' "${@:1:$#-2}")/usr/bin/python3 $PWD/tests/agents/desktop-windows.py ${*: -2}" "$type" \
        >"$tmp/data/applications/$file.desktop"
}

session() {
    local name=$1 tmp="$work/$1"
    mkdir "$tmp"
    mkdir -m 700 "$tmp"/{home,run,config,cache,data,state,bin}
    cp "$target/a5os-settings" "${CARGO_TARGET_DIR:-desktop/target}/${PROFILE:-debug}/a5os-broker" "$tmp/bin/"
    local extensions="$tmp/data/gnome-shell/extensions"
    mkdir -p "$extensions"/{system@a5os,agents@a5os,agents-test@local} "$tmp/share/gnome-shell/modes"
    # The rest of agents@a5os has its own checks.
    sed "s|/usr/bin/a5os-settings|$tmp/bin/a5os-settings|" \
        packages/a5os-desktop/usr/share/gnome-shell/extensions/agents@a5os/desktop.js >"$extensions/agents@a5os/desktop.js"
    grep -q "$tmp/bin/a5os-settings" "$extensions/agents@a5os/desktop.js"
    cp packages/a5os-desktop/usr/share/gnome-shell/extensions/system@a5os/crash.js "$extensions/system@a5os/"
    cat >"$extensions/system@a5os/extension.js" <<'JS'
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import {Crash} from './crash.js';
export default class Test extends Extension {
    enable() {
        this.crash = new Crash();
        this.crash.enable();
    }
    disable() { this.crash.disable(); }
}
JS
    cat >"$extensions/agents@a5os/extension.js" <<'JS'
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import {Desktop} from './desktop.js';
export default class Test extends Extension {
    enable() { this.desktop = new Desktop(); }
    disable() { this.desktop.destroy(); }
}
JS
    cp tests/agents/desktop-observer.js "$extensions/agents-test@local/extension.js"
    local uuid modes
    for uuid in system@a5os agents@a5os agents-test@local; do
        modes='"user"'
        if [[ $uuid == agents-test@local ]]; then modes='"user","unlock-dialog"'; fi
        echo "{\"uuid\":\"$uuid\",\"name\":\"Agents test\",\"description\":\"Fixture\",\"shell-version\":[\"51\"],\"session-modes\":[$modes]}" \
            >"$extensions/$uuid/metadata.json"
    done
    mkdir -p "$tmp/data/applications" "$tmp/data/mime/packages"
    entry org.example.Fixture org.example.Fixture application/x-a5os-mine sender org.example.Fixture
    # Like a terminal program, it opens a window of the app that is in use.
    entry org.example.Inside Inside application/x-a5os-none sender org.example.Fixture
    entry org.example.Nothing Nothing application/x-a5os-none nothing org.example.Nothing
    entry org.example.Files Files inode/directory files org.example.Files
    entry org.example.Viewer Viewer application/x-a5os-viewer viewer org.example.Viewer
    entry org.example.Raiser Raiser application/x-a5os-raiser GDK_BACKEND=x11 raiser org.example.Raiser
    # Its window does not say that it belongs to this entry.
    entry org.example.Other Other application/x-a5os-none stranger org.example.Unknown
    entry fixture-viewer Viewer application/x-a5os-fixture viewer org.example.Another
    sed 's/^Name=.*/&\nNoDisplay=true/; /MimeType/d' "$tmp/data/applications/fixture-viewer.desktop" \
        >"$tmp/data/applications/fixture-hidden.desktop"
    update-desktop-database "$tmp/data/applications"
    printf '[Default Applications]\ninode/directory=org.example.Files.desktop;\n' >"$tmp/config/mimeapps.list"
    cat >"$tmp/data/mime/packages/a5os.xml" <<'XML'
<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">
<mime-type type="application/x-a5os-viewer"><glob pattern="*.fixture"/></mime-type>
<mime-type type="application/x-a5os-mine"><glob pattern="*.mine"/></mime-type>
<mime-type type="application/x-a5os-raiser"><glob pattern="*.x11"/></mime-type>
</mime-info>
XML
    update-mime-database "$tmp/data/mime"
    jq '.enabledExtensions = []' packages/a5os-session/a5os.json >"$tmp/share/gnome-shell/modes/a5os.json"
    if ! env -i HOME="$tmp/home" USER="$(id -un)" PATH=/usr/bin:/bin LANG=C.UTF-8 \
        XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" XDG_RUNTIME_DIR="$tmp/run" \
        XDG_DATA_HOME="$tmp/data" XDG_DATA_DIRS="$tmp/share:/usr/share" XDG_STATE_HOME="$tmp/state" \
        GSETTINGS_BACKEND=keyfile XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=A5OS:GNOME \
        WAYLAND_DISPLAY=lumen-test GDK_BACKEND=wayland GSK_RENDERER=cairo LIBGL_ALWAYS_SOFTWARE=1 \
        PULSE_SERVER="unix:$tmp/run/no-audio" BROKER="$tmp/bin/a5os-broker" \
        WINDOWS="$PWD/tests/agents/desktop-windows.py" PYTHONPATH="$PWD/lumen/tests/gnome" PYTHONDONTWRITEBYTECODE=1 \
        timeout -k 5 110 dbus-run-session -- bash -eu -s -- "tests/agents/${script[$name]}" "$name" >"$tmp/session.log" 2>&1 <<'SH'
export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
gsettings set org.gnome.shell enabled-extensions "['agents-test@local','system@a5os','agents@a5os']"
# A5OS turns the hot corner off. The test pointer starts there.
gsettings set org.gnome.desktop.interface enable-hot-corners false
gsettings set org.gnome.desktop.interface enable-animations false
gsettings set org.gnome.shell welcome-dialog-last-shown-version 99
# Alt+Tab reaches every window, like the A5OS switcher.
gsettings set org.gnome.desktop.wm.keybindings switch-applications '[]'
gsettings set org.gnome.desktop.wm.keybindings switch-windows "['<Alt>Tab']"
# Only the typing check has an X11 app.
options=(--no-x11)
if [[ $2 == typing ]]; then options=(); fi
gnome-shell --mode=a5os --headless "${options[@]}" --virtual-monitor 1280x720@60 \
    --wayland-display="$WAYLAND_DISPLAY" >"$HOME/shell.log" 2>&1 &
shellpid=$!
trap 'kill "$shellpid" 2>/dev/null || true; wait "$shellpid" || true' EXIT
gdbus wait --session --timeout 15 org.gnome.Shell
# Shell owns its name before it loads any extension.
for ((i=0; i<150; i++)); do
    if starting=$(gdbus call --session --dest org.gnome.Shell --object-path /org/a5os/AgentsTest \
        --method org.a5os.AgentsTest.Starting 2>/dev/null) && [[ $starting == '(false,)' ]]; then break; fi
    sleep .1
done
if [[ $2 == typing ]]; then
    # Shell chose the X display. Programs that it starts know it already.
    DISPLAY=$(tr '\0' '\n' <"/proc/$shellpid/environ" | sed -n 's/^DISPLAY=//p')
    export DISPLAY
fi
python3 "$@"
SH
    then
        tail -n 40 "$tmp/home/shell.log" >&2 || true
        tail -n 60 "$tmp/session.log" >&2
        return 1
    fi
    if grep -A6 -E 'JS ERROR|(desktop|crash).js:|Extension (agents|system)@a5os: ' "$tmp/home/shell.log"; then return 1; fi
    grep '^Desktop .* PASS' "$tmp/session.log"
}

if (( ! $# )); then set -- bridge typing crash; fi
pids=()
for name; do
    [[ -n ${script[$name]:-} ]] || { echo "No check named $name." >&2; exit 2; }
    session "$name" &
    pids+=($!)
done
failed=0
for pid in "${pids[@]}"; do wait "$pid" || failed=1; done
exit "$failed"
