"""Changes, their questions and Undo, with fake Bluetooth and sound."""
import json
import os
import subprocess
import time

from gi.repository import GLib

from fakes import ROOT, Broker, Client, Desktop, until

BLUEZ = """<interface name="org.freedesktop.DBus.ObjectManager">
  <method name="GetManagedObjects"><arg type="a{oa{sa{sv}}}" direction="out"/></method>
</interface>
<interface name="org.bluez.Adapter1"><property name="Powered" type="b" access="readwrite"/></interface>
</node>"""
CHANGES = ROOT / 'run/a5os/actions/changes.json'
SOUND = ROOT / 'sound'
(ROOT / 'bin/wpctl').write_text(f"""#!/usr/bin/python3 -I
import json, sys
from pathlib import Path
file = Path({str(SOUND)!r})
state = json.loads(file.read_text())
command, node, *rest = sys.argv[1:]
assert node == '@DEFAULT_AUDIO_SINK@'
if command == 'get-volume':
    print(f"Volume: {{state['volume'] / 100:.2f}}" + (' [MUTED]' if state['muted'] else ''))
elif command == 'inspect':
    print('id 35, type PipeWire:Interface:Node')
    print(f"  * node.name = \\"{{state['device']}}\\"")
else:
    if command == 'set-volume':
        state['volume'] = int(rest[0].removesuffix('%'))
    else:
        state['muted'] = {{'1': True, '0': False}}[rest[0]]
    file.write_text(json.dumps(state))
""")
(ROOT / 'bin/wpctl').chmod(0o755)


def sound(**values):
    state = json.loads(SOUND.read_text()) if SOUND.exists() else {}
    SOUND.write_text(json.dumps(state | values))
    return json.loads(SOUND.read_text())


class Machine(Desktop):
    names = [*Desktop.names, 'org.bluez']
    powered, address, adapter, slow = True, 'AA', True, False

    def xml(self):
        return super().xml().removesuffix('</node>') + BLUEZ

    def objects(self):
        return [*super().objects(), ('/', 'org.freedesktop.DBus.ObjectManager'),
                ('/org/bluez/hci0', 'org.bluez.Adapter1')]

    def reply(self, method, args):
        if method != 'GetManagedObjects':
            return super().reply(method, args)

        def device(name, icon, connected, adapter='/org/bluez/hci0'):
            return {'org.bluez.Device1': {
                'Alias': GLib.Variant('s', name), 'Icon': GLib.Variant('s', icon),
                'Connected': GLib.Variant('b', connected), 'Adapter': GLib.Variant('o', adapter)}}
        objects = {
            '/org/bluez/hci0/dev_1': device('Travel Keyboard', 'input-keyboard', True),
            '/org/bluez/hci0/dev_2': device('Old Mouse', 'input-mouse', False),
            '/org/bluez/hci0/dev_3': device('Headphones', 'audio-headset', True)}
        if self.adapter:
            objects['/org/bluez/hci0'] = {'org.bluez.Adapter1': {
                'Address': GLib.Variant('s', self.address), 'Powered': GLib.Variant('b', self.powered)}}
        return GLib.Variant('(a{oa{sa{sv}}})', (objects,))

    def get(self, *args):
        return GLib.Variant('b', self.powered) if args[-1] == 'Powered' else super().get(*args)

    def set(self, _bus, _sender, _path, _interface, _name, value):
        if self.slow:
            time.sleep(1)
        self.powered = value.unpack()
        return True


desktop = Machine()
sound(volume=115, muted=False, device='speakers')
DOCK = 'org.a5os.dock'
INTERFACE = 'org.gnome.desktop.interface'


def gsettings(*args):
    return subprocess.run(['gsettings', *args], check=True, capture_output=True, text=True).stdout.strip()


def saved(key):
    """Whether the person has a value of their own."""
    file = ROOT / 'config/glib-2.0/settings/keyfile'
    return file.exists() and f'{key}=' in file.read_text()


def change(key, value, title, details, client=None):
    result = (client or agent).call('settings.set', {'key': key, 'value': value})
    (_, kind, _, workspace, shown, rows), _ = desktop.wait_for_prompt()
    assert (kind, workspace, shown) == ('once', 'ui', title), (kind, workspace, shown)
    assert rows == list(details.items()), rows
    return result


def changes():
    return agent.method('ListChanges').result()


def undo(row=-1):
    return agent.method('Undo', '(s)', changes()[row][0])


def check_keys():
    agent.watch('ChangesChanged')
    result = change('dock.position', 'right', 'Change the dock position to Right?', {'From': 'Left', 'To': 'Right'})
    assert result == {'key': 'dock.position', 'value': 'right', 'changed': True}
    assert gsettings('get', DOCK, 'dock-position') == "'RIGHT'"
    (_, client, summary, when, problem), = changes()
    assert (client, summary, problem) == (
        'workspace:ui', 'Change the dock position to Right (from Left)', '')
    assert abs(when - time.time()) < 60
    # Every change asks, even the same one.
    result = change('dock.position', 'right', 'Change the dock position to Right?', {'From': 'Right', 'To': 'Right'})
    assert result['changed'] is False and len(changes()) == 1 and agent.grants() == []
    undo().result()
    assert not saved('dock-position') and changes() == []
    agent.signals(2)
    # A value of the person's own comes back, not the default.
    gsettings('set', INTERFACE, 'text-scaling-factor', '1.1')
    until(lambda: agent.method('Describe', '(s)', json.dumps([
        {'action': 'settings.set', 'arguments': {'key': 'text.size', 'value': 125}}])).result().count('110%'))
    change('text.size', 125, 'Change the text size to 125%?', {'From': '110%', 'To': '125%'})
    assert gsettings('get', INTERFACE, 'text-scaling-factor') == '1.25'
    undo().result()
    assert float(gsettings('get', INTERFACE, 'text-scaling-factor')) == 1.1
    change('dock.hide', 'always', 'Change when the dock hides to Always?', {'From': 'Smart', 'To': 'Always'})
    assert [gsettings('get', DOCK, key) for key in ('dock-fixed', 'autohide', 'intellihide')] == ['false', 'true', 'false']
    undo().result()
    assert not saved('intellihide') and not saved('dock-fixed')
    change('accessibility.reduce_motion', True, 'Turn on reduced motion?', {'From': 'Off', 'To': 'On'})
    assert gsettings('get', 'org.gnome.desktop.a11y.interface', 'reduced-motion') == "'reduce'"
    undo().result()


def check_newer_edit():
    change('appearance.accent', 'teal', 'Change the accent color to Teal?',
           {'From': current_accent(), 'To': 'Teal'})
    gsettings('set', INTERFACE, 'accent-color', 'red')
    until(lambda: changes()[0][4])
    assert changes()[0][4] == 'The setting has changed since.'
    assert undo().error() == 'NotFound'
    assert gsettings('get', INTERFACE, 'accent-color') == "'red'"
    assert agent.method('Undo', '(s)', 'nonsense').error() == 'NotFound'
    CHANGES.unlink()


def current_accent():
    return gsettings('get', INTERFACE, 'accent-color').strip("'").capitalize()


def check_refusals():
    request = ('settings.set', {'key': 'windows.gaps', 'value': False})
    assert Client('label:claude').fails(*request) == 'Denied'
    desktop.no_prompt()
    desktop.answer = 'denied'
    assert agent.fails(*request) == 'Denied'
    desktop.wait_for_prompt()
    desktop.answer = None
    call = agent.start(*request)
    _, reply = desktop.wait_for_prompt()
    agent.cancel(call)
    assert call.error() == 'Cancelled'
    reply.return_value(GLib.Variant('(s)', ('allowed',)))
    desktop.answer = 'allowed'
    # Without a record there would be no Undo.
    CHANGES.write_text('{"version": 2}')
    assert agent.fails(*request) == 'Unavailable'
    desktop.wait_for_prompt()
    assert CHANGES.read_text() == '{"version": 2}'
    CHANGES.unlink()
    assert not saved('gaps-enabled')


def check_bluetooth():
    title, rows = 'Turn off Bluetooth?', {'From': 'On', 'To': 'Off', 'Warning': 'This disconnects Travel Keyboard.'}
    change('bluetooth.enabled', False, title, rows)
    assert desktop.powered is False
    undo().result()
    assert desktop.powered is True
    change('bluetooth.enabled', False, title, rows)
    desktop.address = 'BB'
    assert undo().error() == 'NotFound' and desktop.powered is False
    desktop.address, desktop.powered = 'AA', True
    # The caller leaves while the adapter is busy. The change still counts.
    desktop.slow = True
    leaver = Client('workspace:ui')
    leaver.start('settings.set', {'key': 'bluetooth.enabled', 'value': False})
    desktop.wait_for_prompt()
    time.sleep(.3)
    leaver.close()
    until(lambda: not desktop.powered)
    desktop.slow = False
    until(lambda: len(changes()) == 2)
    undo().result()
    assert desktop.powered is True
    desktop.adapter = False
    assert agent.fails('settings.set', {'key': 'bluetooth.enabled', 'value': False}) == 'Unavailable'
    desktop.no_prompt()
    desktop.adapter = True


def check_sound():
    change('sound.volume', 40, 'Change the volume to 40%?', {'From': '115%', 'To': '40%'})
    assert sound()['volume'] == 40
    sound(device='headphones')
    assert undo().error() == 'NotFound' and sound()['volume'] == 40
    sound(device='speakers')
    undo().result()
    assert sound()['volume'] == 115
    change('sound.muted', True, 'Mute the sound?', {'From': 'Off', 'To': 'On'})
    assert sound()['muted'] is True
    sound(muted=False)
    assert undo().error() == 'NotFound'


def check_plan():
    CHANGES.unlink()
    launcher = Client()
    desktop.focused = launcher.bus.get_unique_name()
    steps = [('settings.set', {'key': 'bluetooth.enabled', 'value': False}),
             ('settings.set', {'key': 'windows.gap_size', 'value': 20})]
    text = json.dumps([{'action': action, 'arguments': arguments} for action, arguments in steps])
    assert json.loads(launcher.method('Describe', '(s)', text).result()) == [
        {'title': 'Turn off Bluetooth', 'detail': 'Now On', 'tier': 'change',
         'warning': 'This disconnects Travel Keyboard.'},
        {'title': 'Change the gap between tiled windows to 20 px', 'detail': 'Now 12 px', 'tier': 'change'}]
    assert desktop.powered
    results = json.loads(launcher.plan(*steps).result())
    assert [step['state'] for step in results] == ['done', 'done']
    desktop.no_prompt()
    assert not desktop.powered and gsettings('get', 'org.a5os.tiling', 'gap-size') == '20'
    assert {row[1] for row in changes()} == {'person'} and len(changes()) == 2
    # Only the last twenty stay.
    for size in range(22):
        launcher.plan(('settings.set', {'key': 'windows.gap_size', 'value': size})).result()
    assert len(changes()) == 20 and changes()[-1][2].endswith('to 21 px (from 20 px)')


with Broker():
    agent = Client('workspace:ui')
    for check in [check_keys, check_newer_edit, check_refusals, check_bluetooth, check_sound, check_plan]:
        check()
        print('Settings PASS', check.__name__.removeprefix('check_').replace('_', ' '))
with Broker():
    undo().result()
    assert len(changes()) == 19 and gsettings('get', 'org.a5os.tiling', 'gap-size') == '20'
