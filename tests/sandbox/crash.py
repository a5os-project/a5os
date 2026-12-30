"""A crash in a workspace never reaches the computer's crash handler, which would read and
keep its memory, and show a window as if an app of the person had closed.

This crashes programs for real, so it only runs in the disposable machine of tests/agents-vm.
"""
import json
import os
from pathlib import Path
import resource
import runpy
import shutil
import signal
import subprocess
import time

from fixture import STAGE, fixture, wait_for

HERE = Path(__file__).resolve().parent
CHROMIUM = 'org.chromium.Chromium.desktop'
# What a hostile program would do, with every way to change the limit first.
CRASH = '''
import ctypes, os, resource
libc = ctypes.CDLL(None)
for soft, hard in ((0, 1), (0, 0), (2, 2)):
    limit = (ctypes.c_uint64 * 2)(soft, hard)
    libc.syscall(160, resource.RLIMIT_CORE, limit)
    libc.syscall(302, 0, resource.RLIMIT_CORE, limit, None)
ctypes.string_at(0)
'''
BROWSER = '''
from devtools import Browser
for end in ('Browser.crash', 'Browser.crashGpuProcess', 'Browser.crash'):
    try:
        browser = Browser()
        browser.call('Browser.getVersion')
        print('crashes', flush=True)
        browser.call(end)
    except (AssertionError, OSError):
        pass
'''


def seen(helper):
    """Every crash that the handler has noted since the last call, and what gets a window."""
    entries = helper['records']()
    return entries, [c.app.get_id() for c in helper['crashes'](entries)]


def ordinary(limit):
    """A program outside any sandbox that crashes with this core limit."""
    program = subprocess.Popen(['/usr/bin/python3', '-I', '-c', 'import ctypes; ctypes.string_at(0)'],
                               stderr=subprocess.DEVNULL, preexec_fn=lambda: resource.setrlimit(resource.RLIMIT_CORE, limit))
    assert program.wait() == -signal.SIGSEGV
    return str(program.pid)


def check_limit(helper):
    """Why the limit is 1 and not 0: this kernel starts a handler behind a pipe for 0 as well."""
    everything = resource.RLIM_INFINITY
    pids = {'1': ordinary((1, 1)), '0': ordinary((0, 0)), 'none': ordinary((everything, everything))}
    noted = set()

    def arrived():
        noted.update(entry['PID'] for entry in seen(helper)[0])
        return {pids['0'], pids['none']} <= noted
    wait_for(arrived, f'Expected records of {pids}, not only {noted}', 20)
    time.sleep(2)
    arrived()
    assert pids['1'] not in noted, 'Limit 1 did not stop the crash handler'
    print('With core limit 1 this kernel starts no crash handler. With 0 or none it does.')


def check_inside(test, helper):
    test.start('evil', '--network', 'offline')
    home = test.store('evil') / 'home'
    shutil.copy(HERE / 'devtools.py', home)
    (home / 'crash.py').write_text(CRASH)
    (home / 'browser.py').write_text(BROWSER)
    code, output = test.inside('evil', 'python3 ~/crash.py; echo "ended with $?"; ulimit -c 0; ulimit -c; python3 ~/browser.py')
    assert 'ended with 139' in output and output.count('crashes') == 3, output
    time.sleep(5)
    noted, shown = seen(helper)
    assert not noted and not shown, f'A window would show {shown}, and the crash handler noted {noted}'
    test.stop('evil')


def check_own(test, helper, session):
    """The person's own Chromium, with an ordinary limit, still gets its window."""
    own, log, runtime = test.top / 'own', test.top / 'own.log', f'/run/user/{os.getuid()}'
    own.mkdir()
    with log.open('w') as errors:
        browser = subprocess.Popen(
            ['bash', '-c', 'exec "$0" "$@" 3<&0 4>&1', STAGE / 'lib/a5os/agent-chromium', '--headless',
             '--remote-debugging-pipe', '--no-first-run', 'about:blank'],
            env={**session, 'A5OS_BROWSER_HOME': str(own), 'XDG_RUNTIME_DIR': runtime,
                 'DBUS_SESSION_BUS_ADDRESS': f'unix:path={runtime}/bus'}, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=errors)
    browser.stdin.write(json.dumps({'id': 1, 'method': 'Browser.getVersion'}).encode() + b'\0')
    browser.stdin.flush()
    assert b'product' in browser.stdout.read(20) + browser.stdout.read1(4096), log.read_text()
    browser.stdin.write(json.dumps({'id': 2, 'method': 'Browser.crash'}).encode() + b'\0')
    browser.stdin.flush()
    browser.wait(30)
    entries = []
    wait_for(lambda: entries.extend(helper['records']()) or entries, 'No record of it. ' + log.read_text()[-1500:], 20)
    # As crash-dialog.py itself does, until the rest of the app has ended.
    time.sleep(3)
    entries.extend(helper['records']())
    windows = [crash.app.get_id() for crash in helper['crashes'](entries)]
    assert windows == [CHROMIUM], (windows, entries)


def main():
    pattern = Path('/proc/sys/kernel/core_pattern').read_text()
    if not Path('/etc/a5os-agents-test').exists() or 'systemd-coredump' not in pattern:
        print('Skipped the crash handler: this needs the disposable machine of tests/agents-vm.')
        return
    session = dict(os.environ)
    with fixture() as test:
        os.environ.update(XDG_RUNTIME_DIR=str(test.run), XDG_DATA_DIRS='/var/lib/flatpak/exports/share:/usr/share')
        helper = runpy.run_path(str(STAGE / 'share/a5os/crash-dialog.py'), run_name='helper')
        check_inside(test, helper)
        check_limit(helper)
        check_own(test, helper, session)
    print('Crashes inside reach no crash handler, and the person\'s own Chromium still gets its window.')


main()
