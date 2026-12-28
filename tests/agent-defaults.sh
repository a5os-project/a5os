#!/usr/bin/env bash
# No sudo, system-wide writes or existing tmux/display connections.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
usr=$PWD/packages/a5os-desktop/usr
bin=$usr/bin
shellcheck "$bin/a5os-agent" tests/agent-defaults.sh tests/agent-view.sh
systemd-analyze verify "$usr/lib/systemd/system/a5os-agent-limits.service"
systemd-analyze --user verify "$usr/lib/systemd/user/a5osagents.slice"
tmp=$(mktemp -d)
export HOME=$tmp/home XDG_RUNTIME_DIR=$tmp TMUX_TMPDIR=$tmp
unset TMUX DISPLAY WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS XAUTHORITY SSH_AUTH_SOCK AGENT_WORKSPACE
mkdir -m700 "$HOME"
mux=(tmux -L a5os-check)
cleanup() {
  "${mux[@]}" kill-server 2>/dev/null || true
  if [[ -n ${pid:-} ]]; then wait "$pid" || true; fi
  rm -rf -- "$tmp"
}
trap cleanup EXIT
for name in job run start desktop attach list stop status worktree browser doctor clean guide tools screen mcp view playwright; do
  [[ $(readlink "$bin/agent-$name") == a5os-agent ]]
done
reject() {
  if "$@" >/dev/null 2>&1; then echo "Unexpected success: $*" >&2; exit 1; fi
}
reject "$bin/agent-start" '../bad'
reject "$bin/agent-stop" 'invalid*'
reject "$bin/agent-browser" 'file:///etc/hosts'
reject "$bin/agent-worktree" '-bad'
reject "$bin/agent-screen" missing screenshot
reject "$bin/agent-screen" '../bad' click 50 50
reject "$bin/agent-view" check --public
reject "$bin/agent-tools" install codex latest
reject "$bin/agent-tools" install unrelated 1.0.0
reject "$bin/agent-playwright" does-not-exist.py
"$bin/agent-guide" | grep 'agent-screen'
mkdir -p "$tmp/fake"
cat > "$tmp/fake/npm" <<'STUB'
#!/usr/bin/env bash
printf '%s\n' "$@"
STUB
chmod +x "$tmp/fake/npm"
ln -s npm "$tmp/fake/cargo"
PATH="$tmp/fake:/usr/bin:/bin" "$bin/agent-tools" install fnm 1.39.0 > "$tmp/install"
grep -Fx '=1.39.0' "$tmp/install"
PATH="$tmp/fake:/usr/bin:/bin" "$bin/agent-tools" install codex 1.2.3 > "$tmp/install"
grep -Fx "$HOME/.local/share/a5os/agent-tools" "$tmp/install"
grep -Fx '@openai/codex@1.2.3' "$tmp/install"
# shellcheck disable=SC2016
DISPLAY=:99 WAYLAND_DISPLAY=wayland-0 "$bin/agent-job" bash -c \
  '[[ ! -v DISPLAY && ! -v WAYLAND_DISPLAY && $1 == "\$HOME" ]]' test '$HOME'
python3 -I - "$usr/share/a5os/agent-limits.py" "$tmp/sys" <<'PY'
from pathlib import Path
import runpy
import sys
limits = runpy.run_path(sys.argv[1])
root = Path(sys.argv[2])
for initial in (1, 2000000):
    for key in limits['FLOORS']:
        path = root / key
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(str(initial))
    limits['apply_minimums'](root)
    for key, floor in limits['FLOORS'].items():
        assert int((root / key).read_text()) == max(initial, floor)
PY
cd "$tmp"
git init -q -b main demo
cd demo
git -c user.name=Fixture -c user.email=agent@example.invalid commit -qm fixture --allow-empty
touch untracked
tree=$("$bin/agent-worktree" one)
test "$(git -C "$tree" branch --show-current)" = agent/one
test ! -e "$tree/untracked"
reject "$bin/agent-worktree" one
"$bin/agent-clean"
test -e untracked
git worktree remove "$tree"
# Exercise the exact server payload with a private X server and user bus.
"$bin/a5os-agent" server check desktop >"$tmp/session.log" 2>&1 &
pid=$!
for ((i=0; i<100; i++)); do
  if ! kill -0 "$pid"; then cat "$tmp/session.log"; exit 1; fi
  if "${mux[@]}" has-session -t work 2>/dev/null; then break; fi
  sleep .1
done
# shellcheck disable=SC2016
"${mux[@]}" send-keys -t work 'xdotool getdisplaygeometry > "$HOME/geometry"' Enter
for ((i=0; i<100; i++)); do
  if [[ -s $HOME/geometry ]]; then break; fi
  sleep .1
done
grep -qx '1920 1080' "$HOME/geometry"
screen=("$bin/agent-screen" check)
DISPLAY=:0 WAYLAND_DISPLAY=wayland-0 "${screen[@]}" info | grep -Fx '1920 1080'
reject "${screen[@]}" open file:///etc/hosts
reject "${screen[@]}" click 4 -9
reject "${screen[@]}" scroll 1 1 4 1000
reject "${screen[@]}" key 'Return exec'
reject "${screen[@]}" launch
# Desktop state, executable names and literal arguments must survive tmux.
cat > "$tmp/check-app" <<'APP'
#!/bin/bash
set -eu
[[ $XDG_STATE_HOME == "$HOME/Agents/workspaces/check/state" ]]
[[ $HISTFILE == "$XDG_STATE_HOME/bash_history" && $TMPDIR == "$XDG_CACHE_HOME/tmp" ]]
[[ $1 == '$(touch injected)' && $2 == 'two words' ]]
command -v fd bat python > "$HOME/aliases"
exec xmessage -title 'Agent test window' -default Done -buttons 'Done:0' 'Private desktop'
APP
chmod +x "$tmp/check-app"
# shellcheck disable=SC2016
"${screen[@]}" launch "$tmp/check-app" '$(touch injected)' 'two words'
for ((i=0; i<50; i++)); do
    if "${screen[@]}" windows | grep -Fx 'Agent test window'; then break; fi
    sleep .1
done
"${screen[@]}" windows | grep -Fx 'Agent test window'
test ! -e injected
test "$(wc -l < "$HOME/aliases")" -eq 3
"${screen[@]}" move 10 20
"${screen[@]}" drag 10 20 30 40
"${screen[@]}" click 100 200
"${screen[@]}" scroll 100 200 5 1
"${screen[@]}" type 'test words'
"${screen[@]}" key Tab
shot=$("${screen[@]}" screenshot)
test "$(magick identify -format '%wx%h' "$shot")" = 1920x1080
test "$(stat -c '%a' "$shot")" = 600
if command -v X0tigervnc >/dev/null && command -v xtigervncviewer >/dev/null; then
    xvfb-run -a -s '-screen 0 1920x1080x24 -nolisten tcp' dbus-run-session -- \
        timeout 25 bash "$root/tests/agent-view.sh" "$bin"
fi
# The caller's display must never be used after the private screen disappears.
"${mux[@]}" set-environment -gu A5OS_SCREEN
reject "${screen[@]}" screenshot
"${mux[@]}" kill-server
wait "$pid"
unset pid
echo 'Agent defaults passed.'
