#!/usr/bin/env bash
# Run GNOME 51's real signal handlers against synthetic devices only.
set -euo pipefail
cd "$(dirname "$0")/../.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
shell=/usr/lib/gnome-shell/libshell-51.so
source=packages/a5os-desktop/usr/share/gnome-shell/extensions/system@a5os
mkdir -m 700 "$tmp"/{home,run,config,cache,data,state}
cp tests/drives/{fixture,check}.js "$tmp/"
gresource extract "$shell" /org/gnome/shell/extensions/extension.js |
    sed -n '/^export class InjectionManager/,$p' >> "$tmp/fixture.js"
gresource extract "$shell" /org/gnome/shell/misc/params.js > "$tmp/params.js"
for name in autorunManager automountManager; do
    gresource extract "$shell" "/org/gnome/shell/ui/components/$name.js" |
        sed -E "s|from '../../misc/params.js'|from './params.js'|
            s|from 'gi://Gio'|from './fixture.js'|
            s@from '(\.\./)+[^']+'@from './fixture.js'@" > "$tmp/$name.js"
done
sed -E "s|resource:///org/gnome/shell/ui/components/|./|
    s@from '(resource:/+org/gnome/shell/[^']+|gi://(Gio|Shell))'@from './fixture.js'@" \
    "$source/drives.js" > "$tmp/drives.js"
# Fail closed if an import wasn't redirected. No real monitor or app launcher.
if grep -E 'gi://(Gio|Shell)|resource:' "$tmp"/{drives,automountManager,autorunManager}.js; then
    exit 1
fi
env -i HOME="$tmp/home" PATH=/usr/bin:/bin LANG=C.UTF-8 GSETTINGS_BACKEND=memory \
    XDG_RUNTIME_DIR="$tmp/run" XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" \
    XDG_DATA_HOME="$tmp/data" XDG_STATE_HOME="$tmp/state" GIO_USE_VFS=local \
    gjs -m "$tmp/check.js"
