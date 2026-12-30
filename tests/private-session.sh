#!/usr/bin/env bash
# Headless tests that need a session bus, including Harbor's GVfs tests.
set -euo pipefail
tmp=$(mktemp -d)
cleanup() {
    # Bus-activated services can still be releasing their FUSE mounts.
    for mount in "$tmp/run/doc" "$tmp/run/gvfs"; do
        if mountpoint -q "$mount"; then fusermount3 -uqz "$mount" || true; fi
    done
    rm -rf --one-file-system -- "$tmp"
}
trap cleanup EXIT
mkdir -m700 "$tmp"/{home,run,config,cache,data,state}

# Set this before starting the bus. Services activated by dbus-daemon inherit
# its runtime directory and can replace the login session's document mount.
unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET XAUTHORITY SESSION_MANAGER AT_SPI_BUS_ADDRESS
unset DBUS_SESSION_BUS_ADDRESS XDG_CURRENT_DESKTOP XDG_SESSION_TYPE
export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
export HOME="$tmp/home" XDG_RUNTIME_DIR="$tmp/run" GSETTINGS_BACKEND=memory
export XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" XDG_DATA_HOME="$tmp/data" XDG_STATE_HOME="$tmp/state"
dbus-run-session -- "$@"
