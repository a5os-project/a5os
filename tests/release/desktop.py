"""Idle lock, dead keys during setup and Chinese input."""
import json
import re
import struct
import time

USER = ('runuser -u mira -- env XDG_CURRENT_DESKTOP=A5OS:GNOME XDG_RUNTIME_DIR=/run/user/1000 '
        'DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus')
# What setup leaves out of a secret on a Danish keyboard. The first three keys only
# prepare an accent, and Space afterwards gives the bare symbol.
REFUSED = {'~': (('alt_r', 'bracket_right'), ('spc',)), '^': (('shift', 'bracket_right'), ('spc',)),
           '`': (('shift', 'equal'), ('spc',)), 'å': (('bracket_left',),), 'æ': (('semicolon',),), 'ø': (('apostrophe',),)}
# A window with one text field. Each change goes to a file the test can read.
FIELD = '''import gi
from pathlib import Path
gi.require_version('Gtk', '4.0')
from gi.repository import Gtk
def start(app):
    entry = Gtk.Entry()
    entry.connect('changed', lambda e: open('/tmp/typed', 'w').write(e.get_text()))
    window = Gtk.ApplicationWindow(application=app, title='Typing test', child=entry, default_width=500)
    window.present()
    entry.grab_focus()
    layout = entry.create_pango_layout('你好，中文输入法')
    Path('/tmp/missing-glyphs').write_text(str(layout.get_unknown_glyphs_count()))
app = Gtk.Application(application_id='org.a5os.TypingTest')
app.connect('activate', start)
app.run()
'''


def idle(vm, session, password, check):
    def locked():
        return vm.sh(f'loginctl show-session {session} -p LockedHint --value') == 'yes'

    def setting(schema, key):
        return vm.sh(f'{USER} gsettings get {schema} {key}').split()[-1]

    minutes = int(setting('org.gnome.desktop.session', 'idle-delay')) / 60
    settings = [setting('org.gnome.desktop.screensaver', key) for key in ('lock-enabled', 'lock-delay')]
    check('a new account locks by itself', 0 < minutes <= 15 and settings == ['true', '0'],
          f'after {minutes:g} minutes, enabled and extra delay {settings}')
    # The same path with a shorter wait. GNOME fades the screen for 10 seconds first.
    vm.key('shift')
    vm.sh(f'{USER} gsettings set org.gnome.desktop.session idle-delay 8')
    for _ in range(5):
        time.sleep(4)
        vm.key('shift')
    check('it stays open while someone uses it', not locked())
    began = time.monotonic()
    while not locked() and time.monotonic() - began < 60:
        time.sleep(.5)
    check('it locks when nobody does', locked(), f'after {time.monotonic() - began:.0f} s')
    vm.key('shift')
    time.sleep(2)
    vm.shot('idle-lock')
    check('a key press shows the lock, not the desktop', locked())
    vm.type(password + '\n')
    time.sleep(4)
    check('the password opens it again', not locked())


def refused(vm, check):
    """Setup waits for a disk passphrase, with a Danish keyboard."""
    for symbol, keys in REFUSED.items():
        for key in keys:
            vm.key(*key)
        try:
            seen = vm.wait('dead key', 'accented', timeout=6, name=f'refused-{ord(symbol)}')
        except RuntimeError as error:
            seen = str(error)
        check(f'{symbol} is refused with a reason', seen in ('dead key', 'accented'), seen)
        vm.key('ctrl', 'u')  # A refused field stays blocked until then.
        time.sleep(.5)


def dropped(vm, symbol, check):
    """Nobody looks up after every key. Whoever types this twice, hidden, believes
    that the symbol is part of the passphrase, and startup would then refuse it."""
    for _ in range(2):
        vm.type('horse')
        for key in REFUSED[symbol]:
            vm.key(*key)
        vm.type('battery7\n')
        time.sleep(1)
    screen = vm.text()
    vm.shot(f'dropped-{ord(symbol)}')
    check(f'a passphrase that lost its {symbol} is not accepted', 'create your account' not in screen.lower(), screen[-900:])


def chinese(vm, check):
    language = vm.sh("tr '\\0' '\\n' </proc/$(pgrep -u mira -x gnome-shell | head -1)/environ | grep ^LANG=")
    check('the desktop runs in Chinese', language == 'LANG=zh_CN.UTF-8', language)
    # A Latin UI font may come first until the renderer asks for actual Han
    # characters. Require a CJK match for 中文你好 and check GTK's layout below.
    font = vm.sh("fc-match -f '%{family}' 'sans-serif:lang=zh-cn:charset=4e2d 6587 4f60 597d'")
    check('Chinese text has a font', 'CJK' in font, font)
    status = vm.sh("dpkg-query -W -f='${db:Status-Status}' ibus-libpinyin", check=False)
    check('Pinyin is installed', status == 'installed', status)
    sources = vm.sh(f'{USER} gsettings get org.gnome.desktop.input-sources sources')
    check('Pinyin is ready alongside the sign-in keyboard',
          sources.startswith("[('xkb', 'us'),") and "('ibus', 'libpinyin')" in sources, sources)
    vm.sh(f'''cat >/tmp/field.py <<'E'
{FIELD}E
{USER} WAYLAND_DISPLAY=wayland-0 systemd-run --user -q python3 /tmp/field.py''')
    time.sleep(6)
    vm.shot('before-typing')
    missing = vm.sh('cat /tmp/missing-glyphs', check=False)
    check('GTK renders all Chinese characters in the text field', missing == '0', missing)
    # Use the desktop shortcut, without reconfiguring the new account.
    vm.key('meta_l', 'shift', 'spc')
    time.sleep(2)
    vm.type('nihao', delay=.2)
    time.sleep(2)
    vm.shot('pinyin')
    vm.key('spc')
    time.sleep(2)
    typed = vm.sh('cat /tmp/typed', check=False)
    check('typing nihao gives Chinese', typed == '你好', typed)


# Names that only agent clients and their installers would look up.
CLIENT_HOSTS = 'anthropic|claude|openai|chatgpt|codex|npmjs|nodejs|github|gemini|ollama'


def asked_names(path):
    """Host names in the DNS questions of a packet capture."""
    data, names, at = path.read_bytes(), set(), 24
    while at + 16 <= len(data):
        size = struct.unpack_from('<I', data, at + 8)[0]
        packet, at = data[at + 16:at + 16 + size], at + 16 + size
        kind = packet[12:14]
        if kind == b'\x08\x00' and packet[23] == 17:
            udp = 14 + (packet[14] & 15) * 4
        elif kind == b'\x86\xdd' and packet[20] == 17:
            udp = 14 + 40
        else:
            continue
        if struct.unpack_from('>H', packet, udp + 2)[0] != 53:
            continue
        labels, place = [], udp + 8 + 12
        while place < len(packet) and 0 < (length := packet[place]) < 64:
            labels.append(packet[place + 1:place + 1 + length].decode('ascii', 'replace'))
            place += length + 1
        names.add('.'.join(labels))
    return sorted(names)


def agents(vm, start, check):
    time.sleep(45)  # Longer than any delayed start of the session.
    screen = vm.text()
    vm.shot(f'{start}-start-settled')
    check(f'{start} start: no agent dialog or notice', not re.search(r'\bagents?\b|\bclaude\b|\bcodex\b|\ballow\b', screen, re.I), screen[-600:])
    running = vm.sh(r'''for p in /proc/[0-9]*; do
  line="$(readlink $p/exe) $(tr '\\0' ' ' <$p/cmdline)"
  case "$line" in */usr/lib/a5os/agent*|*/usr/bin/agent-*|*a5os-agent*|*a5os-broker*|*claude*|*codex*) echo "$line" ;; esac
done 2>/dev/null; find /sys/fs/cgroup -path '*a5osagents.slice*' -name cgroup.procs -exec cat {} +''', check=False)
    check(f'{start} start: no agent program runs', not running, running)
    # The desktop part and the limits belong to the system. They only wait.
    failed = vm.sh('systemctl show a5os-agent-limits -p Result --value; systemctl is-enabled a5os-agent-limits', check=False)
    check(f'{start} start: the resource limits are set', failed.splitlines()[:1] == ['success'], failed)
    files = vm.sh('cd /home/mira; find . -newer /etc/machine-id \\( -iname "*claude*" -o -iname "*codex*" -o -iname "*mcp*" -o -path "*node_modules*" '
                  '-o -path "./.local/bin/*" -o -path "./Agents/*" \\) | head -20', check=False)
    check(f'{start} start: no client is installed or configured', not files, files)
    names = asked_names(vm.work / 'net.pcap')
    check(f'{start} start: no client service is looked up', names and not re.search(CLIENT_HOSTS, ' '.join(names)), f'looked up: {names}')


WINDOW = '''import gi, sys
gi.require_version('Gtk', '4.0')
from gi.repository import Gio, Gtk
name = sys.argv[1]
def start(app):
    entry = Gtk.Entry()
    entry.connect('changed', lambda e: open('/tmp/typed-' + name, 'w').write(e.get_text()))
    Gtk.ApplicationWindow(application=app, title='Window ' + name, child=entry, default_width=420).present()
    entry.grab_focus()
app = Gtk.Application(application_id='org.a5os.Test' + name, flags=Gio.ApplicationFlags.NON_UNIQUE)
app.connect('activate', start)
app.run()
'''


def typed(vm, name):
    return vm.sh(f'cat /tmp/typed-{name}', check=False)


def switching(vm, check):
    vm.sh(f"cat >/tmp/window.py <<'E'\n{WINDOW}E")
    for name in ('One', 'Two'):
        vm.sh(f'{USER} WAYLAND_DISPLAY=wayland-0 systemd-run --user -q --unit=test-{name} python3 /tmp/window.py {name}')
        time.sleep(4)
    vm.type('a')
    time.sleep(.5)
    vm.hold('alt')
    vm.key('tab')
    time.sleep(1)
    screen = vm.text()
    vm.shot('alt-tab')
    vm.hold('alt', False)
    time.sleep(1)
    vm.type('b')
    time.sleep(1)
    seen = {name: typed(vm, name) for name in ('One', 'Two')}
    check('Alt+Tab shows the open windows', 'window one' in screen.lower() and 'window two' in screen.lower(), screen[-500:])
    check('Alt+Tab moves the keyboard to the other window', seen == {'One': 'b', 'Two': 'a'}, seen)


def crash(vm, check):
    """Calculator, started like a person would, crashes while someone types in another window."""
    vm.key('meta_l')
    time.sleep(1.5)
    vm.type('calculator', delay=.1)
    time.sleep(1.5)
    vm.shot('launcher')
    vm.key('ret')
    time.sleep(5)
    vm.shot('calculator')
    process = vm.sh('pgrep -u mira -x a5os-calculator', check=False)
    check('Calculator opens from Lumen', process, vm.text()[-300:])
    if not process:
        return
    vm.hold('alt')
    vm.key('tab')
    vm.hold('alt', False)
    time.sleep(1)
    vm.type('x')
    time.sleep(.5)
    before = {name: typed(vm, name) for name in ('One', 'Two')}
    name = next((name for name, text in before.items() if text.endswith('x')), 'One')
    text = 'the quick brown fox jumps over the lazy dog again and again'
    vm.type(text[:15], delay=.1)
    # Rust catches the first SIGSEGV that no memory access caused, and goes on.
    vm.sh(f'kill -ABRT {process}')
    vm.type(text[15:], delay=.15)
    time.sleep(3)
    screen = vm.text()
    vm.shot('crash-window')
    check('Calculator is gone', not vm.sh('pgrep -u mira -x a5os-calculator', check=False))
    check('a window says which app closed', re.search('calculator closed unexpectedly', screen, re.I), screen[-600:])
    check('typing goes on undisturbed', typed(vm, name) == before[name] + text, f'{name}: {typed(vm, name)!r}')
    cores = vm.sh('coredumpctl list --no-pager --json=short 2>&1', check=False)  # The table shortens names.
    crashed = [core['exe'] for core in json.loads(cores)] if cores.startswith('[') else []
    check('only Calculator crashed', crashed == ['/usr/bin/a5os-calculator'], cores)


def sign_out(vm, number, check):
    """Leave with several apps open, as someone in a hurry does."""
    for app in ('org.a5os.Editor', 'org.a5os.Settings', 'com.mitchellh.ghostty', 'org.a5os.Monitor'):
        vm.sh(f'{USER} WAYLAND_DISPLAY=wayland-0 systemd-run --user -q --scope gtk-launch {app} >/dev/null 2>&1 &')
        time.sleep(2)
    time.sleep(3)
    vm.shot(f'before-sign-out-{number}')
    vm.sh(f'echo sign-out-{number} | systemd-cat -t release-test; {USER} gnome-session-quit --logout --no-prompt', check=False)
    time.sleep(8)
    log = vm.sh(f"journalctl -b -q --no-pager -o cat | sed -n '/^sign-out-{number}$/,$p' | grep -iE 'segfault|dumped core|SIGSEGV|SIGABRT|"
                "Shell@.*(Failed|Main process exited)|g_object_unref: assertion' | head -8", check=False)
    check(f'sign-out {number}: nothing crashes', not log, log)
    check(f'sign-out {number}: the extensions stay on',
          vm.sh("runuser -u mira -- env XDG_CURRENT_DESKTOP=A5OS:GNOME dbus-run-session gsettings get org.gnome.shell disable-user-extensions 2>/dev/null",
                check=False).endswith('false'))


def own_extensions(vm, label, check):
    """GNOME switches off everything a user enabled when its desktop fails within a
    minute of the start. Lumen and the lock decoration are enabled that way, and the
    setting stays. Ending a session on purpose must not count as a failure."""
    off = vm.sh(f'{USER} gsettings get org.gnome.shell disable-user-extensions')
    # The lock decoration is enabled now and only becomes active on the lock screen.
    enabled = vm.sh(f'{USER} gnome-extensions list --enabled', check=False).split()
    why = ''
    if off != 'false':
        # The session before is in this start's journal after signing out, else in the last one.
        why = vm.sh("for boot in 0 -1; do journalctl -b $boot -q --no-pager -o short-monotonic | "
                    "grep -E 'org.gnome.Shell[@-]|disable-extensions|dumped core|segfault|Shutting down GNOME' | tail -8 | cut -c1-220; done", check=False)
    check(f'{label}: GNOME did not switch the extensions off', off == 'false', f'{off} {why}')
    check(f'{label}: Lumen and the lock decoration are on', {'lumen@local', 'lock@a5os'} <= set(enabled), enabled)
    vm.key('meta_l')
    time.sleep(1.5)
    vm.type('calculator', delay=.1)
    time.sleep(1.5)
    screen = vm.text()
    vm.shot('lumen-' + re.sub(r'\W+', '-', label))
    # OCR sometimes joins the words in "New window". Also open the result
    # and check that this search actually launched Calculator in the guest.
    check(f'{label}: Lumen opens and finds an app', re.search(r'new\s*window', screen, re.I), screen[:500])
    calculator = 'pgrep -u mira -x a5os-calculator'
    before = vm.sh(calculator, check=False)
    vm.key('ret')
    time.sleep(5)
    after = vm.sh(calculator, check=False)
    check(f'{label}: the result launches Calculator', not before and after.isdecimal(), f'before {before!r}, after {after!r}')
    if off != 'false':  # The setting stays. Let the next round speak for itself.
        vm.sh(f'{USER} gsettings set org.gnome.shell disable-user-extensions false; sync')
    vm.key('esc')
    vm.key('esc')
    time.sleep(1)


def hang(vm):
    """The desktop no longer ends when asked, as on a computer that is far too slow.

    systemd kills it after five seconds, which GNOME takes for a crash. Stopping the
    process would not do, since systemd wakes it first. Found by the hardware team.
    """
    armed = vm.sh('test -e /run/user/1000/gnome-shell-disable-extensions && echo armed', check=False)
    if armed != 'armed':
        raise RuntimeError('The first minute was over before the desktop could be slowed down')
    vm.sh("""pid=$(pgrep -u mira -x gnome-shell | head -1)
gdb -p "$pid" -batch -ex 'set confirm off' -ex 'call ((void *(*)(int, long)) signal)(15, 1)' >/dev/null 2>&1
(( 0x$(sed -n 's/^SigIgn:[[:space:]]*//p' "/proc/$pid/status") >> 14 & 1 ))""", timeout=60)


def was_killed(vm, boot):
    """Whether systemd really had to kill the desktop of the last session."""
    return vm.sh(f"journalctl -b {boot} -q --no-pager -o cat | grep -E 'org.gnome.Shell@.*(timed out|status=9|Failed with result)' | tail -4", check=False)


def open_x11_app(vm):
    """From the next sign-in on, a small X11 program is open.

    Xwayland then stays until the session ends. If it goes before Shell does, Shell
    can wait for it forever and has to be killed. Found by the hardware team.
    """
    vm.sh("""mkdir -p /home/mira/.config/autostart
printf '[Desktop Entry]\\nType=Application\\nName=X11 test\\nExec=xmessage -buttons ok:0 x11\\n' >/home/mira/.config/autostart/x11.desktop
chown -R mira: /home/mira/.config; sync""")


def x11_open(vm):
    return bool(vm.sh('pgrep -u mira -x xmessage && pgrep -u mira -x Xwayland', check=False))
