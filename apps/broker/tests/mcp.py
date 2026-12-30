"""The MCP server, its terminal commands and the way out of a sandbox."""
import contextlib
import json
import os
import re
import socket
import subprocess
import threading

from gi.repository import GLib

from fakes import HOME, NAME, ROOT, Broker, Client, Desktop

BINARY = os.environ['AGENT_ACTIONS']
desktop = Desktop()
desktop.files = [(f'file://{HOME}/Invoice.pdf', 'Invoice.pdf', 'file', 'application/pdf', 5)]


class Session:
    """One MCP client."""

    def __init__(self, *args, name='Test Client', **env):
        self.process = subprocess.Popen([BINARY, *args], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                        stderr=subprocess.DEVNULL, text=True, env={**os.environ, **env})
        self.count = 0
        result = self.request('initialize', protocolVersion='2025-06-18', clientInfo={'name': name})
        assert result['protocolVersion'] == '2025-06-18' and result['serverInfo']['name'] == 'a5os-actions'
        self.write(jsonrpc='2.0', method='notifications/initialized')

    def write(self, **message):
        print(json.dumps(message), file=self.process.stdin, flush=True)

    def read(self):
        line = self.process.stdout.readline()
        assert line, 'The server stopped'
        return json.loads(line)

    def begin(self, method, **params):
        self.count += 1
        self.write(jsonrpc='2.0', id=self.count, method=method, params=params)
        return self.count

    def request(self, method, **params):
        request = self.begin(method, **params)
        reply = self.read()
        assert reply['id'] == request, reply
        return reply['result']

    def tool(self, tool, **arguments):
        result = self.request('tools/call', name=tool, arguments=arguments)
        value = result['structuredContent']
        assert json.loads(result['content'][0]['text']) == value
        assert result.get('isError', False) == ('error' in value), result
        return value

    def close(self):
        self.process.stdin.close()
        assert self.process.wait(5) == 0


def tools(session):
    return [tool['name'] for tool in session.request('tools/list')['tools']]


def check_without_broker():
    session = Session()
    names = tools(session)
    assert names[:4] == ['files_search', 'windows_list', 'windows_attention', 'settings_open']
    assert not {'windows_focus', 'settings_set', 'files_open'} & set(names)
    owned = GLib.Variant('(s)', (NAME,))
    assert not desktop.driver('NameHasOwner', owned)
    assert session.tool('files_search', query='invoice')['error'] == 'unavailable'
    assert session.tool('nonsense')['error'] == 'unknown-action'
    session.write(jsonrpc='2.0', id=90, method='nonsense')
    assert session.read()['error']['code'] == -32601
    session.process.stdin.write('{\n[]\n')
    session.process.stdin.flush()
    assert [session.read()['error']['code'] for _ in range(2)] == [-32700, -32600]
    session.close()
    huge = subprocess.run([BINARY], input=b'x' * (1 << 20) + b'\n', capture_output=True, timeout=10)
    assert huge.returncode == 1 and b'oversized' in huge.stderr and not huge.stdout
    for args in [['--client'], ['--client', 'a:b'], ['--help'], ['--workspace', '../x'], ['revoke']]:
        assert subprocess.run([BINARY, *args], capture_output=True, timeout=5).returncode in (1, 2), args


def check_calls():
    session = Session(name='“Test” Client')
    session.write(jsonrpc='2.0', id='first', method='tools/call', params={
        'name': 'files_search', 'arguments': {'query': 'invoice'}, '_meta': {'progressToken': 'p1'}})
    progress = session.read()
    assert progress['method'] == 'notifications/progress' and progress['params']['progressToken'] == 'p1'
    reply = session.read()
    assert reply['id'] == 'first'
    assert reply['result']['structuredContent']['matches'][0]['name'] == 'Invoice.pdf', reply
    (_, kind, client, workspace, *_), _ = desktop.wait_for_prompt()
    assert (kind, client, workspace) == ('grant', 'Test Client', '')
    assert session.tool('files_search', query='a')['error'] == 'invalid-arguments'
    # Not offered, and refused without a question.
    for tool, arguments in [('settings_set', {'key': 'sound.muted', 'value': True}),
                            ('files_open', {'uri': f'file://{HOME}/Invoice.pdf'})]:
        assert session.tool(tool, **arguments)['error'] == 'denied'
    desktop.no_prompt()
    desktop.answer = 'denied'
    # Registration names the client. What it says about itself does not count.
    named = Session('--client', 'claude', name='Test Client')
    assert named.tool('files_search', query='invoice')['error'] == 'denied'
    (_, _, client, *_), _ = desktop.wait_for_prompt()
    assert client == 'claude'
    named.close()
    session.close()


def check_cancel():
    session = Session(name='other')
    desktop.answer = None
    desktop.take()
    call = session.begin('tools/call', name='files_search', arguments={'query': 'invoice'})
    (shown, *_), reply = desktop.wait_for_prompt()
    assert session.request('ping') == {}
    session.write(jsonrpc='2.0', method='notifications/cancelled', params={'requestId': call})
    assert desktop.withdrawn.get(timeout=3) == shown
    reply.return_value(GLib.Variant('(s)', ('allowed',)))
    assert session.request('ping') == {}, 'A cancelled call was answered'
    # Closing the client counts as no.
    session.begin('tools/call', name='files_search', arguments={'query': 'invoice'})
    (shown, *_), _ = desktop.wait_for_prompt()
    session.close()
    assert desktop.withdrawn.get(timeout=3) == shown
    assert desktop.take() == []


def check_commands():
    def run(*args, **env):
        return subprocess.run([BINARY, *args], capture_output=True, text=True, timeout=10,
                              env={**os.environ, **env})
    # An unsandboxed workspace has its own bus and must use the login session's.
    outer = re.search('unix:path=([^,]+)', os.environ['DBUS_SESSION_BUS_ADDRESS'])[1]
    (ROOT / 'run/bus').symlink_to(outer)
    inside = {'AGENT_WORKSPACE': 'ui', 'DBUS_SESSION_BUS_ADDRESS': 'unix:path=/nonexistent'}
    for env in [{}, inside]:
        shown = run('grants', **env)
        assert 'label:Test Client  Search file names in your home folder\n' in shown.stdout, shown
    assert run('revoke', 'nonsense').returncode == 1
    assert run('revoke', shown.stdout.split()[0]).returncode == 0
    assert run('grants').stdout == 'No agent has permission to use this desktop.\n'
    assert run('revoke', '--all').returncode == 0
    assert run('grants', A5OS_ACTIONS_SOCKET='/nonexistent').returncode == 1


@contextlib.contextmanager
def sandbox(*args):
    """Stands in for the supervisor, which listens on a socket for one workspace."""
    path = str(ROOT / 'run/actions')
    servers = []
    with socket.socket(socket.AF_UNIX) as listener:
        listener.bind(path)
        listener.listen()

        def accept():
            with contextlib.suppress(OSError):
                while True:
                    peer, _ = listener.accept()
                    with peer:
                        servers.append(subprocess.Popen([BINARY, *args], stdin=peer, stdout=peer))
                        desktop.pids.add(servers[-1].pid)
        threading.Thread(target=accept, daemon=True).start()
        try:
            yield path, servers
        finally:
            listener.shutdown(socket.SHUT_RDWR)
            os.unlink(path)


def check_sandbox():
    desktop.answer = 'allowed'
    blind = {'DBUS_SESSION_BUS_ADDRESS': 'unix:path=/nonexistent'}
    with sandbox('--workspace', 'ui') as (path, servers):
        # The agent chooses these names. Neither reaches the broker.
        session = Session('--client', 'claude', name='root', A5OS_ACTIONS_SOCKET=path, **blind)
        assert {'settings_set', 'files_open'} <= set(tools(session))
        assert session.tool('files_search', query='invoice')['complete']
        (_, _, client, workspace, *_), _ = desktop.wait_for_prompt()
        assert (client, workspace) == ('', 'ui')
        session.close()
        assert servers.pop().wait(5) == 0
        # The other end can also go first.
        session = Session(A5OS_ACTIONS_SOCKET=path, **blind)
        servers.pop().kill()
        assert session.process.wait(5) == 0
        session.process.stdin.close()
    with sandbox('--workspace', 'other') as (path, _):
        session = Session(A5OS_ACTIONS_SOCKET=path)
        assert session.tool('files_search', query='invoice')['error'] == 'denied'
        desktop.no_prompt()
        session.close()


def check_lost_broker(broker):
    session = Session(name='late')
    desktop.answer = None
    session.begin('tools/call', name='files_search', arguments={'query': 'invoice'})
    desktop.wait_for_prompt()
    broker.process.kill()
    assert session.read()['result']['structuredContent']['error'] == 'unavailable'
    desktop.no_prompt()
    session.close()


check_without_broker()
with Broker() as running:
    for check in [check_calls, check_cancel, check_commands, check_sandbox]:
        check()
        print('MCP PASS', check.__name__.removeprefix('check_').replace('_', ' '))
    check_lost_broker(running)
assert Client().bus
print('MCP PASS without a broker, broker lost')
