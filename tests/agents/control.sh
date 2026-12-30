#!/usr/bin/env bash
# The control lock of agent-view, on two private X displays.
set -euo pipefail
cd "$(dirname "$0")/../.."
bin=$PWD/packages/a5os-desktop/usr/bin
tmp=$(mktemp -d)
export HOME=$tmp/home XDG_RUNTIME_DIR=$tmp TMUX_TMPDIR=$tmp RUNTIME_DIRECTORY=$tmp/a5os-agent-control
unset TMUX DISPLAY WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS XAUTHORITY SSH_AUTH_SOCK AGENT_WORKSPACE
mkdir -m700 "$HOME" "$RUNTIME_DIRECTORY"
mux=(tmux -L a5os-control)
cleanup() {
    "${mux[@]}" kill-server 2>/dev/null || true
    # shellcheck disable=SC2046
    kill $(jobs -p) 2>/dev/null || true
    wait || true
    rm -rf -- "$tmp"
}
trap cleanup EXIT
fail() { echo "$*" >&2; cat "$tmp"/*.log >&2; exit 1; }
until_ok() {
    local i message=$1
    shift
    for ((i=0; i<100; i++)); do
        if "$@" >/dev/null 2>&1; then return; fi
        sleep .1
    done
    fail "$message"
}
free() { flock --shared --nonblock "$RUNTIME_DIRECTORY/control" true; }
locked() { ! free; }
window() { xdotool search --onlyvisible --name "A5OS .*control$1.*TigerVNC"; }
closed() { ! window ''; }

"$bin/a5os-agent" server control desktop >"$tmp/server.log" 2>&1 &
until_ok 'The workspace did not start.' "${mux[@]}" has-session -t work
Xvfb -displayfd 3 -screen 0 1920x1080x24 -nolisten tcp 3>"$tmp/display" 2>"$tmp/xvfb.log" &
until_ok 'No second display.' test -s "$tmp/display"
DISPLAY=:$(<"$tmp/display")
export DISPLAY

"$bin/agent-view" control >"$tmp/view.log" 2>&1 &
until_ok 'The viewer did not open.' window ''
free || fail 'Watching took the lock.'
"$bin/agent-screen" control bus | tail -1 | grep -Fx "$RUNTIME_DIRECTORY/control" || fail 'Two different lock files.'
kill "$!"; wait "$!" || true
# Its window can stay for a moment, and is not the next one.
until_ok 'The viewer outlived agent-view.' closed

"$bin/agent-view" control --control >"$tmp/control.log" 2>&1 &
until_ok 'Take Control did not open.' window ''
locked || fail 'Take Control holds no lock.'
if "$bin/agent-screen" control key Tab 2>"$tmp/refused.log"; then fail 'An agent typed while a person was in control.'; fi
grep -q 'A person is controlling this desktop' "$tmp/refused.log" || fail 'Wrong refusal.'
"$bin/agent-screen" control info >/dev/null || fail 'Looking needs no lock.'
[[ $(stat -c %a "$RUNTIME_DIRECTORY/control") == 600 ]] || fail 'Other accounts can open the lock.'
xdotool windowclose "$(window '')"
wait "$!" || true
free || fail 'The lock outlived the viewer.'
"$bin/agent-screen" control key Tab || fail 'Input stayed blocked.'

# An agent in the middle of a command delays the viewer for two seconds only.
flock --shared "$RUNTIME_DIRECTORY/control" sleep 4 &
start=$SECONDS
"$bin/agent-view" control --control >"$tmp/busy.log" 2>&1 &
viewer=$!
until_ok 'A busy agent blocked the viewer.' window '.*also controlled'
(( SECONDS - start < 4 )) || fail 'The viewer waited too long.'
grep -q 'Opening anyway' "$tmp/busy.log" || fail 'No warning.'
until_ok 'The viewer did not take over.' locked
# Ending the workspace closes the viewer without a question.
"${mux[@]}" kill-server
for ((i=0; i<50; i++)); do kill -0 "$viewer" 2>/dev/null || break; sleep .1; done
kill -0 "$viewer" 2>/dev/null && fail 'The viewer outlived its workspace.'
free || fail 'The lock outlived the workspace.'
echo 'Control lock passed.'
