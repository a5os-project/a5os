#!/usr/bin/python3 -I
"""End sessions within their first minute on an installed A5OS, on a slow computer.

GNOME turns added extensions off when Shell fails that early. A requested end must
not count, a crash still must. With PACKAGES, a folder of newer packages, the same
steps first run on the candidate as it is and have to show the fault.
Usage: ~/Agents/debian-trial/vm-slot agent-job tests/session-stop-vm.py CANDIDATE OUTPUT [PACKAGES]
"""
from pathlib import Path
import re
import runpy
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tests/release'))
release = runpy.run_path(str(ROOT / 'tests/release/verify.py'))
import desktop  # noqa: E402
from vm import VM  # noqa: E402

USER, ARMED = desktop.USER, '/run/user/1000/gnome-shell-disable-extensions'
KEY = 'org.gnome.shell disable-user-extensions'
WHY = ("journalctl -b {} -q --no-pager -o short-monotonic | grep -E 'org.gnome.Shell[@-].*(timed|Killing|exited|Failed|Disable|skipped|dumped)' "
       "| tail -6 | cut -c1-200")


def off(vm):
    return vm.sh(f'{USER} gsettings get {KEY}').split()[-1] == 'true'


def enabled(vm, name):
    return 'Enabled: Yes' in vm.sh(f'{USER} gnome-extensions info {name}', check=False)


def hang(vm):
    """Shell no longer reacts, like on a computer that is far too slow."""
    if vm.sh(f'test -e {ARMED} && echo armed', check=False) != 'armed':
        raise RuntimeError('The first minute was over before the test could start')
    # Stopping or freezing it would not do. systemd wakes a stopped process, and a
    # frozen group also holds the commands that systemd runs for the unit.
    vm.sh("""pid=$(pgrep -u mira -x gnome-shell | head -1)
gdb -p "$pid" -batch -ex 'set confirm off' -ex 'call ((void *(*)(int, long)) signal)(15, 1)' >/dev/null 2>&1
(( 0x$(sed -n 's/^SigIgn:[[:space:]]*//p' "/proc/$pid/status") >> 14 & 1 ))""", timeout=60)


def busy(vm):
    """An X11 app is open and Shell shares one processor with other work, like on a slow computer."""
    vm.sh(f"""{USER} systemd-run -q --user --setenv=GDK_BACKEND=x11 a5os-calculator
sleep 3; pgrep -x Xwayland; test -e {ARMED}
taskset -acp 0 "$(pgrep -u mira -x gnome-shell | head -1)" >/dev/null
for n in 1 2 3; do systemd-run -q --slice=-.slice -p DefaultDependencies=no taskset -c 0 sh -c 'while :; do :; done'; done""")


def sign_in(vm, name):
    """Sign in to the desktop. The root shell on the serial port stays from the start."""
    vm.wait('other account', 'password', timeout=90)
    time.sleep(1)
    vm.type(release['PASSWORD'] + '\n')
    vm.wait('welcome', timeout=90, name=name)
    time.sleep(3)


def main():
    source, output = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()
    extra = Path(sys.argv[3]).resolve() if len(sys.argv) > 3 else None
    iso, *_ = release['candidate'](source)
    output.mkdir(parents=True, exist_ok=True)
    report = release['Report'](output, 'session-stop')
    check, image, disks = report.check, release['installed'](report, iso), []
    if extra:
        disk = report.work / 'packages.ext4'
        subprocess.run(['mkfs.ext4', '-q', '-F', '-d', extra, disk, '200M'], check=True, capture_output=True)
        disks = [disk]

    def start(name):
        vm = VM(report.work, image, *disks)
        try:
            # The root shell first. The minute starts with the desktop and is short on a busy computer.
            vm.wait('other account', 'password', timeout=90)
            vm.console('mira', release['PASSWORD'])
            sign_in(vm, name)
        except BaseException:
            vm.__exit__()  # A guest without its test would keep its memory.
            raise
        return vm

    def shut_down(vm):
        vm.sh('(sleep 1; systemctl poweroff) >/dev/null 2>&1 &')
        vm.p.wait(180)

    if extra:
        with start('old') as vm:
            busy(vm)
            vm.poweroff(120)
        with start('old-again') as vm:
            check('BEFORE: the power button turns the extensions off', off(vm), vm.sh(WHY.format(-1), check=False))
            vm.sh(f'{USER} gsettings reset {KEY}')
            vm.sh(f'mount -o ro /dev/disk/by-id/virtio-EXTRA0 /mnt; dpkg -i /mnt/*.deb; sync', timeout=180)
            # This session still ends in the old way. Disarm GNOME's switch, so that the fault cannot strike again.
            vm.sh(f'rm -f {ARMED}')
            vm.poweroff()

    with start('shutdown') as vm:
        check('a new session is complete', not off(vm) and enabled(vm, 'lumen@local') and enabled(vm, 'lock@a5os'))
        busy(vm)
        vm.poweroff(120)
    with start('hang') as vm:
        why = vm.sh("journalctl -b -1 -q --no-pager | grep -E 'Shutting down GNOME|org.gnome.Shell@.*(timed|Failed|Consumed)' | cut -c1-200", check=False)
        check('Shell ends by itself on a slow computer', 'Shutting down GNOME' in why and not re.search('timed|Failed', why), why)
        check('and the next session is complete', not off(vm) and enabled(vm, 'lumen@local') and enabled(vm, 'lock@a5os'))
        hang(vm)
        shut_down(vm)
    with start('crash-at-shutdown') as vm:
        check('a slow Shell at shutdown changes nothing', not off(vm) and enabled(vm, 'lumen@local') and enabled(vm, 'lock@a5os'),
              vm.sh(WHY.format(-1), check=False))
        # Shell ignores the request to end, so it certainly still runs for the crash.
        hang(vm)
        vm.sh('''systemd-run -q -p DefaultDependencies=no --slice=-.slice sh -c 'systemctl poweroff --no-block; sleep 2
pkill -BUS -u mira -x gnome-shell' ''')
        vm.p.wait(180)
    with start('after-shutdown') as vm:
        why = vm.sh(WHY.format(-1), check=False)
        check('a crash while the computer shuts down changes nothing', re.search('BUS', why) and not off(vm) and enabled(vm, 'lock@a5os'), why)
        hang(vm)
        vm.sh(f'({USER} gnome-session-quit --logout --no-prompt &) >/dev/null 2>&1', check=False)
        time.sleep(3)
        sign_in(vm, 'after-logout')
        check('a slow Shell at sign-out changes nothing', not off(vm) and enabled(vm, 'lumen@local') and enabled(vm, 'lock@a5os'),
              vm.sh(WHY.format(0), check=False))

        # A real crash early in the session. Shell survives the first SIGSEGV that another program sends.
        vm.sh(f'test -e {ARMED} && pkill -BUS -u mira -x gnome-shell')
        time.sleep(3)
        sign_in(vm, 'after-crash')
        check('a crash still turns added extensions off', off(vm) and not enabled(vm, 'lock@a5os'), vm.sh(WHY.format(0), check=False))
        check('Lumen belongs to A5OS and stays', enabled(vm, 'lumen@local'))
        check('the person is told', vm.wait('extensions are off', timeout=30, name='message'))
        # Super+N focuses the first action. Tab would choose Keep Off.
        vm.key('meta_l', 'n')
        time.sleep(.7)
        vm.shot('message-focus')
        vm.key('ret')
        for _ in range(10):
            time.sleep(.3)
            if not off(vm):
                break
        check('one button turns them on again', not off(vm) and enabled(vm, 'lock@a5os'))
        check('and the message is settled', not vm.sh('ls ~mira/.local/state/a5os/extensions-off 2>/dev/null', check=False))
        vm.sh(f'{USER} gnome-extensions disable lumen@local; sync')
        time.sleep(1)
        check('Lumen can be turned off', not enabled(vm, 'lumen@local'))
        vm.poweroff()
    with start('last') as vm:
        check('and stays off', not enabled(vm, 'lumen@local') and not off(vm))
        errors = vm.sh("journalctl -q --no-pager | grep -E 'JS ERROR|already disposed|Invalid work id' | tail -5 | cut -c1-300", check=False)
        fresh = vm.sh("journalctl -b -1 -q --no-pager | grep -cE 'JS ERROR|already disposed|Invalid work id'", check=False)
        check('no script errors at the end of a session', fresh == '0', re.sub(r'\s+', ' ', errors))
        vm.poweroff()
    sys.exit(not all(result['pass'] for result in report.results))


if __name__ == '__main__':
    main()
