#!/usr/bin/env bash
# First paint on a new Wayland display and private D-Bus, without real accounts.
set -euo pipefail
cd "$(dirname "$(realpath "$0")")"/..
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
dpkg-deb -x "target/dist/a5os-greeter_$(<../VERSION)_$(dpkg --print-architecture).deb" "$tmp"
cd "$tmp"
# Keep the packaged Cage environment. Substitute only the system keyboard
# file and the child command so the real sign-in path cannot be reached.
sed -e 's|/etc/default/keyboard|./keyboard|g' \
    -e 's|/usr/bin/a5os-greeter --greet|/usr/bin/python3 -I measure.py|' \
    usr/lib/a5os-greeter/cage >start
grep -Fq ' -- /usr/bin/python3 -I measure.py' start
cat >measure.py <<'PY'
import os
import subprocess
import time

binary = './usr/bin/a5os-greeter'
# Evict only the disposable copy. The system's library cache stays warm.
with open(binary, 'rb') as f:
    os.fsync(f.fileno())
    os.posix_fadvise(f.fileno(), 0, 0, os.POSIX_FADV_DONTNEED)

for label in ('Cold', 'Warm'):
    start = time.monotonic_ns()
    with subprocess.Popen([binary, '--preview'], stdin=subprocess.DEVNULL,
                          stdout=subprocess.PIPE) as child:
        try:
            frame = child.stdout.readline()
            elapsed = (time.monotonic_ns() - start) / 1e6
            assert frame.startswith(b'Preview first paint:'), frame
            names = subprocess.check_output([
                'gdbus', 'call', '--session', '--dest', 'org.freedesktop.DBus',
                '--object-path', '/org/freedesktop/DBus', '--method', 'org.freedesktop.DBus.ListNames'])
            assert b'org.freedesktop.portal.Desktop' not in names, 'Unexpected portal startup'
            assert b'org.a11y.Bus' in names, 'Missing accessibility bus'
            print(f'{label} launch to first paint {elapsed:.2f} ms', flush=True)
        finally:
            child.terminate()
PY
env -i HOME="$tmp" PATH=/usr/bin:/bin LANG=C.UTF-8 XDG_RUNTIME_DIR="$tmp" \
    XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" XDG_STATE_HOME="$tmp/state" \
    XDG_DATA_HOME="$tmp/data" WLR_BACKENDS=headless WLR_HEADLESS_OUTPUTS=1 WLR_RENDERER=pixman \
    ATSPI_DBUS_IMPLEMENTATION=dbus-daemon GREETD_SOCK=fixture \
    timeout 15 dbus-run-session -- /bin/sh ./start >result
# Cage can exit successfully even if its child failed.
grep '^Cold launch to first paint ' result
grep '^Warm launch to first paint ' result
