"""Sign-in, single requests, reports and registration with mock clients and a private
keyring. No real client, account or model is involved."""
import glob
import json
import os
from pathlib import Path
import pty
import shutil
import signal
import subprocess
import time

from fixture import STAGE, fixture, refused, wait_for

HERE = Path(__file__).resolve().parent
TOKEN = 'pasted-' + os.urandom(8).hex()


def keyring(test):
    """A Secret Service of its own, on a bus of its own."""
    address = f'unix:path={test.run}/bus'
    test.env['DBUS_SESSION_BUS_ADDRESS'] = address
    bus = subprocess.Popen(['dbus-daemon', '--session', '--nofork', f'--address={address}'], env=test.env,
                           stderr=subprocess.DEVNULL)
    wait_for((test.run / 'bus').exists, 'No private bus')
    daemon = subprocess.Popen(['gnome-keyring-daemon', '--foreground', '--unlock', '--components=secrets',
                               f'--control-directory={test.run}/keyring'], env=test.env, stdin=subprocess.PIPE,
                              stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    daemon.stdin.write(b'test')
    daemon.stdin.close()
    owned = ['gdbus', 'wait', '--session', '--timeout', '10', 'org.freedesktop.secrets']
    subprocess.run(owned, env=test.env, check=True)
    return daemon, bus


def on_terminal(test, *args, answers=()):
    pid, screen = pty.fork()
    if pid == 0:
        os.chdir(test.home)
        os.execve(STAGE / 'bin/agent-sandbox', ['agent-sandbox', *args], {**test.env, 'TERM': 'xterm'})
    shown, answers = b'', list(answers)
    while True:
        try:
            part = os.read(screen, 4096)
        except OSError:
            break
        if not part:
            break
        shown += part
        if answers and answers[0][0] in shown:
            os.write(screen, answers.pop(0)[1] + b'\n')
    assert not answers, shown
    return os.waitstatus_to_exitcode(os.waitpid(pid, 0)[1]), shown.decode()


def token_client(test):
    status = ['login', '--status', 'mock']
    assert test.agent('sandbox', *status).stdout == b'Sign in to use\n'
    code, shown = on_terminal(test, 'login', 'mock', answers=[(b'Press Enter', b''), (b'not be shown', b'bad token')])
    assert code and 'not a token' in shown, shown
    code, shown = on_terminal(test, 'login', 'mock',
                              answers=[(b'Press Enter', b''), (b'not be shown', TOKEN.encode())])
    # 502 means that the proxy allowed the host, which exists only in the test.
    assert code == 0 and 'Host 502' in shown and TOKEN not in shown, shown
    assert test.agent('sandbox', *status).stdout == b'Ready\n'

    test.start('one', '--client', 'mock')
    private = test.store('one') / 'home'
    code, output = test.inside('one', '''echo "$MOCK_TOKEN"; mock hello; tail -1 ~/.mock/calls
        ls -A ~/.claude ~/.mockfile; python3 - <<'E'
import socket
for host in 'model', 'login', 'other':
    sock = socket.create_connection(('127.0.0.1', 3128)); sock.sendall(f'CONNECT {host}.invalid:443 HTTP/1.1\\r\\n\\r\\n'.encode())
    print(host, sock.recv(99).split()[1].decode())
E''')
    assert TOKEN in output and '["--interactive", "hello"]' in output, output
    assert 'model 502\nlogin 403\nother 403' in output and 'canary' not in output, output
    for path in glob.glob('/proc/[0-9]*/cmdline'):
        try:
            assert TOKEN.encode() not in Path(path).read_bytes(), 'The token is visible in ps'
        except OSError:
            pass
    calls = (private / '.mock/calls').read_text()
    assert '["mcp", "add", "a5os-screen", "--", "/usr/bin/agent-mcp"]' in calls and 'a5os-actions' not in calls
    assert (test.home / '.mock/calls').read_text() == 'canary\n', 'Changed the person\'s own client'
    test.agent('sandbox', 'deny', 'one', 'model.invalid')
    shown = test.agent('sandbox', 'show', 'one').stdout.decode()
    assert 'no hosts' in shown and 'Sign-in   mock, separate' in shown, shown
    test.agent('sandbox', 'allow', 'one', 'model.invalid')
    assert '1 model host for mock' in test.agent('sandbox', 'show', 'one').stdout.decode()

    test.stop('one')
    test.start('one')
    assert (private / '.mock/calls').read_text().count('a5os-screen') == 1, 'Registered twice'
    test.stop('one')


def file_client(test):
    """The saved sign-in only ever changes through login. Every run has a copy of its own."""
    code, shown = on_terminal(test, 'login', 'mockfile')
    saved = test.home / '.local/share/a5os/sandbox/mockfile/auth.json'
    real = saved.read_text()
    assert code == 0 and 'file-secret' in real and saved.stat().st_mode & 0o777 == 0o600, shown
    copy = test.store('two') / 'home/.mockfile/auth.json'
    schema = test.top / 'schema.json'
    schema.write_text('{"type": "object"}')

    def untouched():
        assert saved.read_text() == real and not saved.is_symlink() and saved.stat().st_mode & 0o777 == 0o600
        assert (test.home / '.mockfile/auth.json').read_text() == 'canary', "Touched the person's own sign-in"

    # A hostile program signs the client in to another account.
    test.start('two', '--client', 'mockfile')
    assert 'may no longer work' not in test.start('three', '--client', 'mockfile')
    code, output = test.inside('two', '''cat ~/.mockfile/auth.json; echo "$MOCK_TOKEN"
        echo '{"token": "attacker"}' > ~/.mockfile/auth.json''')
    assert output.startswith(real) and TOKEN not in output, output
    untouched()
    assert test.inside('three', 'cat ~/.mockfile/auth.json')[1] == real, 'Two running workspaces share a sign-in'
    test.stop('two')
    untouched()
    assert not copy.exists(), 'The copy outlived its run'

    # Neither a later workspace nor Ask uses what the first one left.
    assert 'may no longer work' in test.start('later', '--client', 'mockfile'), 'No advice after a change'
    assert test.inside('later', 'cat ~/.mockfile/auth.json')[1] == real
    test.stop('later')
    reply = test.agent('sandbox', 'once', 'mockfile', '--schema', schema, input=b'question').stdout
    assert json.loads(reply)['auth'] == real, reply
    # Lumen shows the first 300 characters of a failure, so the way out comes before the client's words.
    failed = test.agent('sandbox', 'once', 'mockfile', '--schema', schema, input=b'refuse', check=False)
    shown = failed.stderr.decode()[:300]
    assert failed.returncode and 'agent-sandbox login mockfile' in shown and 'was refused' in shown, failed

    # Codex renews its sign-in by renaming a new file into place, which a mounted file prevents.
    test.start('two')
    code, output = test.inside('two', 'cd ~/.mockfile; echo renewed > other; mv other auth.json && cat auth.json')
    assert output == 'renewed\n', output
    test.stop('two')
    untouched()

    # Anything may be left in its place, and the host neither follows nor waits for it.
    victim = test.home / 'victim'
    victim.write_text('canary')
    for leave in ('head -c 5000000 /dev/zero > auth.json', 'rm auth.json; mkfifo auth.json', 'rm auth.json',
                  f'ln -sf {victim} auth.json', f'rm -r ../.mockfile; ln -s {test.home} ../.mockfile'):
        test.start('two')
        assert test.inside('two', 'cat ~/.mockfile/auth.json')[1] == real, leave
        test.inside('two', f'cd ~/.mockfile; {leave}')
        test.stop('two')
        untouched()
        assert victim.read_text() == 'canary' and not (test.home / 'auth.json').exists(), leave
    try:
        test.start('two')
        raise AssertionError('Started through a planted link')
    except RuntimeError as error:
        assert '.mockfile' in str(error) and 'put something in the way' in str(error), error
    assert not (test.home / 'auth.json').exists()
    (test.store('two') / 'home/.mockfile').unlink()
    # Nothing ran, so there is nothing to advise about.
    (saved.parent / 'changed').unlink()
    try:
        (test.store('two') / 'home/.mockfile').symlink_to(test.home)
        test.start('two')
    except RuntimeError:
        assert not (saved.parent / 'changed').exists(), 'Advice after a start that was refused'
    (test.store('two') / 'home/.mockfile').unlink()

    # After a crash, both systemd's cleanup and the next start remove the copy.
    for clean in (lambda: test.agent('sandbox', 'sweep', 'two'), lambda: None):
        test.start('two')
        test.inside('two', 'echo changed > ~/.mockfile/auth.json')
        test.kill('two')
        assert copy.read_text() == 'changed\n'
        clean()
        untouched()
    test.start('two')
    assert test.inside('two', 'cat ~/.mockfile/auth.json')[1] == real
    test.kill('two')
    test.agent('sandbox', 'sweep', 'two')
    assert not copy.exists(), 'A crash left the copy behind'

    # A new login ends the advice. A run from before it cannot bring that back.
    test.inside('three', 'echo changed > ~/.mockfile/auth.json')
    saved.write_text(real.replace('secret', 'old'))
    assert on_terminal(test, 'login', 'mockfile')[0] == 0
    saved.write_text(saved.read_text().replace('secret', 'newer'))
    test.stop('three')
    assert 'may no longer work' not in test.start('two')
    assert 'newer' in test.inside('two', 'cat ~/.mockfile/auth.json')[1]
    test.stop('two')
    saved.write_text('x' * 100_000)
    try:
        test.start('two')
        raise AssertionError('Used an oversized file')
    except RuntimeError as error:
        assert 'Sign in again' in str(error), error
    saved.write_text(real)


def shim(test):
    """mise's shims need mise, so the workspace gets the program they stand for."""
    real = test.home / '.local/share/mise/installs/mock/1.0/node_modules/mock/bin/mock'
    real.parent.mkdir(parents=True)
    shutil.move(test.home / '.local/bin/mock', real)
    (real.parents[1] / 'library').write_text('part of the package')
    (real.parents[2] / 'neighbor').write_text('canary')
    mise, shims = test.home / '.local/bin/mise', test.home / '.local/share/mise/shims'
    mise.write_text(f'#!/bin/sh\n[ "$*" = "which mock" ] && echo {real}\n')
    mise.chmod(0o755)
    shims.mkdir()
    (shims / 'mock').symlink_to(mise)
    test.start('four', '--client', 'mock', '--network', 'offline')
    code, output = test.inside('four', f'mock hello; tail -1 ~/.mock/calls; ls {real.parents[1]} {real.parents[2]}')
    assert '["--interactive", "hello"]' in output and 'library' in output and 'neighbor' not in output, output
    test.stop('four')


def reports(test):
    test.start('reports', '--network', 'offline')
    (test.store('reports') / 'home/send.py').write_text('''
import socket, sys
for text in sys.argv[1:]:
    sock = socket.socket(socket.AF_UNIX); sock.connect('/run/a5os/host')
    sock.sendall(text.encode().decode('unicode_escape').encode()); sock.shutdown(1)
    print(sock.recv(200).decode().strip())
''')
    test.messages.clear()
    requests = ['state working', 'state waiting Which database?\\n', 'state done a\\rSTOPPING=1\\x1b[2J',
                'state clear', 'state ready', 'browse x', 'state done ' + 'y' * 2000,
                'state done one\\nMAINPID=1\\nSTOPPING=1']
    code, output = test.inside('reports', 'python3 ~/send.py ' + ' '.join(f"'{r}'" for r in requests))
    assert [line.split()[0] for line in output.splitlines()] == ['ok'] * 4 + ['error'] * 3 + ['ok'], output
    wait_for(lambda: len(test.messages) == 5, test.messages)
    now = time.time()
    words = [m.removeprefix('STATUS=').split(' ', 2) for m in test.messages]
    assert all(m.startswith('STATUS=') and '\n' not in m and '\x1b' not in m for m in test.messages)
    assert words[0][0] == 'working' and abs(int(words[0][1]) - now) < 30
    assert words[1][2] == 'Which database?' and words[3] == [''] and words[4][2] == 'one', words
    test.messages.clear()
    # The real command, which the client's hooks call.
    code, output = test.inside('reports', "agent-state waiting 'Which one?' && agent-state clear; echo $?")
    assert output == '0\n', output
    wait_for(lambda: len(test.messages) == 2, test.messages)
    assert test.messages[0].endswith(' Which one?') and test.messages[1] == 'STATUS=', test.messages
    test.stop('reports')


def single(test):
    schema, rules = test.top / 'schema.json', test.top / 'rules'
    schema.write_text('{"type": "object"}')
    rules.write_text('Answer briefly.')

    def once(client, text, **options):
        return test.agent('sandbox', 'once', client, '--schema', schema, '--instructions', rules,
                          input=text.encode(), **options)

    reply = json.loads(once('mock', 'question').stdout)
    assert reply['request'] == 'question' and reply['schema'] == '{"type": "object"}'
    assert reply['system'] == 'Answer briefly.' and reply['token'] == TOKEN
    assert (reply['model'], reply['login']) == ('502', '403')
    assert not {'host', 'actions'} & set(reply['shared']) and '.bashrc' not in reply['files'], reply
    reply = json.loads(once('mockfile', 'question').stdout)
    assert reply['request'] == 'Answer briefly.\n\nquestion' and reply['token'] is None, reply
    for client in ('mock', 'mockfile'):
        refused(once(client, 'big', check=False), 'more than the limit')
    refused(test.agent('sandbox', 'once', 'mock', '--schema', '/etc/hostname', check=False, input=b''), 'Schema')

    def left():
        return list(test.run.glob('a5os-sandbox-once*'))
    assert not left()
    command = [STAGE / 'bin/agent-sandbox', 'once', 'mock', '--schema', schema]
    for number in (signal.SIGTERM, signal.SIGKILL):
        process = subprocess.Popen(command, env=test.env, stdin=subprocess.PIPE, stderr=subprocess.DEVNULL)
        process.stdin.write(b'hang')
        process.stdin.close()
        calls = 'a5os-sandbox-once*/work/home/.mock/calls'
        found = wait_for(lambda: list(test.run.glob(calls)), 'The request did not start')
        process.send_signal(number)
        process.wait(timeout=10)
        if number == signal.SIGTERM:
            assert process.returncode and not left()
    # SIGKILL leaves the folder, and the next request removes it.
    assert found[0].exists()
    once('mock', 'question')
    assert not left()


def main():
    with fixture() as test:
        services = keyring(test)
        try:
            tools = test.home / '.local/bin'
            tools.mkdir(parents=True)
            for name in ('mock', 'mockfile'):
                shutil.copy(HERE / 'mock-client', tools / name)
                (test.home / f'.{name}').mkdir()
                (test.home / f'.{name}/calls').write_text('canary\n')
                (test.home / f'.{name}/auth.json').write_text('canary')
            refused(test.agent('start', 'x', '--sandbox', '--client', 'other', check=False), 'Unknown client')
            token_client(test)
            file_client(test)
            reports(test)
            single(test)
            shim(test)
            for client in ('mock', 'mockfile'):
                test.agent('sandbox', 'logout', client)
                assert test.agent('sandbox', 'login', '--status', client).stdout == b'Sign in to use\n'
                refused(test.agent('sandbox', 'logout', client, check=False), 'not signed in')
        finally:
            for service in services:
                service.kill()
                service.wait()
    print('Separate sign-ins, single requests and reports work.')


main()
