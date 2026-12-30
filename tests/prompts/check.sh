#!/usr/bin/env bash
# Stage the prompt component with private buses and no authentication agents.
set -euo pipefail
cd "$(dirname "$0")/../.."
share=$PWD/packages/a5os-desktop/usr/share
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
mkdir -m 700 "$tmp"/{home,run,config,cache,data,state,shots}
shell=$tmp/share/gnome-shell
fixture=$shell/extensions/prompts-test@local
theme=$shell/extensions/prompts-theme@local
mkdir -p "$fixture" "$theme" "$shell/modes"
jq '.enabledExtensions = [] | .components = []' packages/a5os-session/a5os.json > "$shell/modes/a5os.json"
cp tests/prompts/fixture.js "$fixture/extension.js"
cp "$share/gnome-shell/extensions/system@a5os/prompts.js" "$theme/"
cp "$share/gnome-shell/extensions/system@a5os/"*.css "$theme/"
echo "export {Prompts as default} from './prompts.js';" > "$theme/extension.js"
cat > "$theme/metadata.json" <<'JSON'
{"uuid":"prompts-theme@local","name":"Prompts theme","description":"Isolated component","shell-version":["51"]}
JSON
cat > "$fixture/metadata.json" <<'JSON'
{"uuid":"prompts-test@local","name":"Prompts test","description":"Private test","shell-version":["51"]}
JSON

for size in 1280x720 360x640; do
    # shellcheck disable=SC2016
    if ! env -i FONTCONFIG_FILE="$PWD/tests/fonts.conf" HOME="$tmp/home" USER="$(id -un)" PATH=/usr/bin:/bin LANG=C.UTF-8 \
        XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" XDG_RUNTIME_DIR="$tmp/run" \
        XDG_DATA_HOME="$tmp/data" XDG_STATE_HOME="$tmp/state" GSETTINGS_BACKEND=keyfile \
        XDG_DATA_DIRS="$tmp/share:/usr/share" XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=A5OS:GNOME \
        WAYLAND_DISPLAY=prompts-test LIBGL_ALWAYS_SOFTWARE=1 PROMPT_TEST="$tmp/shots/$size" \
        timeout 35s dbus-run-session -- bash -ec '
            export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
            exec dbus-run-session -- bash -eu -s -- "$@"
        ' bash "$share" "$size" >"$tmp/session.log" 2>&1 <<'SH'
gsettings set org.gnome.desktop.interface color-scheme prefer-dark
gsettings set org.gnome.desktop.interface font-name 'Geist 11'
gsettings set org.gnome.desktop.interface font-rendering manual
gsettings set org.gnome.desktop.interface font-antialiasing grayscale
gsettings set org.gnome.desktop.interface font-hinting none
gsettings set org.gnome.desktop.interface accent-color orange
gsettings set org.gnome.desktop.a11y.interface high-contrast false
gsettings set org.gnome.desktop.notifications show-banners false
gsettings set org.gnome.desktop.background picture-uri-dark "file://$1/backgrounds/a5os/horizon-dusk.jpg"
gsettings set org.gnome.desktop.background picture-uri "file://$1/backgrounds/a5os/horizon-day.jpg"
gsettings set org.gnome.shell disabled-extensions '[]'
gsettings set org.gnome.shell enabled-extensions "['prompts-test@local','prompts-theme@local']"
gnome-shell --mode=a5os --headless --no-x11 --virtual-monitor "$2@60" --wayland-display="$WAYLAND_DISPLAY" &
pid=$!
trap 'kill "$pid" 2>/dev/null || true; wait "$pid" || true' EXIT
gdbus wait --session --timeout 28 org.a5os.PromptsTest.Done
SH
    then
        tail -60 "$tmp/session.log" >&2
        exit 1
    fi
    if ! grep -q '^PROMPTS PASS' "$tmp/session.log" || grep -q 'JS ERROR:' "$tmp/session.log"; then
        tail -60 "$tmp/session.log" >&2
        exit 1
    fi
    grep '^PROMPTS ' "$tmp/session.log"
    mkdir -p dist/prompts
    cp "$tmp/shots/$size"-*.png dist/prompts/
done
