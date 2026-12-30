#!/usr/bin/env bash
# Attacks sandboxed workspaces from inside, with decoys and fake credentials only.
# Uses private homes and buses. Name parts to run fewer, such as "escape".
set -euo pipefail
cd "$(dirname "$0")/.."
umask 077
shellcheck packages/a5os-desktop/usr/bin/a5os-agent tests/agent-sandbox.sh
cargo build --quiet --locked --release --manifest-path desktop/Cargo.toml -p a5os-sandbox -p a5os-agent-mcp -p a5os-broker -p a5os-agent-state
target=${CARGO_TARGET_DIR:-desktop/target}
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
export A5OS_STAGE=$tmp/usr PYTHONDONTWRITEBYTECODE=1
cp -a packages/a5os-desktop/usr "$A5OS_STAGE"
install -Dm644 tests/sandbox/clients.json "$A5OS_STAGE/share/a5os/agents/clients.json"
install -m755 "$target/release/agent-sandbox" "$A5OS_STAGE/lib/a5os/"
install -m755 "$target/release/a5os-agent-mcp" "$A5OS_STAGE/lib/a5os/agent-mcp"
install -m755 "$target/release/a5os-broker" "$A5OS_STAGE/lib/a5os/actions"
install -m755 "$target/release/agent-actions" "$A5OS_STAGE/lib/a5os/"
install -m755 "$target/release/a5os-agent-state" "$A5OS_STAGE/lib/a5os/agent-state"
unset DISPLAY WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS TMUX SSH_AUTH_SOCK AGENT_WORKSPACE
parts=("$@")
if (( ! $# )); then parts=(actions browser crash desktop escape network extras project signin unit viewer); fi
# Each part has its own home and runtime folder, so they can run together.
declare -A running
for part in "${parts[@]}"; do
    timeout -k 10 300 python3 "tests/sandbox/$part.py" > "$tmp/$part.out" 2>&1 &
    running[$part]=$!
done
failed=0
for part in "${parts[@]}"; do
    if wait "${running[$part]}"; then
        tail -n 3 "$tmp/$part.out"
    else
        echo "FAILED: $part"
        tail -n 60 "$tmp/$part.out"
        failed=1
    fi
done
(( ! failed ))
echo 'Agent sandbox passed.'
