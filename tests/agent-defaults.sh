#!/usr/bin/env bash
# No sudo, system-wide writes or existing tmux/display connections.
set -euo pipefail
cd "$(dirname "$0")/.."
usr=$PWD/packages/a5os-desktop/usr
bin=$usr/bin
shellcheck "$bin/a5os-agent" tests/agent-defaults.sh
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
for name in job run start desktop attach list stop status worktree browser doctor clean; do
  [[ $(readlink "$bin/agent-$name") == a5os-agent ]]
done
reject() {
  if "$@" >/dev/null 2>&1; then echo "Unexpected success: $*" >&2; exit 1; fi
}
reject "$bin/agent-start" '../bad'
reject "$bin/agent-stop" 'invalid*'
reject "$bin/agent-browser" 'file:///etc/hosts'
reject "$bin/agent-worktree" '-bad'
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
"${mux[@]}" kill-server
wait "$pid"
unset pid
echo 'Agent defaults passed.'
