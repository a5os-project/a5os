"""Drive one disposable QEMU guest by keyboard, screen text and serial console."""
import ctypes, json, os, re, shutil, signal, socket, subprocess, time
from pathlib import Path
OVMF = Path('/usr/share/OVMF')
SHIFT = {'!':'1','@':'2','#':'3','$':'4','%':'5','^':'6','&':'7','*':'8','(':'9',')':'0','_':'minus','+':'equal',
         '{':'bracket_left','}':'bracket_right',':':'semicolon','"':'apostrophe','<':'comma','>':'dot','?':'slash','|':'backslash','~':'grave_accent'}
PLAIN = {' ':'spc','\n':'ret','-':'minus','=':'equal','[':'bracket_left',']':'bracket_right',';':'semicolon',"'":'apostrophe',
         ',':'comma','.':'dot','/':'slash','\\':'backslash','`':'grave_accent','\t':'tab'}
# The text console follows the keyboard chosen in setup. These are the keys for
# the characters that console() types, and what a password's keys really gave.
LAYOUTS = {'us': ({}, {}),
           'dk': ({'-': ('slash',), ';': ('shift', 'comma'), ':': ('shift', 'dot'), '&': ('shift', '6'),
                   '@': ('alt_r', '2'), "'": ('backslash',)}, {'-': '+'})}
# The password as set in setup, typed on a console that wrongly kept US keys.
US = {'dk': {'-': ('shift', 'equal')}}
# What follows a text sign-in: the prompt, Debian's notice or Ubuntu's.
SIGNED_IN = (r'ira.{1,2}a.os', 'absolutely no warranty', 'apt list --upgradable')


def stalled():
    """How much of the last 10 seconds jobs in the same slice waited for memory, in percent.

    Guests on a computer that swaps are many times slower. Their timing means nothing.
    """
    own = Path('/sys/fs/cgroup' + Path('/proc/self/cgroup').read_text().strip().rsplit('::', 1)[-1])
    values = [0.0]
    for group in (own, *own.parents):
        try: values.append(float(re.search(r'some avg10=([0-9.]+)', (group / 'memory.pressure').read_text())[1]))
        except (OSError, TypeError): pass
        if group.name.endswith('.slice') and group.name not in ('app.slice', 'user.slice'): break
    return max(values)


class VM:
    worst = 0.0  # The highest value of stalled() while waiting for a guest, over all guests.
    loaded = True  # Only guests started below have this firmware. Others keep their own way.

    def __init__(self, work, disk, *extra, iso=None, net=False, mem=4096, smp=4, secure=True, vga='virtio', layout='us', more=()):
        self.keys, self.typed = LAYOUTS[layout]
        self.layout, self.wrong_console = layout, False
        self.work = Path(work); self.work.mkdir(parents=True, exist_ok=True)
        vars_ = self.work / 'vars.fd'
        if not vars_.exists():
            shutil.copyfile(OVMF / ('OVMF_VARS_4M.ms.fd' if secure else 'OVMF_VARS_4M.fd'), vars_)
        code = OVMF / ('OVMF_CODE_4M.ms.fd' if secure else 'OVMF_CODE_4M.fd')
        self.serial_path = self.work / 'serial'
        self.serial_path.unlink(missing_ok=True)
        args = ['qemu-system-x86_64', '-machine', 'q35,accel=kvm,smm=on', '-cpu', 'host', '-smp', str(smp), '-m', str(mem),
                '-display', 'none', '-vga', vga, '-global', 'driver=cfi.pflash01,property=secure,value=on', '-qmp', 'stdio',
                '-drive', f'if=pflash,unit=0,format=raw,readonly=on,file={code}', '-drive', f'if=pflash,unit=1,format=raw,file={vars_}',
                '-drive', f'if=none,id=os,format={"qcow2" if str(disk).endswith("qcow2") else "raw"},file={disk},cache=unsafe,discard=unmap',
                '-device', 'virtio-blk-pci,drive=os,serial=A5VM0001,bootindex=2',
                '-chardev', f'socket,id=ser,path={self.serial_path},server=on,wait=off,logfile={self.work}/serial.log', '-serial', 'chardev:ser']
        # The traffic is recorded, so that a check can tell whom the guest asked for.
        args += ['-netdev', 'user,id=net0', '-device', 'virtio-net-pci,netdev=net0',
                 '-object', f'filter-dump,id=dump,netdev=net0,file={self.work}/net.pcap'] if net else ['-nic', 'none']
        if iso:
            args += ['-drive', f'if=none,id=iso,format=raw,file={iso},readonly=on', '-device', 'virtio-blk-pci,drive=iso,serial=A5MEDIA1,bootindex=1',
                     '-fw_cfg', 'name=opt/a5os/timing,string=1']
        for i, path in enumerate(extra):
            args += ['-drive', f'if=none,id=x{i},format=raw,file={path},readonly=on', '-device', f'virtio-blk-pci,drive=x{i},serial=EXTRA{i}']
        args += more
        # The guest ends with its test, however that ends. A forgotten one slows down all others.
        libc = ctypes.CDLL(None)
        self.p = subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
                                  preexec_fn=lambda: libc.prctl(1, signal.SIGTERM))  # PR_SET_PDEATHSIG
        self.qmp('qmp_capabilities')
        self.ser, self.loaded, self.began = None, False, time.monotonic()

    def __enter__(self): return self
    def __exit__(self, *_):
        self.p.terminate()
        try: self.p.wait(10)
        except subprocess.TimeoutExpired: self.p.kill()

    def qmp(self, name, /, **a):
        self.p.stdin.write(json.dumps({'execute': name, 'arguments': a}) + '\n'); self.p.stdin.flush()
        while line := self.p.stdout.readline():
            r = json.loads(line)
            if 'error' in r: raise RuntimeError(r['error'])
            if 'return' in r: return r['return']
        raise RuntimeError('QEMU stopped')

    def link(self, up):
        """Plug the network cable in or out."""
        self.qmp('set_link', name='net0', up=up)

    def hold(self, code, down=True):
        self.qmp('input-send-event', events=[{'type': 'key', 'data': {'down': down, 'key': {'type': 'qcode', 'data': code}}}])

    def key(self, *codes):
        ev = [{'type': 'key', 'data': {'down': d, 'key': {'type': 'qcode', 'data': c}}} for d in (True, False) for c in (codes if d else codes[::-1])]
        self.qmp('input-send-event', events=ev)

    def type(self, text, delay=.05, keys={}):
        for c in text:
            if c in keys: self.key(*keys[c])
            elif c in SHIFT: self.key('shift', SHIFT[c])
            elif c.isupper(): self.key('shift', c.lower())
            else: self.key(PLAIN.get(c, c))
            time.sleep(delay)

    def shot(self, name='frame'):
        path = self.work / f'{name}.png'
        self.qmp('screendump', filename=str(path), format='png')
        return path

    def _firmware(self):
        """Start once more if the virtual firmware hangs before it loads anything.

        It does so on some hosts, mostly with a second drive. Nothing of A5OS has run
        by then. Later hangs are left alone, since they could be a real fault.
        """
        if self.loaded or b'BdsDxe' in (self.work / 'serial.log').read_bytes(): self.loaded = True
        elif time.monotonic() - self.began > 25:
            print('NOTE the virtual firmware hung before it loaded anything, so this guest was started again', flush=True)
            self.loaded = True
            self.qmp('system_reset')

    def text(self):
        # One thread. Several fight over the CPU limit of a test job and need minutes.
        return subprocess.run(['tesseract', self.shot(), 'stdout', '--psm', '6'], capture_output=True, text=True, timeout=120,
                              env={**os.environ, 'OMP_THREAD_LIMIT': '1'}).stdout

    def wait(self, *needles, timeout=60, name=None):
        end, screens = time.monotonic() + timeout, []
        while time.monotonic() < end:
            seen = self.text()
            self._firmware()
            VM.worst = max(VM.worst, stalled())
            if seen not in screens: screens.append(seen)
            for n in needles:
                if re.search(n, seen, re.I | (re.M if n.startswith('^') else 0)):
                    if name: shutil.copyfile(self.work / 'frame.png', self.work / f'{name}.png')
                    return n
            time.sleep(.3)
        self.shot('timeout')
        # QEMU on some hosts sleeps before the firmware runs. That says nothing about A5OS.
        if b'BdsDxe' not in (self.work / 'serial.log').read_bytes(): screens.append('THE FIRMWARE NEVER STARTED')
        raise RuntimeError(f'{needles} not on screen. The last ones: {[s[-400:] for s in screens[-4:]]!r}')

    # A root shell on the serial port, enabled by typing on a text console.
    def console(self, user, password, vt='f3'):
        # Wait for every prompt. A busy host can take many seconds for each.
        self.key('ctrl', 'alt', vt); keys, secret = self.keys, {}
        for attempt in range(4):
            self.wait(r'login:[\s_-]*$', timeout=60); self.type(user + '\n')
            self.wait(r'pass.{1,2}ord:[\s_-]*$', timeout=30); self.type(password + '\n', keys=secret)
            # The console font turns m into n and w into u for the text recognition.
            # Look only for words without them, or for the end of Debian's notice.
            # Judge the newest answer only. Older refusals stay on the screen.
            refused = r'incorrect\s+\S+\s+login:[\s_-]*$'
            if self.wait(*SIGNED_IN, refused, timeout=60) != refused: break
            # A right password must work, so report it. Then try US keys to tell why.
            self.shot(f'text-sign-in-refused-{attempt + 1}')
            print(f'NOTE text sign-in {attempt + 1} was refused', flush=True)
            if self.layout in US and attempt % 2 == 0: keys, secret = {}, US[self.layout]
            else: keys, secret = self.keys, {}
        else: raise RuntimeError('text sign-in was refused four times')
        self.wrong_console = keys is not self.keys
        self.type("clear; sudo -S -p sec''ret: systemctl start serial-getty@ttyS0 && echo ser''ial-is-on\n", keys=keys)
        # The console reader can insert a space before the colon. Only match
        # the prompt on its own line, never the command that requested it.
        prompt = r'^\s*secret\s*:'
        if self.wait(prompt, 'serial.is.on', timeout=30) == prompt:
            self.type(password + '\n', keys=secret); self.wait('serial.is.on', timeout=30)
        # The console restarts after a logout and takes the screen back from a
        # switch made at the same moment.
        self.type('exit\n'); time.sleep(2); self.key('ctrl', 'alt', 'f7')
        password = ''.join(self.typed.get(c, c) for c in password)
        if self.ser: self.ser.close()  # From before a restart.
        self.ser = socket.socket(socket.AF_UNIX); self.ser.connect(str(self.serial_path))
        for attempt in range(6):  # The port can lose what arrives while it wakes.
            self.ser.sendall(b'\n')
            try: self._until(b'login: ', 8); break
            except RuntimeError:
                if attempt == 5: raise
        self.ser.sendall(user.encode() + b'\n'); self._until(b'assword: ', 30, '密码'.encode())
        self.ser.sendall(password.encode() + b'\n')
        for attempt in range(10):  # Prompts differ between systems. An answer does not.
            self.ser.sendall(b"echo sh''ell-answers\n")
            try: self._until(b'shell-answers', 6); break
            except RuntimeError:
                if attempt == 9: raise
        self.ser.sendall(b"exec sudo -S -p sec''ret: bash --norc --noprofile\n")
        if b'# ' not in self._until(b'secret:', 30, b'# '):
            self.ser.sendall(password.encode() + b'\n'); self._until(b'# ', 30)
        self.ser.sendall(b"stty -echo; PS1=; PS2=; bind 'set enable-bracketed-paste off' 2>/dev/null; "
                         b"export TERM=dumb PAGER=cat LC_ALL=C.UTF-8; echo rea''dy\n")
        self._until(b'ready', 30); self._drain()
        # Keys typed from here on must reach the desktop, not a login prompt.
        if (active := self.sh('cat /sys/class/tty/tty0/active')) != 'tty7':
            raise RuntimeError(f'the screen shows {active}, not the desktop')

    def _drain(self):
        out = b''
        self.ser.settimeout(.4)
        try:
            while chunk := self.ser.recv(65536): out += chunk
        except TimeoutError: pass
        return out

    def _until(self, needle, timeout, other=None):
        out = b''; end = time.monotonic() + timeout; self.ser.settimeout(.5)
        while time.monotonic() < end:
            try: out += self.ser.recv(65536)
            except TimeoutError: continue
            if needle in out or other and other in out: return out
        raise RuntimeError(f'serial: no {needle!r} in {out[-800:]!r}')

    def sh(self, command, timeout=60, check=True):
        tag = os.urandom(4).hex()
        self.ser.sendall(f'{{ {command}\n}} </dev/null 2>&1; echo "@{tag}:$?@"\n'.encode())
        out = b''; end = time.monotonic() + timeout; self.ser.settimeout(.5)
        while not (m := re.search(rb'@' + tag.encode() + rb':(\d+)@', out)):
            if time.monotonic() > end: raise RuntimeError(f'{command!r} timed out, machine {self.qmp("query-status")["status"]}: {out[-800:]!r}')
            try: out += self.ser.recv(65536)
            except TimeoutError: pass
        text = out[:m.start()].decode(errors='replace').replace('\r\n', '\n').strip()
        if check and int(m[1]): raise RuntimeError(f'{command!r} exited {int(m[1])}: {text[-1500:]}')
        return text

    def slept(self, timeout=12):
        """Wait for a real suspend, then wake the machine. False if it never slept."""
        end = time.monotonic() + timeout
        while self.qmp('query-status')['status'] != 'suspended':
            if time.monotonic() > end: return False
            time.sleep(.1)
        time.sleep(1); self.qmp('system_wakeup')
        while self.qmp('query-status')['status'] != 'running': time.sleep(.1)
        return True

    def until_session(self, find, timeout=60):
        """Wait for a signed-in desktop without leaving it."""
        end = time.monotonic() + timeout
        while True:
            try: return find(self)
            except Exception:
                if time.monotonic() > end: raise
                time.sleep(1)

    def lost_power(self, timeout=300):
        """Wait for the guest to restart itself without shutting down."""
        # QEMU stops writing the log when a connected reader falls a few hundred bytes behind.
        if self.ser: self.ser.close(); self.ser = None
        log = self.work / 'serial.log'
        starts, end = log.read_bytes().count(b'BdsDxe: starting'), time.monotonic() + timeout
        while log.read_bytes().count(b'BdsDxe: starting') == starts:
            if time.monotonic() > end:
                self.shot('never-restarted')
                raise RuntimeError('the guest never restarted')
            # QEMU 11.0.3 can sleep before the firmware runs, until someone asks it something.
            self.qmp('query-status')
            time.sleep(.2)

    def poweroff(self, timeout=60):
        self.qmp('system_powerdown'); self.p.wait(timeout)
