#!/usr/bin/env bash
# Launch each app with real content in a temporary 1× X11 desktop. Exercise
# its compact layout, then verify the window can grow back to desktop size.
set -euo pipefail
cd "$(dirname "$0")/.."
bin=$(realpath "${1:-apps/target/release}")
out=$(realpath -m "${2:-dist/compact}")
mkdir -p "$out"
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
mkdir -m 700 "$tmp"/{home,run,config,cache,data,state,schemas}
cp /usr/share/glib-2.0/schemas/*.{xml,override} "$tmp/schemas/"
cp packages/a5os-desktop/usr/share/glib-2.0/schemas/*.{xml,override} "$tmp/schemas/"
glib-compile-schemas --strict "$tmp/schemas"
cp packages/a5os-desktop/usr/share/backgrounds/a5os/horizon-day.jpg "$tmp/home/Morning.jpg"
printf 'Weekend plans\n\nTake the early train.\n' >"$tmp/home/Weekend.txt"
ffmpeg -v error -f lavfi -i color=c=teal:s=640x360:r=24 -t 25 -threads 2 -c:v mpeg4 "$tmp/home/Sea.mp4"
env -i HOME="$tmp/home" USER="$(id -un)" PATH=/usr/bin:/bin LANG=C.UTF-8 \
  XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" XDG_RUNTIME_DIR="$tmp/run" \
  XDG_DATA_HOME="$tmp/data" XDG_STATE_HOME="$tmp/state" GSETTINGS_BACKEND=memory \
  GSETTINGS_SCHEMA_DIR="$tmp/schemas" XDG_CURRENT_DESKTOP=ubuntu:GNOME \
  GDK_BACKEND=x11 GSK_RENDERER=cairo LIBGL_ALWAYS_SOFTWARE=1 GTK_A11Y=none \
  LD_LIBRARY_PATH="${LD_LIBRARY_PATH:-}" BIN="$bin" OUT="$out" \
  timeout 45s xvfb-run -a -s '-screen 0 1280x900x24 -nolisten tcp' \
  dbus-run-session -- bash -eu -o pipefail <<'SESSION'
export DBUS_SYSTEM_BUS_ADDRESS=$DBUS_SESSION_BUS_ADDRESS
cd "$HOME"
openbox >wm.log 2>&1 &
wm=$!
trap 'kill "$wm" 2>/dev/null || true' EXIT
sleep .3
check_size() {
    local app=$1 file=$2 name=$3 renderer=cairo
    if [[ $app == player ]]; then renderer=gl; fi
    GSK_RENDERER="$renderer" "$BIN/a5os-$app" "$file" >"$app.log" 2>&1 &
    local pid=$!
    local id
    id=$(timeout 8s xdotool search --onlyvisible --sync --name "$name" | tail -1) ||
        { cat "$app.log"; return 1; }
    xdotool windowactivate --sync "$id"
    id=$(xdotool getactivewindow)
    sleep .6
    xdotool windowsize "$id" 380 520
    if [[ $app == editor ]]; then xdotool key ctrl+h; fi
    sleep .6
    local width
    width=$(xdotool getwindowgeometry --shell "$id" | sed -n 's/^WIDTH=//p')
    import -window "$id" "$OUT/$app.png"
    printf '%s requested 380 px, received %s px\n' "$app" "$width"
    if [[ $width != 380 ]]; then failed=1; fi
    xdotool key Escape
    xdotool windowsize "$id" 980 720
    sleep .4
    xdotool getwindowgeometry --shell "$id" | grep -Fxq WIDTH=980
    if grep -E 'CRITICAL|Error loading theme|Theme parser error' "$app.log"; then failed=1; fi
    kill "$pid" 2>/dev/null || true
    wait "$pid" || true
}
failed=0
check_size settings keyboard '^Settings$'
check_size editor Weekend.txt 'Weekend.txt.*Editor'
check_size preview Morning.jpg 'Morning.jpg.*Preview'
check_size player Sea.mp4 'Player'
exit "$failed"
SESSION
