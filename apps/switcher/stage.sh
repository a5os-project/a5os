#!/usr/bin/env bash
# Stage the same native library and typelib for a5os-apps and private sessions.
set -euo pipefail
umask 022
root=${1:?expected staging root}
library=${2:?expected path to liba5os_switcher.so}
lib="$root/usr/lib/$(dpkg-architecture -qDEB_HOST_MULTIARCH)"
install -Dm644 "$library" "$lib/liba5os_switcher.so"
mkdir -p "$lib/girepository-1.0"
gi-compile-repository "$(dirname "$0")/A5Switcher-1.0.gir" \
    -o "$lib/girepository-1.0/A5Switcher-1.0.typelib"
