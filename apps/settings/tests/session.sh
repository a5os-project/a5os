#!/bin/bash
# Cargo test runner. Isolate the GUI process after compilation.
set -eu
private=$(mktemp -d)
trap 'rm -rf "$private"' EXIT
export HOME=$private XDG_RUNTIME_DIR="$private/runtime" XDG_CONFIG_HOME="$private/config"
export XDG_DATA_HOME="$private/data" XDG_STATE_HOME="$private/state" XDG_CACHE_HOME="$private/cache"
export GSETTINGS_SCHEMA_DIR="$private/schemas"
mkdir -m 700 "$XDG_RUNTIME_DIR" "$GSETTINGS_SCHEMA_DIR"
root=$(cd "$(dirname "$0")/../../.." && pwd)
cp "$root/packages/a5os-desktop/usr/share/glib-2.0/schemas/org.a5os.terminal.gschema.xml" "$GSETTINGS_SCHEMA_DIR/"
glib-compile-schemas --strict "$GSETTINGS_SCHEMA_DIR"
export GSETTINGS_BACKEND=memory XDG_CURRENT_DESKTOP=ubuntu:GNOME
export GDK_BACKEND=x11 GTK_A11Y=none GSK_RENDERER=cairo
unset WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS SESSION_MANAGER
xvfb-run -a dbus-run-session -- "$@"
