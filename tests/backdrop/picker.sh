#!/bin/bash
# Exercise the login service and inspect both paused and moving previews.
set -euo pipefail
cd "$(dirname "$0")/../.."
binary=$(realpath "${1:-apps/target/release/a5os-settings}")
test -x "$binary"
exec apps/settings/tests/session.sh bash -eu -s -- "$binary" <<'SESSION'
export GSETTINGS_BACKEND=keyfile GDK_SCALE=1
unset GSK_RENDERER
gsettings set org.a5os.backdrop speed 0.0
openbox >"$HOME/openbox.log" 2>&1 &
wm=$!
# Keep the unit's environment scoped to the waiting process.
mapfile -t settings < <(sed -n 's/^Environment=//p' apps/settings/data/a5os-wallpaper.service | xargs -n1)
env "${settings[@]}" "$1" wallpaper --prepare &
picker=$!
trap 'kill "$picker" "$wm" 2>/dev/null || true' EXIT
gdbus wait --session --timeout 10 org.a5os.Wallpaper
"$1" wallpaper
timeout 10 xdotool search --sync --onlyvisible --name '^Wallpaper$' >/dev/null
xdotool type 'silk live'

# Sample the bright band inside the card and the same band to its right.
# The selected swatch alone changes even if the service disabled OpenGL.
check_color() {
    for attempt in {1..30}; do
        magick import -window root "$HOME/frame.miff"
        if magick "$HOME/frame.miff" -crop 80x80+700+480 -format "%[fx:$1]" info: | grep -qx 1 &&
           magick "$HOME/frame.miff" -crop 160x140+1000+440 -format "%[fx:$1]" info: | grep -qx 1; then
            return
        fi
        sleep .1
    done
    echo "Wallpaper card and background did not both show $2" >&2
    exit 1
}
check_color 'mean.b > mean.r + 0.05' violet
xdotool key --delay 60 Tab Right Right Right Right Right space
check_color 'mean.r > mean.b + 0.05' crimson
xdotool key Escape
test "$(gsettings get org.a5os.backdrop palette)" = "'scene'"
# Reopen with motion enabled, move past the first scene and let the slide
# settle. Compare pixels well inside each card, away from the border and text.
gsettings set org.a5os.backdrop palette crimson
gsettings set org.a5os.backdrop speed 1.0
sleep .3
"$1" wallpaper
timeout 10 xdotool search --sync --onlyvisible --name '^Wallpaper$' >/dev/null
xdotool type 'live'
xdotool key --delay 55 Right Right Left
sleep .8
check_color 'mean.r > mean.b + 0.05' crimson
sleep .65
magick import -window root "$HOME/later.miff"
for crop in 220x130+530+445 180x110+190+460 180x110+910+460; do
    for frame in frame later; do
        magick "$HOME/$frame.miff" -crop "$crop" +repage "$HOME/$frame.png"
        magick "$HOME/$frame.png" -format '%[fx:mean.r > mean.b]' info: | grep -qx 1
    done
    magick "$HOME/frame.png" "$HOME/later.png" -compose difference -composite \
        -format '%[fx:mean > 0.002]' info: | grep -qx 1 || {
        echo "Live card $crop stopped moving after switching scenes" >&2
        exit 1
    }
done
xdotool key Escape
echo 'Live cards and backdrop follow the palette and keep moving after switching.'
SESSION
