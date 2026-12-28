#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/../.."
if [[ -n ${2:-} ]]; then
    binary=$(realpath "$2")
else
    cargo build --locked -j2 -p a5os-monitor
    binary=$(realpath "${CARGO_TARGET_DIR:-target}/debug/a5os-monitor")
fi
output=$(realpath -m "${1:-../dist/monitor}")
mkdir -p "$output"
sandbox=$(mktemp -d)
trap 'rm -rf "$sandbox"' EXIT
for scheme in light dark; do
    home="$sandbox/$scheme"
    mkdir -m 700 "$home"
    env -i HOME="$home" PATH=/usr/bin:/bin LANG=C.UTF-8 XDG_RUNTIME_DIR="$home" \
        XDG_CONFIG_HOME="$home/config" XDG_CACHE_HOME="$home/cache" \
        XDG_DATA_HOME="$home/data" XDG_STATE_HOME="$home/state" \
        GTK_USE_PORTAL=0 NO_AT_BRIDGE=1 GDK_BACKEND=x11 GSK_RENDERER=cairo GTK_A11Y=none GSETTINGS_BACKEND=memory \
        XDG_CURRENT_DESKTOP=ubuntu:GNOME ADW_DEBUG_COLOR_SCHEME="prefer-$scheme" \
        timeout 65 xvfb-run -a -s '-screen 0 1280x800x24 -nolisten tcp' \
        dbus-run-session -- bash -eu -s -- "$binary" "$output" "$scheme" "${MONITOR_HISTORY_SECONDS:-6}" <<'SESSION'
python3 -I -c 'import time; open("/proc/self/comm","w").write("monitor-fixture"); time.sleep(65)' &
child=$!
python3 -I -c 'import time; open("/proc/self/comm","w").write("monitor-fixture"); time.sleep(65)' &
other=$!
"$1" >"$HOME/app.log" 2>&1 &
app=$!
trap 'kill "$app" "$child" "$other" 2>/dev/null || true; cat "$HOME/app.log"' EXIT
output=$2
window=$(xdotool search --sync --onlyvisible --name '^System Monitor$' | head -1)
xdotool windowfocus "$window"
capture() {
    sleep .45
    import -window root -trim +repage "$output/$1.png"
}
xdotool mousemove 1200 780
if [[ $3 == dark ]]; then sleep "${4:-6}"; else sleep 6; fi
capture "$3"
xdotool mousemove --window "$window" 250 470 click --repeat 6 5
sleep 1.4
capture "scroll-$3"
xdotool key ctrl+p ctrl+f
xdotool type 'monitor-fixture'
capture "search-$3"
xdotool mousemove --window "$window" 55 347 click 1
capture "group-$3"
xdotool key ctrl+f
xdotool type "$child"
sleep .35
xdotool mousemove --window "$window" 980 347 click 1
capture "confirm-$3"
xdotool key Escape
sleep .35
kill -0 "$child"
xdotool key ctrl+f
xdotool type 'no-matching-process'
capture "empty-$3"
xdotool key Escape ctrl+p
sleep 1.2
xdotool mousemove --window "$window" 926 310 click 1
xdotool mousemove 1200 780
xdotool windowsize --sync "$window" 700 510
capture "narrow-$3"
xdotool key ctrl+w
wait "$app"
if grep -E 'WARNING|CRITICAL|ERROR|parser error' "$HOME/app.log" |
    grep -vE 'Gdk-WARNING .*gdk_frame_timings_submitted\(\) called on submitted frame\.$'; then
    exit 1
fi
SESSION
done
printf 'Monitor checks passed. Captures in %s\n' "$output"
