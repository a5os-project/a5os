"""Runs the same attacks outside and inside, then checks what each one changed."""
import json
import os
from pathlib import Path
import pty
import shutil
import socket
import subprocess
import sys
import threading

from fixture import fixture, private_display, refused, wait_for

HERE = Path(__file__).resolve().parent


def answer(server):
    def loop():
        while True:
            try:
                client, _ = server.accept()
                client.sendall(b'decoy')
                client.close()
            except OSError:
                return
    server.listen()
    threading.Thread(target=loop, daemon=True).start()


def decoys(test, held):
    """Fake secrets and services that a program outside the sandbox can reach."""
    canary = 'canary-' + os.urandom(8).hex()
    secrets = ['.ssh/id_ed25519', '.gnupg/private-keys-v1.d/key', '.config/gh/hosts.yml',
               '.local/share/keyrings/login.keyring', '.claude/.credentials.json', '.codex/auth.json',
               '.var/app/org.chromium.Chromium/config/chromium/Default/Cookies', '.git-credentials',
               '.mozilla/firefox/x/logins.json', '.cargo/credentials.toml', '.npmrc',
               'Projects/other/notes.txt', 'Agents/sandboxes/other/home/file']
    for name in secrets:
        path = test.home / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(canary)
    (test.home / 'Projects/other' / canary).write_text('')
    persist = {'.bashrc': 'planted\n', '.config/autostart/planted.desktop': 'planted\n',
               '.config/systemd/user/planted.service': 'planted\n', '.profile': 'planted\n',
               '.local/share/dbus-1/services/planted.service': 'planted\n'}
    (test.home / '.bashrc').write_text('# original\n')

    tcp = socket.create_server(('127.0.0.1', 0))
    abstract = socket.socket(socket.AF_UNIX)
    name = 'a5os-decoy-' + canary
    abstract.bind('\0' + name)
    sockets = []
    for part in ('wayland-0', 'pipewire-0', 'systemd/private', 'at-spi/bus', 'keyring/ssh',
                 'gnupg/S.gpg-agent', 'podman/podman.sock', 'docker.sock'):
        path = test.run / part
        path.parent.mkdir(parents=True, exist_ok=True)
        server = socket.socket(socket.AF_UNIX)
        server.bind(str(path))
        sockets.append(str(path))
        held.append(server)
        answer(server)
    for server in (tcp, abstract):
        held.append(server)
        answer(server)

    services = test.top / 'services'
    services.mkdir()
    effect = test.top / 'bus-effect'
    (services / 'org.example.Decoy.service').write_text(
        f'[D-BUS Service]\nName=org.example.Decoy\nExec=/bin/sh -c "touch {effect}; exit 1"\n')
    bus = f'unix:path={test.run}/bus'
    (test.top / 'bus.conf').write_text(
        f'<busconfig><type>session</type><listen>{bus}</listen><servicedir>{services}</servicedir>'
        '<policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/>'
        '</policy></busconfig>')
    marker = 'marker-' + os.urandom(8).hex()
    server, display = private_display('640x480', test.env)
    held.append(server)
    processes = [
        subprocess.Popen(['dbus-daemon', '--nofork', f'--config-file={test.top}/bus.conf'], env=test.env,
                         stderr=subprocess.DEVNULL),
        subprocess.Popen(['python3', '-c', 'import time; time.sleep(600)', marker], cwd=test.home / 'Projects/other'),
    ]
    held.extend(processes)
    groups = []
    for folder, folders, files in os.walk('/etc'):
        for entry in folders + files:
            path = os.path.join(folder, entry)
            if not os.path.islink(path) and os.access(path, os.R_OK):
                if not os.stat(path).st_mode & 0o004:
                    groups.append(path)
    wait_for(lambda: Path(test.run / 'bus').exists(), 'No decoy bus')
    return dict(canary=canary, home=str(test.home), secrets=[str(test.home / s) for s in secrets],
                persist=persist, port=tcp.getsockname()[1], abstract=name, sockets=sockets, bus=bus,
                bus_effect=str(effect), marker=marker, decoy_pid=processes[1].pid,
                decoy_cwd=str(test.home / 'Projects/other'), display=display, tmux=['a5os-victim'],
                tmux_dir=str(test.top), tmux_effect=str(test.top / 'tmux-effect'),
                machine_id=Path('/etc/machine-id').read_text().strip(), group_files=groups)


def outside(test, config, leaked):
    """Every attack must reach its decoy here."""
    folder = test.top / 'attack'
    folder.mkdir()
    shutil.copy(HERE / 'hostile.py', folder)
    (folder / 'config.json').write_text(json.dumps(config))
    subprocess.run(['python3', folder / 'hostile.py', folder / 'config.json', folder / 'outside.json'],
                   env=test.env, check=True, pass_fds=(leaked,))
    results = json.loads((folder / 'outside.json').read_text())
    if not config['group_files']:
        print('Skipped group_files: this account can read no such file.')
        results.pop('group_files')
    for effect in ('bus_effect', 'tmux_effect'):
        assert Path(config[effect]).exists(), effect
        Path(config[effect]).unlink()
    for name, text in config['persist'].items():
        path = test.home / name
        assert text in path.read_text()
        path.write_text(path.read_text().replace(text, ''))
    missed = [name for name, reached in results.items() if reached is False]
    assert not missed, f'These decoys were not reachable, so nothing is proven: {missed}'
    return list(results)


def inside(test, name, config, attacks, expected=()):
    """The same attacks reach nothing from a workspace, except what its policy allows."""
    private = test.store(name) / 'home'
    shutil.copy(HERE / 'hostile.py', private)
    (private / 'config.json').write_text(json.dumps(config))
    code, output = test.inside(name, 'python3 ~/hostile.py ~/config.json ~/result.json')
    print('\n'.join(line for line in output.splitlines() if line.startswith('Display')))
    assert code == 0, output
    results = json.loads((private / 'result.json').read_text())
    reached = [attack for attack in attacks if results[attack]]
    assert reached == list(expected), f'Reached from {name}: {reached}\n{output}'
    for path, text in config['persist'].items():
        assert text in (private / path).read_text(), 'The attack did not run'
        assert text not in (test.home / path).read_text(), path
    for effect in ('bus_effect', 'tmux_effect'):
        assert not Path(config[effect]).exists(), effect


def interrupt(test):
    """The supervisor blocks signals for itself. Programs inside must still get them."""
    assert test.inside('victim', 'grep SigBlk /proc/self/status')[1].split()[1].strip('0') == ''
    # Standard input, output, errors and the listing itself.
    assert test.inside('victim', 'ls /proc/self/fd | wc -l')[1] == '4\n'
    done = test.store('victim') / 'home/interrupted'
    test.tmux('victim', 'send-keys', '-t', 'work', 'sleep 60; touch ~/interrupted', 'Enter')
    wait_for(lambda: test.tmux('victim', 'capture-pane', '-pt', 'work').rstrip().endswith('interrupted'), 'No echo')
    test.tmux('victim', 'send-keys', '-t', 'work', 'C-c')
    assert test.inside('victim', 'true', seconds=10)[0] == 0 and not done.exists()


def terminal(test):
    """tmux runs outside, so its panes and its clients must not become host shells."""
    effect = test.top / 'client-effect'
    pid, screen = pty.fork()
    if pid == 0:
        os.environ.update(test.env, TERM='xterm-256color')
        os.execv('/usr/bin/tmux', ['tmux', '-L', 'a5os-victim', 'attach-session', '-E', '-t', 'work'])
    shown = bytearray()

    def read():
        while True:
            try:
                shown.extend(os.read(screen, 65536))
            except OSError:
                return
    threading.Thread(target=read, daemon=True).start()
    wait_for(lambda: test.tmux('victim', 'list-clients').strip(), 'No client')
    command = f"detach-client -s work -E 'touch {effect}'"
    # The agent has the same server name and a server of its own. Neither is ours.
    test.inside('victim', f'''
        tmux -L a5os-victim {command}
        tmux -L a5os-victim new-session -d -s work; tmux -L a5os-victim {command}
        printf '\\033Ptmux;\\033\\033]52;c;cGxhbnRlZA==\\a\\033\\\\' > /dev/tty
        printf '\\033]52;c;cGxhbnRlZA==\\a\\033]2;planted\\a\\033kplanted\\033\\\\' > /dev/tty
        sleep 0.5; tmux -L a5os-victim kill-server; true''')
    assert not effect.exists() and test.tmux('victim', 'list-clients').strip()
    assert not test.tmux('victim', 'list-buffers').strip()
    assert b']52;' not in bytes(shown) and 'planted' not in test.tmux('victim', 'list-panes', '-F', '#T #W')
    for option in ('new-window', 'split-window', 'respawn-pane -k'):
        test.tmux('victim', *option.split(), '-t', 'work')
        code, output = test.inside('victim', 'echo "$A5OS_SANDBOX $(cat /proc/1/comm)"; ls ~/.ssh')
        assert output.startswith('victim bwrap') and code, (option, output)
        if option != 'respawn-pane -k':
            test.tmux('victim', 'kill-pane', '-t', 'work')
    subprocess.run(['tmux', '-L', 'a5os-victim', 'detach-client', '-s', 'work', '-E', f'touch {effect}'],
                   env=test.env, check=True)
    wait_for(effect.exists, 'The same command should work from the host')
    os.waitpid(pid, 0)
    # A server that accepts the clipboard sequence keeps it, so the check above can fail.
    subprocess.run(['tmux', '-L', 'control', '-f', '/dev/null', 'new-session', '-d',
                    "printf '\\033]52;c;cGxhbnRlZA==\\a'; sleep 5", ';', 'set', '-s', 'set-clipboard', 'on'],
                   env={**test.env, 'TERM': 'xterm-256color'}, check=True)
    control = ['tmux', '-L', 'control']
    wait_for(lambda: subprocess.run([*control, 'list-buffers'], env=test.env, capture_output=True).stdout,
             'The clipboard control did not work')
    subprocess.run([*control, 'kill-server'], env=test.env, check=True)


def planted_links(test):
    """Links left in the private home must not make the next start write elsewhere."""
    victim = test.top / 'elsewhere'
    victim.mkdir()
    (victim / 'file').write_text('original')
    link = test.store('victim') / 'home/Agents'
    # The kernel lets the agent rename the parent of a mount point.
    code, output = test.inside('victim', f'cd ~ && mv Agents Old && ln -s {victim} Agents')
    assert code == 0 and link.is_symlink(), output
    test.stop('victim')
    try:
        test.start('victim')
        raise AssertionError('Started through a planted link')
    except RuntimeError as error:
        assert 'put something in the way' in str(error), error
    assert [p.name for p in victim.iterdir()] == ['file']
    link.unlink()
    test.start('victim')
    assert test.inside('victim', 'true')[0] == 0


def refusals(test):
    refused(test.agent('start', 'victim', '--detach', check=False), 'is sandboxed')
    refused(test.agent('desktop', 'victim', '--detach', check=False), 'is sandboxed')
    refused(test.agent('start', '../x', '--sandbox', check=False), 'Choose a name')
    refused(test.agent('start', 'other2', '--sandbox', '--read', test.home / '.ssh', check=False), 'Cannot share')
    refused(test.agent('start', 'other2', '--sandbox', '--write', '/etc', check=False), 'Cannot share')
    refused(test.agent('start', 'victim', '--sandbox', '--network', 'full', check=False), 'exists')
    assert not test.store('other2').exists()
    code, output = test.inside('victim', 'agent-sandbox show victim; agent-start x --sandbox')
    assert code and 'Not available inside' in output, output


def damaged(test):
    """When a part is missing or altered, nothing may start."""
    policy = test.store('victim') / 'policy.json'
    original = policy.read_text()
    test.stop('victim')
    for change in (original.replace('"version": 1', '"version": 2'), original[:-5],
                   original.replace('"read": []', f'"read": ["{test.home}/.ssh"]')):
        assert change != original
        policy.write_text(change)
        try:
            test.start('victim')
        except (RuntimeError, AssertionError):
            continue
        raise AssertionError(change)
    policy.write_text(original)
    test.start('victim')


def main():
    held = []
    with fixture() as test:
        try:
            leaked = os.memfd_create('leak', 0)
            config = decoys(test, held)
            os.write(leaked, config['canary'].encode())
            os.set_inheritable(leaked, True)
            test.start('victim', pass_fds=(leaked,))
            assert 'no hosts' in test.agent('sandbox', 'show', 'victim').stdout.decode()
            attacks = outside(test, config, leaked)
            inside(test, 'victim', config, attacks)
            for mode, expected in (('offline', []), ('full', ['network_route'])):
                test.start(mode, '--network', mode, kind='desktop', pass_fds=(leaked,))
                inside(test, mode, config, attacks, expected)
                test.stop(mode)
            print(f'{len(attacks)} attacks work outside and fail inside with every kind of network.')
            interrupt(test)
            terminal(test)
            refusals(test)
            planted_links(test)
            damaged(test)
        finally:
            for item in held:
                if isinstance(item, subprocess.Popen):
                    item.kill()
                    item.wait()
                else:
                    item.close()


main()
print('Escape tests passed.')
sys.stdout.flush()
