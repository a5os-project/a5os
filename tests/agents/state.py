"""Exercise agent-state with real temporary units of the systemd user manager."""
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import json
import os
import shutil
import socket
import subprocess
import tempfile
import threading
import time
import uuid

ROOT = Path(__file__).resolve().parents[2]
TARGET = Path(os.environ.get('CARGO_TARGET_DIR', ROOT / 'desktop/target'))
EXTENSION = ROOT / 'packages/a5os-desktop/usr/share/gnome-shell/extensions/agents@a5os'


def until(test, message, seconds=8):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if value := test():
            return value
        time.sleep(.05)
    raise AssertionError(message)


def status(unit):
    return subprocess.check_output(['systemctl', '--user', 'show', '-P', 'StatusText', unit],
                                   text=True).strip()


def stage(tmp):
    """A private copy of the installed commands."""
    usr = Path(tmp) / 'usr'
    (usr / 'bin').mkdir(parents=True)
    (usr / 'lib/a5os').mkdir(parents=True)
    shutil.copy(TARGET / 'debug/a5os-agent-state', usr / 'lib/a5os/agent-state')
    shutil.copy(ROOT / 'packages/a5os-desktop/usr/bin/a5os-agent', usr / 'bin')
    (usr / 'share/a5os/agents').mkdir(parents=True)
    shutil.copy(ROOT / 'packages/a5os-desktop/usr/share/a5os/agents/report', usr / 'share/a5os/agents')
    for action in ('state', 'stop', 'temporary'):
        (usr / f'bin/agent-{action}').symlink_to('a5os-agent')
    return usr / 'bin'


class Watcher:
    """The extension's own model, following the same manager."""

    def __init__(self, names):
        self.lines = []
        self.process = subprocess.Popen(['gjs', '-m', ROOT / 'tests/agents/watch.js', EXTENSION / 'units.js', *names],
                                        stdout=subprocess.PIPE, text=True)
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self):
        for line in self.process.stdout:
            self.lines.append(json.loads(line))

    def stop(self):
        self.process.kill()
        self.process.wait()

    def last(self, name):
        return next((line for line in reversed(self.lines) if line['name'] == name), {})


class Workspace:
    """Keeps its settings in its runtime directory and ends with this test."""

    def __init__(self, commands, tmp):
        self.name = f'mcp-{uuid.uuid4()}'
        self.unit = f'a5os-agent-{self.name}.service'
        self.commands = commands
        self.tmp = tmp

    def start(self):
        subprocess.run([self.commands / 'agent-temporary', self.name, '--detach'], check=True,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    def run(self, script):
        """Run a script inside the workspace and return its output and exit status."""
        result = Path(self.tmp) / f'result-{uuid.uuid4()}'
        subprocess.run(['tmux', '-L', f'a5os-{self.name}', 'new-window', '-d', '-t', 'work', '--', 'bash', '-c',
                        f'{{ {script}\n}} >"$1.part" 2>&1; echo "$?" >>"$1.part"; mv "$1.part" "$1"', 'bash', result],
                       check=True)
        until(result.exists, f'No result from {script}')
        *output, code = result.read_text().splitlines()
        return '\n'.join(output), int(code)

    def stop(self):
        subprocess.run([self.commands / 'agent-stop', self.name], stderr=subprocess.DEVNULL)


def check_workspaces(commands, tmp):
    one, two = Workspace(commands, tmp), Workspace(commands, tmp)
    state = commands / 'agent-state'
    watcher = Watcher([one.name, two.name])
    try:
        for workspace in (one, two):
            workspace.start()
        until(lambda: watcher.last(one.name).get('running') and watcher.last(two.name).get('running'),
              'The extension did not see the workspaces')
        seen = watcher.last(one.name)
        assert seen['desktop'] and seen['temporary'] and not seen['sandboxed'], seen
        assert one.run('test ! -v NOTIFY_SOCKET') == ('', 0), 'Programs inherit the notification socket'
        # agent-view and agent-screen find the control lock through this variable.
        runtime = subprocess.check_output(['tmux', '-L', f'a5os-{one.name}', 'show-environment', '-g',
                                           'RUNTIME_DIRECTORY'], text=True).strip().split('=', 1)[1]
        assert Path(runtime).parent == Path(os.environ['XDG_RUNTIME_DIR']) and Path(runtime).is_dir(), runtime

        start = time.monotonic()
        assert one.run(f"'{state}' waiting 'Which <b>database</b> 100%h?'") == ('', 0)
        elapsed = time.monotonic() - start
        word, stamp, message = status(one.unit).split(' ', 2)
        assert (word, message) == ('waiting', 'Which <b>database</b> 100%h?')
        assert abs(int(stamp) - time.time()) < 5
        until(lambda: watcher.last(one.name).get('word') == 'waiting', 'The extension missed a state')
        assert watcher.last(one.name)['message'] == 'Which <b>database</b> 100%h?'
        # A repeated state keeps its first time, also for a later login.
        time.sleep(1.1)
        assert one.run(f"'{state}' waiting 'Still there?'") == ('', 0)
        assert status(one.unit) == f'waiting {stamp} Still there?'
        # A claimed name changes nothing. systemd looks at the sender's cgroup.
        assert two.run(f"AGENT_WORKSPACE='{one.name}' '{state}' working") == ('', 0)
        assert status(one.unit).startswith('waiting ') and status(two.unit).startswith('working ')
        assert one.run(f"'{state}' clear") == ('', 0)
        assert status(one.unit) == ''
        hook = commands.parent / 'share/a5os/agents/report'
        assert one.run(f"sh '{hook}' working $$ Codex") == ('', 0)
        assert status(one.unit).startswith('working ')
        # Hooks use one command everywhere. A workspace ignores the client.
        assert one.run(f"'{state}' done --client $$ --name Codex 'All good'") == ('', 0)
        assert status(one.unit).split(' ', 2)[::2] == ['done', 'All good']
        output, code = one.run(f"'{state}' thinking")
        assert code == 2 and output.startswith('Usage:'), output
        print(f'Two workspaces reported their own state, {elapsed * 1000:.0f} ms with tmux.')
        for workspace in (one, two):
            workspace.stop()
        until(lambda: watcher.last(one.name).get('gone') and watcher.last(two.name).get('gone'),
              'The extension kept a stopped workspace')
        # Reading a stopped unit would load it again and again.
        count = len(watcher.lines)
        time.sleep(1.5)
    finally:
        watcher.stop()
        for workspace in (one, two):
            workspace.stop()
    assert len(watcher.lines) - count < 5, f'{len(watcher.lines) - count} events after the workspaces stopped'
    print(f'The extension followed them with {len(watcher.lines)} updates and none after they stopped.')


class Client:
    """A shell that stands in for a coding client in an ordinary terminal."""

    def __init__(self, commands, folder):
        self.state = commands / 'agent-state'
        self.shell = subprocess.Popen(['bash'], cwd=folder, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        self.unit = f'a5os-client-{self.shell.pid}.service'

    def run(self, script):
        print(f'{{ {script}\n}} 2>&1; echo "end $?"', file=self.shell.stdin, flush=True)
        output = []
        for line in self.shell.stdout:
            if line.startswith('end '):
                return ''.join(output).strip(), int(line.split()[1])
            output.append(line)
        raise AssertionError('The client ended')

    def report(self, *arguments):
        return self.run(f"'{self.state}' {' '.join(arguments)} --client $$ --name Codex")

    def close(self):
        self.shell.kill()
        self.shell.wait()


def check_clients(commands, tmp):
    folder = Path(tmp) / 'site 100%h'
    folder.mkdir()
    runtime = Path(os.environ['XDG_RUNTIME_DIR'])
    client = Client(commands, folder)
    pid = client.shell.pid
    directory = runtime / f'a5os-client-{pid}'
    watcher = Watcher([str(pid)])
    try:
        start = time.monotonic()
        # Two hooks can fire at the same time, before there is a holder.
        output, code = client.run(f"'{client.state}' working --client $$ --name Codex & "
                                  f"'{client.state}' working --client $$ --name Codex & wait -n && wait -n")
        first = time.monotonic() - start
        assert (output, code) == ('', 0), output
        assert status(client.unit).startswith('working ')
        assert (directory / 'state').is_socket() and directory.stat().st_mode & 0o777 == 0o700
        holder = subprocess.check_output(['systemctl', '--user', 'show', '-P', 'MainPID', client.unit], text=True).strip()
        start = time.monotonic()
        assert client.report('waiting', "'Which one?'") == ('', 0)
        later = time.monotonic() - start
        assert status(client.unit).split(' ', 2)[::2] == ['waiting', 'Which one?']
        until(lambda: watcher.last(str(pid)).get('word') == 'waiting', 'The extension missed the client')
        assert watcher.last(str(pid))['label'] == 'Codex in site 100%h', watcher.last(str(pid))
        assert holder == subprocess.check_output(
            ['systemctl', '--user', 'show', '-P', 'MainPID', client.unit], text=True).strip(), 'A second holder started'
        stamp = status(client.unit).split(' ')[1]
        time.sleep(1.1)
        assert client.report('waiting') == ('', 0) and status(client.unit) == f'waiting {stamp}'
        # The hooks of the coding clients, which run in a shell of their own.
        hook = commands.parent / 'share/a5os/agents/report'
        for word in ('working', 'waiting', 'clear'):
            command = f'sh {hook} {word} "$PPID" "Claude Code" 2>/dev/null || true'
            assert client.run(f"sh -c '{command}; :'") == ('', 0)
            assert status(client.unit).split(' ')[0] == ('' if word == 'clear' else word)
        assert client.report('clear') == ('', 0) and status(client.unit) == ''

        # Only the client's own children may report for it.
        for wrong in (pid, 1, 'x'):
            result = subprocess.run([client.state, 'done', '--client', str(wrong)], capture_output=True, text=True)
            assert result.returncode in (1, 2) and result.stderr, wrong
        with socket.socket(socket.AF_UNIX) as stranger:
            stranger.connect(str(directory / 'state'))
            try:
                stranger.sendall(b'state done\n')
            except (BrokenPipeError, ConnectionResetError):
                pass  # Refused before it could write.
            assert stranger.recv(256) == b'error Not started by this client.\n'
        assert status(client.unit) == ''

        # A lost holder takes its row along. The next report starts another.
        subprocess.run(['systemctl', '--user', 'kill', '--signal=KILL', client.unit], check=True)
        until(lambda: watcher.last(str(pid)).get('gone'), 'The row outlived its holder')
        assert client.report('done') == ('', 0) and status(client.unit).startswith('done ')
        client.close()
        until(lambda: not directory.exists() and watcher.last(str(pid)).get('gone'), 'The holder outlived its client')
        print(f'A client reported in {first * 1000:.0f} ms with a new holder and {later * 1000:.0f} ms after that.')
    finally:
        client.close()
        watcher.stop()
        subprocess.run(['systemctl', '--user', 'stop', client.unit], stderr=subprocess.DEVNULL)


def check_ends(commands, tmp):
    """A workspace ends with its first session or its owner, without polling."""
    def cgroup(workspace):
        path = subprocess.check_output(['systemctl', '--user', 'show', '-P', 'ControlGroup', workspace.unit],
                                       text=True).strip()
        return {int(pid) for pid in Path(f'/sys/fs/cgroup{path}/cgroup.procs').read_text().split()}

    def waits(workspace):
        commands = []
        for pid in cgroup(workspace):
            try:
                commands.append(Path(f'/proc/{pid}/cmdline').read_bytes().split(b'\0'))
            except (FileNotFoundError, ProcessLookupError):
                pass
        waiting = any(b'a5os-end' in command for command in commands)
        return waiting and (workspace is closed or any(b'wait' in command or b'tail' in command for command in commands))

    def active(workspace):
        return subprocess.run(['systemctl', '--user', 'is-active', '--quiet', workspace.unit]).returncode == 0

    closed, orphan = Workspace(commands, tmp), Workspace(commands, tmp)
    owner = subprocess.Popen(['bash'], stdin=subprocess.PIPE, text=True)
    try:
        closed.start()
        # The dispatcher's parent owns a temporary workspace.
        print(f"'{commands / 'agent-temporary'}' {orphan.name} --detach >/dev/null 2>&1", file=owner.stdin, flush=True)
        until(lambda: active(orphan), 'The second workspace did not start')
        # Waiting for the end is the last thing that a starting workspace does.
        until(lambda: all(waits(workspace) for workspace in (closed, orphan)), 'A workspace did not finish starting', 20)
        time.sleep(1.5)
        before = [cgroup(workspace) for workspace in (closed, orphan)]
        switches = []
        for _ in range(2):
            total = 0
            for pid in before[0]:
                fields = dict(line.split(':', 1) for line in Path(f'/proc/{pid}/status').read_text().splitlines())
                if fields['Name'].strip() in ('bash', 'a5os-agent', 'agent-state', 'tmux: client'):
                    total += int(fields['voluntary_ctxt_switches'])
            switches.append(total)
            time.sleep(3)
        assert [cgroup(workspace) for workspace in (closed, orphan)] == before, 'Processes come and go while idle'
        assert switches[0] == switches[1], f'The idle workspace woke up: {switches}'
        mux = ['tmux', '-L', f'a5os-{closed.name}']
        subprocess.run([*mux, 'new-session', '-d', '-s', 'other'], check=True)
        subprocess.run([*mux, 'kill-session', '-t', 'other'], check=True)
        time.sleep(.3)
        assert active(closed), 'Closing another session ended the workspace'
        subprocess.run([*mux, 'new-session', '-d', '-s', 'other'], check=True)
        subprocess.run([*mux, 'kill-session', '-t', 'work'], check=True)
        until(lambda: not active(closed), 'The workspace outlived its first session')
        assert active(orphan)
        owner.kill()
        owner.wait()
        until(lambda: not active(orphan), 'The workspace outlived its owner')
        print('An idle workspace starts nothing, and ends with its session or its owner.')
    finally:
        owner.kill()
        owner.wait()
        for workspace in (closed, orphan):
            workspace.stop()


def check_sandbox(commands, tmp):
    """The client side of /run/a5os/host, in a private mount namespace."""
    path = Path(tmp) / 'host'
    server = socket.socket(socket.AF_UNIX)
    server.bind(str(path))
    server.listen()
    server.settimeout(8)
    lines = []
    replies = iter([b'ok\n', b'ok\n', b'error Unknown\x1b state\n', None])

    def serve():
        for reply in replies:
            connection, _ = server.accept()
            with connection:
                lines.append(connection.makefile('rb').readline())
                if reply is None:
                    time.sleep(3)
                else:
                    connection.sendall(reply)
    threading.Thread(target=serve, daemon=True).start()

    def report(*arguments):
        start = time.monotonic()
        result = subprocess.run(['bwrap', '--ro-bind', '/', '/', '--tmpfs', '/run', '--bind', path, '/run/a5os/host',
                                 commands / 'agent-state', *arguments], capture_output=True, text=True)
        return result.returncode, result.stderr, time.monotonic() - start

    assert report('waiting', 'Which\ndatabase?')[0] == 0
    assert report('clear')[0] == 0
    code, error, _ = report('done')
    assert code == 1 and 'Unknown  state' in error, error
    code, error, elapsed = report('working')
    assert code == 1 and 1.8 < elapsed < 2.8, (error, elapsed)
    assert lines == [b'state waiting Which database?\n', b'state clear\n', b'state done\n', b'state working\n'], lines
    print('Sandbox requests, refusal and the two second limit passed.')


def main():
    subprocess.run(['cargo', 'build', '--quiet', '--locked', '--manifest-path', ROOT / 'desktop/Cargo.toml',
                    '-p', 'a5os-agent-state'], check=True)
    with tempfile.TemporaryDirectory() as tmp:
        commands = stage(tmp)
        outside = subprocess.run([commands / 'agent-state', 'working'], capture_output=True, text=True)
        assert outside.returncode == 1 and 'name the client' in outside.stderr, outside
        # Each check has its own units, so they can run side by side.
        with ThreadPoolExecutor() as pool:
            for check in [pool.submit(check, commands, tmp)
                          for check in (check_sandbox, check_clients, check_workspaces, check_ends)]:
                check.result()
    print('Agent state passed.')


if __name__ == '__main__':
    main()
