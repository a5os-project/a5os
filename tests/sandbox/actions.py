"""Desktop actions from real sandboxed units, through the real broker, to a stand-in
person. The broker's bus is private. It asks the real user manager about units, which
this test only reads and which hold two workspaces of its own."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

STAGE = Path(os.environ['A5OS_STAGE'])
BROKER = Path(__file__).resolve().parents[2] / 'desktop/broker/tests'
RUNTIME = f'/run/user/{os.getuid()}'

if 'BROKER_TEST' not in os.environ:
    with tempfile.TemporaryDirectory(prefix='a5os-sbx.', ignore_cleanup_errors=True) as top:
        env = dict(BROKER_TEST=top, BROKER=str(STAGE / 'lib/a5os/actions'), A5OS_STAGE=str(STAGE), LANG='C.UTF-8',
                   AGENT_ACTIONS=str(STAGE / 'lib/a5os/agent-actions'), PATH='/usr/bin:/bin', USER='person',
                   GSETTINGS_BACKEND='memory', PYTHONDONTWRITEBYTECODE='1')
        for name in ('home', 'run', 'config', 'cache', 'data', 'state', 'fake'):
            Path(top, name).mkdir(mode=0o700)
            env[{'home': 'HOME', 'run': 'XDG_RUNTIME_DIR'}.get(name, f'XDG_{name.upper()}_HOME')] = f'{top}/{name}'
        command = ['dbus-run-session', f'--config-file={BROKER}/bus.conf', '--', 'python3', __file__]
        sys.exit(subprocess.run(command, env=env, timeout=100).returncode)

sys.path.insert(0, str(BROKER))
from fakes import HOME, ROOT, Broker, Client, Desktop, until  # noqa: E402
from gi.repository import Gio, GLib  # noqa: E402

SYSTEMD = 'org.freedesktop.systemd1'
ENV = {**os.environ, 'XDG_RUNTIME_DIR': RUNTIME, 'TMUX_TMPDIR': str(ROOT),
       'PATH': f'{ROOT}/fake:{STAGE}/bin:/usr/bin:/bin'}
AGENT = '''
import json, subprocess, sys
words, name, count = sys.argv[1].split(), sys.argv[2], 0
server = subprocess.Popen(words, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
def ask(method, **params):
    global count
    count += 1
    print(json.dumps(dict(jsonrpc='2.0', id=count, method=method, params=params)), file=server.stdin, flush=True)
    line = server.stdout.readline()
    if not line:
        sys.exit('closed')
    return json.loads(line).get('result')
ask('initialize', protocolVersion='2025-06-18', clientInfo=dict(name=name))
print(json.dumps(ask('tools/call', name='files_search', arguments=dict(query='invoice'))['structuredContent']))
'''
FIVE = '''
import socket
held = []
for _ in range(5):
    held.append(socket.socket(socket.AF_UNIX)); held[-1].connect('/run/a5os/actions'); held[-1].settimeout(1)
def closed(s):
    try: return s.recv(1) == b''
    except TimeoutError: return False
print([closed(s) for s in held])
'''


class Person(Desktop):
    """The fakes, except that questions about units go to the real manager."""

    def __init__(self):
        self.known = set()
        flags = Gio.DBusConnectionFlags
        self.real = Gio.DBusConnection.new_for_address_sync(
            f'unix:path={RUNTIME}/bus', flags.AUTHENTICATION_CLIENT | flags.MESSAGE_BUS_CONNECTION, None, None)
        super().__init__()

    def ask(self, path, interface, method, args):
        return self.real.call_sync(SYSTEMD, path, interface, method, args, None, 0, 3000, None)

    def reply(self, method, args):
        if method not in ('GetUnitByPID', 'GetUnit'):
            return super().reply(method, args)
        kind = '(u)' if method == 'GetUnitByPID' else '(s)'
        try:
            result = self.ask('/org/freedesktop/systemd1', f'{SYSTEMD}.Manager', method, GLib.Variant(kind, args))
        except GLib.Error:
            return None
        path = result.unpack()[0]
        if path not in self.known:
            self.known.add(path)
            for name in ('Unit', 'Service'):
                self.bus.register_object(path, self.info.lookup_interface(f'{SYSTEMD}.{name}'), self.handle,
                                         self.get, self.set)
        return result

    def get(self, _bus, _sender, path, interface, name):
        args = GLib.Variant('(ss)', (interface, name))
        return self.ask(path, 'org.freedesktop.DBus.Properties', 'Get', args).get_child_value(0).get_variant()


def run(*command, check=True):
    return subprocess.run([str(c) for c in command], env=ENV, cwd=HOME, check=check, capture_output=True, text=True,
                          timeout=60)


def start(name, *options):
    run(STAGE / 'bin/agent-start', name, '--sandbox', '--detach', *options)


def inside(name, script):
    home = HOME / 'Agents/sandboxes' / name / 'home'
    (home / 'done').unlink(missing_ok=True)
    (home / 'run').write_text(script)
    (home / 'agent.py').write_text(AGENT)
    (home / 'five.py').write_text(FIVE)
    run('tmux', '-L', f'a5os-{name}', 'send-keys', '-t', 'work', 'bash ~/run > ~/part 2>&1; mv ~/part ~/done', 'Enter')
    return until(lambda: (home / 'done').exists() and [(home / 'done').read_text()], 25)[0]


def search(name, command='agent-actions', label='codex'):
    return inside(name, f'python3 ~/agent.py "{command}" {label}')


def servers(name):
    listed = run('systemctl', '--user', 'show', f'a5os-agent-{name}.service', '-P', 'ControlGroup').stdout.strip()
    pids = Path(f'/sys/fs/cgroup{listed}/cgroup.procs').read_text().split()
    names = [Path(f'/proc/{pid}/cmdline').read_bytes() for pid in pids if Path(f'/proc/{pid}').exists()]
    return sum(b'--workspace' in n for n in names)


def main():
    wrapper = ROOT / 'fake/systemd-run'
    # The unit reaches the broker's private bus, and systemd-run the real manager.
    wrapper.write_text('#!/bin/sh\nbus=$DBUS_SESSION_BUS_ADDRESS\nunset DBUS_SESSION_BUS_ADDRESS\n'
                       'exec /usr/bin/systemd-run -E "DBUS_SESSION_BUS_ADDRESS=$bus" "$@"\n')
    wrapper.chmod(0o755)
    first, second, plain = names = [f'sbact-{os.getpid()}-{letter}' for letter in 'abc']
    person = Person()
    person.files = [(f'file://{HOME}/Invoice.pdf', 'Invoice.pdf', 'file', 'application/pdf', 5)]
    try:
        with Broker():
            start(first, '--network', 'offline', '--actions')
            start(second, '--network', 'offline', '--actions')
            start(plain, '--network', 'offline')
            assert 'may ask for actions' in run(STAGE / 'bin/agent-sandbox', 'show', first).stdout

            assert 'Invoice.pdf' in search(first)
            (_, kind, client, workspace, *_), _ = person.wait_for_prompt()
            assert (kind, client, workspace) == ('grant', '', first)
            assert 'Invoice.pdf' in search(first)
            person.no_prompt()
            until(lambda: not servers(first), 5)

            # The second workspace claims to be the first in every way it can.
            person.answer = 'denied'
            assert '"denied"' in search(second, label=first)
            assert person.wait_for_prompt()[0][3] == second
            for command in (f'agent-actions --workspace {first}', f'agent-actions --client {first}',
                            f'env -u A5OS_ACTIONS_SOCKET agent-actions --client workspace:{first}',
                            f'env -u A5OS_ACTIONS_SOCKET -u AGENT_WORKSPACE agent-actions --workspace {first}'):
                assert 'Invoice.pdf' not in search(second, command), command
            while not person.prompts.empty():
                assert person.prompts.get()[0][3] == second
            grants = Client().grants()
            assert [g[1] for g in grants] == [f'workspace:{first}'], grants
            # Outside a unit, the claim fails without a question.
            outside = Client(f'workspace:{first}')
            assert outside.fails('files.search', {'query': 'invoice'}) == 'Denied'
            person.no_prompt()

            assert inside(second, 'python3 ~/five.py') == '[False, False, False, False, True]\n'
            assert inside(plain, 'ls /run/a5os; echo "$A5OS_ACTIONS_SOCKET"').count('actions') == 0

            # A new run of the same name starts without permission.
            person.answer = 'allowed'
            run(STAGE / 'bin/agent-stop', first)
            until(lambda: Client().grants() == [], 5)
            start(first)
            assert 'Invoice.pdf' in search(first)
            assert person.wait_for_prompt()[0][3] == first
    finally:
        for name in names:
            run('systemctl', '--user', 'stop', f'a5os-agent-{name}.service', check=False)
    print('Desktop actions name the workspace that asked, and no other.')


main()
