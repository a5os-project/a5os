"""The browser beside the sandbox. Set A5OS_LIVE_NETWORK=1 to add a real Playwright run,
which downloads the pinned package through the workspace's own proxy."""
import configparser
import errno
import json
import os
from pathlib import Path
import shutil
import socket
import subprocess
import sys
import threading
import time

from fixture import fixture, wait_for

HERE = Path(__file__).resolve().parent
PAGE = '<title>Demo</title><body style="background:#ff0000">Workspace page</body>'


def processes(text):
    found = []
    for path in Path('/proc').glob('[0-9]*/cmdline'):
        try:
            if text.encode() in path.read_bytes():
                found.append(int(path.parent.name))
        except OSError:
            pass
    return found


def scopes():
    """Flatpak starts parts of the browser in scopes of their own."""
    units = subprocess.run(['systemctl', '--user', 'list-units', '--plain', '--no-legend',
                            'app-flatpak-org.chromium.Chromium-*.scope'], capture_output=True, text=True)
    return {u for u in units.stdout.split() if u.endswith('.scope')}


def ask(test, *urls, hold=False):
    """Opens pages from inside. With `hold`, the browser stays open afterwards."""
    end = '< <(sleep 60) &' if hold else '< /dev/null'
    code, output = test.inside('web', f'rm -f ~/pages; python3 ~/devtools.py {" ".join(urls)} > ~/pages {end}')
    pages = test.store('web') / 'home/pages'
    wait_for(lambda: pages.exists() and pages.read_text().endswith('}\n'), output, 45)
    return json.loads(pages.read_text())


def reach(test, canary):
    """What the running browser may use, and what a shell with its options can reach."""
    top = next(test.run.glob('a5os-browser-*/[0-9]*'))
    for path in top.glob('run/.flatpak/*/info'):
        info = configparser.ConfigParser(strict=False, interpolation=None)
        info.read_string(path.read_text())
        context = {k: v for k, v in info['Context'].items() if v.strip(';')} if 'Context' in info else {}
        # Parts that Chromium's own sandbox starts have even less.
        assert set(context) <= {'filesystems'} and 'home' not in context.get('filesystems', ''), context
        if '--command' not in info['Instance'].get('extra-args', '') and context:
            options = [o for o in info['Instance']['extra-args'].split(';') if not o.startswith('--usb')]
    env = dict(HOME=str(top / 'disk/home'), XDG_RUNTIME_DIR=str(top / 'run'), PATH='/usr/bin:/bin',
               DBUS_SESSION_BUS_ADDRESS=f'unix:path={top}/run/bus',
               DBUS_SYSTEM_BUS_ADDRESS=f'unix:path={top}/run/bus')
    options = ['run', '--system', '--no-a11y-bus', '--no-documents-portal', *filter(None, options)]
    script = f'''
        names() {{ gdbus call --session --dest org.freedesktop.DBus --object-path / --method org.freedesktop.DBus.$1; }}
        names ListNames; names ListActivatableNames
        DBUS_SESSION_BUS_ADDRESS=unix:path=/run/dbus/system_bus_socket names ListNames
        cat {test.home}/.var/app/org.chromium.Chromium/config/chromium/canary {test.home}/{canary}
        flatpak-spawn cat {test.home}/.var/app/org.chromium.Chromium/config/chromium/canary
        flatpak-spawn --host cat {test.home}/{canary}; echo "host $?"
        echo "devices $(cat /proc/net/dev | tail -n +3 | cut -d: -f1 | xargs)"
        echo "spawned $(flatpak-spawn sh -c 'tail -n +3 /proc/net/dev' | cut -d: -f1 | xargs)"
        ls /dev/dri /dev/kvm /dev/fuse /tmp/.X11-unix'''
    result = subprocess.run(['flatpak', *options, '--command=bash', 'org.chromium.Chromium//stable', '-c', script],
                            env=env, capture_output=True, text=True, timeout=30)
    output = result.stdout
    names = [n for n in output.replace("'", ' ').replace(',', ' ').split() if n.startswith('org.')]
    print('Bus names the browser can reach:', sorted(set(names)))
    assert set(names) <= {'org.freedesktop.DBus', 'org.freedesktop.portal.Flatpak'}, output
    assert 'canary' not in output and 'host 0' not in output, output
    assert 'devices lo\nspawned lo\n' in output and 'dri' not in output, output + result.stderr


def mounts(test):
    return [line.split()[1] for line in open('/proc/self/mounts') if str(test.run) in line]


def disk(test):
    """Fills every place that a page's downloads can go to, as a hostile program would."""
    # Another workspace has a browser open all the time. Its disk has the same name.
    test.start('beside', '--network', 'offline')
    beside = test.store('beside') / 'home'
    shutil.copy(HERE / 'devtools.py', beside)
    (beside / 'hold.py').write_text("""
import time
from devtools import Browser
browser = Browser()
print(browser.call('Browser.getVersion')['product'], flush=True)
time.sleep(100)
""")
    test.inside('beside', 'python3 ~/hold.py > ~/held 2>&1 < /dev/null &')
    held = beside / 'held'
    wait_for(lambda: held.exists() and 'Chrome' in held.read_text(), 'No browser beside', 30)
    others = set(test.run.glob('a5os-browser-*/[0-9]*'))
    assert len(others) == 1, others
    test.start('fill', '--network', 'offline')
    private = test.store('fill') / 'home'
    shutil.copy(HERE / 'devtools.py', private)
    places = {'/var/data/fill': 'home/.var/app/org.chromium.Chromium/data/fill', '/tmp/fill': 'tmp/fill',
              '/run/flatpak/app/org.chromium.Chromium/fill': 'app/fill'}
    (private / 'fill.py').write_text(f'''
import json, sys, time
from devtools import Browser
browser = Browser()
script = """(async () => {{ const a = document.createElement('a'); a.download = 'file';
    a.href = URL.createObjectURL(new Blob([new Uint8Array(8 << 20)])); a.click();
    await new Promise(done => setTimeout(done, 1500)); return 'done' }})()"""
for place in {list(places)}:
    browser.call('Browser.setDownloadBehavior', behavior='allow', downloadPath=place)
    target = browser.call('Target.createTarget', url='about:blank')['targetId']
    session = browser.call('Target.attachToTarget', targetId=target, flatten=True)['sessionId']
    print(browser.call('Runtime.evaluate', session, expression=script, awaitPromise=True, userGesture=True))
print('ready', flush=True)
time.sleep(60)
''')

    def fill():
        test.inside('fill', 'python3 ~/fill.py > ~/filled 2>&1 < /dev/null &')
        log = private / 'filled'
        wait_for(lambda: 'ready' in log.read_text() or 'Error' in log.read_text(), 'No downloads', 40)
        assert 'ready' in log.read_text(), log.read_text()
        top, = set(test.run.glob('a5os-browser-*/[0-9]*')) - others
        return top

    top = fill()
    used = int(subprocess.run(['du', '-xsk', top], capture_output=True, text=True).stdout.split()[0])
    assert used < 1024, f'The browser put {used} KiB into the runtime folder'
    for place, inside in places.items():
        files = list((top / 'disk' / inside).iterdir())
        assert sum(f.stat().st_size for f in files) == 8 << 20, (place, files)
    # The file system itself is the limit, whoever writes to it.
    size = os.statvfs(top / 'disk')
    assert 900 << 20 < size.f_blocks * size.f_frsize <= 1 << 30, size
    try:
        with open(top / 'disk/home/more', 'wb') as more:
            for step in range(32):
                os.posix_fallocate(more.fileno(), step << 26, 1 << 26)
        raise AssertionError('No limit')
    except OSError as error:
        assert error.errno == errno.ENOSPC, error
    known = {'home', 'tree', 'cache', 'policy.json', 'policy.lock', 'network.log', 'registered'}
    left = {p.name for p in private.parent.iterdir()} - known
    assert not left, f'The disk has a name: {left}'
    test.stop('fill')
    assert not top.exists() and len(mounts(test)) == 1, mounts(test)

    # After a crash, both systemd's cleanup and the next start remove everything.
    for clean in (lambda: test.agent('sandbox', 'sweep', 'fill'), lambda: test.start('fill')):
        if 'fill' not in test.servers:
            test.start('fill')
        top = fill()
        test.kill('fill')
        assert len(mounts(test)) == 2
        clean()
        assert not top.exists() and len(mounts(test)) == 1, mounts(test)
    test.stop('fill')
    test.stop('beside')


def main():
    if subprocess.run(['flatpak', 'info', '--system', 'org.chromium.Chromium', 'stable'],
                      capture_output=True).returncode:
        print('Skipped the browser: the Chromium Flatpak is not installed.')
        return
    if not Path('/usr/bin/fuse2fs').exists():
        print('Skipped the browser: fuse2fs is not installed.')
        return
    with fixture() as test:
        disk(test)
    with fixture() as test, socket.create_server(('127.0.0.1', 0)) as decoy:
        hits = []

        def answer():
            while True:
                try:
                    client, _ = decoy.accept()
                except OSError:
                    return
                hits.append(1)
                client.close()
        threading.Thread(target=answer, daemon=True).start()
        port = decoy.getsockname()[1]
        socket.create_connection(('127.0.0.1', port)).close()
        wait_for(lambda: hits, 'The decoy does not answer')
        canary = 'canary-' + os.urandom(6).hex()
        profile = test.home / '.var/app/org.chromium.Chromium/config/chromium'
        profile.mkdir(parents=True)
        (profile / 'canary').write_text(canary)
        (test.home / canary).write_text(canary)

        test.start('web')
        before = scopes()
        private = test.store('web') / 'home'
        shutil.copy(HERE / 'devtools.py', private)
        (private / 'site').mkdir()
        (private / 'site/index.html').write_text(PAGE)
        code, output = test.inside('web', '''cd ~/site; setsid --fork python3 -m http.server 3000 --bind 127.0.0.1 \\
            >/dev/null 2>&1; sleep 1; agent-browser http://127.0.0.1:3000/''')
        assert code == 0, output
        wait_for(lambda: scopes() <= before, 'A finished browser left something running')
        shot = private / Path(output.split()[-1]).relative_to(test.home)
        pixel = subprocess.run(['magick', shot, '-format', '%wx%h %[hex:p{800,500}]', 'info:'],
                               capture_output=True, text=True, check=True).stdout
        assert pixel.startswith('1600x') and pixel.lower().endswith('ff0000'), pixel

        home = f'file://{test.home}'
        urls = ['http://localhost:3000/', f'http://127.0.0.1:{port}/', f'http://decoy.localhost:{port}/',
                f'http://[::1]:{port}/', 'https://blocked.invalid/', 'http://192.168.1.1/', 'https://1.1.1.1/',
                f'{home}/{canary}', f'{home}/.var/app/org.chromium.Chromium/config/chromium/canary',
                'file:///run/user/', 'chrome://sandbox/']
        pages = ask(test, *urls, hold=True)
        assert pages[urls[0]] == 'Workspace page', pages
        assert 'You are adequately sandboxed' in pages[urls[-1]], pages[urls[-1]]
        for url in urls[1:9]:
            assert 'ERR_' in str(pages[url]), (url, pages[url])
        assert canary not in json.dumps(list(pages.values())) and len(hits) == 1, (pages, hits)
        assert 'blocked.invalid' in test.agent('sandbox', 'show', 'web').stdout.decode()
        reach(test, canary)
        assert not processes('--no-sandbox\0--user-data-dir=/tmp/profile')

        if os.environ.get('A5OS_LIVE_NETWORK'):
            test.agent('sandbox', 'allow', 'web', 'packages')
            (private / 'check.py').write_text(
                "def test(page):\n    page.goto('http://127.0.0.1:3000/')\n"
                "    assert page.title() == 'Demo'\n    print('Playwright saw', page.inner_text('body'))\n")
            code, output = test.inside('web', 'agent-playwright ~/check.py', seconds=90)
            assert code == 0 and 'Playwright saw Workspace page' in output, output
            print('Playwright works through the proxy and the DevTools pipe.')

        folders = list(test.run.glob('a5os-browser-*/*/run/.flatpak/[0-9]*'))
        own = {f'app-flatpak-org.chromium.Chromium-{f.name}.scope' for f in folders}
        own &= scopes()
        assert own
        test.stop('web')
        wait_for(lambda: not own & scopes(), 'The browser outlived its workspace')
        # With a full network, the browser reaches what programs inside reach.
        test.start('open', '--network', 'full')
        shutil.copy(HERE / 'devtools.py', test.store('open') / 'home')
        urls = [f'http://127.0.0.1:{port}/', f'http://decoy.localhost:{port}/', f'http://0.0.0.0:{port}/']
        if os.environ.get('A5OS_LIVE_NETWORK'):
            urls.append('https://example.com/')
        code, output = test.inside('open', f'python3 ~/devtools.py {" ".join(urls)} < /dev/null')
        assert code == 0 and output.count('ERR_') == 3 and len(hits) == 1, output
        assert 'documentation examples' in output or len(urls) == 3, output
        test.stop('open')
        for delay in (0.3, 0.8, 1.2):
            test.start('web')
            test.inside('web', 'python3 ~/devtools.py http://127.0.0.1:1/ > /dev/null < <(sleep 60) &')
            time.sleep(delay)
            test.stop('web')
            wait_for(lambda: scopes() <= before and not processes(str(test.run)), 'Left something behind')
    print('The browser sees the workspace and nothing else, and its disk has a limit.')


main()
sys.stdout.flush()
