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
xdotool key Caps_Lock
capture caps
xdotool key Caps_Lock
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
  convert "$out/$size-$shot.png" -crop "25x18+$((width/2-104))+$((height/2+35))" +repage -threshold 50% -depth 8 "gray:$HOME/$shot"
done
if cmp -s "$HOME/ready" "$HOME/masked"; then echo "Missing password focus" >&2; exit 1; fi
cmp "$HOME/masked" "$HOME/masked-again"
xdotool key Return
capture submitted
xdotool key Return
sleep .5
capture checking
xdotool key Caps_Lock
sleep .5
capture retry
xdotool key 70
capture retry-speech
xdotool type again
capture caps-retry
xdotool key Caps_Lock
capture retyping
xdotool key Return
sleep 1.3
capture complete
xdotool key Return
capture restarted
# Xvfb keycodes for F1 through F6 are 67 through 72. Avoid xdotool adding Alt.
xdotool key 68
capture username
xdotool key Escape
capture returned
xdotool type sample
capture refocused
xdotool key 68
xdotool type absent
xdotool key Return
capture unknown
xdotool type mira
xdotool key Return
capture switched
xdotool key 67
capture options
xdotool key space
capture layouts
xdotool key Down Return
capture layout-change
xdotool key Escape 67
capture layout-reset
xdotool key Tab
capture focused
# Restart and shutdown are simulated in --preview. Escape cancels the
# first question and restores focus. Enter must default to Cancel too.
xdotool key Tab Tab Tab Tab Tab Tab Return
capture restart
xdotool key Escape Tab Return
capture power-off
xdotool key Return
capture cancelled
xdotool key Return
sleep .25
xdotool key Tab Return
capture confirmed
xdotool key 67
xdotool key Escape 72
capture display
xdotool key 69
capture keyboard
xdotool key 69
capture restored
xdotool key 70
capture speech
xdotool type sample
capture hint-cleared
# Enter the synthetic username using only on-screen keys. Exercise delete,
# the action row and focus restoration as well as both keyboard sizes.
xdotool key 68 69
sleep .25
keys=$((width-24))
if (( keys > 676 )); then keys=676; fi
tap() {
  local row=$1 index=$2 count=$3
  xdotool mousemove "$(((width-keys)/2+(2*index+1)*keys/(2*count)))" "$((height-27-41*row))" click 1
}
tap 4 0 12
tap 0 2 5
tap 1 6 11
tap 3 7 12
tap 3 3 12
tap 2 0 12
tap 0 3 5
tap 0 4 5
xdotool mousemove 1 1
capture typed
xdotool key 67 Tab Tab Tab Tab Tab space Tab space
capture accessible-options
xdotool key Tab Tab Return
capture accessible-power
xdotool key Escape
xdotool key Escape
capture contrast
xdotool key Escape
wait "$pid"
launch --recovery
capture recovery
xdotool key 72
capture recovery-display
xdotool key Return
capture repaired
xdotool key Escape
wait "$pid"
launch --multiple
capture multiple
xdotool type leo
xdotool key Return
capture second
xdotool type sample
xdotool mousemove "$((width/2-138))" "$((height/2+45))" click 1
xdotool mousemove 1 1
sleep 1.3
capture lock-click
xdotool key Escape
wait "$pid"
# Check visible results, including the absence of an account-picker step.
check() {
  local text
  text=$(convert "$out/$size-$1.png" -resize 200% -colorspace gray -negate png:- |
    tesseract stdin stdout --psm 11 2>/dev/null)
  grep -Eiq "$2" <<<"$text" || { echo "Unexpected $1 screen at $size" >&2; exit 1; }
}
check ready mira
check caps 'caps lock'
check caps-retry 'caps lock'
# The wordmark stays put throughout authentication. The progress indicator
# appears only on a slow reply and disappears when the input is ready again.
for shot in ready caps submitted checking retry returned; do
  convert "$out/$size-$shot.png" -crop "240x78+$((width/2-120))+$((height/2-94))" +repage "rgb:$HOME/$shot-brand"
  cmp "$HOME/ready-brand" "$HOME/$shot-brand"
  convert "$out/$size-$shot.png" -crop "24x24+$((width/2+126))+$((height/2+33))" +repage "rgb:$HOME/$shot-progress"
done
cmp "$HOME/ready-progress" "$HOME/submitted-progress"
# The native Caps Lock icon occupies this same spot after the error.
cmp "$HOME/caps-progress" "$HOME/retry-progress"
if cmp -s "$HOME/ready-progress" "$HOME/checking-progress"; then echo "Missing progress" >&2; exit 1; fi
convert "$out/$size-refocused.png" -crop "25x18+$((width/2-104))+$((height/2+35))" +repage -threshold 50% -depth 8 "gray:$HOME/refocused"
cmp "$HOME/masked" "$HOME/refocused"
check retry 'try again'
check retry-speech 'try again'
# Starting another attempt clears the previous failure without moving the field.
for shot in ready retyping restored hint-cleared; do
  convert "$out/$size-$shot.png" -crop "304x32+$((width/2-152))+$((height/2+83))" +repage "gray:$HOME/$shot"
done
for shot in retyping restored hint-cleared; do cmp "$HOME/ready" "$HOME/$shot"; done
check complete 'no session was started'
check restarted mira
check unknown 'check your local username'
check switched mira
check options 'keyboard layout'
check options 'recovery console'
# GTK's Empty theme supplies no dropdown arrow. Check the indicator inside
# the button, clear of the focus outline and the layout name.
for shot in options accessible-options; do
  arrow=$(convert "$out/$size-$shot.png" -crop "22x16+$((width/2+128))+$((height/2-170))" \
    +repage -colorspace gray -threshold 60% -format '%[fx:maxima]' info:)
  [[ $arrow == 1 ]] || { echo "Missing layout arrow in $shot at $size" >&2; exit 1; }
done
check layouts Danish
for shot in options layout-change layout-reset; do
  convert "$out/$size-$shot.png" -crop "146x26+$((width/2-147))+$((height/2-168))" +repage -threshold 50% -depth 8 "gray:$HOME/$shot-layout"
done
if cmp -s "$HOME/options-layout" "$HOME/layout-change-layout"; then echo "Missing layout change" >&2; exit 1; fi
cmp "$HOME/options-layout" "$HOME/layout-reset-layout"
check restart 'restart this computer'
check power-off 'power off this computer'
check cancelled 'recovery console'
check confirmed 'no power action'
check accessible-power 'power off this computer'
check display 'display unchanged'
check keyboard 'Shift'
check restored mira
check speech 'speech off'
check typed mira
# High contrast adds a white outline to the options button.
for shot in ready contrast; do
  convert "$out/$size-$shot.png" -crop "100x12+$((width-140))+0" +repage -threshold 85% -depth 8 "gray:$HOME/$shot"
done
if cmp -s "$HOME/ready" "$HOME/contrast"; then echo "Missing high contrast" >&2; exit 1; fi
check recovery 'lock check failed'
check recovery-display 'recovery console'
check repaired mira
check multiple 'sample accounts'
check second leo
check lock-click 'try again'
