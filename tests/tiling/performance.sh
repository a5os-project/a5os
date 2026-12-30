#!/usr/bin/env bash
# A separate session for timing, without screenshots or test delays between keys.
set -euo pipefail
cd "$(dirname "$0")/../.."
scale=${A5OS_TILING_SCALE:-1}
[[ $scale == 1 || $scale == 2 ]] || { echo 'Choose A5OS_TILING_SCALE=1 or 2' >&2; exit 2; }
graphics=()
case ${1:-} in
    --software)
        graphics=(LIBGL_ALWAYS_SOFTWARE=1 GSK_RENDERER=cairo) ;;
    '') ;;
    *) echo 'Usage: tests/tiling/performance.sh [--software]' >&2; exit 2 ;;
esac
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
mkdir -m 700 "$tmp"/{home,run,config,cache,data,state,schemas}
(
    cd desktop
    cargo build --locked --release -p a5os-tiling
    bash tiling/stage.sh "$tmp" "${CARGO_TARGET_DIR:-target}/release/liba5os_tiling.so"
)
lib="$tmp/usr/lib/$(dpkg-architecture -qDEB_HOST_MULTIARCH)"
extensions=$tmp/data/gnome-shell/extensions
share=packages/a5os-desktop/usr/share
mkdir -p "$extensions/tiling-perf@local"
cp -R tests/shell/start@local "$extensions/"
cp "$share/gnome-shell/extensions/overview@a5os/start.js" "$extensions/start@local/"
cp -R "$share/gnome-shell/extensions/tiling@a5os" "$extensions/"
cp tests/tiling/performance.js "$extensions/tiling-perf@local/extension.js"
echo '{"uuid":"tiling-perf@local","name":"Timing","description":"Private test","shell-version":["51"]}' > "$extensions/tiling-perf@local/metadata.json"
cp "$share/glib-2.0/schemas/org.a5os.tiling.gschema.xml" "$tmp/schemas"
glib-compile-schemas --strict "$tmp/schemas"
if ! env -i HOME="$tmp/home" USER="$(id -un)" PATH=/usr/bin:/bin LANG=C.UTF-8 \
    GI_TYPELIB_PATH="$lib/girepository-1.0" LD_LIBRARY_PATH="$lib" \
    XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" XDG_RUNTIME_DIR="$tmp/run" \
    XDG_DATA_HOME="$tmp/data" XDG_STATE_HOME="$tmp/state" GSETTINGS_BACKEND=keyfile \
    GSETTINGS_SCHEMA_DIR="$tmp/schemas" XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=GNOME \
    WAYLAND_DISPLAY=lumen-test GDK_BACKEND=wayland "${graphics[@]}" \
    PYTHONDONTWRITEBYTECODE=1 PYTHONPATH="$PWD/lumen/tests/gnome" \
    timeout 90s dbus-run-session -- bash -eu -s -- "$scale" >"$tmp/session.log" 2>&1 <<'SH'
export AT_SPI_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS" DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
dbus-update-activation-environment AT_SPI_BUS_ADDRESS DBUS_SYSTEM_BUS_ADDRESS
/usr/libexec/at-spi2-registryd &
registry=$!
gsettings set org.gnome.shell enabled-extensions "['start@local','tiling@a5os','tiling-perf@local']"
gsettings set org.gnome.desktop.interface enable-animations true
gsettings set org.gnome.desktop.notifications show-banners false
gsettings set org.gnome.mutter edge-tiling false
for dir in left right up down; do
    gsettings set org.gnome.desktop.wm.keybindings move-to-monitor-$dir '[]'
done
for key in maximize unmaximize; do
    gsettings set org.gnome.desktop.wm.keybindings "$key" '[]'
done
for key in toggle-tiled-left toggle-tiled-right switch-monitor; do
    gsettings set org.gnome.mutter.keybindings "$key" '[]'
done
gnome-shell --mode=user --headless --no-x11 --force-animations \
    --virtual-monitor "$((1440 * $1))x$((900 * $1))@60" --wayland-display="$WAYLAND_DISPLAY" &
shellpid=$!
trap 'kill "$shellpid" "$registry" 2>/dev/null || true; wait "$shellpid" || true' EXIT
gdbus wait --session --timeout 20 org.a5os.TestDesktop
gdctl set -L -M Meta-0 --primary --scale "$1"
gnome-extensions info tiling@a5os | grep -F "Path: $XDG_DATA_HOME/gnome-shell/extensions/tiling@a5os"
python3 -u tests/tiling/performance.py
SH
then
    grep -E '^Tiling |GL |[Rr]enderer|JS |Gjs-CRITICAL' "$tmp/session.log" >&2 || true
    tail -40 "$tmp/session.log" >&2
    exit 1
fi
if grep -E 'JS ERROR|JS WARNING|Gjs-CRITICAL' "$tmp/session.log"; then
    exit 1
fi
grep -Ei '^Tiling |GPU .*selected.*primary' "$tmp/session.log"
grep -q "^Tiling accelerated=.* scale=$scale refresh=60 animations=true" "$tmp/session.log"
if [[ ${1:-} == --software ]] && grep -q '^Tiling accelerated=true ' "$tmp/session.log"; then
    echo 'Shell still has hardware acceleration. Run tests/debian/run bash tests/tiling/performance.sh --software.' >&2
    exit 1
fi
