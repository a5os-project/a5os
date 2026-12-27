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

# A normal launch needs neither a temporary directory nor cleanup helpers.
mkdir -m 700 runtime
cat >record <<'RECORD'
#!/bin/sh
set -eu
case "$A5OS_LAYOUT_REQUEST" in
    "$XDG_RUNTIME_DIR"/a5os-layout-*) ;;
    *) exit 1 ;;
esac
test ! -e "$A5OS_LAYOUT_REQUEST"
printf '%s\n' "$A5OS_LAYOUT_REQUEST"
RECORD
first=$(env -i PATH=/nonexistent GREETD_SOCK=fixture XDG_RUNTIME_DIR="$PWD/runtime" /bin/sh ./start)
second=$(env -i PATH=/nonexistent GREETD_SOCK=fixture XDG_RUNTIME_DIR="$PWD/runtime" /bin/sh ./start)
[[ $first != "$second" && -z $(ls -A runtime) ]]

# Switch layout, restore the system variant, then exit. On error the
# wrapper must discard a pending request without restarting Cage.
cat >record <<'RECORD'
#!/bin/sh
set -eu
test ! -e "$A5OS_LAYOUT_REQUEST"
printf '%s|%s\n' "$XKB_DEFAULT_LAYOUT" "$XKB_DEFAULT_VARIANT"
case "$ACTION" in
    switch)
        if [ ! -e switched ]; then
            : >switched
            printf gb >"$A5OS_LAYOUT_REQUEST"
        elif [ "$XKB_DEFAULT_LAYOUT" = gb ]; then
            printf system >"$A5OS_LAYOUT_REQUEST"
        fi ;;
    invalid) printf unknown >"$A5OS_LAYOUT_REQUEST" ;;
    fail) printf de >"$A5OS_LAYOUT_REQUEST"; exit 42 ;;
esac
RECORD
printf '%s\n' 'XKBLAYOUT="dk,us"' 'XKBVARIANT="nodeadkeys,"' >keyboard
run_layout() {
    env -i PATH=/usr/bin:/bin GREETD_SOCK=fixture XDG_RUNTIME_DIR="$2" \
        TMPDIR="$PWD/runtime" ACTION="$1" timeout 5 /bin/sh ./start
}
for runtime in "$PWD/runtime" ""; do
    rm -f switched
    [[ $(run_layout switch "$runtime") == $'dk|nodeadkeys\ngb|\ndk|nodeadkeys' ]]
    result=0
    run_layout invalid "$runtime" >/dev/null || result=$?
    [[ $result == 1 ]]
    result=0
    run_layout fail "$runtime" >/dev/null || result=$?
    [[ $result == 42 && -z $(ls -A runtime) ]]
done
