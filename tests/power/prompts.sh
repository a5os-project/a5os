#!/usr/bin/env bash
# Exercise GNOME 51's actual prompt decision without a login session or logind.
set -euo pipefail
cd "$(dirname "$0")/../.."
override=$PWD/packages/a5os-desktop/usr/share/glib-2.0/schemas/90_a5os.gschema.override
timeout 45s bwrap --unshare-all --die-with-parent --clearenv \
    --ro-bind /usr /usr --symlink usr/bin /bin --symlink usr/lib /lib --symlink usr/lib64 /lib64 \
    --dev /dev --proc /proc --tmpfs /tmp --tmpfs /run --dir /run/test --dir /home/test \
    --file 3 /etc/passwd 3<<<"test:x:$(id -u):$(id -g):Test:/home/test:/bin/bash" \
    --file 4 /etc/group 4<<<"test:x:$(id -g):" \
    --ro-bind "$override" /test.gschema.override --chdir /tmp \
    --setenv PATH /usr/bin:/bin --setenv LANG C.UTF-8 --setenv HOME /home/test \
    --setenv XDG_RUNTIME_DIR /run/test --setenv XDG_CURRENT_DESKTOP A5OS:GNOME \
    --setenv GSETTINGS_BACKEND keyfile --setenv GSETTINGS_SCHEMA_DIR /tmp/schemas \
    --setenv GIO_USE_VFS local --setenv DBUS_SYSTEM_BUS_ADDRESS unix:path=/no-system-bus \
    dbus-run-session -- bash -eu <<'SANDBOX'
mkdir /tmp/schemas
cp /usr/share/glib-2.0/schemas/org.gnome.SessionManager.gschema.xml /test.gschema.override /tmp/schemas/
glib-compile-schemas --strict /tmp/schemas
mkdir -p "$HOME/.config/gnome-session/sessions"
printf '[GNOME Session]\nName=Disposable\n' > "$HOME/.config/gnome-session/sessions/disposable.session"

/usr/bin/python3 -I - <<'PY'
import os
from pathlib import Path
import subprocess
import time
from gi.repository import Gio, GLib

bus = Gio.bus_get_sync(Gio.BusType.SESSION)
sm = 'org.gnome.SessionManager'
base = '/org/gnome/SessionManager'
dialog = Gio.DBusNodeInfo.new_for_xml("""<node>
<interface name="org.gnome.SessionManager.EndSessionDialog">
<method name="Open"><arg type="u"/><arg type="u"/><arg type="u"/><arg type="ao"/></method>
</interface></node>""")
dialogs = []


def opened(_bus, _name, _path, _interface, _method, args, reply):
    dialogs.append(args.unpack()[-1])
    reply.return_value(None)


def call(method, args=None):
    return bus.call_sync(sm, base, sm, method, args, None,
                         Gio.DBusCallFlags.NO_AUTO_START, 2500, None).unpack()


bus.register_object(base + '/EndSessionDialog', dialog.interfaces[0], opened)
Gio.bus_own_name_on_connection(bus, 'org.gnome.Shell', Gio.BusNameOwnerFlags.NONE, None, None)
context = GLib.MainContext.default()
log = Path('/tmp/session.log')
for flag in ('--reboot', '--power-off', '--logout'):
    for prompt, blocked in [(False, False), (False, True), (True, False)]:
        dialogs.clear()
        if prompt:
            subprocess.run(['gsettings', 'set', sm, 'logout-prompt', 'true'], check=True)
        else:
            subprocess.run(['gsettings', 'reset', sm, 'logout-prompt'], check=True)
        with log.open('w') as stream:
            manager = subprocess.Popen(['/usr/libexec/gnome-session-service', '--session=disposable'],
                                       env={**os.environ, 'GNOME_SESSION_DEBUG': '1'},
                                       stdout=stream, stderr=stream)
        try:
            subprocess.run(['gdbus', 'wait', '--session', '--timeout', '3', sm], check=True)
            if 'Using null backend' not in log.read_text():
                raise RuntimeError('Test requires GNOME’s null power backend')
            call('Initialized')
            assert call('IsSessionRunning') == (True,)
            if blocked:
                call('Inhibit', GLib.Variant('(susu)', ('Test', 0, 'Unsaved input', 1)))
            with subprocess.Popen(['/usr/bin/gnome-session-quit', flag]) as request:
                # The null backend never completes a power transition. Leaving
                # QUERY_END_SESSION means GNOME proceeded without a dialog.
                deadline = time.monotonic() + 4
                while not dialogs and 'ending phase QUERY_END_SESSION' not in log.read_text():
                    assert time.monotonic() < deadline, log.read_text()
                    context.iteration(False)
                    time.sleep(.01)
                request.terminate()
            assert [len(paths) for paths in dialogs] == ([int(blocked)] if prompt or blocked else []), log.read_text()
        finally:
            manager.kill()
            manager.wait()
    print(f'{flag} passed with default settings, a blocking app and a personal prompt preference')
PY
SANDBOX
