"""Two private desktops, driven from the host, from inside and through the viewer."""
import base64
import json
import os
from pathlib import Path
import subprocess

from fixture import fixture, private_display, refused, wait_for


def screen(test, name, *args, **options):
    return test.agent('screen', name, *args, **options).stdout.decode()


def pointer(test, name):
    """Where the pointer is on a private desktop, reported by a program inside."""
    result = test.store(name) / 'home/position'
    result.unlink(missing_ok=True)
    screen(test, name, 'launch', 'bash', '-c', 'xdotool getmouselocation > ~/p; mv ~/p ~/position')
    wait_for(result.exists, 'No position')
    return result.read_text().split()[:2]


def isolation(test):
    effect = test.top / 'effect'
    for name in ('left', 'right'):
        assert '1920 1080' in screen(test, name, 'info')
        screen(test, name, 'launch', 'xmessage', '-title', f'Only {name}', 'Private')
        wait_for(lambda name=name: f'Only {name}' in screen(test, name, 'windows'), 'No window')
    shown = screen(test, 'left', 'windows')
    assert 'Only right' not in shown and '\x1b' not in shown, repr(shown)
    screen(test, 'left', 'launch', 'bash', '-c', f'touch {effect}; echo "$A5OS_SANDBOX" > ~/ran')
    ran = test.store('left') / 'home/ran'
    wait_for(lambda: ran.exists() and ran.read_text() == 'left\n', 'Launch did not run inside')
    assert not effect.exists()
    path = Path(screen(test, 'left', 'screenshot').strip())
    assert path.parent == test.home / 'Agents/screenshots' and path.stat().st_mode & 0o777 == 0o600
    size = subprocess.run(['magick', 'identify', '-format', '%wx%h', path], capture_output=True, check=True)
    assert size.stdout == b'1920x1080'
    for bad in (('open', 'file:///etc/passwd'), ('open', 'http://localhost/'), ('click', '1', '-1'), ('unknown',)):
        assert test.agent('screen', 'left', *bad, check=False).returncode

    # The agent can replace the tools inside, and their output still cannot do harm.
    tools = test.store('left') / 'home/.local/bin'
    tools.mkdir(parents=True)
    for tool, text in (('xprop', 'printf "\\033]52;c;AAAA\\007 0x1"'), ('xdotool', 'printf "\\033]0;planted\\007"'),
                       ('magick', 'echo not a picture')):
        (tools / tool).write_text(f'#!/bin/sh\n{text}\n')
        (tools / tool).chmod(0o755)
    assert '\x1b' not in screen(test, 'left', 'windows') + screen(test, 'left', 'info')
    refused(test.agent('screen', 'left', 'screenshot', check=False), 'capture failed')
    for tool in tools.iterdir():
        tool.unlink()


def from_inside(test):
    code, output = test.inside('left', '''agent-job echo direct; agent-stop left; agent-start other
        gdbus call --session --dest org.a11y.Bus --object-path /org/a11y/bus --method org.a11y.Bus.GetAddress
        xdpyinfo | grep -c dimensions; ls /tmp/.X11-unix; agent-screen left windows''')
    assert output.startswith('direct\n') and output.count('Not available inside') == 2, output
    assert 'unix:path=/run/user/' in output and '\nX0\n' in output and 'Only left' in output, output

    calls = [('initialize', dict(protocolVersion='2025-06-18')), ('tools/call', dict(name='windows', arguments={})),
             ('tools/call', dict(name='screenshot', arguments={}))]
    lines = [json.dumps(dict(jsonrpc='2.0', id=i, method=m, params=p)) for i, (m, p) in enumerate(calls)]
    for name in ('left', 'right'):
        (test.store(name) / 'home/calls').write_text('\n'.join(lines) + '\n')
        code, output = test.inside(name, 'agent-mcp < ~/calls > ~/replies')
        assert code == 0, output
        replies = [json.loads(line)['result'] for line in (test.store(name) / 'home/replies').open()]
        text = replies[1]['content'][0]['text']
        assert f'Only {name}' in text and text.count('Only') == 1, replies[1]
        assert base64.b64decode(replies[2]['content'][0]['data']).startswith(b'\x89PNG')


def viewer(test):
    """Runs the viewer on a second private display that stands in for the login one."""
    display, test.env['DISPLAY'] = private_display('1920x1080', test.env)
    locked = 'flock -sn /run/a5os/control true && echo free || echo held'

    def xdotool(*args):
        return subprocess.run(['xdotool', *args], env=test.env, check=True, capture_output=True, text=True).stdout

    def open_view(*flags):
        view = subprocess.Popen([os.path.join(os.environ['A5OS_STAGE'], 'bin/agent-view'), 'left', *flags],
                                env=test.env, stderr=subprocess.PIPE, text=True)
        window = xdotool('search', '--sync', '--onlyvisible', '--name', 'A5OS .*left.*TigerVNC').split()[0]
        xdotool('windowfocus', window)
        xdotool('mousemove', '--window', window, '10', '10')
        return view, window

    try:
        for flags in ((), ('--control',)):
            screen(test, 'left', 'move', '100', '200')
            wait_for(lambda: pointer(test, 'left') == ['x:100', 'y:200'], 'The pointer did not move')
            view, window = open_view(*flags)
            xdotool('mousemove', '700', '500', 'click', '1')
            move = test.agent('screen', 'left', 'move', '300', '300', check=False)
            if flags:
                wait_for(lambda: pointer(test, 'left') != ['x:100', 'y:200'], 'No control')
                refused(move, 'A person is controlling')
                assert pointer(test, 'left') != ['x:300', 'y:300']
            else:
                assert move.returncode == 0 and pointer(test, 'left') == ['x:300', 'y:300'], 'A watcher took over'
            assert test.inside('left', locked)[1] == ('held\n' if flags else 'free\n')
            xdotool('windowclose', window)
            view.wait(timeout=10)
        # An agent that keeps the lock cannot keep the person out.
        test.inside('left', 'setsid --fork flock -s /run/a5os/control sleep 60')
        view, window = open_view('--control')
        xdotool('windowclose', window)
        assert 'did not pause' in view.communicate(timeout=10)[1]
        assert not list(test.run.glob('*/view-*')), 'The viewer left its socket behind'
    finally:
        display.kill()
        display.wait()


def main():
    with fixture() as test:
        test.start('left', '--network', 'offline', kind='desktop')
        test.start('right', kind='desktop')
        isolation(test)
        from_inside(test)
        viewer(test)
        test.start('plain', '--network', 'offline')
        refused(test.agent('screen', 'plain', 'info', check=False), 'has no desktop')
        test.stop('right')
        refused(test.agent('screen', 'right', 'info', check=False), 'not running')
    print('Private desktops stay apart and open in the viewer.')


main()
