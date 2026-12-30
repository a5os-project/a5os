"""Exercise the local MCP bridge with real temporary systemd workspaces.

The checks run side by side. Name some of them to run only those. "browser"
needs the system Chromium Flatpak and "apps" the installed A5OS apps, so those
two run only by name.
"""
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import base64
import fcntl
import json
import os
import re
import select
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import traceback

ROOT = Path(__file__).resolve().parents[1]
PORTAL = ['gdbus', 'call', '--session', '--dest', 'org.freedesktop.portal.Documents',
          '--object-path', '/org/freedesktop/portal/documents',
          '--method', 'org.freedesktop.portal.Documents.GetMountPoint']
FIXTURE = 'org.a5os.AgentFixture.desktop'


def until(check, message, seconds=10):
    deadline = time.monotonic() + seconds
    while not (result := check()):
        assert time.monotonic() < deadline, message
        time.sleep(0.1)
    return result


class Client:
    """One MCP connection, with a private desktop after the first tool call."""

    def __init__(self, process):
        self.process, self.last = process, 0

    def send(self, method, **params):
        self.last += 1
        self.notify(method, id=self.last, **params)
        return self.last

    def notify(self, method, id=None, **params):
        data = dict(jsonrpc='2.0', method=method, params=params)
        if id is not None:
            data['id'] = id
        print(json.dumps(data), file=self.process.stdin, flush=True)

    def reply(self, number):
        answer = json.loads(self.process.stdout.readline())
        assert answer['id'] == number, answer
        return answer['result']

    def request(self, method, **params):
        return self.reply(self.send(method, **params))

    def call(self, tool, **args):
        return self.request('tools/call', name=tool, arguments=args)

    def __call__(self, tool, **args):
        """The text of a call that must work."""
        result = self.call(tool, **args)
        assert not result.get('isError'), (tool, args, result)
        return result['content'][0].get('text')

    def fails(self, tool, *parts, **args):
        """The text of a call that must fail and explain itself."""
        result = self.call(tool, **args)
        text = result['content'][0].get('text')
        assert result.get('isError'), (tool, args, text)
        for part in parts:
            assert part in text, (tool, args, part, text)
        return text

    def ref(self, name, role):
        line = self('ui_find', name=name, role=role, exact=True).splitlines()[0]
        return line.split()[0]


@contextmanager
def client(commands):
    with subprocess.Popen([commands / 'agent-mcp'], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          text=True) as process:
        one = Client(process)
        try:
            assert 'tools' in one.request('initialize', protocolVersion='2025-06-18')['capabilities']
            yield one
        finally:
            process.stdin.close()
            process.wait(timeout=15)


def runtime(name):
    """The private runtime directory of one workspace, read from systemd."""
    unit = subprocess.check_output(['systemctl', '--user', 'show', f'a5os-agent-{name}.service',
                                    '-p', 'RuntimeDirectory', '--value'], text=True).strip()
    assert unit.startswith('a5os-agent-'), unit
    return Path(os.environ['XDG_RUNTIME_DIR'], unit)


def isolation(commands):
    """Two clients never share a desktop, and nothing outlives them."""
    with client(commands) as one, client(commands) as two:
        tools = {tool['name'] for tool in one.request('tools/list')['tools']}
        assert {'screen_info', 'ui_tree', 'capture'} <= tools and len(tools) == 17, tools
        first, second = one('screen_info'), two('screen_info')
        assert first.split()[3] != second.split()[3]
        name = first.split()[2]
        subprocess.run([commands / 'agent-screen', name, 'launch', 'xmessage', '-title', 'MCP fixture',
                        'Private window'], check=True, stdout=subprocess.DEVNULL)
        assert 'MCP fixture' in one('wait_for', window='MCP fixture')
        assert 'MCP fixture' not in two('windows')
        # xmessage knows nothing about accessibility.
        assert 'window "MCP fixture" has no accessible content. Use capture.' in one('ui_tree')
        two.fails('ui_tree', 'No matching window')
        one('move', x=100, y=100)
        one('click', x=5, y=5)
        image = base64.b64decode(one.call('screenshot')['content'][0]['data'], validate=True)
        assert image.startswith(b'\x89PNG\r\n\x1a\n')
        private = runtime(name)
        subprocess.run([commands / 'agent-screen', name, 'launch', *PORTAL], check=True, stdout=subprocess.DEVNULL)
        until((private / 'doc').is_mount, 'The document portal is not private')
    for desktop in (first, second):
        result = subprocess.run([commands / 'agent-screen', desktop.split()[2], 'info'], capture_output=True)
        assert result.returncode != 0, 'Workspace survived MCP disconnect'
    until(lambda: not private.exists(), 'The runtime directory or a mount survived')


def controls(commands):
    """Find, press and fill controls by name, and refuse anything unclear."""
    with client(commands) as one, client(commands) as two:
        opened = one('launch_app', app=FIXTURE)
        assert re.fullmatch(r'Opened e\d+ window "Fixture".*', opened), opened
        tree = one('ui_tree')
        for line in ('button "Save"', 'button "Off" (disabled)', 'text box "Title"', ' = "hello"',
                     'password text "Password" (hidden)', 'text box "Code" (hidden)', 'list item "Beta"'):
            assert line in tree, (line, tree)
        assert 's3cret' not in tree and '•' not in tree and 'clipboard' not in tree, tree
        assert len(one('ui_tree', interactive=True)) < len(tree)
        short = one('ui_tree', max_lines=5).splitlines()
        assert len(short) <= 5 and '… ' in short[-1], short
        two.fails('ui_tree', 'No matching window')

        # A press reports its effect. The old button is gone afterwards.
        save = one.ref('Save', 'button')
        assert one.ref('Save', 'button') == save
        assert 'label "Saved 1"' in one('ui_press', ref=save)
        one.fails('ui_press', f'{save} no longer exists', ref=save)
        assert 'label "Saved 2"' in one('ui_press', name='Save')
        rename = one.ref('Rename', 'button')
        one('ui_press', ref=rename)
        one.fails('ui_press', f'{rename} was button "Rename" and is now button "Renamed"', ref=rename)

        # Nothing is pressed when the target is unclear.
        one.fails('ui_press', 'is disabled', name='Off')
        one.fails('ui_press', '2 controls are named "Twin"', 'e', name='Twin')
        one.fails('ui_press', 'No control is named exactly "save"', 'button "Save"', name='save')
        one.fails('ui_press', 'Missing ref or name', role='button')
        one.fails('ui_press', 'e9999 is not known', ref='e9999')
        one.fails('ui_find', 'Missing name or role')
        assert 'label "Saved 2"' in one('ui_find', name='saved')

        # GTK gives these no press action and reports their positions wrongly.
        assert 'label "Opened Beta"' in one('ui_press', name='Beta')
        assert 'label "Opened Gamma"' in one('ui_press', name='Gamma')
        assert 'label "Opened Alpha"' in one('ui_press', name='Alpha')
        assert 'check box "Remember" (focused, checked)' in one('ui_press', name='Remember')
        one('wait_for', name='Remember', state='checked')
        assert 'Medium' in one('ui_press', name='Small', role='combo box')
        assert 'label "Size 1"' in one('ui_press', name='Medium', role='list item')
        assert 'Archive' in one('ui_press', name='More')
        assert 'label "Archived"' in one('ui_press', name='Archive')

        # Fields take text without submitting it. Hidden ones stay with the person.
        assert '= "two \\"words\\""' in one('ui_set_text', name='Title', text='two "words"')
        assert 'Submitted' not in one('ui_tree')
        one.fails('ui_set_text', 'now contains "abc" instead', name='Short', text='abcdef')
        for name in ('Password', 'Code'):
            error = one.fails('ui_set_text', 'agent-view mcp-', name=name, text='x')
            assert 's3cret' not in error
        one.fails('ui_set_text', 'No text field is named exactly "Save"', name='Save', text='x')
        one.fails('ui_set_text', 'not an editable', ref=one.ref('Save', 'button'), text='x')
        assert one('ui_set_text', name='Title', text='').endswith('= ""')

        # A person in control blocks everything that presses or types.
        name = one('screen_info').split()[2]
        with open(runtime(name) / 'control') as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            for tool, args in (('ui_press', dict(name='Save')), ('ui_set_text', dict(name='Title', text='x')),
                               ('click', dict(x=1, y=1)), ('key', dict(keys='a')), ('type_text', dict(text='a'))):
                one.fails(tool, 'A person is controlling this desktop', **args)
            assert 'Saved 2' not in one('ui_tree') and one.call('screenshot')['content'][0]['data']
        assert 'label "Saved 3"' in one('ui_press', name='Save')


def waiting(commands):
    """Waits end with an event, a timeout, a cancellation or the end of input."""
    with client(commands) as one:
        one('launch_app', app=FIXTURE)
        one('ui_press', name='Later')
        assert 'label "Arrived"' in one('wait_for', name='Arrived')
        one('wait_for', name='Ready', state='absent')
        started = time.monotonic()
        error = one.fails('wait_for', 'Timed out', 'label "Arrived"', name='arrive', timeout_ms=400)
        assert 0.4 <= time.monotonic() - started < 3, error
        one.fails('wait_for', 'Timed out', 'window "Fixture"', window='Other', timeout_ms=100)
        one.fails('wait_for', 'needs name or role', window='Fixture', state='checked')
        one('wait_for', name='Off', role='button', state='disabled')
        one('wait_for', window='Other', state='absent')

        # A cancelled wait ends at once and gets no answer.
        started = time.monotonic()
        wait = one.send('tools/call', name='wait_for', arguments=dict(name='Never', timeout_ms=30000))
        ping = one.send('ping')
        assert not select.select([one.process.stdout], [], [], 0.6)[0], 'The wait did not wait'
        one.notify('notifications/cancelled', requestId=wait)
        assert one.reply(ping) == {} and time.monotonic() - started < 5

        # Launchers that are missing, open a terminal or never show a window.
        one.fails('launch_app', 'not installed', app='org.a5os.Missing.desktop')
        one.fails('launch_app', 'opens a terminal', app='org.a5os.Terminal.desktop')
        one.fails('launch_app', 'exited without opening a window', app='org.a5os.Quits.desktop')
        one.fails('launch_app', 'opened no window within 300 ms', app='org.a5os.Silent.desktop', timeout_ms=300)

        # An app that hangs is named, and what it showed is not called closed.
        assert 'stopped responding' in one('ui_press', name='Hang')
        one.fails('ui_press', 'stopped responding', name='Save')
        until(lambda: 'Save' in one('ui_tree'), 'The app did not recover', 15)
        one.fails('ui_press', 'the press may have happened', name='Freeze')
        until(lambda: 'Save' in one('ui_tree'), 'The app did not recover', 15)
        assert 'Closed window "Fixture"' in one('ui_press', name='Leave')
        name = one('screen_info').split()[2]

        # Someone stops the desktop from outside.
        subprocess.run(['systemctl', '--user', 'stop', f'a5os-agent-{name}.service'], check=True)
        for tool in ('ui_tree', 'screenshot', 'windows'):
            one.fails(tool, f'The private desktop {name} was stopped')
    # The end of input stops a wait and the desktop.
    with client(commands) as one:
        name = one('screen_info').split()[2]
        one.send('tools/call', name='wait_for', arguments=dict(name='Never', timeout_ms=30000))
        started = time.monotonic()
    assert time.monotonic() - started < 10
    assert subprocess.run([commands / 'agent-screen', name, 'info'], capture_output=True).returncode


def pictures(commands):
    """Captures contain what was asked for, even where GTK reports it elsewhere."""
    with client(commands) as one, tempfile.TemporaryDirectory() as tmp:
        one('launch_app', app=FIXTURE)
        def shot(**args):
            image, text = one.call('capture', **args)['content']
            path = Path(tmp, 'shot.png')
            path.write_bytes(base64.b64decode(image['data'], validate=True))
            size = subprocess.check_output(['magick', 'identify', '-format', '%w %h', path], text=True)
            x, y = re.match(r'Origin (\d+),(\d+)\. ', text['text']).groups()
            return path, tuple(map(int, size.split())), (int(x), int(y)), text['text']
        _, size, origin, _ = shot(window='Fixture')
        assert size == (640, 800), size
        assert shot(x=10, y=20, width=30, height=40)[1:3] == ((30, 40), (10, 20))
        _, size, place, text = shot(ref=one.ref('Remember', 'check box'))
        assert 'rough positions' in text and size[0] <= 640 and size[1] < 800, (size, text)
        # The box is drawn 48 pixels further down and right than GTK says.
        one('click', x=place[0] + 48 + 8, y=place[1] + 48 + 12)
        one('wait_for', name='Remember', state='checked')
        one.fails('capture', 'Missing x')
        one.fails('capture', 'Missing height', x=1, y=1, width=5)
        one.fails('capture', '0 windows match', 'Fixture', window='Other')


PAGE = b"""<!doctype html><title>Order form</title><h1>Order</h1>
<form onsubmit="document.title='Submitted';return false">
<label>Name <input value="Ann"></label><label>Key <input type=password value="s3cret"></label>
<label><input type=checkbox> Terms</label><button>Send</button></form>
<button onclick="this.textContent='Done'">Save</button><canvas width=50 height=50></canvas>"""


def browser(commands):
    """Chromium pages work through the same tools."""
    class Page(BaseHTTPRequestHandler):
        def do_GET(self):
            self.send_response(200)
            self.send_header('Content-Type', 'text/html')
            self.end_headers()
            self.wfile.write(PAGE)

        def log_message(self, *_):
            pass

    server = ThreadingHTTPServer(('127.0.0.1', 0), Page)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    with client(commands) as one:
        one('open_url', url=f'http://127.0.0.1:{server.server_port}/')
        one('wait_for', name='Save', role='button', window='Order form', timeout_ms=15000)
        tree = one('ui_tree', window='Order form')
        for line in ('text box "Name" = "Ann"', 'password text "Key" (hidden)', 'check box "Terms"', 'heading "Order"'):
            assert line in tree, (line, tree)
        assert 's3cret' not in tree and '•' not in tree, tree
        save = one.ref('Save', 'button')
        assert 'button "Done"' in one('ui_press', ref=save)
        one.fails('ui_press', 'is now button "Done"', ref=save)
        one('ui_press', name='Terms')
        one('wait_for', name='Terms', state='checked')
        assert '= "Bo -- x"' in one('ui_set_text', name='Name', text='Bo -- x')
        one.fails('ui_set_text', 'without line breaks', name='Name', text='a\nb')
        one.fails('ui_set_text', 'hides its text', name='Key', text='x')
        assert 'Submitted' not in one('windows')
        image, text = one.call('capture', ref=one.ref('Send', 'button'))['content']
        assert 'rough' not in text['text'] and len(image['data']) < 20000
        one('ui_press', name='Send')
        one('wait_for', window='Submitted')
        name = one('screen_info').split()[2]
        group = runtime(name).name.removeprefix('a5os-agent-')
        profile = Path.home() / 'Agents/browsers' / group
        assert profile.is_dir()
    server.shutdown()
    until(lambda: not profile.exists(), 'The browser profile survived')


def apps(commands):
    """The example from the guide, and a Settings row without a press action."""
    with client(commands) as one, client(commands) as two:
        one('launch_app', app='org.a5os.Calculator.desktop')
        one('ui_set_text', name='Expression', text='7+5')
        one('ui_press', name='=', role='button')
        one('wait_for', name='12', window='Calculator')
        two('launch_app', app='org.a5os.Settings.desktop')
        two('ui_press', name='Dock', role='list item')
        two('wait_for', name='Position on Screen', role='combo box')


def main():
    target = Path(os.environ.get('CARGO_TARGET_DIR', ROOT / 'desktop/target'))
    with tempfile.TemporaryDirectory() as tmp:
        usr = Path(tmp) / 'usr'
        commands = usr / 'bin'
        commands.mkdir(parents=True)
        helper = usr / 'lib/a5os/agent-mcp'
        helper.parent.mkdir(parents=True)
        shutil.copy(target / 'release/a5os-agent-mcp', helper)
        shutil.copy(ROOT / 'packages/a5os-desktop/usr/bin/a5os-agent', commands)
        for action in ('mcp', 'screen'):
            (commands / f'agent-{action}').symlink_to('a5os-agent')
        launchers = usr / 'share/applications'
        launchers.mkdir(parents=True)
        fixture = f'/usr/bin/python3 -I {ROOT / "tests/agent-fixture.py"}'
        for name, body in (('AgentFixture', f'Exec={fixture}'), ('Quits', 'Exec=/usr/bin/true'),
                           ('Silent', 'Exec=/usr/bin/sleep 20'), ('Terminal', 'Exec=/usr/bin/true\nTerminal=true')):
            (launchers / f'org.a5os.{name}.desktop').write_text(
                f'[Desktop Entry]\nType=Application\nName={name}\n{body}\n')
        shutil.copytree(ROOT / 'packages/a5os-desktop/usr/lib/a5os', usr / 'lib/a5os', dirs_exist_ok=True)
        usual = ('isolation', 'controls', 'waiting', 'pictures')
        with ThreadPoolExecutor() as pool:
            checks = {check.__name__: pool.submit(check, commands)
                      for check in (isolation, controls, waiting, pictures, browser, apps)
                      if check.__name__ in (sys.argv[1:] or usual)}
        failed = {name: error for name, check in checks.items() if (error := check.exception())}
        for name, error in failed.items():
            print(f'{name}:', *traceback.format_exception(error)[-2:], file=sys.stderr)
        assert not failed, f'Failed: {", ".join(failed)}'
    print('Agent desktop tools passed:', ', '.join(checks))


if __name__ == '__main__':
    main()
