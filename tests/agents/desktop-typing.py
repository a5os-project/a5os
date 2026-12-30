"""Someone types without looking up while an agent uses every action it has.

The real broker and bridge run in a private Shell, and the keys go through
Mutter. Each action starts in a pause, which is when a person could be about to
type a password. Then the keys go on, one every few milliseconds, while windows
appear. All of the text must arrive in the window it was meant for.
Usage: desktop-typing.py typing|crash, from desktop.sh
"""
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import threading
import time

from gi.repository import Gio, GLib

from keys import Keys

HOME = Path.home()
MINE, AGENT = 'Terminal of the person', 'Terminal of the agent'
CLOSED = 'App Closed'
PAUSE = 1.1


def connect():
    flags = Gio.DBusConnectionFlags
    return Gio.DBusConnection.new_for_address_sync(
        os.environ['DBUS_SESSION_BUS_ADDRESS'],
        flags.AUTHENTICATION_CLIENT | flags.MESSAGE_BUS_CONNECTION, None, None)


def probe(method):
    result = observer.call_sync('org.gnome.Shell', '/org/a5os/AgentsTest', 'org.a5os.AgentsTest', method,
                                None, None, 0, 9000, None).unpack()
    return result[0] if result else None


def until(check, what, seconds=10):
    end = time.monotonic() + seconds
    while not (value := check()):
        assert time.monotonic() < end, f'{what}. Focus is on {probe("Focus")!r}'
        time.sleep(.05)
    return value


def fake_systemd():
    """Vouches for this process as the sandboxed workspace “ui”."""
    xml = '''<node>
      <interface name="org.freedesktop.systemd1.Manager">
        <method name="GetUnitByPID"><arg type="u"/><arg type="o" direction="out"/></method>
        <method name="GetUnit"><arg type="s"/><arg type="o" direction="out"/></method></interface>
      <interface name="org.freedesktop.systemd1.Unit"><property name="Id" type="s" access="read"/>
        <property name="InvocationID" type="ay" access="read"/></interface>
      <interface name="org.freedesktop.systemd1.Service">
        <property name="ExecStart" type="a(sasbttttuii)" access="read"/></interface></node>'''
    words = ['/usr/bin/a5os-agent', 'server', 'ui', 'desktop', '--sandbox']
    values = {'Id': GLib.Variant('s', 'a5os-agent-ui.service'), 'InvocationID': GLib.Variant('ay', bytes(16)),
              'ExecStart': GLib.Variant('a(sasbttttuii)', [(words[0], words, False, 0, 0, 0, 0, 0, 0, 0)])}
    ready = threading.Event()

    def serve():
        context = GLib.MainContext()
        context.push_thread_default()
        bus = connect()
        node = Gio.DBusNodeInfo.new_for_xml(xml)
        for path, interface in zip(['/org/freedesktop/systemd1', '/unit', '/unit'], node.interfaces):
            bus.register_object(path, interface, lambda *a: a[6].return_value(GLib.Variant('(o)', ('/unit',))),
                                lambda *a: values[a[4]], None)
        bus.call_sync('org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus', 'RequestName',
                      GLib.Variant('(su)', ('org.freedesktop.systemd1', 4)), None, 0, 3000, None)
        ready.set()
        GLib.MainLoop(context).run()
    threading.Thread(target=serve, daemon=True).start()
    assert ready.wait(5)


class Agent:
    def __init__(self, name):
        self.name, self.bus, self.count = name, connect(), 0

    def call(self, action, **arguments):
        """The result, or the name of the error."""
        self.count += 1
        args = GLib.Variant('(ssss)', (f'r{self.count}', self.name, action, json.dumps(arguments)))
        try:
            reply = self.bus.call_sync('org.a5os.Actions', '/org/a5os/Actions', 'org.a5os.Actions', 'Call',
                                       args, None, 0, 20000, None)
        except GLib.Error as error:
            return (Gio.DBusError.get_remote_error(error) or error.message).split('.')[-1]
        return json.loads(reply.unpack()[0])


def spawn(*words, **options):
    process = subprocess.Popen(words, text=True, **options)
    running.append(process)
    return process


def tell(command):
    print(command, file=person.stdin, flush=True)


def texts():
    tell('text')
    return json.loads(person.stdout.readline())


def windows():
    listed = agent.call('windows.list')
    assert isinstance(listed, dict), listed
    return {row['title']: row['id'] for row in listed['windows']}


def go_to(title):
    """With Alt+Tab, so the broker has no part in it. The window used longest ago
    comes first, so this passes through all of them."""
    for _ in range(12):
        if probe('Focus') == title:
            return
        keys.send(0xffe9, True)
        for _ in range(len(windows()) - 1):
            keys.tap(0xff09)
            time.sleep(.02)
        keys.send(0xffe9, False)
        time.sleep(.3)
    raise AssertionError(f'Cannot reach {title!r}, only {probe("Focus")!r}')


def arrives():
    """A window that opens while Shell still starts may have the focus and no keys."""
    before = texts()[MINE]
    for title in [AGENT, MINE]:
        go_to(title)
    keys.type('.')
    time.sleep(.3)
    return texts()[MINE] != before


def attempt(name, client, action, window=None, expect=None, raises=False, **arguments):
    """One action. `window` is what it opens, and has to appear and ask for attention.

    An app that `raises` a window itself gives it the focus for a moment inside
    Mutter, where no key can arrive. Any other window must never have it.
    """
    go_to(MINE)
    before = texts()
    probe('Focused')
    keys.type('sudo ')
    answers = []
    calling = threading.Thread(target=lambda: answers.append(client.call(action, **arguments)))
    calling.start()
    time.sleep(PAUSE)
    typed = 'sudo '
    end = time.monotonic() + 1.4
    while time.monotonic() < end or calling.is_alive():
        keys.type('hunter2 ')
        typed += 'hunter2 '
        time.sleep(.05)
    if window:
        until(lambda: window in windows(), f'{name} never opened {window!r}')
    keys.type('end ')
    time.sleep(.3)
    problems, after = [], texts()
    gained = after[MINE][len(before[MINE]):]
    if gained != typed + 'end ':
        elsewhere = {title: text[len(before.get(title, '')):] for title, text in after.items()
                     if title != MINE and text != before.get(title, '')}
        problems.append(f'{len(gained)} of {len(typed) + 4} keys arrived, and elsewhere {elsewhere}')
    focused = [title for title in probe('Focused') if title != MINE]
    if probe('Focus') != MINE or focused and not raises:
        problems.append(f'the focus went to {focused}')
    answer = answers[0]
    if (answer if isinstance(answer, str) else None) != expect:
        problems.append(f'the answer was {answer}')
    if window and not problems and window not in probe('Marked'):
        problems.append(f'{window!r} did not ask for attention')
    print(f'{"FAIL" if problems else "ok"}  {name}' + ''.join(f'\n      {text}' for text in problems), flush=True)
    failed.extend(problems)


def uri(name):
    return f'file://{HOME}/{name}'


def every_action():
    ids = windows()
    attempt('switch with an old permission', agent, 'windows.focus', expect='Denied', id=ids[AGENT])
    attempt('mark the agent\'s terminal', agent, 'windows.attention', window=AGENT, id=ids[AGENT])
    attempt('launch the terminal that is open', agent, 'apps.launch', app='org.example.Fixture.desktop')
    attempt('launch an app', agent, 'apps.launch', window='Viewer', app='org.example.Viewer.desktop')
    attempt('launch it again', agent, 'apps.launch', window='Viewer', app='org.example.Viewer.desktop')
    attempt('launch an app that hides its name', agent, 'apps.launch', window='Stranger',
            app='org.example.Other.desktop')
    attempt('open Settings', agent, 'settings.open', window='Settings', panel='dock')
    attempt('open another page', agent, 'settings.open', window='Settings', panel='bluetooth')
    attempt('show a file', agent, 'files.reveal', window='Files a.fixture', uri=uri('a.fixture'))
    attempt('show another file', agent, 'files.reveal', window='Files b.fixture', uri=uri('b.fixture'))
    attempt('open a file in a running app', sandboxed, 'files.open', window='Viewer a.fixture', uri=uri('a.fixture'))
    attempt('open a file in an X11 app', sandboxed, 'files.open', window='Raiser one.x11', raises=True,
            uri=uri('one.x11'))
    attempt('open another there', sandboxed, 'files.open', window='Raiser two.x11', raises=True,
            uri=uri('two.x11'))
    # The person is not held back, not even right after an agent opened something.
    if not failed:
        go_to(MINE)
        assert sandboxed.call('files.open', uri=uri('c.fixture')) == {}
        until(lambda: 'Viewer c.fixture' in probe('Marked'), 'The file did not open')
        tell('open My new window')
        until(lambda: probe('Focus') == 'My new window', 'The person\'s own window stayed behind')
        go_to('Viewer c.fixture')
        assert 'Viewer c.fixture' not in probe('Marked')
        go_to(MINE)
        assert sandboxed.call('files.open', uri=uri('one.x11')) == {}
        until(lambda: 'Raiser one.x11' in probe('Marked'), 'The X11 app did not ask')
        go_to('Raiser one.x11')
        go_to(MINE)
    attempt('open a file in the app in use', sandboxed, 'files.open', window='Mine a.mine', raises=True,
            uri=uri('a.mine'))
    attempt('launch a program inside the app in use', agent, 'apps.launch', window='Mine terminal', raises=True,
            app='org.example.Inside.desktop')
    assert not failed, f'{len(failed)} problems'
    print('Desktop typing PASS every action left the keyboard with the person')


def end_viewer():
    """Shell started it, and other sessions can run the same program."""
    for process in Path('/proc').glob('[0-9]*'):
        try:
            if f'HOME={HOME}'.encode() in (process / 'environ').read_bytes().split(b'\0') and \
                    b'viewer' in (process / 'cmdline').read_bytes().split(b'\0'):
                os.kill(int(process.name), signal.SIGKILL)
        except OSError:
            pass


def appears(case):
    """The window for a crashed app opens while the person types."""
    go_to(MINE)
    before = texts()[MINE]
    window = spawn(sys.executable, script, 'crash', 'org.a5os.CrashReport')
    typed, end = '', time.monotonic() + 2.5
    while time.monotonic() < end or CLOSED not in windows():
        assert time.monotonic() < end + 10, 'The crash window did not open'
        keys.type('hunter2 ')
        typed += 'hunter2 '
        time.sleep(.05)
    time.sleep(.3)
    gained = texts()[MINE][len(before):]
    problems = []
    if gained != typed or probe('Focus') != MINE:
        problems.append(f'{len(gained)} of {len(typed)} keys arrived, and the focus is on {probe("Focus")!r}')
    # Choosing it works the first time.
    go_to(AGENT)
    go_to(MINE)
    keys.send(0xffe9, True)
    for _ in range(list(windows()).index(CLOSED)):
        keys.tap(0xff09)
        time.sleep(.02)
    keys.send(0xffe9, False)
    time.sleep(.4)
    if probe('Focus') != CLOSED:
        problems.append(f'choosing it led to {probe("Focus")!r}')
    print(f'{"FAIL" if problems else "ok"}  {case}' + ''.join(f'\n      {text}' for text in problems), flush=True)
    failed.extend(problems)
    window.kill()
    window.wait()
    until(lambda: CLOSED not in windows(), 'The crash window did not close')


def switch(on):
    """Turn the extension with the crash window off or on, as Settings does."""
    subprocess.run(['gsettings', 'set', 'org.gnome.shell', 'disabled-extensions', '[]' if on else "['system@a5os']"], check=True)
    # Shell also loads the ones after it again.
    until(lambda: ('system@a5os' in probe('Active')) == on and 'agents@a5os' in probe('Active'), 'No switch')


def lock():
    """Shell turns both extensions off, and on again in their usual order."""
    probe('Lock')
    until(lambda: not {'system@a5os', 'agents@a5os'} & set(probe('Active')), 'They run while locked')
    probe('Unlock')
    until(lambda: {'system@a5os', 'agents@a5os'} <= set(probe('Active')), 'Unlocking did not bring them back')


def crash_window():
    """Two protections meet here, and each can take the other for an intruder. The
    order in which Shell loads them decides which one hears of the focus first."""
    def launch(app):
        assert agent.call('apps.launch', app=f'org.example.{app}.desktop') == {}

    def use():
        assert sandboxed.call('files.open', uri=uri('a.mine')) == {}
        until(lambda: 'Mine a.mine' in windows(), 'The file did not open')

    appears('no agent')
    for order in ('', ', with its extension off meanwhile', ', then locked and unlocked'):
        # Until an app shows its window, every new one opens behind.
        for case, act in [('after an agent opened an app', lambda: launch('Viewer')),
                          ('after an agent used the app in use', use),
                          ('while an app of an agent shows nothing', lambda: launch('Nothing'))]:
            go_to(MINE)
            if 'off' in order:
                switch(False)
            act()
            if 'off' in order:
                switch(True)
            elif order:
                lock()
            appears(case + order)
        tell('close Mine a.mine')
        end_viewer()
        until(lambda: windows().keys() == {AGENT, MINE}, 'The windows did not close')
    assert not failed, f'{len(failed)} problems'
    print('Desktop crash PASS the window for a crashed app left the keyboard with the person')


running, failed = [], []
keys, observer = Keys(), connect()
fake_systemd()
state = HOME.parent / 'state/a5os/actions'
state.mkdir(parents=True, mode=0o700)
# Permissions from before this rule existed. `windows` once meant switching too.
scopes = ['windows', 'windows.attention', 'settings.open', 'files.reveal', 'apps.launch']
(state / 'grants.json').write_text(json.dumps({'version': 1, 'grants': [
    {'id': scope, 'client': 'label:agent', 'scope': scope, 'created': 1} for scope in scopes]}))
for name in ['a.fixture', 'b.fixture', 'c.fixture', 'one.x11', 'two.x11', 'a.mine']:
    (HOME / name).write_text('x')
script = os.environ['WINDOWS']
try:
    while probe('Overview'):    # Shell starts there
        keys.tap(keys.ESC)
        time.sleep(.2)
    spawn(os.environ['BROKER'])
    person = spawn(sys.executable, script, 'person', 'org.example.Fixture', AGENT, MINE,
                   stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    spawn(sys.executable, script, 'files', 'org.example.Files')
    agent, sandboxed = Agent('label:agent'), Agent('workspace:ui')
    until(lambda: isinstance(agent.call('windows.list'), dict) and len(windows()) == 2, 'The windows did not open', 30)
    until(arrives, 'No key reaches the windows', 30)
    {'typing': every_action, 'crash': crash_window}[sys.argv[1]]()
finally:
    for process in running:
        process.kill()
    keys.stop()
