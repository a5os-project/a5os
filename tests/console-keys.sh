#!/usr/bin/env bash
# The key map helper loads exactly the map that Debian's cached script names.
set -euo pipefail
cd "$(dirname "$(realpath "$0")")"/..
desktop=packages/a5os-desktop
helper=$PWD/$desktop/usr/lib/a5os/console-keys
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
mkdir "$tmp/bin" "$tmp/keys"
# shellcheck disable=SC2016
printf '#!/bin/sh\necho "$*" >>"$CALLS"\nexit "${RESULT:-0}"\n' >"$tmp/bin/loadkeys"
chmod +x "$tmp/bin/loadkeys"
sed "s|/etc/console-setup/|$tmp/keys/|g" "$helper" >"$tmp/helper"
run() {
    : >"$tmp/calls"
    status=0
    CALLS=$tmp/calls PATH=$tmp/bin:$PATH sh "$tmp/helper" || status=$?
    calls=$(sed "s|$tmp/keys/||" "$tmp/calls")
}
expect() { [[ $2 == "$3" ]] || { printf '%s\nExpected: %s\nFound:    %s\n' "$1" "$3" "$2" >&2; exit 1; }; }
script() { printf '%s\n' '#!/bin/sh' "kbd_mode '-u' " "loadkeys '$tmp/keys/$1' > '/dev/null' " >"$tmp/keys/cached_setup_keyboard.sh"; }

run
expect 'Nothing cached yet' "$status:$calls" '0:'
# An old map with another name stays behind after a change of the settings.
touch "$tmp/keys"/cached_{UTF-8_del,UTF-8_bs}.kmap.gz
for map in cached_UTF-8_del.kmap.gz cached_UTF-8_bs.kmap.gz; do
    script "$map"
    run
    expect "The map $map" "$status:$calls" "0:-q -C /dev/tty2 $map"
done
script cached_missing.kmap.gz
run
expect 'A missing map' "$status:$calls" '0:'
script ../../other.kmap.gz
run
expect 'A map from another folder' "$status:$calls" '0:'
script cached_UTF-8_del.kmap.gz
RESULT=1 run
expect 'A failure is visible in the journal' "$status" 1

# A failure must not fail the service, and Debian's own service has to exist.
grep -qx 'ExecStartPost=-/usr/lib/a5os/console-keys' "$desktop/usr/lib/systemd/system/keyboard-setup.service.d/a5os.conf"
unit=/usr/lib/systemd/system/keyboard-setup.service
if [[ -e $unit ]]; then grep -q '^ExecStart=.*/keyboard-setup.sh$' "$unit"; fi
echo 'The text consoles get their key map through a free console.'
