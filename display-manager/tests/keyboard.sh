#!/usr/bin/env bash
set -euo pipefail
[[ ${A5OS_PRIVATE_PREVIEW:-} == 1 ]] || { echo "Use scripts/preview" >&2; exit 1; }
bin=$1 out=$2 size=$3
openbox >/dev/null 2>&1 &
wm=$!
trap 'kill "$wm" 2>/dev/null || true' EXIT
until xprop -root _NET_SUPPORTING_WM_CHECK | grep -q 'window id'; do sleep .02; done
capture() {
  sleep .15
  import -window root "$out/$size-$1.png"
}
launch() {
  "$bin" --preview "$@" &
  pid=$!
  timeout 5 xdotool search --sync --onlyvisible --pid "$pid" --name '^A5OS$' >/dev/null
}
launch
capture ready
xdotool type sample
capture masked
xdotool key --repeat 6 BackSpace
xdotool type random
capture masked-again
# Two different six-character samples must paint the same dots. Compare the
# field interior away from the blinking caret and exclude the rest of the UI.
width=${size%x*}
height=${size#*x}
for shot in ready masked masked-again; do
  convert "$out/$size-$shot.png" -crop "25x18+$((width/2-123))+$((height/2+40))" +repage -threshold 50% -depth 8 "gray:$HOME/$shot"
done
if cmp -s "$HOME/ready" "$HOME/masked"; then echo "Missing password focus" >&2; exit 1; fi
cmp "$HOME/masked" "$HOME/masked-again"
xdotool key Return
capture retry
xdotool type again
xdotool key Return
capture complete
xdotool key Return
capture restarted
xdotool key F2
capture username
xdotool type absent
xdotool key Return
capture unknown
xdotool type mira
xdotool key Return
capture switched
xdotool key Escape
wait "$pid"
launch --multiple
capture multiple
xdotool type leo
xdotool key Return
capture second
xdotool key Escape
wait "$pid"
# Check visible results, including the absence of an account-picker step.
check() {
  local text
  text=$(tesseract "$out/$size-$1.png" stdout --psm 11 2>/dev/null)
  grep -Eiq "$2" <<<"$text" || { echo "Unexpected $1 screen at $size" >&2; exit 1; }
}
check ready mira
check retry 'try again'
check complete 'no session was started'
check restarted mira
check unknown 'check your local username'
check switched mira
check multiple 'sample accounts'
check second leo
