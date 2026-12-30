"""Fake desktop services on a private bus, and small clients for the broker."""
import json
import os
from pathlib import Path
import queue
import subprocess
import threading
import time
import uuid

import gi
gi.require_version('Gio', '2.0')
from gi.repository import Gio, GLib

ROOT = Path(os.environ['BROKER_TEST'])
HOME = Path.home()
assert HOME == ROOT / 'home', 'Run tests/session.sh'
# No test may reach the computer's own system bus.
os.environ['DBUS_SYSTEM_BUS_ADDRESS'] = os.environ['DBUS_SESSION_BUS_ADDRESS']
NAME = 'org.a5os.Actions'
ERROR = 'org.a5os.Actions.Error.'

XML = """<node>
<interface name="org.a5os.Agents.Desktop">
  <method name="Ready"><arg type="b" direction="out"/></method>
  <method name="ListWindows"><arg type="a(ssssubb)" direction="out"/></method>
  <method name="ActivateWindow"><arg type="s"/><arg type="b" direction="out"/></method>
  <method name="MarkWindow"><arg type="s"/><arg type="b" direction="out"/></method>
  <method name="OpenSettings"><arg type="s"/><arg type="b"/><arg type="b" direction="out"/></method>
  <method name="LaunchApp"><arg type="s"/><arg type="b"/><arg type="b" direction="out"/></method>
  <method name="OpenFile"><arg type="s"/><arg type="s"/><arg type="b"/><arg type="b" direction="out"/></method>
  <method name="RevealFile"><arg type="s"/><arg type="b"/><arg type="b" direction="out"/></method>
</interface>
<interface name="org.a5os.Agents.Prompt">
  <method name="Confirm"><arg type="s"/><arg type="s"/><arg type="s"/><arg type="s"/><arg type="s"/>
    <arg type="a(ss)"/><arg type="s" direction="out"/></method>
  <method name="Withdraw"><arg type="s"/></method>
</interface>
<interface name="io.github.andershfranzen.Harbor.FileNames">
  <method name="Find"><arg type="s"/><arg type="u"/><arg type="a(ssssx)" direction="out"/><arg type="b" direction="out"/></method>
</interface>
<interface name="io.github.lumen.Windows">
  <method name="IsFocused"><arg type="s"/><arg type="b" direction="out"/></method>
</interface>
<interface name="org.freedesktop.systemd1.Manager">
  <method name="GetUnitByPID"><arg type="u"/><arg type="o" direction="out"/></method>
  <method name="GetUnit"><arg type="s"/><arg type="o" direction="out"/></method>
</interface>
<interface name="org.freedesktop.systemd1.Unit">
  <property name="Id" type="s" access="read"/><property name="InvocationID" type="ay" access="read"/>
</interface>
<interface name="org.freedesktop.systemd1.Service">
  <property name="ExecStart" type="a(sasbttttuii)" access="read"/>
</interface>
</node>"""


def connect(bus='SESSION'):
    address = os.environ[f'DBUS_{bus}_BUS_ADDRESS']
    flags = Gio.DBusConnectionFlags
    return Gio.DBusConnection.new_for_address_sync(
        address, flags.AUTHENTICATION_CLIENT | flags.MESSAGE_BUS_CONNECTION, None, None)


class Desktop:
    """Everything the broker talks to, on its own thread and connection."""
    names = ['org.gnome.Shell', 'io.github.andershfranzen.Harbor', 'org.freedesktop.systemd1']

    def __init__(self):
        self.ready = self.found = True
        self.answer = 'allowed'     # None keeps the dialog open
        self.prompts = queue.Queue()
        self.withdrawn = queue.Queue()
        self.calls = []
        self.windows = []
        self.files = []
        self.hold = set()           # Methods that never answer
        self.unit = 'a5os-agent-ui.service'
        self.words = ['/usr/bin/a5os-agent', 'server', 'ui', 'desktop', '--sandbox']
        self.invocation = bytes(range(16))
        self.pids = {os.getpid()}   # Processes in that unit
        self.held = []
        self.focused = None         # Bus name of the focused launcher
        started = threading.Event()
        threading.Thread(target=self.serve, args=(started,), daemon=True).start()
        assert started.wait(5)

    def serve(self, started):
        context = GLib.MainContext()
        context.push_thread_default()
        self.bus = connect()
        self.info = Gio.DBusNodeInfo.new_for_xml(self.xml())
        for path, name in self.objects():
            self.bus.register_object(path, self.info.lookup_interface(name), self.handle,
                                     self.get, self.set)
        for name in self.names:
            self.own(name)
        started.set()
        GLib.MainLoop(context).run()

    def xml(self):
        return XML

    def objects(self):
        return [('/org/a5os/Agents/Desktop', 'org.a5os.Agents.Desktop'),
                ('/org/a5os/Agents/Prompt', 'org.a5os.Agents.Prompt'),
                ('/io/github/andershfranzen/Harbor/FileNames', 'io.github.andershfranzen.Harbor.FileNames'),
                ('/io/github/lumen/Windows', 'io.github.lumen.Windows'),
                ('/org/freedesktop/systemd1', 'org.freedesktop.systemd1.Manager'),
                ('/unit', 'org.freedesktop.systemd1.Unit'), ('/unit', 'org.freedesktop.systemd1.Service')]

    def own(self, name):
        args = GLib.Variant('(su)', (name, 4))
        assert self.driver('RequestName', args) == 1

    def release(self, name):
        self.driver('ReleaseName', GLib.Variant('(s)', (name,)))

    def driver(self, method, args):
        return self.bus.call_sync('org.freedesktop.DBus', '/org/freedesktop/DBus',
                                  'org.freedesktop.DBus', method, args, None, 0, 3000, None).unpack()[0]

    def handle(self, _bus, _sender, _path, _interface, method, args, reply):
        args = args.unpack()
        if method == 'Confirm':
            self.prompts.put((args, reply))
            if self.answer:
                reply.return_value(GLib.Variant('(s)', (self.answer,)))
            return
        if method == 'Withdraw':
            self.withdrawn.put(args[0])
            reply.return_value(None)
            return
        if method == 'IsFocused':
            reply.return_value(GLib.Variant('(b)', (args[0] == self.focused,)))
            return
        if method not in ('Ready', 'GetUnit', 'GetUnitByPID'):
            self.calls.append((method, *args))
        if method in self.hold:
            self.held.append(reply)
            return
        result = self.reply(method, args)
        if result is None:
            reply.return_dbus_error('org.freedesktop.DBus.Error.Failed', 'Fixture refusal')
        else:
            reply.return_value(result)

    def reply(self, method, args):
        if method == 'Ready':
            return GLib.Variant('(b)', (self.ready,))
        if method == 'ListWindows':
            return GLib.Variant('(a(ssssubb))', (self.windows,))
        if method == 'Find':
            return GLib.Variant('(a(ssssx)b)', (self.files, True))
        if method in ('GetUnitByPID', 'GetUnit'):
            known = args[0] in self.pids or args[0] == self.unit
            return GLib.Variant('(o)', ('/unit',)) if known and self.unit else None
        return GLib.Variant('(b)', (self.found,))

    def get(self, _bus, _sender, _path, _interface, name):
        return {'Id': lambda: GLib.Variant('s', self.unit),
                'InvocationID': lambda: GLib.Variant('ay', self.invocation),
                'ExecStart': lambda: GLib.Variant('a(sasbttttuii)', [
                    (self.words[0], self.words, False, 0, 0, 0, 0, 0, 0, 0)])}[name]()

    def set(self, *_args):
        return False

    def wait_for_prompt(self):
        return self.prompts.get(timeout=5)

    def no_prompt(self):
        assert self.prompts.empty(), self.prompts.get()

    def take(self):
        calls, self.calls = self.calls, []
        return calls


class Call:
    """One call in flight on a client's connection."""

    def __init__(self, bus, request, method, args):
        self.request = request
        self.done = queue.Queue()
        self.thread = threading.Thread(target=self.run, args=(bus, method, args), name='call', daemon=True)
        self.thread.start()

    def run(self, bus, method, args):
        try:
            reply = bus.call_sync(NAME, '/org/a5os/Actions', NAME, method, args, None, 0, 90000, None)
            self.done.put((None, reply.unpack()))
        except GLib.Error as error:
            name = Gio.DBusError.get_remote_error(error) or str(error)
            self.done.put((name.removeprefix(ERROR), error.message))

    def result(self, timeout=15):
        error, value = self.done.get(timeout=timeout)
        assert error is None, (error, value)
        return value[0] if value else None

    def error(self, timeout=15):
        error, value = self.done.get(timeout=timeout)
        assert error, value
        assert len(value) < 300, value
        return error


class Client:
    def __init__(self, name='label:test'):
        self.name = name
        self.bus = connect()
        self.progress = queue.Queue()

    def method(self, method, signature=None, *args):
        value = GLib.Variant(signature, args) if signature else None
        return Call(self.bus, None, method, value)

    def start(self, action, arguments, request=None, client=None):
        request = request or uuid.uuid4().hex
        if not isinstance(arguments, str):
            arguments = json.dumps(arguments)
        args = GLib.Variant('(ssss)', (request, client or self.name, action, arguments))
        return Call(self.bus, request, 'Call', args)

    def call(self, action, arguments, **options):
        return json.loads(self.start(action, arguments, **options).result())

    def fails(self, action, arguments, **options):
        return self.start(action, arguments, **options).error()

    def cancel(self, call):
        self.method('Cancel', '(s)', call.request).result()

    def describe(self, *steps):
        """What Lumen shows for a plan."""
        text = json.dumps([{'action': action, 'arguments': arguments} for action, arguments in steps])
        return json.loads(self.method('Describe', '(s)', text).result())

    def plan(self, *steps, request='plan', files=()):
        """Start a plan as Lumen would. `files` is what Describe said about each step."""
        rows = [{'action': action, 'arguments': arguments} for action, arguments in steps]
        for row, file in zip(rows, files):
            row.update({'file': file} if file else {})
        call = self.method('RunReviewed', '(ss)', request, json.dumps(rows))
        call.request = request
        return call

    def watch(self, signal):
        """Collect a signal's arguments until `signals` reads them."""
        self.seen = []
        self.bus.signal_subscribe(NAME, NAME, signal, None, None, 0,
                                  lambda *args: self.seen.append(args[5].unpack()))

    def signals(self, count, seconds=3):
        context = GLib.MainContext.default()
        end = time.monotonic() + seconds
        while len(self.seen) < count and time.monotonic() < end:
            context.iteration(False) or time.sleep(.005)
        seen, self.seen = self.seen, []
        assert len(seen) == count, seen
        return seen

    def grants(self):
        return self.method('ListGrants').result()

    def close(self):
        self.bus.close_sync(None)


class Broker:
    def __enter__(self):
        self.log = (ROOT / 'broker.log').open('a+')
        self.process = subprocess.Popen([os.environ['BROKER']], stderr=self.log)
        subprocess.run(['gdbus', 'wait', '--session', '--timeout', '5', NAME], check=True)
        return self

    def __exit__(self, *_error):
        if self.process.poll() is None:
            self.process.terminate()
            self.process.wait(5)
        self.log.seek(0)
        text = self.log.read()
        assert 'panicked' not in text and 'CRITICAL' not in text, text
        # Arguments never reach the journal.
        assert 'invoice' not in text, text


def until(check, seconds=3):
    end = time.monotonic() + seconds
    while not (value := check()):
        assert time.monotonic() < end, 'Timed out'
        time.sleep(.01)
    return value
