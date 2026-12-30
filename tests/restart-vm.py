#!/usr/bin/python3 -I
"""Time restarts of an installed A5OS from the signed-in desktop.

First with a brltty that never ends, which cost 90 seconds before A5OS limited it.
With --random also ordinary restarts under changing conditions, because that fault
was rare. OUTPUT/restart/kernel.log names every process that systemd-shutdown had
to wait for. --before is for a candidate without the fix. It has to show the fault,
then gets the file from this checkout.
Usage: vm-slot agent-job tests/restart-vm.py CANDIDATE OUTPUT [--before] [--random COUNT]
"""
import argparse
import json
from pathlib import Path
import random
import runpy
import statistics
import sys
import time

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tests/release'))
release = runpy.run_path(str(ROOT / 'tests/release/verify.py'))
import desktop  # noqa: E402
from vm import VM  # noqa: E402

USER = desktop.USER
DROPIN = 'usr/lib/systemd/system/brltty.service.d/50-a5os-stop.conf'
LIMIT = 15  # Seconds. An ordinary restart takes 1 to 7 until the firmware starts.
# These end only with systemd-shutdown. Anything else there can cost 90 seconds.
LAST = {'systemd-journald', 'systemd-udevd', '(udev-worker)', 'plymouthd'}
PREPARE = r'''cat >/etc/systemd/system/restart-left.service <<'U'
[Unit]
DefaultDependencies=no
Requires=final.target
After=shutdown.target umount.target final.target
Before=systemd-reboot.service
[Service]
Type=oneshot
ExecStart=/bin/sh -c 'ps -eo args --no-headers | grep -vE "^\\[|^ps |restart-left|/systemd/systemd |^/bin/sh -c|^grep |^sed " | sed "s/^/left: /"'
[Install]
WantedBy=reboot.target
U
systemctl daemon-reload; systemctl enable -q restart-left.service
cat >/etc/default/grub.d/zz-restart.cfg <<'U'
GRUB_CMDLINE_LINUX_DEFAULT="$GRUB_CMDLINE_LINUX_DEFAULT loglevel=5 console=ttyS1,115200 console=tty0 plymouth.ignore-serial-consoles"
U
update-grub 2>/dev/null; sync'''
APPS = {'nothing': 'true', 'an X11 program': f'{USER} systemd-run -q --user xmessage -buttons ok:0 x11',
        **{name: f'{USER} WAYLAND_DISPLAY=wayland-0 systemd-run -q --user --scope gtk-launch {app} >/dev/null 2>&1 &'
           for name, app in (('a terminal', 'com.mitchellh.ghostty'), ('Chromium', 'org.chromium.Chromium'))},
        'an agent workspace': f'cd /home/mira; {USER} HOME=/home/mira USER=mira SHELL=/bin/bash agent-desktop test --detach'}
WAYS = {'systemctl': 'systemctl reboot', 'the session': f'{USER} gnome-session-quit --reboot --no-prompt'}


def lose_signal(vm):
    """Leave brltty in the state that it rarely reaches by itself.

    To end, it wakes its server thread with SIGUSR2 and waits for it. A signal that
    comes just before that thread goes to sleep is lost, and both wait forever.
    Bluetooth detection can end brltty in another way, so look at USB only.
    """
    vm.sh("""sed -i '/^braille-device/d' /etc/brltty.conf; echo 'braille-device usb:' >>/etc/brltty.conf
systemctl restart brltty; sleep 1; pid=$(systemctl show brltty -P MainPID)
gdb -p "$pid" -batch -ex 'set confirm off' -ex 'call ((void *(*)(int, long)) signal)(12, 1)' >/dev/null 2>&1
(( 0x$(sed -n 's/^SigIgn:[[:space:]]*//p' "/proc/$pid/status") >> 11 & 1 ))""", timeout=60)


def restart(vm, command='systemctl reboot'):
    """Seconds from the request until the firmware starts again."""
    vm.sh(f'(sleep 1; {command}) >/dev/null 2>&1 &')
    began = time.monotonic() + 1
    vm.lost_power(200)
    return time.monotonic() - began


def left(vm):
    """Programs that still ran after all units of the last session had stopped."""
    lines = vm.sh("journalctl -b -1 -q --no-pager -o cat -u restart-left | sed -n 's/^left: //p'", check=False).splitlines()
    return sorted({Path(line.split()[0]).name for line in lines})


def braille(vm):
    """How many seconds the last restart waited for brltty, and what systemd said about it."""
    lines = vm.sh("journalctl -b -1 -q --no-pager -o short-monotonic _PID=1 | grep -E 'brltty.service|Stopp(ing|ed) brltty' | tail -8", check=False).splitlines()
    at = {word: float(line.split('[')[1].split(']')[0]) for line in lines for word in ('Stopping', 'Stopped') if word in line}
    return at.get('Stopped', 0) - at.get('Stopping', -1000), ' / '.join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('candidate', type=Path)
    parser.add_argument('output', type=Path)
    parser.add_argument('--before', action='store_true')
    parser.add_argument('--random', type=int, default=0, metavar='COUNT')
    args = parser.parse_args()
    iso, *_ = release['candidate'](args.candidate.resolve())
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    report = release['Report'](output, 'restart')
    check, sign_in = report.check, release['sign_in']
    with VM(report.work, release['installed'](report, iso), more=['-serial', f'file:{report.work}/kernel.log']) as vm:
        sign_in(vm)
        vm.sh(PREPARE, timeout=90)
        if args.before:
            lose_signal(vm)
            took = restart(vm)
            check('BEFORE: a brltty that never ends costs 90 seconds', took > 85, f'{took:.1f} s')
            sign_in(vm)
            check('BEFORE: brltty is there after all units have stopped', 'brltty' in left(vm), left(vm))
            vm.sh(f"mkdir -p /{Path(DROPIN).parent}; cat >/{DROPIN} <<'U'\n{(ROOT / 'packages/a5os-desktop' / DROPIN).read_text()}U\n"
                  'systemctl daemon-reload; sync')
        lose_signal(vm)
        took = restart(vm)
        sign_in(vm)
        waited, log = braille(vm)
        check('a brltty that never ends costs three seconds', took < 60 and waited < 5, f'{waited:.1f} of {took:.1f} s')
        check('and it really had to be killed', 'timed out. Killing' in log, log)
        check('nothing else runs until the end', set(left(vm)) and set(left(vm)) <= LAST, left(vm))
        vm.sh("sed -i '/^braille-device/d' /etc/brltty.conf")
        times, choose = [], random.Random(args.random)
        for number in range(1, args.random + 1):
            app, way, pause = choose.choice([*APPS]), choose.choice([*WAYS]), choose.choice([3, 6, 15])
            vm.sh(APPS[app], check=False)
            time.sleep(pause)
            times.append({'seconds': round(restart(vm, WAYS[way]), 1), 'open': app, 'through': way, 'pause': pause})
            (report.work / 'times.json').write_text(json.dumps(times, indent=1) + '\n')
            print(number, times[-1], flush=True)
            sign_in(vm)
        if times:
            seconds = [entry['seconds'] for entry in times]
            check(f'{len(times)} ordinary restarts are all quick', max(seconds) < LIMIT,
                  f'median {statistics.median(seconds):.1f} s, slowest {max(seconds):.1f} s')
        release['healthy'](report, vm)
        vm.poweroff()
    sys.exit(not all(result['pass'] for result in report.results))


if __name__ == '__main__':
    main()
