"""Ask for the lock again while the unlock animation is still running.

A request in that moment must win. Losing it leaves a computer open that was
just locked, or that went to sleep with a closing lid.
"""
import time

# The first request comes long after the animation. If even that one is lost,
# the test itself is broken and the others mean nothing.
BASELINE = 2500
DELAYS = (BASELINE, 0, 30, 100, 200, 250, 300, 400, 600)
# The desktop name selects A5OS's defaults. Without it the extension list is empty.
USER = ('runuser -u mira -- env XDG_CURRENT_DESKTOP=A5OS:ubuntu:GNOME XDG_RUNTIME_DIR=/run/user/1000 '
        'DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus')
# Software rendering switches animations off and hides the problem. The log
# line proves that they were on. Only this test guest gets the extension.
EXTENSION = '''import St from 'gi://St';
export default class A {
    enable() {
        const settings = St.Settings.get();
        if (!settings.enable_animations)
            settings.uninhibit_animations();
        console.log(`RELOCK animations ${settings.enable_animations}`);
    }
    disable() {}
}
'''
# A lid switch made of software. logind treats it like the one in a laptop.
LID = '''import fcntl, os, struct, sys, time
f = os.open('/dev/uinput', os.O_WRONLY)
fcntl.ioctl(f, 0x40045564, 5); fcntl.ioctl(f, 0x4004556d, 0)
fcntl.ioctl(f, 0x405c5503, struct.pack('HHHH80sI', 0x19, 1, 5, 1, b'Test Lid Switch', 0)); fcntl.ioctl(f, 0x5501)
def lid(closed):
    for event in ((5, 0, closed), (0, 0, 0)):
        os.write(f, struct.pack('llHHi', 0, 0, *event))
def sleeps():
    return open('/sys/power/suspend_stats/success').read()
os.path.exists('/run/lid') or os.mkfifo('/run/lid')
while True:
    for line in open('/run/lid'):
        before, end = sleeps(), time.monotonic() + 15
        lid(1)
        while sleeps() == before and time.monotonic() < end:
            time.sleep(.02)
        lid(0)  # Opening a real lid is what wakes the laptop.
'''
# Sends the request at an exact time after the password was accepted. The kernel
# reports when the helper that checks it is started and when it ends. Looking for
# it every few milliseconds misses it on a busy computer.
TRIGGER = '''import ctypes, glob, os, select, subprocess, sys, time
HELPER = b'/usr/lib/a5os-greeter/a5os-unlock'
libc = ctypes.CDLL(None)
watch = libc.inotify_init()
assert libc.inotify_add_watch(watch, HELPER, 0x20) >= 0  # IN_OPEN
open('/run/relock-armed', 'w').close()
def helper():
    for name in glob.glob('/proc/[0-9]*/comm'):
        try:
            if open(name).read() == 'a5os-unlock\\n':
                return os.pidfd_open(int(name.split('/')[2]))
        except OSError:
            pass
os.read(watch, 4096)
end = time.monotonic() + 1
while (process := helper()) is None and time.monotonic() < end:
    pass
if process is not None:
    select.select([process], [], [])
time.sleep(float(sys.argv[1]))
open('/run/relocked', 'w').write('seen' if process is not None else 'too fast to see')
subprocess.run(['sh', '-c', sys.argv[2]])
'''
ACTIONS = {
    'lock': 'loginctl lock-session {session}',
    'suspend': 'systemctl suspend',
    'lid': 'echo close >/run/lid',
}


def prepare(vm, trigger):
    """Once per guest, before the sign-in that is tested."""
    base = '/home/mira/.local/share/gnome-shell/extensions/animate@test.local'
    vm.sh(f'''(set -e; mkdir -p {base}
cat >{base}/metadata.json <<'J'
{{"uuid":"animate@test.local","name":"a","description":"a","shell-version":["51"],"session-modes":["user","ubuntu","a5os","unlock-dialog"]}}
J
cat >{base}/extension.js <<'J'
{EXTENSION}J
chown -R mira: /home/mira/.local
list=$({USER} gsettings get org.gnome.shell enabled-extensions)
case "$list" in "['"*) ;; *) echo "Unexpected extension list $list"; exit 1 ;; esac
{USER} gsettings set org.gnome.shell enabled-extensions "${{list%]}}, 'animate@test.local']"
{USER} gsettings set org.gnome.desktop.session idle-delay 0
{USER} gsettings set org.gnome.desktop.screensaver lock-enabled true
{USER} gsettings set org.gnome.desktop.screensaver lock-delay 0)''')
    vm.sh(f"cat >/root/relock.py <<'J'\n{TRIGGER}J")
    if trigger == 'lid':
        # GNOME blocks the lid switch while an external screen is attached, and
        # takes the guest's only screen for one. With just a laptop's own screen
        # it leaves the lid to logind, so take its power service out here. logind
        # ignores the lid for 30 seconds after waking, longer than one round here.
        # Without any pause it would see the closed lid and sleep again at once.
        vm.sh(f'''ln -s /dev/null /etc/systemd/user/org.gnome.SettingsDaemon.Power.service
mkdir -p /etc/systemd/logind.conf.d; printf '[Login]\\nHoldoffTimeoutSec=2\\n' >/etc/systemd/logind.conf.d/test-lid.conf
modprobe uinput; cat >/root/lid.py <<'J'
{LID}J
cat >/etc/systemd/system/test-lid.service <<'J'
[Service]
ExecStart=/usr/bin/python3 /root/lid.py
[Install]
WantedBy=multi-user.target
J
echo uinput >/etc/modules-load.d/test-lid.conf; systemctl enable test-lid.service''')


def cycles(vm, session, trigger, password, check, delays=DELAYS):
    def locked():
        return vm.sh(f'loginctl show-session {session} -p LockedHint --value') == 'yes'

    def until(wanted, seconds=6):
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            if locked() == wanted:
                return True
            time.sleep(.2)
        return False

    log = vm.sh("journalctl -b -q --no-pager -o cat | grep 'RELOCK animations' | tail -1", check=False)
    if not log.endswith('true'):  # Tell a broken test from a desktop that dropped its extensions.
        vm.shot('no-animations')
        log += vm.sh(f'''{USER} gsettings get org.gnome.shell enabled-extensions
{USER} gsettings get org.gnome.shell disable-user-extensions; {USER} gnome-extensions info animate@test.local
{USER} gnome-extensions list --enabled | tr '\\n' ' '; journalctl -b -q --no-pager _COMM=gnome-shell | tail -20
echo PREVIOUS START; journalctl -b -1 -q --no-pager _COMM=gnome-shell | tail -20''', check=False)
        print(log, flush=True)
    check('animations are on', log.endswith('true'), log, stop=True)
    action = ACTIONS[trigger].format(session=session)
    for delay in delays:
        name = f'{trigger} {delay} ms after unlocking'
        vm.sh(f'loginctl lock-session {session}')
        if not until(True):
            check(name, False, 'could not lock to begin with')
            continue
        time.sleep(1)
        vm.key('shift')
        time.sleep(1)
        vm.sh(f'''rm -f /run/relocked /run/relock-armed; systemctl reset-failed relock 2>/dev/null
systemd-run -q --collect --unit=relock python3 /root/relock.py {delay / 1000} '{action}'
until [ -e /run/relock-armed ]; do sleep .02; done''')
        vm.type(password + '\n')
        if trigger != 'lock' and not vm.slept():
            check(name, False, 'the computer never went to sleep, so nothing was tested. '
                  + vm.sh('systemd-inhibit --list --no-pager --no-legend; journalctl -b -q --no-pager | grep -iE "lid|suspend|sleep|PM:" | tail -25', check=False),
                  stop=delay == BASELINE)
            continue
        time.sleep(2.5 + (delay / 1000 if trigger == 'lock' else 0))
        if vm.sh('cat /run/relocked', check=False) != 'seen':
            check(name, False, 'the request was never sent, so nothing was tested', stop=True)
        settled = locked()
        # What anyone passing by could do. No password.
        vm.key('shift')
        time.sleep(.5)
        vm.key('meta_l')
        time.sleep(1)
        touched = locked()
        check(name, settled and touched, f'locked afterwards {settled}, after touching the keyboard {touched}',
              stop=delay == BASELINE)
        if not touched:
            vm.shot(f'open-{trigger}-{delay}')
            vm.sh(f'loginctl lock-session {session}')
            until(True)
        vm.key('esc')
        time.sleep(.5)
        vm.type(password + '\n')
        if not until(False):
            check(name + ', then unlock', False, 'the password no longer unlocks', stop=True)
