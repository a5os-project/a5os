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

from gi.repository import Gio


def call(bus, name, path, method):
    interface, member = method.rsplit('.', 1)
    return bus.call_sync(name, path, interface, member, None, None,
                         Gio.DBusCallFlags.NO_AUTO_START, 1000, None).unpack()[0]


def check_services(previous):
    session = Gio.bus_get_sync(Gio.BusType.SESSION)
    names = call(session, 'org.freedesktop.DBus', '/org/freedesktop/DBus',
                 'org.freedesktop.DBus.ListNames')
    assert 'org.freedesktop.portal.Desktop' not in names, 'Unexpected portal startup'
    # A running bus alone cannot prove GTK registered the preview. Check the
    # private registry without starting either service from the test.
    address = call(session, 'org.a11y.Bus', '/org/a11y/bus', 'org.a11y.Bus.GetAddress')
    flags = Gio.DBusConnectionFlags
    bus = Gio.DBusConnection.new_for_address_sync(
        address, flags.AUTHENTICATION_CLIENT | flags.MESSAGE_BUS_CONNECTION, None, None)
    root = '/org/a11y/atspi/accessible/root'
    # Registration is asynchronous and can finish after the first frame.
    registry = 'org.a11y.atspi.Registry'
    deadline = time.monotonic() + 2
    while time.monotonic() < deadline:
        names = call(bus, 'org.freedesktop.DBus', '/org/freedesktop/DBus',
                     'org.freedesktop.DBus.ListNames')
        if registry in names:
            apps = call(bus, registry, root, 'org.a11y.atspi.Accessible.GetChildren')
            for owner, path in apps:
                if path == root and owner != previous:
                    bus.close_sync(None)
                    return owner
        time.sleep(0.01)
    raise AssertionError('Preview missing from AT-SPI registry')


binary = './usr/bin/a5os-greeter'
# Evict only the disposable copy. The system's library cache stays warm.
with open(binary, 'rb') as f:
    os.fsync(f.fileno())
    os.posix_fadvise(f.fileno(), 0, 0, os.POSIX_FADV_DONTNEED)

previous = None
for label in ('Cold', 'Warm'):
    start = time.monotonic_ns()
    with subprocess.Popen([binary, '--preview'], stdin=subprocess.DEVNULL,
                          stdout=subprocess.PIPE) as child:
        try:
            frame = child.stdout.readline()
            elapsed = (time.monotonic_ns() - start) / 1e6
            assert frame.startswith(b'Preview first paint:'), frame
            previous = check_services(previous)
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
