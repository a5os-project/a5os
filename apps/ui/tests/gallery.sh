#!/usr/bin/env bash
# Exercise GTK with no connection to the user's desktop or preferences.
set -euo pipefail

cd "$(dirname "$0")/../.."
cargo build --locked -p a5os-ui --example gallery
binary=$(realpath "${CARGO_TARGET_DIR:-target}/debug/examples/gallery")
output=$(realpath -m "${1:-../dist/gallery}")
mkdir -p "$output"
sandbox=$(mktemp -d)
trap 'rm -rf "$sandbox"' EXIT
for contrast in 0 1; do
    home="$sandbox/$contrast"
    mkdir -m 700 "$home"
    env -i HOME="$home" PATH=/usr/bin:/bin LANG=C.UTF-8 XDG_RUNTIME_DIR="$home" \
        XDG_CONFIG_HOME="$home/config" XDG_CACHE_HOME="$home/cache" \
        XDG_DATA_HOME="$home/data" XDG_STATE_HOME="$home/state" \
        GDK_BACKEND=x11 GSK_RENDERER=cairo GTK_A11Y=none GSETTINGS_BACKEND=memory \
        XDG_CURRENT_DESKTOP=ubuntu:GNOME ADW_DEBUG_COLOR_SCHEME=prefer-light \
        ADW_DEBUG_HIGH_CONTRAST="$contrast" \
        timeout 25 xvfb-run -a -s '-screen 0 1280x800x24 -nolisten tcp' \
        dbus-run-session -- bash -eu -s -- "$binary" "$output" <<'SESSION'
"$1" >"$HOME/app.log" 2>&1 &
app=$!
trap 'kill "$app" 2>/dev/null || true; cat "$HOME/app.log"' EXIT
output=$2
window=$(xdotool search --sync --onlyvisible --name '^A5OS Gallery$' | head -1)
xdotool windowfocus "$window"
capture() {
    sleep 0.4
    import -window root -trim +repage "$output/$1.png"
}
if [[ $ADW_DEBUG_HIGH_CONTRAST == 1 ]]; then
    capture contrast
    grep -qx 'High contrast = true' "$HOME/app.log"
else
    capture light
    grep -qx 'High contrast = false' "$HOME/app.log"
    xdotool key Return
    sleep 0.4
    xdotool type 'Horizon'
    capture note
    xdotool key Return
    sleep 0.2
    xdotool key Return
    sleep 0.4
    grep -qx 'Note opened' "$HOME/app.log"
    grep -qx 'Entry length = 7' "$HOME/app.log"
    grep -qx 'Note cleared' "$HOME/app.log"
    xdotool mousemove --window "$window" 28 28 click 1
    capture dark
    grep -qx 'Dark = true' "$HOME/app.log"
    xdotool windowsize --sync "$window" 360 480
    capture narrow
fi
if grep -E 'WARNING|CRITICAL|ERROR|parser error' "$HOME/app.log"; then
    exit 1
fi
SESSION
done

# Check rendered window surfaces as well as the style manager's state.
pixel() { convert "$output/$1.png" -format '%[pixel:p{64,128}]' info:; }
[[ $(pixel light) != "$(pixel dark)" ]]
[[ $(pixel light) != "$(pixel contrast)" ]]
printf 'Gallery checks passed. Captures in %s\n' "$output"
