#!/bin/bash
# Real libmpv, a silent local clip, private X server and session bus.
set -euo pipefail

player=$(realpath "${1:-${CARGO_TARGET_DIR:-target}/release/a5os-player}")
test -x "$player"
temp=$(mktemp -d)
trap 'rm -rf "$temp"' EXIT
cd "$temp"
mkdir -m 700 home runtime
ffmpeg -v error -f lavfi -i color=c=lime:s=960x540:r=24 -t 25 -threads 2 \
    -metadata title="Player fixture" -c:v mpeg4 'Test video.mp4'
env -i HOME="$PWD/home" USER="$(id -un)" PATH=/usr/bin:/bin LANG=C.UTF-8 \
    XDG_RUNTIME_DIR="$PWD/runtime" GSETTINGS_BACKEND=memory GTK_A11Y=none \
    LIBGL_ALWAYS_SOFTWARE=1 GSK_RENDERER=gl GDK_BACKEND=x11 \
    LD_LIBRARY_PATH="${LD_LIBRARY_PATH:-}" PLAYER="$player" \
    xvfb-run -a -s '-screen 0 1280x900x24 +extension GLX -nolisten tcp' \
    dbus-run-session -- timeout 45 bash -eu <<'SESSION'
openbox >/dev/null 2>&1 &
sleep .25
"$PLAYER" 'Test video.mp4' &
pid=$!
trap 'kill "$pid" 2>/dev/null || true' EXIT
interface=org.mpris.MediaPlayer2.Player
call() {
    gdbus call --session --dest org.mpris.MediaPlayer2.a5osPlayer \
        --object-path /org/mpris/MediaPlayer2 --method "$@"
}
get() { call org.freedesktop.DBus.Properties.Get "$interface" "$1"; }
expect() {
    for attempt in {1..100}; do
        if get "$1" 2>/dev/null | grep -q "$2"; then return; fi
        sleep .05
    done
    get "$1"
    echo "Expected $1 to contain $2" >&2
    exit 1
}
check_video() {
    # Verify a green frame rather than relying solely on libmpv's clock.
    sleep .4
    import -window "$(xdotool getactivewindow)" -gravity center -crop 180x90+0+0 sample.png
    convert sample.png -format '%[fx:mean.g-mean.r]' info: | awk '{exit !($1 > .97)}'
}
expect PlaybackStatus Playing
expect Metadata 'Player fixture'
call "$interface.Pause"
expect PlaybackStatus Paused
call "$interface.Seek" 7000000
expect Position 'int64 [789][0-9]\{6\}'
check_video
xdotool key p
check_video
xdotool getactivewindow getwindowgeometry --shell | grep -E '^WIDTH=4[0-9]{2}$'
xdotool key Escape
sleep .3
xdotool key f
check_video
xdotool key Escape
sleep .3
xdotool windowsize "$(xdotool getactivewindow)" 480 340
check_video
xdotool key space
expect PlaybackStatus Playing
call "$interface.Stop"
expect PlaybackStatus Stopped
"$PLAYER" 'Test video.mp4'
expect PlaybackStatus Playing
"$PLAYER" missing.mp4
expect PlaybackStatus Stopped
"$PLAYER" "Test video.mp4"
expect PlaybackStatus Playing
call org.mpris.MediaPlayer2.Quit
wait "$pid"
trap - EXIT
SESSION
