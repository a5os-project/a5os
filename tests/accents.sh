#!/usr/bin/env bash
# Switch swatches in the real Appearance panel with both clients already open.
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
for package in a5os-desktop a5os-harbor a5os-apps a5os-lumen; do
    dpkg-deb -x "dist/$(./a5os filename "$package")" "$tmp"
done
mkdir -p "$tmp"/{base,share/applications}
ln -s /usr/share/{glib-2.0,glycin-loaders,icons,mime,themes} "$tmp/base/"
ln -s "$tmp/usr/share/"{icons,themes,a5os} "$tmp/share/"
# Expose only the Files desktop entry to search with an inert launch command.
id=io.github.andershfranzen.Harbor.desktop
sed 's|^Exec=/usr/bin/harbor|Exec=/usr/bin/true|' "$tmp/usr/share/applications/$id" > "$tmp/share/applications/$id"

for mode in light dark; do
    root=$tmp/$mode
    mkdir -p "$root"/{home,run,config/gtk-4.0,cache,state,data}
    mkdir "$root"/home/{Documents,Downloads,Music,Pictures,Projects,Videos,Vacation}
    for dir in Documents Downloads Music Pictures Videos; do
        name=${dir^^}
        printf 'XDG_%s_DIR="%s/home/%s"\n' "${name/DOWNLOADS/DOWNLOAD}" "$root" "$dir"
    done > "$root/config/user-dirs.dirs"
    # A user-supplied icon must keep priority over the installed variants.
    personal=$root/data/icons/A5OS/scalable/places
    mkdir -p "$personal"
    cp "$tmp/share/icons/A5OS/accents/teal/A5OS/scalable/places/folder-videos.svg" "$personal/"
    printf '[Settings]\ngtk-theme-name=A5OS\ngtk-icon-theme-name=A5OS\ngtk-interface-color-scheme=%s\n' "$mode" > "$root/config/gtk-4.0/settings.ini"
    env -i HOME="$root/home" USER="$(id -un)" PATH="$tmp/usr/bin:/usr/bin:/bin" LANG=C.UTF-8 \
        XDG_RUNTIME_DIR="$root/run" XDG_CONFIG_HOME="$root/config" XDG_DATA_HOME="$root/data" \
        XDG_CACHE_HOME="$root/cache" XDG_STATE_HOME="$root/state" XDG_DATA_DIRS="$tmp/share:$tmp/base" \
        GSETTINGS_BACKEND=keyfile GDK_BACKEND=x11 GSK_RENDERER=cairo GTK_A11Y=atspi GDK_DEBUG=no-portals \
        HARBOR_DISABLE_TAILSCALE=1 GIO_USE_VFS=local GIO_USE_VOLUME_MONITOR=unix ADW_DEBUG_COLOR_SCHEME="prefer-$mode" \
        timeout 40s xvfb-run -a -s '-screen 0 1360x850x24 -nolisten tcp' \
        dbus-run-session -- bash -eu -s -- "$mode" "${1:-$tmp/shots}" <<'SESSION'
export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS" AT_SPI_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
/usr/libexec/at-spi2-registryd >"$XDG_STATE_HOME/registry.log" 2>&1 &
openbox --sm-disable >"$XDG_STATE_HOME/wm.log" 2>&1 &
gsettings set org.gnome.desktop.interface accent-color orange
a5os-settings appearance &
settings=$!
trap 'kill "$settings" 2>/dev/null || true' EXIT
/usr/bin/python3 -I tests/accents.py "$1" "$2"
SESSION
done
