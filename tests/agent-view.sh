#!/usr/bin/env bash
# Run only under a second, isolated Xvfb display.
set -euo pipefail
bin=$1
for mode in watch control; do
    flags=()
    if [[ $mode == control ]]; then flags+=(--control); fi
    "$bin/agent-view" check "${flags[@]}" >"$HOME/view.log" 2>&1 &
    pid=$!
    trap 'kill "$pid" 2>/dev/null || true' EXIT
    win=$(timeout 8 xdotool search --sync --onlyvisible --name 'A5OS .*check.*TigerVNC' | head -1) || { cat "$HOME/view.log"; exit 1; }
    xdotool windowfocus "$win"
    xdotool mousemove --window "$win" 10 10
    sleep .4
    if [[ $mode == watch ]]; then
        "$bin/agent-screen" check move 100 200
    elif "$bin/agent-screen" check move 100 200 2>"$HOME/refused"; then
        echo 'An agent moved the pointer while a person was in control.' >&2
        exit 1
    else
        grep -F 'A person is controlling this desktop.' "$HOME/refused"
    fi
    sleep .2
    xdotool mousemove 700 500 click 1
    sleep .3
    # shellcheck disable=SC2016
    "$bin/agent-screen" check launch bash -c 'xdotool getmouselocation --shell > "$HOME/position"'
    for ((i=0; i<30; i++)); do
        if [[ -s $HOME/position ]]; then break; fi
        sleep .1
    done
    cat "$HOME/position"
    if [[ $mode == watch ]]; then
        grep -Fx X=100 "$HOME/position"
    else
        grep -Fx X=700 "$HOME/position"
    fi
    rm "$HOME/position"
    xdotool windowclose "$win"
    wait "$pid" || true
    trap - EXIT
    "$bin/agent-screen" check move 100 200
done
