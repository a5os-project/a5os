"""Reorder virtual screens through Settings and leave the dialog unanswered."""
import os
import time
import gi

gi.require_version('Atspi', '2.0')
from gi.repository import Atspi, Gio, GLib

assert os.environ['WAYLAND_DISPLAY'] == 'a5os-screens'
assert os.environ['DBUS_SYSTEM_BUS_ADDRESS'] == os.environ['DBUS_SESSION_BUS_ADDRESS']
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
service = 'org.gnome.Mutter.DisplayConfig'


def layout():
    state = bus.call_sync(service, '/org/gnome/Mutter/DisplayConfig', service,
                          'GetCurrentState', None, None, 0, 3000, None).unpack()
    return {entry[5][0][0]: entry[:5] for entry in state[2]}


def wait_for(check, message, seconds=8):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        if result := check():
            return result
        time.sleep(.15)
    raise AssertionError(message)


def descendants(node):
    if node is None:
        return
    yield node
    for i in range(node.get_child_count()):
        yield from descendants(node.get_child_at_index(i))


def click(name):
    def find():
        root = Atspi.get_desktop(0)
        for i in range(root.get_child_count()):
            app = root.get_child_at_index(i)
            if not app or app.get_name() in ('gnome-shell', 'gnome-shell-wayland'):
                continue
            try:
                for n in descendants(app):
                    if (n.get_name() == name and n.get_role() == Atspi.Role.PUSH_BUTTON
                            and n.get_state_set().contains(Atspi.StateType.SENSITIVE)):
                        return n
            except GLib.Error:
                continue
        return None

    button = wait_for(find, f'No enabled {name} button')
    assert button.do_action(0), name


Atspi.init()
before = layout()
assert set(before) == {'Meta-0', 'Meta-1'} and before['Meta-1'][0] == 1440, before
click('Move Leftmost')
click('Apply')
wait_for(lambda: layout()['Meta-0'][0] == 1280, 'Settings did not swap the two monitors')
print('Displays changed through Settings on two virtual outputs', flush=True)
wait_for(lambda: layout() == before, 'Mutter failed to restore the previous layout', 32)
print('Displays reverted automatically after the confirmation timeout')
