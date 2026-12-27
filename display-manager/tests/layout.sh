#!/usr/bin/env bash
# Read only fixture settings and run a recording stand-in for Cage.
set -euo pipefail
cd "$(dirname "$(realpath "$0")")"/..
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
sed -e 's|/etc/default/keyboard|./keyboard|g' -e 's|/usr/bin/cage |./record |' packaging/cage >"$tmp/start"
cd "$tmp"
cat >record <<'RECORD'
#!/bin/sh
set -eu
test "$GDK_DEBUG" = no-portals
test "$GTK_THEME" = Empty
printf '%s|%s|%s|%s\n' "$XKB_DEFAULT_LAYOUT" "$XKB_DEFAULT_VARIANT" "$XKB_DEFAULT_MODEL" "$XKB_DEFAULT_OPTIONS"
RECORD
chmod +x record
settings() {
    env -i PATH=/usr/bin:/bin GREETD_SOCK=fixture XKB_DEFAULT_LAYOUT=ignored /bin/sh ./start
}
[[ $(settings) == 'us|||' ]]
cat >keyboard <<'SETTINGS'
XKBLAYOUT="$(touch unexpected)"
XKBLAYOUT="dk,us" # default
XKBLAYOUT="fr"
XKBVARIANT="nodeadkeys,"
XKBMODEL="pc105"
XKBOPTIONS="grp:alt_shift_toggle,compose:ralt"
SETTINGS
[[ $(settings) == 'dk|nodeadkeys|pc105|grp:alt_shift_toggle,compose:ralt' ]]
test ! -e unexpected
printf '%s\n' 'XKBLAYOUT=""' 'XKBLAYOUT="de"' 'XKBVARIANT="bad value"' >keyboard
printf '%s' 'XKBOPTIONS="ctrl:nocaps"' >>keyboard
[[ $(settings) == 'us|||ctrl:nocaps' ]]
