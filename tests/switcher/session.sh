#!/usr/bin/env bash
# Drive a private GNOME Shell with two virtual displays and disposable settings.
set -euo pipefail
cd "$(dirname "$0")/../.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
mkdir -m 700 "$tmp"/{home,run,config,cache,data,state}
(
    cd desktop
    cargo build --locked --release -p a5os-switcher
    bash switcher/stage.sh "$tmp" "${CARGO_TARGET_DIR:-target}/release/liba5os_switcher.so"
)
lib="$tmp/usr/lib/$(dpkg-architecture -qDEB_HOST_MULTIARCH)"
env -i HOME="$tmp/home" PATH=/usr/bin:/bin LANG=C.UTF-8 \
    GI_TYPELIB_PATH="$lib/girepository-1.0" LD_LIBRARY_PATH="$lib" gjs -m tests/switcher/native.js
extensions="$tmp/data/gnome-shell/extensions"
mkdir -p "$extensions/switcher-test@local"
cp -R tests/shell/start@local "$extensions/"
cp packages/a5os-desktop/usr/share/gnome-shell/extensions/overview@a5os/start.js "$extensions/start@local/"
cp -r packages/a5os-desktop/usr/share/gnome-shell/extensions/switcher@a5os "$extensions/"
cp tests/switcher/observer.js "$extensions/switcher-test@local/extension.js"
echo '{"uuid":"switcher-test@local","name":"Observer","description":"Tests only","shell-version":["51"]}' > "$extensions/switcher-test@local/metadata.json"
cp -r packages/a5os-desktop/usr/share/icons "$tmp/data/"
/usr/bin/python3 -I packages/a5os-desktop/icons/build.py "$tmp/data/icons/A5OS"
mkdir -p "$tmp/data/applications"
install -m644 apps/data/org.a5os.{Calculator,Editor,Preview}.svg harbor/data/io.github.andershfranzen.Harbor.svg -t "$tmp/data/icons/hicolor/scalable/apps/"
for icon in org.a5os.Calculator org.a5os.Editor org.a5os.Preview io.github.andershfranzen.Harbor; do
    case "$icon" in
        org.a5os.Calculator) name=Calculator ;;
        org.a5os.Editor) name="Text Editor" ;;
        org.a5os.Preview) name="Image Viewer" ;;
        io.github.andershfranzen.Harbor) name=Files ;;
    esac
    printf '[Desktop Entry]\nType=Application\nName=%s\nIcon=%s\nExec=true\n' "$name" "$icon" \
        > "$tmp/data/applications/org.a5os.Test${icon//-/}.desktop"
done
if ! env -i HOME="$tmp/home" USER="$(id -un)" PATH=/usr/bin:/bin LANG=C.UTF-8 \
    GI_TYPELIB_PATH="$lib/girepository-1.0" LD_LIBRARY_PATH="$lib" \
    XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" XDG_RUNTIME_DIR="$tmp/run" \
    XDG_DATA_HOME="$tmp/data" XDG_STATE_HOME="$tmp/state" GSETTINGS_BACKEND=keyfile \
    XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=GNOME WAYLAND_DISPLAY=lumen-test \
    GSK_RENDERER=cairo LIBGL_ALWAYS_SOFTWARE=1 GDK_BACKEND=wayland \
    PYTHONDONTWRITEBYTECODE=1 PYTHONPATH="$PWD/lumen/tests/gnome" \
    timeout 60s dbus-run-session -- bash -eu -s >"$tmp/session.log" 2>&1 <<'SH'
export AT_SPI_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS" DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
dbus-update-activation-environment AT_SPI_BUS_ADDRESS DBUS_SYSTEM_BUS_ADDRESS
/usr/libexec/at-spi2-registryd &
registry=$!
gsettings set org.gnome.shell enabled-extensions "['start@local','switcher@a5os','switcher-test@local']"
gsettings set org.gnome.desktop.background picture-uri "file://$PWD/packages/a5os-desktop/usr/share/backgrounds/a5os/horizon-dusk.jpg"
gsettings set org.gnome.desktop.background picture-uri-dark "file://$PWD/packages/a5os-desktop/usr/share/backgrounds/a5os/horizon-dusk.jpg"
gsettings set org.gnome.desktop.notifications show-banners false
gsettings set org.gnome.desktop.interface color-scheme prefer-dark
gsettings set org.gnome.desktop.interface accent-color orange
gsettings set org.gnome.desktop.interface icon-theme A5OS
gsettings set org.gnome.mutter dynamic-workspaces false
gsettings set org.gnome.mutter workspaces-only-on-primary false
gsettings set org.gnome.desktop.wm.preferences num-workspaces 5
gsettings set org.gnome.desktop.wm.keybindings switch-applications '[]'
gsettings set org.gnome.desktop.wm.keybindings switch-applications-backward '[]'
gsettings set org.gnome.desktop.wm.keybindings switch-windows "['<Alt>Tab']"
gsettings set org.gnome.desktop.wm.keybindings switch-windows-backward "['<Shift><Alt>Tab']"
gnome-shell --mode=user --headless --no-x11 --virtual-monitor 1440x900@60 \
    --virtual-monitor 800x600@60 --wayland-display="$WAYLAND_DISPLAY" &
shellpid=$!
trap 'kill "$shellpid" "$registry" 2>/dev/null || true; wait "$shellpid" || true' EXIT
gdbus wait --session --timeout 15 org.a5os.TestDesktop
gdctl set -L -M Meta-0 --primary -L -M Meta-1 --right-of Meta-0
python3 tests/switcher/session.py
SH
then
  tail -75 "$tmp/session.log" >&2
  exit 1
fi
grep '^Switcher' "$tmp/session.log"
if grep -E 'JS ERROR|JS CRITICAL|Gjs-CRITICAL' "$tmp/session.log"; then
    exit 1
fi
mkdir -p dist/switcher
cp "$tmp"/home/*.png dist/switcher/
