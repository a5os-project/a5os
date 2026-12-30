"""The broker ends quietly when the session bus closes, as at sign-out."""
import os
import subprocess

from gi.repository import Gio, GLib

daemon = subprocess.Popen(['dbus-daemon', '--session', '--nofork', '--print-address=1'], stdout=subprocess.PIPE, text=True)
address = daemon.stdout.readline().strip()
broker = subprocess.Popen([os.environ['BROKER']], env={**os.environ, 'DBUS_SESSION_BUS_ADDRESS': address},
                          stderr=subprocess.PIPE, text=True)
bus = Gio.DBusConnection.new_for_address_sync(address, Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT |
                                              Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION, None, None)
bus.set_exit_on_close(False)
loop = GLib.MainLoop()
Gio.bus_watch_name_on_connection(bus, 'org.a5os.Actions', 0, lambda *_: loop.quit(), None)
GLib.timeout_add_seconds(10, loop.quit)
loop.run()
assert broker.poll() is None, 'The broker did not start'
daemon.kill()
errors = broker.communicate(timeout=10)[1]
assert broker.returncode == 0 and 'panicked' not in errors, (broker.returncode, errors)
print('Broker PASS closed bus')
