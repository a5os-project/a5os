#!/usr/bin/env python3
"""Sign in, lock and recover in a disposable Debian 14 guest. See desktop-vm.sh.

Input goes through the emulated keyboard, like a person's. The root shell on the
serial port only arranges a scenario and reads the resulting state, except in
recovery(), where every repair is typed on a text console.
"""
import json
import os
import re
import socket
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tests/release"))
from vm import VM  # noqa: E402

PASSWORD = "sample-4711"
LIB = "/usr/lib/a5os-greeter"
SHELL = "/usr/lib/gnome-shell/libshell-51.so"
OVERLAYS = [f"/org/gnome/shell={LIB}/shell"]
FROZEN = [f"/org/gnome/shell={LIB}/reviewed"]
OPTIONAL = [f"/org/gnome/shell/ui/{name}={LIB}/{name}" for name in ("background.js", "dateMenu.js", "layout.js")]
STOCK_LAYOUT = OPTIONAL[:2]
REVIEWED = json.loads((Path(__file__).resolve().parents[1] / "packaging/reviewed.json").read_text())


def check(value, message):
    if not value:
        raise AssertionError(message)


class Guest(VM):
    def __init__(self, image, work):
        self.work = work
        work.mkdir(parents=True, exist_ok=True)
        self.serial_path = work / "serial"
        self.serial_path.unlink(missing_ok=True)
        # The pc machine with SeaBIOS wakes from deep sleep. See TESTING.md.
        self.p = subprocess.Popen(
            ["qemu-system-x86_64", "-machine", "pc,accel=kvm,vmport=off", "-cpu", "host", "-smp", "4", "-m", "4096",
             "-display", "none", "-vga", "std", "-nic", "none", "-qmp", "stdio",
             "-kernel", image / "vmlinuz", "-initrd", image / "initrd.img",
             "-append", "root=/dev/vda rw quiet loglevel=3 systemd.show_status=false",
             "-drive", f"file={image}/disk.raw,if=virtio,format=raw,snapshot=on",
             "-chardev", f"socket,id=ser,path={self.serial_path},server=on,wait=off,logfile={work}/serial.log",
             "-serial", "chardev:ser"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        try:
            self.qmp("qmp_capabilities")
            self.ser = socket.socket(socket.AF_UNIX)
            self.ser.connect(str(self.serial_path))
            self.eventually(self.ready, "No shell on the serial port", 60, 1)
        except BaseException:
            self.__exit__()  # "with" only cleans up after a constructor that returned.
            raise

    def ready(self):
        # Input sent during the boot or while waking can arrive in part. Ctrl+C drops
        # an open quote, but also what the terminal has not read yet. So only the
        # answer to the latest attempt counts. Nothing is in flight after that. The
        # answer is part of the same line, so it proves that the settings arrived too.
        tag = os.urandom(4).hex()
        self.ser.sendall(b"\x03\nstty -echo && PS1= PS2= && bind 'set enable-bracketed-paste off' 2>/dev/null"
                         + f" && echo {tag[:4]}''{tag[4:]}\n".encode())
        return tag.encode() in self._drain()

    def eventually(self, test, message, timeout=30, pause=.2):
        end = time.monotonic() + timeout
        while not (value := test()):
            if time.monotonic() > end:
                self.shot("failure")
                raise AssertionError(message)
            time.sleep(pause)
        return value

    def ok(self, command):
        return self.sh(f"if {command}; then echo yes; else echo no; fi").endswith("yes")

    def user(self, command, name="mira"):
        return self.sh(f"uid=$(id -u {name}); runuser -u {name} -- env XDG_RUNTIME_DIR=/run/user/$uid "
                       f"DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$uid/bus {command}")

    # The one graphical login of an account that came through our PAM service.
    def session(self, name="mira"):
        script = (f"for id in $(loginctl list-sessions --no-legend | awk '$3 == \"{name}\" {{print $1}}'); do "
                  "[ \"$(loginctl show-session $id -p Service --value)\" != a5os-greetd ] || echo $id; done")
        return self.sh(script, check=False).strip()

    def locked(self, name="mira"):
        return self.sh(f"loginctl show-session {self.session(name)} -p LockedHint --value").strip() == "yes"

    def shell_pid(self, name="mira"):
        return self.sh(f"pgrep -u {name} -x gnome-shell", check=False).strip()

    def visible(self, needle):
        # The pointer starts on top of the text. Move it to a corner.
        for _ in range(12):
            self.qmp("input-send-event", events=[{"type": "rel", "data": {"axis": axis, "value": -120}} for axis in "xy"])
        time.sleep(.1)
        return re.search(needle, self.text(), re.I)

    def greeter(self, needle="mira", name=None):
        self.eventually(lambda: self.ok("pgrep -x a5os-greeter >/dev/null"), "The greeter did not start", 120)
        self.eventually(lambda: self.visible(needle), f"Sign-in does not show {needle}", 120)
        if name:
            self.shot(name)

    def sign_in(self, overlays, password=PASSWORD, name="mira"):
        # Ask Shell about its overview from the moment it can answer.
        self.sh(f"""systemctl stop overview 2>/dev/null
systemd-run -q --collect --unit=overview -p User={name} -p StandardOutput=truncate:/run/overview -p StandardError=null \\
    -E DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$(id -u {name})/bus sh -c 'while :; do
        busctl --user get-property org.gnome.Shell /org/gnome/Shell org.gnome.Shell OverviewActive; sleep .02; done'""")
        self.type(password + "\n")
        self.eventually(lambda: self.session(name) and self.shell_pid(name), "No desktop session", 120)
        pid = self.shell_pid(name)
        self.eventually(lambda: self.ok(f"runuser -u {name} -- env XDG_RUNTIME_DIR=/run/user/$(id -u {name}) "
                                        "systemctl --user -q is-active gnome-session.target"), "GNOME did not start", 120)
        env = dict(line.split("=", 1) for line in
                   self.sh(f"tr '\\0' '\\n' </proc/{pid}/environ").splitlines() if "=" in line)
        check(env.get("G_RESOURCE_OVERLAYS", "").split(":/") == ":".join(overlays).split(":/"),
              f"Unexpected Shell modules {env.get('G_RESOURCE_OVERLAYS')}")
        check("--mode=a5os" in self.sh(f"tr '\\0' ' ' </proc/{pid}/cmdline"), "Unexpected Shell mode")
        # Shell ignores shortcuts until its opening animation has ended.
        self.eventually(lambda: self.ok(f"journalctl -b -o cat _PID={pid} | grep -q '^GNOME Shell started at'"),
                        "GNOME Shell did not finish starting", 120)
        answers = set(self.sh("systemctl stop overview; sort -u /run/overview").splitlines())
        opened = "b true" in answers
        check(answers and opened == (OPTIONAL[2] not in overlays), f"Overview during startup: {answers}")
        if opened:
            self.key("esc")
        return env

    def unlock(self, label, password=PASSWORD, name="mira", wrong="incorrect"):
        session, pid = self.session(name), self.shell_pid(name)
        self.eventually(lambda: self.locked(name), f"{label}: not locked")
        # A locked screen fades to black until someone touches a key.
        self.eventually(lambda: self.key("shift") or name in self.text(), f"{label}: no password prompt", 20, .3)
        self.shot(f"{label}-locked")
        # The screen may still show the message of an earlier attempt, and what is
        # typed during a check is dropped. So wait for the end of this one.
        failures = self.sh("journalctl -b -o cat -t a5os-unlock | grep -c 'auth.*failure'", check=False)
        self.type(wrong + "\n")
        self.eventually(lambda: self.ok(f"[ $(journalctl -b -o cat -t a5os-unlock | grep -c 'auth.*failure') -gt {failures} ] "
                                        "&& ! pgrep -x a5os-unlock >/dev/null"), f"{label}: the wrong password was not checked")
        self.wait("try again", name=f"{label}-rejected")
        check(self.locked(name), f"{label}: a wrong password unlocked the session")
        self.type(password + "\n")
        self.eventually(lambda: not self.locked(name), f"{label}: the right password did not unlock")
        check((session, pid) == (self.session(name), self.shell_pid(name)), f"{label}: the session was replaced")

    def sign_out(self, name="mira"):
        self.user("gnome-session-quit --logout --no-prompt", name)
        self.eventually(lambda: not self.session(name), "The session did not end", 120)
        self.greeter("mira|username|account")
        check(not self.ok(f"test -e /run/user/$(id -u {name})/a5os-greeter"), "Session state left behind")

    def suspended(self):
        return self.qmp("query-status")["status"] == "suspended"

    def wake(self, label):
        self.eventually(self.suspended, f"{label}: the guest did not suspend", 30)
        self.qmp("system_wakeup")
        self.eventually(lambda: not self.suspended(), f"{label}: the guest did not wake")
        # The serial port can lose what is sent while it wakes.
        self.eventually(self.ready, f"{label}: no reply after waking")


def log_in(vm):
    """The console font makes some letters look alike."""
    vm.wait("login:")
    vm.type("mira\n")
    vm.wait(r"pass\w+:")
    vm.type(PASSWORD + "\n")
    vm.wait(r"test:~")


def console(vm):
    vm.key("ctrl", "alt", "f3")
    log_in(vm)


def leave(vm):
    """Return to sign-in once the console asks for the next login."""
    vm.type("clear; exit\n")
    # Debian's .bash_logout clears the screen by switching to another console and
    # back, which would undo a switch made in the same moment.
    vm.wait(r"(?m)^\S*debian.*\n+.*login:")
    vm.key("ctrl", "alt", "f7")


def repair(vm, command):
    """Type a repair in a console login, as TESTING.md describes."""
    vm.type(f"clear; sudo {command} && echo FIXED\n")
    vm.wait(r"pass\w+ for")
    vm.type(PASSWORD + "\n")
    vm.wait(r"(?m)^fixed", timeout=20)


def desktop(vm):
    """Sign in, lock, unlock and sign out, twice."""
    vm.sh("systemd-run -q --unit=bus -p StandardOutput=truncate:/run/bus.log busctl --system monitor")
    vm.greeter(name="greeter")
    vm.type("incorrect\n")
    vm.wait("try again", name="greeter-rejected")
    check(not vm.session(), "A wrong password started a session")
    env = vm.sign_in(OVERLAYS + OPTIONAL)
    for key, value in {"XDG_CURRENT_DESKTOP": "A5OS:GNOME", "XDG_SESSION_DESKTOP": "a5os", "XDG_SESSION_TYPE": "wayland"}.items():
        check(env.get(key) == value, f"{key} is {env.get(key)}")
    check("/usr/share/a5os" in env.get("XDG_DATA_DIRS", "").split(":"), f"XDG_DATA_DIRS is {env.get('XDG_DATA_DIRS')}")
    pid = vm.shell_pid()
    check(vm.sh(f"cat /proc/{pid}/loginuid") == "1000", "Missing login UID")
    check(not vm.locked(), "A new session is locked")
    keyring = vm.user("busctl --user get-property org.freedesktop.secrets /org/freedesktop/secrets/collection/login "
                      "org.freedesktop.Secret.Collection Locked")
    check(keyring == "b false", f"Login keyring: {keyring}")
    vm.key("meta_l", "l")
    vm.unlock("keyboard")
    vm.sh(f"loginctl lock-session {vm.session()}")
    vm.unlock("logind")
    vm.user("gsettings set org.gnome.desktop.session idle-delay 3")
    vm.eventually(vm.locked, "The idle session did not lock", 60, 1)
    vm.user("gsettings set org.gnome.desktop.session idle-delay 0")
    vm.unlock("idle")
    vm.sign_out()
    vm.sign_in(OVERLAYS + OPTIONAL)
    vm.key("meta_l", "l")
    vm.unlock("second-login")
    vm.sign_out()
    # Nothing on this path may look for GDM, whether or not it would answer.
    log = vm.sh("systemctl stop bus; grep -c org.freedesktop.login1 /run/bus.log; grep -c DisplayManager /run/bus.log || true").split()
    check(int(log[0]) > 20 and log[1] == "0", f"System bus messages for logind and GDM: {log}")


SHELL_UNIT = "/etc/systemd/user/org.gnome.Shell@a5os.service.d"
# Text recognition cannot tell the 5 in A5OS from an S.
REFUSAL = "stopped this session"


def guard(vm):
    """A Shell that cannot lock must not become a desktop."""
    vm.greeter()
    env = "%t/a5os-greeter/shell.env"
    # Change what the launcher wrote, before our first check or after it.
    faults = {
        "missing": ("40", f"ExecStartPre=/bin/rm {env}", "lock is not loaded"),
        "empty": ("40", f"ExecStartPre=/bin/cp /dev/null {env}", "lock is not loaded"),
        "wrong": ("40", f"ExecStartPre=/bin/sh -c 'echo G_RESOURCE_OVERLAYS=/org/gnome/shell=/tmp >{env}'", "lock is not loaded"),
        "late": ("60", f"ExecStartPre=/bin/cp /dev/null {env}", "lock is not loaded"),
        "updated": ("60", f"ExecStartPre=/bin/sh -c 'cp -p {LIB}/unlock.js {LIB}/new && mv {LIB}/new {LIB}/unlock.js'", "was updated"),
        # The right files and environment, but Shell decides that it cannot lock.
        "lockless": ("60", "ExecStartPre=/bin/sh -c 'while test -e /run/systemd/seats; do touch %t/hide; sleep .05; done'",
                     "without a screen lock"),
    }
    vm.sh(f"mkdir -p {SHELL_UNIT}; chown mira {LIB}")
    vm.sh("systemd-run -q --unit=hide sh -c 'until test -e /run/user/1000/hide; do sleep .05; done; "
          "mv /run/systemd/seats /run/systemd/hidden'")
    for label, (order, line, reason) in faults.items():
        vm.sh(f"rm -f {SHELL_UNIT}/*; printf '[Service]\\n%s\\n' {json.dumps(line)} >{SHELL_UNIT}/{order}-test.conf")
        since = vm.sh("date +%s.%N")
        vm.type(PASSWORD + "\n")
        vm.wait(REFUSAL, timeout=40, name=f"guard-{label}")
        check(not vm.shell_pid(), f"{label}: GNOME Shell is still running")
        journal = vm.sh(f"journalctl --since=@{since} --no-pager -o cat | grep '{REFUSAL}'")
        check(reason in journal, f"{label}: {journal}")
        # Typed text must not appear, since this can pass for a password prompt.
        vm.type("secretword")
        check("secretword" not in vm.text(), f"{label}: the message echoes input")
        vm.sh("test -e /run/systemd/seats || mv /run/systemd/hidden /run/systemd/seats")
        vm.key("ret")
        vm.greeter()
        check(not vm.session(), f"{label}: the session is still open")
    vm.sh(f"rm -r {SHELL_UNIT} /run/user/1000/hide; chown root {LIB}; test -d /run/systemd/seats")
    # From a text console, without the greeter.
    console(vm)
    vm.type("clear; XDG_SESSION_TYPE=wayland gnome-session --session=a5os\n")
    vm.wait(REFUSAL, name="guard-console")
    vm.eventually(lambda: not vm.shell_pid(), "GNOME Shell started without the greeter")
    leave(vm)
    vm.greeter()
    vm.sign_in(OVERLAYS + OPTIONAL)
    vm.key("meta_l", "l")
    vm.unlock("guard-after")


def lid_switch(vm):
    """Give the guest a lid, and let logind handle it. 1 closes, 0 opens, 2 closes it until the guest wakes."""
    vm.sh("modprobe uinput; mkfifo -m 666 /run/lid")
    # A lid switch, as udev and logind see it on a laptop.
    vm.sh("""cat >/run/lid.py <<'PY'
import fcntl, struct, time, os, sys
fd = os.open('/dev/uinput', os.O_WRONLY)
fcntl.ioctl(fd, 0x40045564, 5)   # UI_SET_EVBIT EV_SW
fcntl.ioctl(fd, 0x4004556d, 0)   # UI_SET_SWBIT SW_LID
os.write(fd, b'Test Lid Switch'.ljust(80, b'\\0') + struct.pack('HHHH', 0x19, 0, 5, 0) + bytes(4 + 4 * 64 * 4))
fcntl.ioctl(fd, 0x5501)          # UI_DEV_CREATE
def sleeps():
    with open('/sys/power/suspend_stats/success') as count:
        return count.read()
def lid(closed):
    for event in ((5, 0, closed), (0, 0, 0)):
        os.write(fd, struct.pack('llHHi', 0, 0, *event))
while True:
    with open('/run/lid') as commands:
        for line in commands:
            slept = sleeps()
            lid(int(line) > 0)
            if int(line) == 2:
                while sleeps() == slept:
                    time.sleep(.01)
                lid(0)
PY
systemd-run -q --unit=lid python3 -I /run/lid.py""")
    vm.eventually(lambda: "Test Lid Switch" in vm.sh("journalctl -b -u systemd-logind --no-pager"), "logind ignored the lid")
    # GNOME ignores the lid while an external display is connected, and takes the
    # guest's only display for one. Release that as on a laptop's own panel.
    vm.sh("pkill -x gsd-power")
    vm.eventually(lambda: not vm.ok("systemd-inhibit --list --no-legend | grep -q handle-lid"), "GNOME still handles the lid")


def sleep(vm):
    """Suspend and a laptop lid, with the idle lock turned off in Settings."""
    vm.greeter()
    vm.sign_in(OVERLAYS + OPTIONAL)
    vm.user("gsettings set org.gnome.desktop.screensaver lock-enabled false")
    vm.sh("systemctl suspend")
    vm.wake("suspend")
    vm.unlock("suspend")
    lid_switch(vm)
    vm.sh("echo 1 >/run/lid")
    vm.wake("lid")
    check(vm.locked(), "The session was open when the lid closed")
    vm.sh("echo 0 >/run/lid")
    vm.unlock("lid")


def change_shell(vm, edits):
    """Install a Shell library with other bytes at some offsets."""
    vm.sh(f"""python3 -I - <<'PY'
import os, shutil
path = '{SHELL}'
data = bytearray(open(path, 'rb').read())
for start, text in {edits!r}.items():
    data[start:start + len(text)] = text
open(path + '.new', 'wb').write(data)
shutil.copymode(path, path + '.new')
os.rename(path + '.new', path)
PY""")


def layout(vm):
    """The module that skips GNOME's overview at sign-in. Without it all else stays the same."""
    vm.greeter()
    start, size = vm.modules["ui/layout.js"]
    marker = b"// Force an update of the regions before"
    library = (vm.image / "libshell-51.so").read_bytes()[start:start + size]
    check(library.count(marker) == 1, "GNOME's layout module has changed")
    vm.sh(f"cp -p {SHELL} /root/shell; cp -p {LIB}/layout.js /root/layout.js")

    def cycle(label, overlays):
        vm.sign_in(overlays)
        vm.key("meta_l", "l")
        vm.unlock(f"layout-{label}")
        vm.sign_out()
    # A GNOME update that changes only this module.
    change_shell(vm, {start + library.index(marker): marker.replace(b"Force", b"FORCE")})
    check(vm.sh(f"{LIB}/session --health") == "", "An optional module affects the health check")
    cycle("unreviewed", OVERLAYS + STOCK_LAYOUT)
    # One that changes the lock as well, like GNOME 51.2.
    change_shell(vm, {vm.modules[name][0]: b"@@@ not JavaScript, never load this @@@@" for name in REVIEWED["resources"]})
    cycle("unreviewed-lock", OVERLAYS + FROZEN + STOCK_LAYOUT)
    vm.sh(f"mv /root/shell {SHELL}")
    # A damaged file of ours, then one that changes after the session chose it.
    vm.sh(f"echo changed >{LIB}/layout.js")
    cycle("damaged", OVERLAYS + STOCK_LAYOUT)
    vm.sh(f"""cp -p /root/layout.js {LIB}/layout.js; chown mira {LIB}/layout.js; mkdir -p {SHELL_UNIT}
printf '[Service]\\nExecStartPre=/bin/sh -c "echo // >>{LIB}/layout.js"\\n' >{SHELL_UNIT}/40-test.conf""")
    cycle("changing", OVERLAYS + OPTIONAL)
    check(vm.sh(f"tail -1 {LIB}/layout.js") == "//", "The test did not change the file")
    vm.sh(f"rm -r {SHELL_UNIT}; mv /root/layout.js {LIB}/layout.js")
    cycle("restored", OVERLAYS + OPTIONAL)


# When to ask for a lock, in ms after the right password starts the unlock. The
# animation takes 250 ms.
MOMENTS = (0, 10, 25, 50, 75, 100, 125, 150, 175, 200, 225, 240, 250, 260, 275, 300, 350, 400, 500, 600)
HOLDOFF = 3
EXTENSION = "/usr/share/gnome-shell/extensions/race@test"
SOURCE = """
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import St from 'gi://St';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const manager = (method, parameters) => Gio.DBus.system.call('org.freedesktop.login1', '/org/freedesktop/login1',
    'org.freedesktop.login1.Manager', method, parameters, null, Gio.DBusCallFlags.NONE, -1, null, null);
const requests = {
    'lock-session': id => manager('LockSession', new GLib.Variant('(s)', [id])),
    'suspend': () => manager('Suspend', new GLib.Variant('(b)', [false])),
    'lid': () => GLib.spawn_command_line_async("sh -c 'echo 2 >/run/lid'"),
    'ScreenSaver.Lock': () => Gio.DBus.session.call('org.gnome.Shell.ScreenShield', '/org/gnome/ScreenSaver',
        'org.gnome.ScreenSaver', 'Lock', null, null, Gio.DBusCallFlags.NONE, -1, null, null),
};

export default class Race {
    enable() {
        if (this._ready)
            return;
        this._ready = true;
        // Shell turns animations off when it draws in software, as in this guest.
        const settings = St.Settings.get();
        if (!settings.enable_animations)
            settings.uninhibit_animations();
        print('RACE animations', settings.enable_animations);
        const shield = Main.screenShield;
        const {lock} = shield;
        let began = 0;
        shield.lock = function (animate) {
            const ms = (GLib.get_monotonic_time() - began) / 1000;
            print('RACE request', ms.toFixed(0), 'state', this._lockScreenState);
            lock.call(this, animate);
        };
        // Emitted first thing when an unlock begins.
        shield.connect('wake-up-screen', () => {
            began = GLib.get_monotonic_time();
            const plan = '/run/race/plan';
            if (shield._lockScreenState !== 3 || !GLib.file_test(plan, GLib.FileTest.EXISTS))
                return;
            const [kind, ms, id] = new TextDecoder().decode(GLib.file_get_contents(plan)[1]).trim().split(' ');
            GLib.unlink(plan);
            GLib.timeout_add_once(GLib.PRIORITY_HIGH, Number(ms), () => requests[kind](id));
        });
        if (GLib.file_test('/run/race/broken', GLib.FileTest.EXISTS))
            shield._ensureUnlockDialog = () => { throw new Error('Simulated failure'); };
    }

    disable() {}
}
"""


def install_race(vm):
    """Animations as on real hardware, and requests at exact moments. Test only."""
    metadata = {"uuid": "race@test", "name": "Race", "description": "Test", "shell-version": ["51"],
                "session-modes": ["user", "a5os", "unlock-dialog"]}
    vm.sh(f"mkdir -p {EXTENSION} /run/race; chmod 777 /run/race\n"
          f"cat >{EXTENSION}/metadata.json <<'JSON'\n{json.dumps(metadata)}\nJSON\n"
          f"cat >{EXTENSION}/extension.js <<'JS'\n{SOURCE}\nJS\n"
          "printf '[org.gnome.shell]\\nenabled-extensions=[\"race@test\"]\\n' >/usr/share/glib-2.0/schemas/99_race.gschema.override\n"
          "glib-compile-schemas /usr/share/glib-2.0/schemas")


def lock_and_wake(vm):
    vm.sh(f"loginctl lock-session {vm.session()}")
    vm.eventually(vm.locked, "Not locked")
    vm.eventually(lambda: vm.key("shift") or "mira" in vm.text(), "No password prompt", 20, .3)


def requests(vm):
    """When each lock request reached Shell, in ms since the unlock began, and the state of the shield."""
    return re.findall(r"RACE request (\d+) state (\d)", vm.sh("journalctl -b -o cat -t gnome-shell | grep 'RACE request'"))


def still_locked(vm, what):
    """Well after any animation, and after someone has touched a key.

    ScreenSaver.Lock fades to black 300 ms after the shield is down, and a key
    pressed before that does not stop it. So touch a key again when it is dark.
    """
    time.sleep(.7)
    check(vm.locked(), f"{what}: the lock was lost")
    for _ in range(2):
        vm.eventually(lambda: vm.key("shift") or "mira" in vm.text(), f"{what}: no password prompt", 20, .3)
        check(vm.locked(), f"{what}: a key press unlocked the session")
        time.sleep(.4)


def held(vm, what, lost):
    """Whether the lock held. If not, note it and lock again, so that every moment gets its turn."""
    try:
        still_locked(vm, what)
        return True
    except AssertionError as error:
        lost.append(str(error))
        print(f"    {error}", flush=True)
        vm.key("shift")
        time.sleep(.5)
        lock_and_wake(vm)
        return False


def race_once(vm, kind, ms, lost):
    """Unlock, and ask for a lock at this moment. Repeat it if the request came too late."""
    what = f"{kind} {ms} ms into an unlock"
    for _ in range(4):
        before = len(requests(vm))
        if kind == "lid":
            time.sleep(HOLDOFF)
        vm.sh(f"echo {kind} {ms} {vm.session()} >/run/race/new; chown mira /run/race/new; mv /run/race/new /run/race/plan")
        vm.type(PASSWORD + "\n")
        if kind in ("suspend", "lid"):
            vm.wake(what)  # Ask QEMU only. The serial port loses what is sent while the guest falls asleep.
        else:
            vm.eventually(lambda: vm.ok("test ! -e /run/race/plan"), f"{what}: the password did not unlock")
        # The launcher repeats requests during the first seconds. The first one counts.
        at, state = vm.eventually(lambda: requests(vm)[before:], f"{what}: no request reached the lock")[0]
        kept = held(vm, what, lost)
        if int(at) - ms < 100 or not kept:
            return f"{ms}→{at}{'*' if state == '3' else ''}{'' if kept else ' LOST'}"
    raise AssertionError(f"{what}: the request kept arriving late, after {at} ms")


def race(vm, kinds=("lock-session", "ScreenSaver.Lock")):
    """A lock request during an unlock. It always wins.

    Run it on an image with older packages to see which requests those lose.
    """
    lost = []
    install_race(vm)
    # logind ignores the lid for 30 s after waking. Too long to meet an unlock.
    vm.sh(f"mkdir -p /etc/systemd/logind.conf.d; printf '[Login]\\nHoldoffTimeoutSec={HOLDOFF}s\\n' "
          ">/etc/systemd/logind.conf.d/test.conf; systemctl reload systemd-logind")
    vm.greeter()
    vm.sign_in(OVERLAYS + OPTIONAL)
    check(vm.ok("journalctl -b -o cat | grep -qx 'RACE animations true'"), "Animations are off")
    lid_switch(vm)
    lock_and_wake(vm)
    for kind in kinds:
        measured = [race_once(vm, kind, ms, lost) for ms in MOMENTS]
        print(f"  {kind}, planned→received ms, * during the animation: {' '.join(measured)}", flush=True)
    # While PAM still checks the right password. Give it a second to do so.
    vm.sh("sed -i '1i auth optional pam_exec.so quiet /bin/sleep 1' /etc/pam.d/a5os-unlock")
    kind = kinds[0]
    action = {"suspend": "systemctl suspend"}.get(kind, f"loginctl lock-session {vm.session()}")
    measured = []
    for ms in (0, 300, 600, 900):
        before = len(requests(vm))
        vm.sh(f"systemd-run -q sh -c 'until pgrep -x a5os-unlock; do sleep .01; done; sleep {ms / 1000}; {action}'")
        vm.type(PASSWORD + "\n")
        if kind == "suspend":
            vm.wake(f"{kind} during the check")
        time.sleep(1.5)
        check(len(requests(vm)) > before, f"{kind} {ms}: no request reached the lock")
        kept = held(vm, f"{kind} {ms} ms into the password check", lost)
        measured.append(f"{ms}{'' if kept else ' LOST'}")
    print(f"  {kind} during a password check of 1 s, ms: {' '.join(measured)}", flush=True)
    vm.sh("sed -i 1d /etc/pam.d/a5os-unlock")
    check(not lost, f"{len(lost)} requests were lost")
    vm.unlock("race-after")
    vm.sign_out()


def race_asleep(vm):
    """The same with a suspend and a closed lid."""
    race(vm, ("suspend", "lid"))


def attempt(vm, what, arm, event, sleeps=False):
    """Sign in with a lock request on the way. Return what the sign-in had reached by then."""
    vm.sh("logger -t early BEGIN")
    arm()
    if sleeps:
        vm.wake(what)
    vm.eventually(lambda: vm.session() and vm.shell_pid() and vm.locked(), f"{what}: not locked", 60)
    still_locked(vm, what)
    journal = vm.sh("journalctl -b --no-pager -o short-monotonic | "
                    "grep -E ': BEGIN|: REQUEST|PM: suspend entry|GNOME Shell started at|gnome-session|New session'")
    before, found, _ = journal.rpartition(": BEGIN")[2].partition(event)
    check(found, f"{what}: {event} is missing in the journal")
    vm.unlock("early")
    vm.sign_out()
    for reached, name in (("GNOME Shell started at", "desktop"), (r"gnome-session\S*\[", "GNOME starts"),
                          (r"New session '\S+' of user 'mira' with class 'user'", "session opens")):
        if re.search(reached, before):
            return name
    return "password"


def early(vm):
    """A lock request while GNOME starts. Nobody hears one before the launcher runs. It starts GNOME once it listens."""
    vm.greeter()
    measured = []
    for ms in (0, 50, 100, 200, 400, 700, 1000, 1500, 2500):
        def arm():
            vm.sh("systemd-run -q sh -c 'until pgrep -u mira -f ^/usr/bin/gnome-session; do sleep .005; done; "
                  f"sleep {ms / 1000}; logger -t early REQUEST; "
                  "loginctl lock-session $(loginctl show-user mira -p Display --value)'")
            vm.type(PASSWORD + "\n")
        measured.append(f"{ms} ({attempt(vm, f'lock-session {ms} ms into GNOME', arm, ': REQUEST')})")
    print(f"  lock-session, ms since GNOME's first process: {', '.join(measured)}", flush=True)


def early_asleep(vm):
    """The computer sleeps between the password and a running desktop, like a lid closed at once."""
    vm.greeter()
    for slow in (False, True):
        measured = []
        if slow:
            vm.sh("sed -i '/common-auth/a auth optional pam_exec.so quiet /bin/sleep 1' /etc/pam.d/a5os-greetd")
        for ms in ((100, 400, 700) if slow else (0, 50, 100, 150, 200, 300, 400, 550, 700, 1000, 1500, 2500)):
            def arm():
                vm.type(PASSWORD + "\n")
                vm.sh(f"systemd-run -q sh -c 'sleep {ms / 1000}; systemctl suspend'")
            measured.append(f"{ms} ({attempt(vm, f'suspend {ms} ms after the password', arm, 'PM: suspend entry', True)})")
        print(f"  suspend, ms since the password{', with a check of 1 s' if slow else ''}: {', '.join(measured)}", flush=True)


def late_password(vm):
    """The right password after logind has announced sleep. Waking may not find an open session."""
    lost = []
    # Programs can delay sleep, by default for 5 s. This one takes all of its 2 s.
    vm.sh(f"mkdir -p /etc/systemd/logind.conf.d; printf '[Login]\\nInhibitDelayMaxSec=2s\\n' >/etc/systemd/logind.conf.d/test.conf; "
          "systemctl reload systemd-logind; "
          "systemd-run -q --unit=hold systemd-inhibit --what=sleep --mode=delay --who=slow --why=test sleep 600")
    vm.greeter()
    vm.sign_in(OVERLAYS + OPTIONAL)

    def accepted():
        # PAM opens the login keyring with a right password only.
        return int(vm.sh("journalctl -b -o cat -t a5os-unlock | grep -c 'unlocked login keyring'", check=False))

    def prompt():
        lock_and_wake(vm)
        time.sleep(.8)  # The fade to black swallows the first key.
        vm.key("shift")
        time.sleep(.3)

    def announce(what, text, then=lambda: None, checked=True):
        prompt()
        before = accepted()
        vm.sh("systemctl suspend")
        vm.type(text)
        vm.wake(what)
        then()
        time.sleep(1.5)
        check(not checked or accepted() > before, f"{what}: PAM did not see the right password")
        if held(vm, what, lost):
            print(f"  {what}: locked after waking", flush=True)

    announce("a password after the announcement", PASSWORD + "\n")
    announce("a password typed before sleep and sent after waking", PASSWORD, lambda: vm.key("ret"), checked=False)
    vm.sh("sed -i '1i auth optional pam_exec.so quiet /bin/sleep 3' /etc/pam.d/a5os-unlock")
    announce("a check that ends after waking", PASSWORD + "\n", lambda: time.sleep(1.5))
    vm.sh("sed -i 1d /etc/pam.d/a5os-unlock")
    check(not lost, "; ".join(lost))
    vm.unlock("late-after")
    # Sleep that is announced and then fails. The prompt refuses the password only until then.
    vm.sh("d=/run/systemd/system/systemd-suspend.service.d; mkdir -p $d; "
          "printf '[Service]\\nExecStart=\\nExecStart=/bin/false\\n' >$d/fail.conf; systemctl daemon-reload")
    prompt()
    before = accepted()
    vm.sh("systemctl suspend")
    vm.type(PASSWORD + "\n")
    vm.eventually(lambda: accepted() > before, "PAM did not see the right password", 5)
    check(not vm.ok("systemctl is-failed -q systemd-suspend"), "The password came after the announcement")
    vm.eventually(lambda: vm.ok("systemctl is-failed -q systemd-suspend"), "The suspend did not fail")
    time.sleep(1)
    check(vm.locked(), "The password opened the session during the announcement")
    vm.unlock("late-failed")
    print("  the right password unlocks after a sleep that failed", flush=True)


def refused(vm, reason, name):
    """The session ends with its reason on the screen, and Enter leads back to sign-in."""
    vm.wait(REFUSAL, name=name)
    text = vm.text()
    check(reason in text, "No reason on the console")
    check(re.search("dpkg.*configure", text), "No way to finish an interrupted update")
    check(not vm.shell_pid(), "The desktop is still open")


def logind_silent(vm):
    """logind does not answer while a session starts. No desktop may open without its listener."""
    vm.greeter()
    vm.sh("""cat >/usr/local/sbin/stall <<'SH'
#!/bin/sh
[ "$PAM_TYPE" = open_session ] || exit 0
pkill -STOP -x systemd-logind
systemd-run -q --on-active=8 pkill -CONT -x systemd-logind
SH
chmod +x /usr/local/sbin/stall; cp /etc/pam.d/a5os-greetd /root/greetd.pam
echo 'session optional pam_exec.so /usr/local/sbin/stall' >>/etc/pam.d/a5os-greetd; systemctl restart greetd""")
    vm.greeter()
    vm.type(PASSWORD + "\n")
    refused(vm, "login service could not be reached", "logind-silent")
    # It stays there until someone has read it.
    time.sleep(8)
    refused(vm, "login service could not be reached", "logind-silent")
    vm.sh("cp /root/greetd.pam /etc/pam.d/a5os-greetd")
    vm.key("ret")
    vm.greeter()
    vm.sh("systemctl restart greetd")
    vm.greeter()
    vm.sign_in(OVERLAYS + OPTIONAL)
    vm.sign_out()


def listener_lost(vm):
    """The launcher loses its connection while GNOME starts, before Shell hears requests itself."""
    vm.sh("""cat >/run/cut.py <<'PY'
import ctypes, os, socket, subprocess, time
def pids(*match):
    return subprocess.run(['pgrep', '-u', 'mira', *match], capture_output=True, text=True).stdout.split()
while not pids('-f', '^/usr/bin/gnome-session'):
    time.sleep(.005)
pid = int(pids('-x', 'session')[0])
handle = os.pidfd_open(pid)
for fd in os.listdir(f'/proc/{pid}/fd'):
    copy = ctypes.CDLL(None).syscall(438, handle, int(fd), 0)  # pidfd_getfd
    try:
        connection = socket.socket(fileno=copy)
        if 'system_bus_socket' in str(connection.getpeername()):
            connection.shutdown(socket.SHUT_RDWR)
            print('cut', fd)
    except OSError:
        pass
PY
systemd-run -q --unit=cut python3 -I /run/cut.py""")
    vm.greeter()
    vm.type(PASSWORD + "\n")
    vm.eventually(lambda: vm.ok("journalctl -b -o cat -u cut | grep -q '^cut'"), "Found no connection to cut")
    refused(vm, "The connection was closed", "listener-lost")
    vm.key("ret")
    vm.greeter()
    vm.sign_in(OVERLAYS + OPTIONAL)
    vm.sign_out()


def shell_stuck(vm):
    """Shell takes the name of its lock and then does not run for 8 s. A request meanwhile must not get lost."""
    vm.sh("""cat >/run/stuck.sh <<'SH'
until runuser -u mira -- env DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$(id -u mira)/bus \\
    busctl --user status org.gnome.Shell.ScreenShield >/dev/null 2>&1; do sleep .01; done
shell=$(pgrep -u mira -x gnome-shell)
kill -STOP $shell; sleep 6.5
loginctl lock-session $(loginctl show-user mira -p Display --value); logger -t stuck REQUEST; sleep 1.5
kill -CONT $shell
SH
systemd-run -q --unit=stuck bash /run/stuck.sh""")
    vm.greeter()
    vm.sign_in(OVERLAYS + OPTIONAL)
    vm.eventually(lambda: vm.ok("journalctl -b -o cat -t stuck | grep -q REQUEST"), "No request was sent")
    vm.eventually(vm.locked, "The request was lost", 15)
    still_locked(vm, "a request while Shell was stuck")
    vm.unlock("stuck")
    vm.sign_out()


def guesses(vm):
    """Escape may not cut PAM's delay after a wrong password short, or make the prompt unusable."""
    vm.greeter()
    vm.sign_in(OVERLAYS + OPTIONAL)
    lock_and_wake(vm)
    count = lambda: int(vm.sh("journalctl -b -o cat -t a5os-unlock | grep -c 'auth.*failure'", check=False))
    start, end = time.monotonic(), time.monotonic() + 12
    while time.monotonic() < end:
        vm.type("x\n")
        time.sleep(.13)
        vm.key("esc")
    tried, seconds = count(), time.monotonic() - start
    print(f"  {tried} passwords checked in {seconds:.0f} s with Escape after each", flush=True)
    check(tried <= seconds / 1.5 + 1, f"{tried} guesses in {seconds:.0f} s")
    check(tried, "No password was checked")
    # The next password can be typed at once. It waits for its turn.
    vm.type(PASSWORD + "\n")
    vm.eventually(lambda: not vm.locked(), "The right password did not unlock after Escape", 10)
    lock_and_wake(vm)
    vm.type("x\n")
    time.sleep(.2)
    vm.key("esc")
    vm.type(PASSWORD + "\n")
    vm.sh(f"loginctl lock-session {vm.session()}")
    time.sleep(4)
    still_locked(vm, "a request while a password waits for its turn")
    # A helper that never ends holds up the next password for 15 s, not for good.
    vm.sh("sed -i '1i auth optional pam_exec.so quiet /bin/sleep 300' /etc/pam.d/a5os-unlock")
    vm.type("x\n")
    vm.eventually(lambda: vm.ok("pgrep -x a5os-unlock"), "The helper did not start")
    vm.sh("sed -i 1d /etc/pam.d/a5os-unlock")
    vm.key("esc")
    start = time.monotonic()
    vm.type(PASSWORD + "\n")
    vm.eventually(lambda: not vm.locked(), "A stuck helper blocks the prompt", 30)
    print(f"  the right password unlocked {time.monotonic() - start:.0f} s after Escape on a stuck helper", flush=True)
    vm.sign_out()


def settings(vm):
    """Who may weaken the lock. And what happens when it fails."""
    vm.greeter()
    vm.sign_in(OVERLAYS + OPTIONAL)
    vm.user("gsettings set org.gnome.desktop.lockdown disable-lock-screen true")
    vm.user("gsettings set org.gnome.desktop.screensaver lock-enabled false")
    vm.user("gsettings set org.gnome.desktop.screensaver lock-delay 3600")
    vm.key("meta_l", "l")
    vm.unlock("own-setting-keyboard")
    vm.sh(f"loginctl lock-session {vm.session()}")
    vm.unlock("own-setting-logind")
    vm.sh("systemctl suspend")
    vm.wake("own setting")
    vm.unlock("own-setting-suspend")
    vm.user("gsettings reset-recursively org.gnome.desktop.screensaver")
    vm.user("gsettings set org.gnome.desktop.session idle-delay 3")
    vm.eventually(vm.locked, "disable-lock-screen stopped the idle lock", 60, 1)
    vm.user("gsettings set org.gnome.desktop.session idle-delay 0")
    vm.unlock("own-setting-idle")
    vm.sign_out()
    # The same key from an administrator, in the way that dconf documents.
    vm.sh("""mkdir -p /etc/dconf/profile /etc/dconf/db/local.d/locks
printf 'user-db:user\\nsystem-db:local\\n' >/etc/dconf/profile/user
printf '[org/gnome/desktop/lockdown]\\ndisable-lock-screen=true\\n' >/etc/dconf/db/local.d/00-lock
echo /org/gnome/desktop/lockdown/disable-lock-screen >/etc/dconf/db/local.d/locks/lock; dconf update""")
    vm.sign_in(OVERLAYS + OPTIONAL)
    vm.key("meta_l", "l")
    vm.sh(f"loginctl lock-session {vm.session()}")
    time.sleep(2)
    check(not vm.locked(), "An administrator could not turn the lock off")
    vm.sign_out()
    vm.sh("rm -r /etc/dconf/profile/user /etc/dconf/db/local*")
    # Shell fails to build its lock screen. The desktop may not stay open.
    install_race(vm)
    vm.sh("touch /run/race/broken")
    vm.sign_in(OVERLAYS + OPTIONAL)
    vm.sh(f"loginctl lock-session {vm.session()}")
    vm.wait(REFUSAL, name="lock-failed")
    check("could not lock the screen" in vm.text(), "No reason on the console")
    check(not vm.shell_pid(), "The desktop is still open")
    vm.key("ret")
    vm.greeter()


def frozen(vm):
    """An unreviewed Shell. Every pinned module is broken, so any use of one stops Shell."""
    vm.greeter()
    change_shell(vm, {vm.modules[name][0]: b"@@@ not JavaScript, never load this @@@@" for name in REVIEWED["resources"]})
    notice = vm.sh(f"{LIB}/session --health")
    check("Unreviewed GNOME Shell module" in notice, f"Unexpected health check: {notice}")
    vm.sh("systemctl restart greetd")
    vm.greeter(name="frozen-greeter")
    vm.type("incorrect\n")
    vm.wait("try again")
    check(not vm.session(), "A wrong password started a session")
    vm.sign_in(OVERLAYS + FROZEN + OPTIONAL)
    # The person using an older lock is told, in the notification list.
    vm.key("meta_l", "v")
    vm.wait("lock update pending", name="frozen-notice")
    vm.key("esc")
    vm.key("meta_l", "l")
    vm.unlock("frozen-keyboard")
    vm.sh(f"loginctl lock-session {vm.session()}")
    vm.unlock("frozen-logind")
    vm.sh("systemctl suspend")
    vm.wake("frozen-suspend")
    vm.unlock("frozen-suspend")
    vm.sign_out()
    vm.sign_in(OVERLAYS + FROZEN + OPTIONAL)


def recovery(vm):
    """Without GDM the text console is the only way back."""
    vm.greeter()
    faults = {
        "overlay": (f"touch {LIB}/shell/ui/unreviewed", f"rm {LIB}/shell/ui/unreviewed"),
        "pam": ("mv /etc/pam.d/a5os-unlock /root/", "mv /root/a5os-unlock /etc/pam.d/"),
        "mode": ("sed -i.saved s/parentMode/parent/ /usr/share/gnome-shell/modes/a5os.json",
                 "mv /usr/share/gnome-shell/modes/a5os.json.saved /usr/share/gnome-shell/modes/a5os.json"),
    }
    for label, (damage, command) in faults.items():
        vm.sh(damage)
        vm.sh("systemctl reset-failed greetd; systemctl restart greetd")
        vm.greeter("lock check failed", name=f"recovery-{label}")
        # Nothing accepts a password in this state, so none can start a session.
        vm.type(PASSWORD)
        console(vm)
        repair(vm, command)
        leave(vm)
        vm.wait("lock check failed")
        vm.key("ret")
        vm.greeter(name=f"recovery-{label}-repaired")
        check(not vm.session(), f"{label}: a session started by itself")
    vm.sign_in(OVERLAYS + OPTIONAL)
    vm.sign_out()
    # Sign-in cannot start at all. A text console must appear by itself.
    faults = {
        "greeter": ("chmod -x /usr/bin/a5os-greeter", "chmod +x /usr/bin/a5os-greeter"),
        "service": ("mv /etc/pam.d/a5os-greetd /root/", "mv /root/a5os-greetd /etc/pam.d/"),
    }
    for label, (damage, command) in faults.items():
        vm.sh(damage)
        vm.sh("systemctl reset-failed greetd; systemctl restart greetd")
        vm.eventually(lambda: vm.sh("systemctl is-active greetd", check=False) == "failed", "greetd kept restarting", 40)
        vm.wait("sign-in could not start", name=f"recovery-{label}")
        # Every start of greetd also restarts what watches for updates.
        failed = vm.sh("systemctl --failed --no-legend --plain | awk '{print $1}'").split()
        check(failed == ["greetd.service"], f"Failed units: {failed}")
        check(re.search("dpkg.*configure", vm.text()), "No way to finish an interrupted update")
        log_in(vm)
        repair(vm, command)
        vm.type("clear; sudo systemctl reset-failed greetd; sudo systemctl restart greetd\n")
        vm.greeter(name=f"recovery-{label}-repaired")
        check(vm.sh("systemctl is-active getty@tty7", check=False) == "inactive", "The text console stayed open")
        check(vm.ok("systemctl is-active -q a5os-shell-check.path"), "Nothing watches for updates")
        vm.sign_in(OVERLAYS + OPTIONAL)
        vm.sign_out()


def accounts(vm):
    """Account policy, with several local accounts."""
    vm.greeter()
    vm.sh("""for name in stale gone barred; do useradd -m -s /bin/bash $name; echo "$name:sample-4711" | chpasswd; done
chage -d 0 stale; chage -E 1 gone; usermod -L barred; systemctl restart greetd""")

    def choose(name):
        vm.greeter("username|account")
        vm.type(name + "\n")
    choose("root")
    vm.wait("check your local username", name="root")
    for name in ("gone", "barred"):
        vm.sh("systemctl reset-failed greetd; systemctl restart greetd")
        choose(name)
        vm.wait(name)
        vm.type(PASSWORD + "\n")
        vm.wait("try again|expired|unavailable|failed", name=name)
        check(not vm.session(name), f"{name} signed in")
    vm.sh("systemctl reset-failed greetd; systemctl restart greetd")
    choose("stale")
    vm.wait("stale")
    vm.type(PASSWORD + "\n")
    vm.wait("current password", name="stale-change")
    check(not vm.session("stale"), "An expired password started a session")
    replacement = "fresh-Word-88"
    vm.type(PASSWORD + "\n")
    vm.wait("new password")
    vm.type(replacement + "\n")
    vm.wait("retype")
    vm.sign_in(OVERLAYS + OPTIONAL, replacement, "stale")
    vm.key("meta_l", "l")
    # Unlocking checks the account again, now with the new password.
    vm.unlock("stale", replacement, "stale", wrong=PASSWORD)
    # A password that becomes too old while the session is open still unlocks it.
    # Sign-in asks for a new one. An expired account stays out.
    vm.sh("chage -M 30 -d $(date -d '-31 days' +%F) stale")
    vm.key("meta_l", "l")
    vm.unlock("aged", replacement, "stale")
    vm.sh(f"chage -E 1 stale; loginctl lock-session {vm.session('stale')}")
    vm.eventually(lambda: vm.locked("stale"), "Not locked")
    vm.eventually(lambda: vm.key("shift") or "stale" in vm.text(), "No password prompt", 20, .3)
    vm.type(replacement + "\n")
    vm.wait("try again", name="expired-account")
    check(vm.locked("stale"), "An expired account unlocked its session")
    vm.sh("chage -E -1 stale")
    vm.eventually(lambda: vm.locked("stale"), "Unlocked without a password")
    vm.unlock("aged-again", replacement, "stale")
    vm.sign_out("stale")
    choose("stale")
    vm.wait("stale")
    vm.type(replacement + "\n")
    vm.wait("current password", name="aged-sign-in")


SCENARIOS = {f.__name__: f for f in (desktop, race, race_asleep, early, early_asleep, late_password, logind_silent, listener_lost, shell_stuck,
                                      guesses, settings, guard, frozen, layout, recovery, sleep, accounts)}


def main():
    image, out, *names = sys.argv[1:]
    image, out = Path(image), Path(out)
    modules = json.loads((image / "modules.json").read_text())
    failed = []
    for name in names or SCENARIOS:
        start = time.monotonic()
        with Guest(image, out / name) as vm:
            vm.modules, vm.image = modules, image
            try:
                SCENARIOS[name](vm)
                result = "passed"
            except Exception as error:
                failed.append(name)
                result = f"FAILED: {error}"
                try:
                    vm.shot("failure")
                    (vm.work / "journal").write_text(vm.sh("journalctl -b --no-pager -o short-monotonic | tail -400", check=False))
                except Exception:
                    pass
        print(f"{name}: {result} ({time.monotonic() - start:.0f} s)", flush=True)
    if failed:
        raise SystemExit("Failed: " + ", ".join(failed))


if __name__ == "__main__":
    main()
