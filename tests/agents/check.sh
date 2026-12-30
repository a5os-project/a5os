#!/usr/bin/env bash
# Run each case in tests/agents/cases in private headless GNOME sessions.
# Usage: check.sh [CASE...]
# An optional cases/NAME.sh is sourced first, to replace paths in $extension.
set -euo pipefail
cd "$(dirname "$0")/../.."
if (( $# )); then
    cases=("$@")
else
    cases=()
    for file in tests/agents/cases/*.js; do cases+=("$(basename "$file" .js)"); done
fi
work=$(mktemp -d)
# shellcheck disable=SC2329
cleanup() {
    # The document portal and gvfs can outlive their session for a moment, and
    # leave their mounts behind.
    local mount try
    for ((try=0; try<25; try++)); do
        for mount in "$work"/*/run/{doc,gvfs}; do fusermount3 -uqz "$mount" 2>/dev/null || true; done
        if rm -rf --one-file-system -- "$work" 2>/dev/null; then return; fi
        sleep .2
    done
    echo "Could not remove $work" >&2
    return 1
}
trap cleanup EXIT

session() {
    local name=$1 size=$2
    local tmp="$work/$name-$size"
    mkdir "$tmp"
    mkdir -m 700 "$tmp"/{home,run,config,cache,data,state,shots,bin}
    local extensions="$tmp/data/gnome-shell/extensions"
    local extension="$extensions/agents@a5os"
    mkdir -p "$tmp/share/gnome-shell/modes" "$extensions/agents-test@local"
    jq '.enabledExtensions = []' packages/a5os-session/a5os.json >"$tmp/share/gnome-shell/modes/a5os.json"
    cp -R packages/a5os-desktop/usr/share/gnome-shell/extensions/{agents,panel}@a5os "$extensions/"
    glib-compile-schemas --strict "$extensions/panel@a5os/schemas"
    cp -R tests/agents/{support.js,dialog.js,menu.js,systemd.js,terminal.py,cases} "$extensions/agents-test@local/"
    cp tests/agents/observer.js "$extensions/agents-test@local/extension.js"
    echo '{"uuid":"agents-test@local","name":"Agents fixture","description":"Private test","shell-version":["51"],"session-modes":["user","unlock-dialog"]}' \
        >"$extensions/agents-test@local/metadata.json"
    # Commands record their arguments instead of opening anything.
    cat >"$tmp/bin/record" <<'STUB'
#!/usr/bin/env bash
(IFS='|'; printf '%s\n' "${0##*/}|$*") >>"$HOME/commands"
[[ ! -e $HOME/fail ]]
STUB
    chmod +x "$tmp/bin/record"
    local command
    for command in agent-view agent-attach xdg-terminal-exec; do ln -s record "$tmp/bin/$command"; done
    sed -i -E "s#/usr/bin/(agent-view|agent-attach|xdg-terminal-exec)#$tmp/bin/\1#" "$extension"/*.js
    if [[ -f tests/agents/cases/$name.sh ]]; then
        # shellcheck source=/dev/null
        source "tests/agents/cases/$name.sh"
    fi
    if ! env -i HOME="$tmp/home" USER="$(id -un)" PATH=/usr/bin:/bin LANG=C.UTF-8 \
        XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" XDG_RUNTIME_DIR="$tmp/run" \
        XDG_DATA_HOME="$tmp/data" XDG_STATE_HOME="$tmp/state" GSETTINGS_BACKEND=keyfile \
        XDG_DATA_DIRS="$tmp/share:/usr/share" XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=A5OS:GNOME \
        WAYLAND_DISPLAY=agents-test LIBGL_ALWAYS_SOFTWARE=1 GDK_BACKEND=wayland GTK_A11Y=none \
        PULSE_SERVER="unix:$tmp/run/no-audio" AGENTS_TEST="$name" AGENTS_SHOTS="$tmp/shots/$name-$size" \
        timeout 110s dbus-run-session -- bash -eu -s -- "$size" "$PWD/packages/a5os-desktop/usr/share/backgrounds/a5os" \
        >"$tmp/session.log" 2>&1 <<'SH'
export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
dbus-update-activation-environment DBUS_SYSTEM_BUS_ADDRESS
# A5OS turns the hot corner off. The test pointer starts there.
gsettings set org.gnome.desktop.interface enable-hot-corners false
gsettings set org.gnome.desktop.interface color-scheme prefer-dark
gsettings set org.gnome.desktop.interface accent-color orange
gsettings set org.gnome.desktop.background picture-uri "file://$2/horizon-day.jpg"
gsettings set org.gnome.desktop.background picture-uri-dark "file://$2/horizon-dusk.jpg"
gsettings set org.gnome.shell welcome-dialog-last-shown-version 99
gsettings set org.gnome.shell enabled-extensions "['agents-test@local','panel@a5os','agents@a5os']"
gsettings set org.gnome.shell disabled-extensions '[]'
gnome-shell --mode=a5os --headless --no-x11 --virtual-monitor "$1@60" --wayland-display="$WAYLAND_DISPLAY" &
pid=$!
trap 'kill "$pid" 2>/dev/null || true; wait "$pid" || true' EXIT
# A case that cannot load fails here instead of at the long limit.
gdbus wait --session --timeout 20 org.a5os.AgentsTest.Started
gdbus wait --session --timeout 80 org.a5os.AgentsTest.Done
SH
    then
        echo "AGENTS FAIL $name $size: session ended early" >>"$tmp/session.log"
    fi
    mkdir -p dist/agents
    cp "$tmp/session.log" "dist/agents/$name-$size.log"
    if compgen -G "$tmp/shots/*.png" >/dev/null; then cp "$tmp/shots"/*.png dist/agents/; fi
    if ! grep -q '^AGENTS PASS' "$tmp/session.log" ||
        grep -Eq 'agents@a5os.*Error|/agents@a5os/[a-z]+\.js|AGENTS FAIL' "$tmp/session.log"; then
        echo "== $name $size failed. Full log in dist/agents/$name-$size.log" >&2
        grep -E -A12 'JS ERROR|AGENTS FAIL|Extension .*rror' "$tmp/session.log" >&2 || tail -40 "$tmp/session.log" >&2
        return 1
    fi
    grep '^AGENTS ' "$tmp/session.log"
}

pids=()
for name in "${cases[@]}"; do
    [[ -f tests/agents/cases/$name.js ]] || { echo "No case named $name." >&2; exit 1; }
    for size in ${AGENTS_SIZES:-1280x720 360x640}; do
        session "$name" "$size" &
        pids+=($!)
    done
done
failed=0
for pid in "${pids[@]}"; do wait "$pid" || failed=1; done
exit "$failed"
