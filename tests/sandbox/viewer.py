"""What a hostile workspace can do to the person's desktop through agent-view. The attacks
run at the same time, each against a viewer on a private display of its own."""
from concurrent.futures import ThreadPoolExecutor
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import time

from fixture import STAGE, fixture, private_display, wait_for
from hostile_vnc import ATTACKS

HERE = Path(__file__).resolve().parent
# These never get as far as a picture.
EARLY = {'password', 'login', 'old_password', 'refusal'}


def children(pid):
    for child in Path(f'/proc/{pid}/task/{pid}/children').read_text().split():
        yield child
        yield from children(child)


class Desktop:
    """A display that stands in for the person's own."""
    def __init__(self, env):
        self.server, display = private_display('1000x600', env)
        self.env = {**env, 'DISPLAY': display}
        self.stuck = False
        self.windows = subprocess.Popen(['openbox', '--sm-disable'], env=self.env,
                                        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    def run(self, *args):
        try:
            return subprocess.run(args, env=self.env, capture_output=True, text=True, timeout=3).stdout
        except subprocess.TimeoutExpired:
            self.stuck = True
            return ''

    def watch(self, name):
        """Opens the viewer and notes everything that reaches the person within a few seconds."""
        view = subprocess.Popen([STAGE / 'bin/agent-view', name], env=self.env, stdout=subprocess.PIPE,
                                stderr=subprocess.STDOUT)
        titles, memory, crashes, end = set(), 0, False, time.monotonic() + 7
        while time.monotonic() < end and view.poll() is None:
            for window in self.run('xdotool', 'search', '--onlyvisible', '--name', '.').split():
                titles.add(self.run('xdotool', 'getwindowname', window).strip())
                self.run('xdotool', 'windowfocus', window)
            try:
                for child in children(view.pid):
                    status = Path(f'/proc/{child}/status').read_text()
                    if 'xtigervncviewer' in Path(f'/proc/{child}/cmdline').read_text():
                        memory = max(memory, int(status.split('VmHWM:')[1].split()[0]) >> 10)
                    # The program itself, and not one that is about to start it.
                    if Path(f'/proc/{child}/comm').read_text().strip() == 'xtigervncviewer':
                        limits = Path(f'/proc/{child}/limits').read_text()
                        crashes |= not re.search(r'Max core file size +1 +1 ', limits)
            except (OSError, IndexError):
                pass
            time.sleep(0.1)
        copied = subprocess.run([sys.executable, HERE / 'clipboard.py'], env=self.env, check=True,
                                capture_output=True, text=True, timeout=30).stdout.strip()
        still = view.poll() is None
        if still:
            for child in children(view.pid):
                os.kill(int(child), 15)
        output = view.communicate(timeout=10)[0]
        titles.discard('')
        return dict(titles=titles, memory=memory, crashes=crashes, copied=copied, open=still, output=output,
                    stuck=self.stuck)

    def close(self):
        self.windows.kill()
        self.server.kill()
        self.windows.wait()
        self.server.wait()


def problems(name, seen):
    """Everything in `seen` that the workspace may not do."""
    if seen['titles'] - {'Agent - TigerVNC'}:
        yield f'a dialog: {seen["titles"]}'
    if name in EARLY and seen['open']:
        yield 'the viewer stayed open'
    if seen['copied']:
        yield f'the clipboard: {seen["copied"]}'
    if b'\x1b' in seen['output'] or b'expired' in seen['output']:
        yield f'text in the terminal: {seen["output"]}'
    if seen['memory'] > 700:
        yield f'{seen["memory"]} MiB of memory'
    if seen['crashes']:
        yield 'a crash handler outside'
    if seen['stuck']:
        yield 'a display that stopped answering'
    if name not in EARLY and not seen['titles']:
        yield 'nothing, because its window never opened'


def main():
    with fixture() as test:
        # Without a sandbox, agent-view reads the screen's name from the workspace's tmux server.
        fake = test.top / 'plain'
        (fake / 'xvfb-run.x').mkdir(parents=True)
        (fake / 'xvfb-run.x/Xauthority').touch()
        shutil.copy(HERE / 'hostile_vnc.py', fake / 'X0tigervnc')
        (fake / 'X0tigervnc').write_text('#!/usr/bin/python3\n' + (HERE / 'hostile_vnc.py').read_text())
        (fake / 'X0tigervnc').chmod(0o755)
        test.tmux('plain', '-f', '/dev/null', 'new-session', '-d', 'sleep 100')
        test.tmux('plain', 'set-environment', '-g', 'A5OS_SCREEN', f'plain:99:{fake}/xvfb-run.x/Xauthority')

        test.start('evil', '--network', 'offline', kind='desktop')
        home = test.store('evil') / 'home'
        shutil.copy(HERE / 'hostile_vnc.py', home)
        test.inside('evil', f'setsid --fork python3 ~/hostile_vnc.py {" ".join(ATTACKS)} > ~/served 2>&1 < /dev/null')
        desktops = [Desktop(test.env) for _ in range(2 * len(ATTACKS))]
        try:
            wait_for(lambda: all('window id' in d.run('xprop', '-root', '_NET_SUPPORTING_WM_CHECK') for d in desktops),
                     'No window manager')
            with ThreadPoolExecutor(len(desktops)) as pool:
                plain, sandboxed = {}, []
                for desktop, name in zip(desktops, ATTACKS):
                    desktop.env.update(ATTACK=name, PATH=f'{fake}:{desktop.env["PATH"]}')
                    plain[name] = pool.submit(desktop.watch, 'plain')
                for desktop in desktops[len(ATTACKS):]:
                    # One after the other, so that each viewer is known to meet the next attack.
                    served = (home / 'served').read_text().count('serves')
                    sandboxed.append(pool.submit(desktop.watch, 'evil'))
                    wait_for(lambda served=served: (home / 'served').read_text().count('serves') > served, 'Not attacked')
        finally:
            for desktop in desktops:
                desktop.close()
            test.tmux('plain', 'kill-server')
        names = [line.split()[1] for line in (home / 'served').read_text().splitlines() if line.startswith('serves')]
        assert sorted(names) == sorted(ATTACKS), names
        found = [f'{place}, {name}: {problem}'
                 for place, results in (('sandboxed', dict(zip(names, sandboxed))), ('not sandboxed', plain))
                 for name, result in results.items() for problem in problems(name, result.result())]
        assert not found, 'The workspace reached the person with\n  ' + '\n  '.join(found)
    print(f'{len(ATTACKS)} attacks through the viewer reach neither dialogs, clipboard, terminal nor memory.')


main()
