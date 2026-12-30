#!/usr/bin/env bash
# Run the broker on private buses against fake desktop services. Nothing here
# reaches the login session, its settings or its devices.
# Usage: session.sh [CHECK...], by default all of them at the same time.
set -euo pipefail
cd "$(dirname "$(realpath "$0")")"
target=$(realpath "${CARGO_TARGET_DIR:-../../target}/${PROFILE:-debug}")
root=$(mktemp -d)
# "swap" runs once in memory and once on a disk, which keep the time of a change differently.
memory=$(mktemp -d -p /dev/shm) disk=$(mktemp -d -p /var/tmp)
trap 'rm -rf -- "$root" "$memory" "$disk"' EXIT
mkdir "$root/schemas"
cp /usr/share/glib-2.0/schemas/*.xml "$root/schemas/"
cp ../../../packages/a5os-desktop/usr/share/glib-2.0/schemas/org.a5os.{dock,tiling}.gschema.xml "$root/schemas/"
glib-compile-schemas "$root/schemas"
private() {
    local home=${3:-$root}/$1
    set -- "$2"
    mkdir -p "$home"/{home,run,config,cache,data,state,bin,lib}
    # The broker finds the text helper beside itself, as installed.
    cp "$target/a5os-broker" "$home/lib/actions"
    cp "${CARGO_TARGET_DIR:-../../../apps/target}/${PROFILE:-debug}/a5os-recognize" "$home/lib/recognize"
    chmod 700 "$home/run"
    env -i HOME="$home/home" USER="$(id -un)" PATH="$home/bin:/usr/bin:/bin" LANG=C.UTF-8 \
        XDG_CONFIG_HOME="$home/config" XDG_CACHE_HOME="$home/cache" XDG_DATA_HOME="$home/data" \
        XDG_RUNTIME_DIR="$home/run" XDG_STATE_HOME="$home/state" SWAP_ON="$(stat -fc %T "$home")" GSETTINGS_BACKEND=keyfile \
        GSETTINGS_SCHEMA_DIR="$root/schemas" \
        PYTHONDONTWRITEBYTECODE=1 BROKER="$home/lib/actions" AGENT_ACTIONS="$target/agent-actions" BROKER_TEST="$home" \
        timeout -k 5 100 dbus-run-session --config-file=bus.conf -- /usr/bin/python3 "$@"
}
jobs=()
if (( $# == 0 )); then set -- session settings files swap-memory swap-disk mcp idle waiting closing; fi
for check; do
    case $check in
        swap-memory) base=$memory ;;
        swap-disk) base=$disk ;;
        *) base=$root ;;
    esac
    private "$check" "${check%-*}.py" "$base" >"$root/$check.log" 2>&1 &
    jobs+=("$!:$check")
done
failed=0
for job in "${jobs[@]}"; do
    wait "${job%%:*}" || failed=1
    cat "$root/${job#*:}.log"
done
exit "$failed"
