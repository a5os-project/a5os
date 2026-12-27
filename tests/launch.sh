#!/usr/bin/env bash
# Usage: bash tests/launch.sh [candidate-directory [number-of-warm-runs [app ...]]]
set -euo pipefail
candidate=$(realpath "${1:-dist}")
runs=${2:-3}
apps=("${@:3}")
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-"$PWD/dist/launch-target"}
cargo build --manifest-path tests/launch/Cargo.toml --release --locked
observer=$(realpath "$CARGO_TARGET_DIR/release/a5os-launch-test")
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
cp apps/disks/tests/udisks.py "$tmp"
(
    cd "$candidate"
    for package in apps desktop; do
        record=$(grep -E "  \\./a5os-${package}_[^/]+[.]deb$" SHA256SUMS)
        [[ $record != *$'\n'* ]]
        sha256sum --quiet --check - <<< "$record"
        dpkg-deb -x "${record#*  }" "$tmp"
        echo "Testing $record" >&2
    done
)
cd "$tmp"
mkdir -m 700 home run data config state cache schemas
cp /usr/share/glib-2.0/schemas/*.{xml,override} schemas/
cp usr/share/glib-2.0/schemas/*.{xml,override} schemas/
glib-compile-schemas --strict schemas
env -i HOME="$tmp/home" USER="$(id -un)" PATH=/usr/bin:/bin LANG=C.UTF-8 \
    XDG_RUNTIME_DIR="$tmp/run" XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" \
    XDG_DATA_HOME="$tmp/data" XDG_STATE_HOME="$tmp/state" XDG_DATA_DIRS="$tmp/usr/share/ubuntu:$tmp/usr/share:/usr/share" \
    XDG_CURRENT_DESKTOP=ubuntu:GNOME GSETTINGS_SCHEMA_DIR="$tmp/schemas" GSETTINGS_BACKEND=memory \
    GDK_SCALE=1 GTK_A11Y=none GDK_DEBUG=no-portals GDK_BACKEND=x11 LIBGL_ALWAYS_SOFTWARE=1 GIO_USE_VFS=local \
    A5OS_LAUNCH_TEST=private CLK_TCK="$(getconf CLK_TCK)" WARM_RUNS="$runs" \
    xvfb-run -a -s '-screen 0 1280x900x24 -nolisten tcp' dbus-run-session -- bash -eu -s -- "$observer" "${apps[@]}" <<'SESSION'
export DBUS_SYSTEM_BUS_ADDRESS=$DBUS_SESSION_BUS_ADDRESS
dbus-update-activation-environment DBUS_SYSTEM_BUS_ADDRESS
/usr/bin/python3 -I udisks.py >drives.log &
mock=$!
trap 'kill "$mock" 2>/dev/null || true; wait "$mock" || true' EXIT
gdbus wait --session --timeout 5 org.freedesktop.UDisks2
"$@"
SESSION
