"""One sandbox as a real, uniquely named systemd user unit with a temporary home."""
import os
from pathlib import Path
import subprocess
import tempfile

from fixture import STAGE, wait_for

# As long as a name may be, because it becomes part of several socket paths.
NAME = f'sbtest-{os.getpid()}-'.ljust(40, 'x')
UNIT = f'a5os-agent-{NAME}.service'
NAMES = ('dbus-send --bus=unix:path=$XDG_RUNTIME_DIR/bus --print-reply --dest=org.freedesktop.DBus / '
         'org.freedesktop.DBus.ListNames')
RUNTIME = Path(f'/run/user/{os.getuid()}')


def left():
    number = 0xcbf29ce484222325
    for byte in f'a5os-sandbox-{NAME}'.encode():
        number = (number ^ byte) * 0x100000001b3 % (1 << 64)
    folders = RUNTIME / f'a5os-sandbox-{NAME}', RUNTIME / f'a5os-browser-{number:016x}'
    # A folder can be gone from view while something is still mounted in it.
    mounts = Path('/proc/self/mounts').read_text()
    return [p for p in folders if p.exists() or f' {p}/' in mounts]


def scopes(run):
    units = run('systemctl', '--user', 'list-units', '--plain', '--no-legend', 'app-flatpak-*.scope').stdout
    return {u for u in units.split() if u.endswith('.scope')}


def browser(run, private):
    """Chromium with the real runtime folder, left open for the caller."""
    (private / 'devtools.py').write_text((Path(__file__).parent / 'devtools.py').read_text())
    before = scopes(run)
    run('tmux', '-L', f'a5os-{NAME}', 'send-keys', '-t', 'work',
        'python3 ~/devtools.py data:text/html,shown > ~/page < <(sleep 60) &', 'Enter')
    wait_for(lambda: (private / 'page').exists() and 'shown"}' in (private / 'page').read_text(), 'No page')
    assert scopes(run) - before
    assert any(str(p) in Path('/proc/self/mounts').read_text() for p in left()), 'No disk'


def main():
    with tempfile.TemporaryDirectory(prefix='a5os-sbx.', ignore_cleanup_errors=True) as top:
        env = dict(HOME=f'{top}/home', XDG_RUNTIME_DIR=str(RUNTIME), TMUX_TMPDIR=top, LANG='C.UTF-8',
                   PATH=f'{STAGE}/bin:/usr/bin:/bin')
        os.mkdir(env['HOME'], 0o700)
        client, saved = Path(env['HOME'], '.local/bin/mockfile'), Path(env['HOME'], '.local/share/a5os/sandbox/mockfile/auth.json')
        for path, source in ((client, Path(__file__).parent / 'mock-client'), (saved, None)):
            path.parent.mkdir(parents=True)
            path.write_text(source.read_text() if source else 'sign-in')
        client.chmod(0o755)

        def run(*command, check=True):
            return subprocess.run(command, env=env, cwd=env['HOME'], check=check, capture_output=True,
                                  text=True, timeout=60)

        def show(name):
            return run('systemctl', '--user', 'show', UNIT, '-P', name).stdout.strip()

        try:
            run(f'{STAGE}/bin/agent-start', NAME, '--sandbox', '--network', 'offline', '--client', 'mockfile', '--detach')
            assert show('ActiveState') == 'active' and len(left()) == 2
            for name, value in dict(NotifyAccess='main', TasksMax='4096', MemoryMax=str(6 << 30),
                                    Slice='a5osagents.slice').items():
                assert show(name) == value, (name, show(name))
            assert f'server {NAME} start --sandbox' in show('ExecStart')
            # Starting the same name twice must fail without disturbing the first.
            again = run(f'{STAGE}/bin/agent-start', NAME, '--sandbox', '--detach', check=False)
            assert again.returncode and 'busy' in again.stderr, again.stderr

            private = Path(env['HOME'], 'Agents/sandboxes', NAME, 'home')
            copy = private / '.mockfile/auth.json'
            assert copy.read_text() == 'sign-in'
            copy.write_text('changed inside')
            script = 'cat /proc/self/attr/current; cat /proc/self/cgroup; ls /run /run/user/*; ' + NAMES
            run('tmux', '-L', f'a5os-{NAME}', 'send-keys', '-t', 'work',
                f'({script}) > ~/part 2>&1; mv ~/part ~/out', 'Enter')
            wait_for((private / 'out').exists, 'No answer from inside')
            text = (private / 'out').read_text()
            if Path('/etc/apparmor.d/bwrap-userns-restrict').exists():
                assert 'unpriv_bwrap (enforce)' in text, text
            assert '0::/\n' in text and 'systemd' not in text, text
            # The bus at the usual path is a private one. The real one knows systemd.
            assert 'org.freedesktop.DBus' in text, text
            assert 'org.freedesktop.systemd1' in run('sh', '-c', NAMES).stdout

            # A report from inside becomes this unit's status and nothing else.
            report = "import socket; s = socket.socket(socket.AF_UNIX); s.connect('/run/a5os/host'); " \
                     "s.sendall(b'state waiting Ready to review?\\nSTOPPING=1')"
            (private / 'report.py').write_text(report)
            run('tmux', '-L', f'a5os-{NAME}', 'send-keys', '-t', 'work', 'python3 ~/report.py', 'Enter')
            wait_for(lambda: show('StatusText').startswith('waiting '), 'No status')
            assert show('StatusText').endswith(' Ready to review?') and show('ActiveState') == 'active'

            installed = run('flatpak', 'info', '--system', 'org.chromium.Chromium', 'stable', check=False)
            if not installed.returncode and Path('/usr/bin/fuse2fs').exists():
                browser(run, private)
                # Without its supervisor, systemd still ends the browser's scopes.
                before = scopes(run)
                run('systemctl', '--user', 'kill', '--kill-whom=main', '--signal=KILL', UNIT)
                wait_for(lambda: show('ActiveState') != 'active' and before - scopes(run), 'Survived')
                wait_for(lambda: not left(), 'systemd left the runtime folders')
            else:
                run('systemctl', '--user', 'kill', '--kill-whom=main', '--signal=KILL', UNIT)
                wait_for(lambda: show('ActiveState') != 'active' and not left(), 'Survived')
            wait_for(lambda: not copy.exists(), 'systemd left the copy of the sign-in')
            assert saved.read_text() == 'sign-in'
            run(f'{STAGE}/bin/agent-start', NAME, '--sandbox', '--detach')
            assert copy.read_text() == 'sign-in'

            run(f'{STAGE}/bin/agent-stop', NAME)
            assert not left() and not copy.exists()
            # Pasta joins the namespace from within a unit as well.
            policy = private.parent / 'policy.json'
            saved = policy.read_text()
            policy.write_text(saved.replace('"mode": "offline"', '"mode": "full"'))
            run(f'{STAGE}/bin/agent-start', NAME, '--sandbox', '--detach')
            run('tmux', '-L', f'a5os-{NAME}', 'send-keys', '-t', 'work',
                'cat /proc/net/dev /proc/self/attr/current /proc/self/status > ~/part; mv ~/part ~/full', 'Enter')
            wait_for((private / 'full').exists, 'No answer from a full network')
            text = (private / 'full').read_text()
            assert text.count(': ') >= 2 and 'CapBnd:\t0000000000000000' in text, text
            if Path('/etc/apparmor.d/bwrap-userns-restrict').exists():
                assert 'unpriv_bwrap (enforce)' in text, text
            run(f'{STAGE}/bin/agent-stop', NAME)
            policy.write_text('{}')
            broken = run(f'{STAGE}/bin/agent-start', NAME, '--sandbox', '--detach', check=False)
            assert broken.returncode, broken.stdout
            assert show('ActiveState') != 'active'
        finally:
            run('systemctl', '--user', 'stop', UNIT, check=False)
    print('The systemd unit starts, limits and stops a sandbox.')


main()
