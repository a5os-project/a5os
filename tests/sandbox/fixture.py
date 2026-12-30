"""A private home, runtime folder and staged A5OS for one sandbox test.

Nothing here touches the login session. `agent-start` meets a stand-in systemd-run, and
the test runs the unit's command itself. unit.py covers the real service manager.
"""
from contextlib import contextmanager
import json
import os
from pathlib import Path
import shlex
import signal
import socket
import subprocess
import sys
import tempfile
import threading
import time

STAGE = Path(os.environ['A5OS_STAGE'])


def wait_for(check, message, seconds=20):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        value = check()
        if value:
            return value
        time.sleep(0.05)
    raise AssertionError(message)


def private_display(size, env):
    """Starts a private X server. Returns it and its display."""
    ready, writer = os.pipe()
    server = subprocess.Popen(['Xvfb', '-displayfd', str(writer), '-screen', '0', f'{size}x24', '-nolisten', 'tcp'],
                              pass_fds=(writer,), stderr=subprocess.DEVNULL, env=env)
    os.close(writer)
    # It writes the line break separately, and ends if nobody reads that any more.
    with open(ready) as numbers:
        line = numbers.readline()
    assert line.endswith('\n'), 'No private X server'
    return server, ':' + line.strip()


class Fixture:
    def __init__(self, top):
        self.top = Path(top)
        self.home, self.run = self.top / 'home', self.top / 'run'
        fake = self.top / 'fake'
        for path in (self.home, self.run, fake):
            path.mkdir(mode=0o700)
        launcher = fake / 'systemd-run'
        launcher.write_text(f'#!/bin/sh\nfor arg; do printf "%s\\n" "$arg"; done > {self.top}/unit\n')
        launcher.chmod(0o755)
        self.env = dict(HOME=str(self.home), XDG_RUNTIME_DIR=str(self.run), TMUX_TMPDIR=str(self.top),
                        PATH=f'{fake}:{STAGE}/bin:/usr/bin:/bin', LANG='C.UTF-8', USER='person')
        self.servers, self.messages = {}, []
        self.notify = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)
        self.notify.bind(str(self.top / 'notify'))
        threading.Thread(target=self._collect, daemon=True).start()

    def _collect(self):
        while True:
            try:
                self.messages.append(self.notify.recv(65536).decode())
            except OSError:
                return

    def agent(self, action, *args, check=True, cwd=None, **options):
        result = subprocess.run([STAGE / f'bin/agent-{action}', *map(str, args)], env=self.env,
                                cwd=cwd or self.home, capture_output=True, timeout=60, **options)
        if check and result.returncode:
            raise AssertionError(f'agent-{action} {args}: {result.stderr.decode()}')
        return result

    def store(self, name):
        return self.home / 'Agents/sandboxes' / name

    def start(self, name, *options, kind='start', cwd=None, pass_fds=()):
        """Runs agent-start, then the command it gave to systemd."""
        result = self.agent(kind, name, '--sandbox', '--detach', *options, cwd=cwd)
        unit = (self.top / 'unit').read_text().splitlines()
        command = unit[unit.index('--') + 1:]
        assert command[1:] == ['server', name, kind, '--sandbox'], command
        self.messages.clear()
        log = self.top / f'{name}.log'
        with log.open('wb') as output:
            server = subprocess.Popen(command, env={**self.env, 'NOTIFY_SOCKET': str(self.top / 'notify')},
                                      stdin=subprocess.DEVNULL, stdout=output, stderr=output,
                                      pass_fds=pass_fds)
        self.servers[name] = server
        wait_for(lambda: 'READY=1' in self.messages or server.poll() is not None, 'No answer', 60)
        if 'READY=1' not in self.messages:
            del self.servers[name]
            raise RuntimeError(log.read_text())
        return result.stderr.decode()

    def kill(self, name):
        """As after a crash, where nothing cleans up."""
        server = self.servers.pop(name)
        server.kill()
        server.wait()

    def stop(self, name):
        server = self.servers.pop(name)
        server.send_signal(signal.SIGTERM)
        server.wait(timeout=15)

    def tmux(self, name, *args):
        result = subprocess.run(['tmux', '-L', f'a5os-{name}', *args], env=self.env,
                                capture_output=True, text=True, timeout=10)
        return result.stdout

    def inside(self, name, script, target='work', seconds=60):
        """Types a command into the workspace, the way a person or agent does."""
        home = self.store(name) / 'home'
        for part in ('test-out', 'test-code'):
            (home / part).unlink(missing_ok=True)
        (home / 'test-run').write_text(script)
        self.tmux(name, 'send-keys', '-t', target,
                  'bash ~/test-run > ~/test-out 2>&1; echo $? > ~/test-part; mv ~/test-part ~/test-code', 'Enter')
        code = home / 'test-code'
        wait_for(code.exists, f'No result from {name}: ' + script[:200], seconds)
        return int(code.read_text()), (home / 'test-out').read_text(errors='replace')

    def close(self):
        for name in list(self.servers):
            try:
                self.stop(name)
            except subprocess.TimeoutExpired:
                print(f'{name} did not stop', file=sys.stderr)
        self.notify.close()


@contextmanager
def fixture():
    with tempfile.TemporaryDirectory(prefix='a5os-sbx.', ignore_cleanup_errors=True) as top:
        test = Fixture(top)
        try:
            yield test
        except Exception:
            for log in Path(top).glob('*.log'):
                print(f'--- {log.name}\n{log.read_text()[-3000:]}', file=sys.stderr)
            raise
        finally:
            test.close()


def refused(result, text):
    message = result.stderr.decode()
    assert result.returncode and text in message, (result.returncode, message)


def git(path, *args, **env):
    clean = dict(HOME='/nonexistent', PATH='/usr/bin:/bin', GIT_CONFIG_NOSYSTEM='1',
                 GIT_AUTHOR_NAME='Test', GIT_AUTHOR_EMAIL='test@example.invalid',
                 GIT_COMMITTER_NAME='Test', GIT_COMMITTER_EMAIL='test@example.invalid', **env)
    result = subprocess.run(['git', '-C', str(path), *args], env=clean, capture_output=True, text=True)
    assert result.returncode == 0, result.stderr
    return result.stdout.strip()


def quote(value):
    return shlex.quote(json.dumps(value))
