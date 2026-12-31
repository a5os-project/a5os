#!/usr/bin/python3 -I
"""Drive the guest of tests/snapshot/run through its serial port, boot menu included.

Usage: check.py WORK [prepare | CHECK[:LAYOUT]...]
"""
import ctypes
import json
import os
from pathlib import Path
import re
import shutil
import signal
import socket
import subprocess
import sys
import time

PHRASE = 'correct horse'
LAYOUTS = ('plain', 'encrypted')
FIRMWARE = [Path(folder) for folder in (os.environ.get('VMBASE', '/usr') + '/share/OVMF', '/usr/share/OVMF')]
# The menus of the program, as GRUB shows them.
BACK, TODAY, GO = 'Go back to an earlier system', time.strftime('%Y'), 'Go back to '


def firmware(name):
    return next(folder / name for folder in FIRMWARE if (folder / name).exists())


class Guest:
    def __init__(self, work, disk, *extra, options=(), log='serial.log'):
        self.work, self.seen = work, ''
        self.path = work / 'serial'
        self.path.unlink(missing_ok=True)
        self.log = (work / log).open('ab')
        drives = []
        if '-kernel' not in options:
            variables = work / f'{disk.stem}.fd'
            if not variables.exists():
                shutil.copyfile(firmware('OVMF_VARS_4M.ms.fd'), variables)
            drives = ['-global', 'driver=cfi.pflash01,property=secure,value=on',
                      '-drive', f'if=pflash,unit=0,format=raw,readonly=on,file={firmware("OVMF_CODE_4M.ms.fd")}',
                      '-drive', f'if=pflash,unit=1,format=raw,file={variables}']
        for index, path in enumerate((disk, *extra)):
            kind = 'qcow2' if path.suffix == '.qcow2' else 'raw'
            drives += ['-drive', f'if=none,id=d{index},format={kind},file={path},cache=writeback,discard=unmap',
                       '-device', f'virtio-blk-pci,drive=d{index},bootindex={index + 1}']
        libc = ctypes.CDLL(None)
        # A guest ends with its test, however that ends.
        self.process = subprocess.Popen(
            ['qemu-system-x86_64', '-machine', 'q35,accel=kvm,smm=on', '-cpu', 'host', '-smp', '4', '-m', os.environ.get('A5OS_GUEST_MEMORY', '2048'),
             '-display', 'none', '-nic', 'none', *drives, *options, '-qmp', 'stdio',
             '-chardev', f'socket,id=s,path={self.path},server=on,wait=on', '-serial', 'chardev:s'],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
            preexec_fn=lambda: libc.prctl(1, signal.SIGKILL))  # PR_SET_PDEATHSIG
        self.socket = socket.socket(socket.AF_UNIX)
        for _ in range(100):
            try:
                self.socket.connect(str(self.path))
                break
            except OSError:
                time.sleep(.1)
        self.qmp('qmp_capabilities')

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.kill()

    def kill(self):
        """Cut the power. What the guest wrote so far is on the disk, in that order."""
        self.process.kill()
        self.process.wait()

    def qmp(self, name, **arguments):
        self.process.stdin.write(json.dumps({'execute': name, 'arguments': arguments}) + '\n')
        self.process.stdin.flush()
        while line := self.process.stdout.readline():
            answer = json.loads(line)
            if 'error' in answer:
                raise RuntimeError(answer['error'])
            if 'return' in answer:
                return answer['return']
        raise RuntimeError('QEMU stopped')

    def read(self, seconds):
        self.socket.settimeout(seconds)
        try:
            data = self.socket.recv(65536)
        except TimeoutError:
            return False
        except ConnectionResetError:
            return False
        self.log.write(data)
        self.log.flush()
        self.seen += data.decode(errors='replace')
        return bool(data)

    def expect(self, pattern, timeout=60):
        """Wait for a pattern and forget everything before its end."""
        end = time.monotonic() + timeout
        while not (match := re.search(pattern, self.seen)):
            if time.monotonic() > end:
                raise RuntimeError(f'no {pattern!r} in {self.seen[-1500:]!r}')
            if not self.read(.5) and self.process.poll() is not None:
                raise RuntimeError(f'the guest stopped before {pattern!r}: {self.seen[-1500:]!r}')
        self.seen = self.seen[match.end():]
        return match

    def send(self, text):
        self.socket.sendall(text.encode())

    def choose(self, title, timeout=60):
        """Move to an entry of the boot menu, which marks the current one with a star."""
        marked, seen = r'\x1b\[\d+;003H\*([^\x1b]*)', ''
        self.expect(f'(?={marked})', timeout)
        key = '\x01'  # The first entry. A pending one is marked at the start.
        for _ in range(12):
            while self.read(.3):
                pass
            seen = re.findall(marked, self.seen) or [seen]
            if title in seen[-1]:
                self.seen = ''
                self.send('\r')
                return
            seen, self.seen = seen[-1], ''
            self.send(key)
            key = '\x0e'  # The next entry.
        raise RuntimeError(f'no entry {title!r}, last {seen!r}')

    def boot(self, *titles, phrase=None, timeout=60):
        """Choose entries in the menu, or let it start by itself. Return with a shell."""
        for title in titles:
            self.choose(title)
        if phrase:
            self.expect('(?i)passphrase for|enter passphrase', timeout)
            time.sleep(.5)
            self.send(phrase + '\r')
        self.expect(r'root@\w+:~# ', timeout)
        self.send("set +H; stty -echo; PS1= PS2=; bind 'set enable-bracketed-paste off'; export TERM=dumb; echo rea''dy\r")
        self.expect('ready')
        # The menu starts nothing by itself. Wait for what else starts with the system.
        self.sh('systemctl is-system-running --wait || true', timeout)
        return self

    def sh(self, command, timeout=90, check=True):
        tag = os.urandom(4).hex()
        while self.read(.05):
            pass
        self.seen = ''
        self.send(f"{{ {command}\n}} </dev/null 2>&1; echo '@{tag}':$?:\r")
        match = self.expect(rf'(?s)(.*?)@{tag}:(\d+):', timeout)
        text = match[1].replace('\r\n', '\n').strip()
        if check and int(match[2]):
            raise RuntimeError(f'{command!r} exited {match[2]}: {text[-2000:]}')
        return text

    def off(self):
        self.send('sync; systemctl poweroff\r')
        end = time.monotonic() + 30
        while self.process.poll() is None:  # A console that nobody reads blocks the guest.
            if time.monotonic() > end:
                raise RuntimeError(f'the guest does not stop: {self.seen[-1500:]!r}')
            if not self.read(.5):
                time.sleep(.1)


class Checks:
    def __init__(self, work, layout):
        self.work, self.layout, self.failed = work, layout, 0
        self.phrase = PHRASE if layout == 'encrypted' else None
        self.count, self.began = 0, time.monotonic()

    def check(self, name, passed, detail=''):
        self.failed += not passed
        print('PASS' if passed else 'FAIL', f'{time.monotonic() - self.began:4.0f}s {self.layout}: {name}', '|', str(detail).replace('\n', ' / ')[:400], flush=True)

    def base(self):
        """The first disk copies itself into the layout on a second one."""
        disk = self.work / f'{self.layout}.raw'
        if (self.work / f'{self.layout}.done').exists():
            return disk
        disk.unlink(missing_ok=True)
        with disk.open('wb') as stream:
            stream.truncate(24 << 30)
        first = self.work / 'first.qcow2'
        overlay(self.work / 'first.raw', first)
        options = ['-kernel', self.work / 'vmlinuz', '-initrd', self.work / 'initrd', '-append', 'root=/dev/vda rw console=ttyS0']
        with Guest(self.work, first, disk, options=list(map(str, options))) as guest:
            guest.boot()
            guest.sh(f'layout /dev/vdb {repr(self.phrase) if self.phrase else ""}', 300)
            guest.off()
        first.unlink()
        (self.work / f'{self.layout}.done').touch()
        return disk

    def guest(self, disk=None, options=()):
        if disk is None:
            self.count += 1
            disk = self.work / f'{self.layout}-{self.count}.qcow2'
            overlay(self.base(), disk)
            (self.work / f'{disk.stem}.fd').unlink(missing_ok=True)
        self.disk = disk
        return Guest(self.work, disk, options=options)

    def start(self, guest, *titles):
        return guest.boot(*titles, phrase=self.phrase)


def overlay(base, path):
    path.unlink(missing_ok=True)
    subprocess.run(['qemu-img', 'create', '-q', '-f', 'qcow2', '-F', 'raw', '-b', base, path], check=True)


INSTALL = 'DEBIAN_FRONTEND=noninteractive apt-get install -y'
LIST = "a5os-snapshot list | grep -E '^ +[0-9]+ ' || true"
PENDING = 'ls /.snapshots/{pending.cfg,restoring} /boot/a5os-snapshots/pending.cfg 2>/dev/null'


def numbers(text):
    return [int(line.split()[0]) for line in text.splitlines()]


def transactions(c):
    """One snapshot for each run of APT, whoever starts it."""
    with c.guest() as g:
        c.start(g)
        c.check('the layout is as agreed', 'subvol=/@,' in g.sh('findmnt -no OPTIONS /') + ',' and
                g.sh('stat -c %a /.snapshots') == '700', g.sh('findmnt -nr -t btrfs,ext4 -o TARGET,FSROOT'))
        c.check('nothing before the first change', numbers(g.sh(LIST)) == [])
        out = g.sh(f'{INSTALL} two=2')
        c.check('apt-get takes one', numbers(g.sh(LIST)) == [1] and out.count('A5OS took snapshot') == 1, g.sh(LIST))
        out = g.sh('unattended-upgrade -v 2>&1; grep -c "Log started" /var/log/unattended-upgrades/unattended-upgrades-dpkg.log', 200)
        c.check('unattended-upgrade takes one for all of its steps', numbers(g.sh(LIST)) == [2, 1] and int(out.splitlines()[-1]) >= 3,
                f'{out.splitlines()[-1]} steps, {g.sh(LIST)}')
        c.check('its fixes are installed', g.sh('cat /usr/share/{one,three,four}/version') == '2\n2\n2')
        before = numbers(g.sh(LIST))
        out = g.sh('pkgcli -y update desk; pkgcli -y remove four', 120, check=False)
        after = numbers(g.sh(LIST))
        c.check('PackageKit takes one for each transaction', len(set(after) - set(before)) == 2, f'{before} {after} {out[-200:]}')
        first = numbers(g.sh(LIST))[0]
        g.sh('apt-get remove -y three')
        c.check('a removal takes one too', numbers(g.sh(LIST))[0] == first + 1, g.sh(LIST))
        g.sh('apt-get install -y three=1; apt-get -s install four; apt-get -d install -y four; apt-get update')
        c.check('simulations and downloads take none', numbers(g.sh(LIST))[0] == first + 2, g.sh(LIST))
        c.check('at most three on one day besides its first', len(numbers(g.sh(LIST))) == 4 and numbers(g.sh(LIST))[-1] == 1, g.sh(LIST))
        g.sh('echo "A5OS::Snapshots \\"false\\";" >/etc/apt/apt.conf.d/99local; apt-get install -y four; rm /etc/apt/apt.conf.d/99local')
        c.check('an administrator can turn them off', numbers(g.sh(LIST))[0] == first + 2)
        # The hook's configuration stays when a5os-desktop is removed. Its menu does not.
        out = g.sh('mv /usr/lib/a5os/grub-snapshots /root/; apt-get install -y --reinstall one; mv /root/grub-snapshots /usr/lib/a5os/')
        c.check('without a5os-desktop there are none', numbers(g.sh(LIST))[0] == first + 2 and 'A5OS' not in out, re.findall('A5OS.*', out))
        # What the installer does: APT in a chroot on another disk that already has the layout.
        g.sh("""truncate -s 8G /home/disk; mkfs.btrfs -q /home/disk; mkdir /mnt/new; mount /home/disk /mnt/new
btrfs -q subvolume create /mnt/new/@; btrfs -q subvolume create /mnt/new/@snapshots; umount /mnt/new
mount -o subvol=@ /home/disk /mnt/new; tar -C / --one-file-system -c . | tar -C /mnt/new -x
mount -o subvol=@snapshots /home/disk /mnt/new/.snapshots
for name in dev proc run sys; do mount --rbind --make-rslave /$name /mnt/new/$name; done""", 120)
        out = g.sh('chroot /mnt/new apt-get install -y --reinstall one')
        c.check('an installation in a chroot takes none', numbers(g.sh(LIST))[0] == first + 2 and 'A5OS' not in out and
                g.sh('ls /mnt/new/.snapshots') == '' and 'btrfs /@' in g.sh('chroot /mnt/new findmnt -nro FSTYPE,FSROOT /'),
                g.sh('chroot /mnt/new findmnt -nro FSTYPE,FSROOT /; ls /mnt/new/.snapshots'))
        c.check('its boot menu can show snapshots', 'menu.cfg' in g.sh(
            'chroot /mnt/new env GRUB_DEVICE=a GRUB_DEVICE_BOOT=a GRUB_DEVICE_BOOT_UUID=1 /etc/grub.d/45_a5os-snapshots'))
        g.sh('umount -R /mnt/new; rm /home/disk')
        # A program that is gone must not stop APT. Nor may a failing one.
        g.sh('mv /usr/bin/a5os-snapshot /root/; apt-get remove -y four; mv /root/a5os-snapshot /usr/bin/')
        g.sh('mv /usr/bin/btrfs /root/')
        c.check('without btrfs-progs, APT and the services stay quiet', 'A5OS' not in g.sh('apt-get install -y four; apt-get remove -y four') and
                g.sh('a5os-snapshot prune; a5os-snapshot settle') == '' and numbers(g.sh(LIST))[0] == first + 2)
        c.check('and a person learns what to install', all('sudo apt install btrfs-progs' in g.sh(f'a5os-snapshot {what}', check=False)
                                                           for what in ('list', 'create', f'delete {first + 2} --yes')))
        for kind in ('hostonly', 'no-hostonly'):
            built = g.sh(f'dracut --{kind} --force /root/initrd $(uname -r) >/root/dracut.log 2>&1; echo "exit $?"; lsinitrd /root/initrd | '
                         'grep -oE "a5os-snapshot-restore.service$|/btrfs.ko" | sort -u', 200)
            c.check(f'the {kind} initramfs builds without it and has the Btrfs driver', built.split() == ['exit', '0', '/btrfs.ko'], built)
        # Something else goes wrong instead.
        out = g.sh("printf '#!/bin/sh\\necho ERROR: broken >&2\\nexit 1\\n' >/usr/bin/btrfs; chmod 755 /usr/bin/btrfs; apt-get install -y four; mv /root/btrfs /usr/bin/")
        c.check('a failure says so once and changes nothing else', out.count('could not take a snapshot') == 1 and
                'four' in g.sh('dpkg-query -W four'), re.findall('A5OS could.*', out))
        c.check('nothing is left behind', numbers(g.sh("ls /.snapshots | grep -E '^[0-9]+$' | sort -rn; true")) == numbers(g.sh(LIST)) and
                len(g.sh("btrfs subvolume list / | grep '@snapshots/'").splitlines()) == len(numbers(g.sh(LIST))),
                g.sh('ls /.snapshots; btrfs subvolume list /'))
        c.check('only root can look inside', g.sh('runuser -u mira -- ls /.snapshots', check=False).endswith('Permission denied'))
        c.check('packages are not kept twice', g.sh('find /.snapshots/*/root/var/cache/apt/archives -name "*.deb" | wc -l') == '0')
        g.off()


def space(c):
    """Little room: old snapshots go, the newest and a person's own stay, and updates install."""
    with c.guest() as g:
        c.start(g)
        g.sh("""a5os-snapshot create 'My own; $(reboot) "one"'""")
        for name in ('one', 'two', 'three'):
            g.sh(f'{INSTALL} {name}=2')
        c.check('four to begin with', numbers(g.sh(LIST)) == [4, 3, 2, 1], g.sh(LIST))
        # What a snapshot alone still holds makes room when it goes.
        free = "$(( $(stat -f -c '%a*%S' /) / 1048576 ))"
        g.sh(f'fallocate -l $(( {free} - 2900 ))M /home/filler; sync')
        out = g.sh(f'{INSTALL} four=2')
        left = numbers(g.sh(LIST))
        # Number 4 was the newest one while there was too little room.
        c.check('the oldest go when room is short', left == [5, 4, 1] and 'took snapshot 5' in out, f'{left} {re.findall("A5OS.*", out)}')
        g.sh(f'fallocate -l $(( {free} - 1200 ))M /home/filler2; sync')
        out = g.sh(f'{INSTALL} large')
        c.check('without room, the update installs without one', numbers(g.sh(LIST)) == [5, 1] and
                out.count('A5OS could not take a snapshot first. Only 1 GB') == 1 and 'large' in g.sh('dpkg-query -W large'),
                f'{numbers(g.sh(LIST))} {re.findall("A5OS.*", out)}')
        # Fill every last block. Deleting must still work, or nobody gets out of this.
        g.sh('cat /dev/zero >/home/filler3 2>/dev/null; for n in $(seq 300); do cat /dev/zero >/home/small$n 2>/dev/null; done; sync', check=False)
        out = g.sh('a5os-snapshot delete 5 --yes; stat -f -c "%a free blocks" /', check=False)
        c.check('deleting works on a full disk', numbers(g.sh(LIST)) == [1] and 'submenu' in g.sh(
            'cat /.snapshots/menu.cfg /boot/a5os-snapshots/menu.cfg 2>/dev/null', check=False), out)
        g.sh('rm /home/filler* /home/small*; sync; a5os-snapshot create x; sed -i s/made/update/ /.snapshots/6/info')
        c.check('a number is never used again', numbers(g.sh(LIST)) == [6, 1], g.sh(LIST))
        g.sh(f'{INSTALL} --reinstall one; {INSTALL} --reinstall two')
        g.sh('sed -i "s/^time=.*/time=1/" /.snapshots/*/info; a5os-snapshot prune; a5os-snapshot prune')
        c.check('age waits for a clock that is right', numbers(g.sh(LIST)) == [8, 7, 6, 1], g.sh(LIST))
        g.sh('mkdir -p /run/systemd/timesync; touch /run/systemd/timesync/synchronized; a5os-snapshot prune')
        first = numbers(g.sh(LIST))
        g.sh('a5os-snapshot prune; a5os-snapshot prune; a5os-snapshot prune')
        c.check('it takes one at a time, but not the newest or a person’s own', first == [8, 7, 1] and
                numbers(g.sh(LIST)) == [8, 1], f'{first} {g.sh(LIST)}')
        g.sh('a5os-snapshot delete 1 --yes')
        c.check('deleting works', numbers(g.sh(LIST)) == [8] and g.sh('ls -d /.snapshots/1', check=False).startswith('ls:'))
        g.off()


def accounts(g):
    return g.sh('grep ^mira /etc/shadow; id -nG mira; getent passwd noor; getent passwd olga', check=False)


def back(c):
    """Break the system with a new kernel in between, go back from the menu, and undo that."""
    with c.guest() as g:
        c.start(g)
        old = g.sh('uname -r')
        g.sh('useradd -m olga; echo olga:x-123 | chpasswd; usermod -aG sudo,audio mira; mkdir -p /etc/NetworkManager/system-connections; '
             'echo old >/etc/NetworkManager/system-connections/home; machinectl --version >/dev/null; mkdir -p /srv/data; '
             'btrfs -q subvolume create /srv/data/nested; echo 1 >/srv/data/nested/file')
        # The kernel that runs is removed in the same change.
        out = g.sh(f'{INSTALL} linux-image-rt-amd64 desk=2 linux-image-amd64- linux-image-{old}-', 300)
        new = g.sh("ls /boot/vmlinuz-* | sed 's|.*/vmlinuz-||'")
        c.check('the update replaces the kernel', new != old and '\n' not in new and 'took snapshot 1' in out, new)
        if c.phrase:
            # Debian writes a rebuilt kernel into the file that is there.
            saved = 'sha256sum /boot/a5os-snapshots/1/*'
            first = g.sh(saved)
            g.sh(f'for f in /boot/{{vmlinuz,config}}-{new}; do cat /etc/passwd >>$f; done; {INSTALL} two=2; {INSTALL} three=2')
            c.check('saved kernels never change', g.sh(saved) == first)
            c.check('snapshots share them', len(set(g.sh('stat -c %i /boot/a5os-snapshots/[23]/vmlinuz-*').split())) == 1)
            g.sh(f'cp -p /usr/lib/modules/{new}/vmlinuz /boot/vmlinuz-{new}; a5os-snapshot delete 2 --yes; a5os-snapshot delete 3 --yes')
        g.sh('echo mira:second-password | chpasswd; gpasswd -d mira sudo; userdel -r olga; useradd -m noor; echo noor:n-1 | chpasswd; '
             'echo new >/etc/NetworkManager/system-connections/home; echo mine >/home/mira/file; echo entry >/var/log/mine; '
             'mkdir -p /var/lib/flatpak/app; echo 2 >/srv/data/nested/file')
        today = accounts(g)
        g.send('sync; systemctl reboot\r')

        # The update masked the text login, so there is no way in. The menu still works.
        g.choose(BACK, 120)
        g.choose(TODAY)
        g.choose(GO)
        c.start(g)
        c.check('the old system starts with its kernel', g.sh('uname -r') == old and g.sh('cat /usr/share/desk/version') == '1', g.sh('cat /proc/cmdline'))
        c.check('its modules load', g.sh('modprobe zram && modinfo -n dummy').startswith(f'/lib/modules/{old}'))
        c.check('people, passwords and rights are today’s', accounts(g) == today and 'sudo' not in today and 'noor' in today and 'olga' not in today, accounts(g))
        c.check('so are networks', g.sh('cat /etc/NetworkManager/system-connections/home') == 'new')
        c.check('files, logs and Flatpaks stay', g.sh('cat /home/mira/file /var/log/mine; ls -d /var/lib/flatpak/app').split() == ['mine', 'entry', '/var/lib/flatpak/app'])
        c.check('nested subvolumes move along', g.sh('cat /srv/data/nested/file') == '2')
        c.check('/boot fits', g.sh("ls /boot/vmlinuz-* /boot/initrd.img-* | sed 's|/boot/[a-z.]*-||' | sort -u") == old and
                old in g.sh('grep -m1 vmlinuz /boot/grub/grub.cfg'), g.sh('ls /boot'))
        c.check('nothing is pending', not g.sh('ls /.snapshots/{pending.cfg,restoring} /boot/a5os-snapshots/pending.cfg 2>/dev/null', check=False))
        c.check('no unit failed', g.sh('systemctl --failed --no-legend --plain') == '', g.sh('systemctl --failed --no-legend'))
        c.check('dpkg is clean', g.sh('dpkg --audit; apt-get check >/dev/null') == '')
        left = numbers(g.sh(LIST))[0]  # Not always 2, since numbers are never used again.
        c.check('automatic updates wait', f"'undo': '{left}'" in g.sh('python3 -Ic "import runpy; print(runpy.run_path(\'/usr/share/a5os/updates.py\')[\'went_back\']())"'))
        c.check('the system that was left is kept', numbers(g.sh(LIST)) == [left, 1] and 'left for the system' in g.sh(LIST), g.sh(LIST))
        c.check('it holds no way in for others', g.sh(f'runuser -u mira -- cat /.snapshots/{left}/root/etc/shadow', check=False).endswith('Permission denied'))
        g.sh('update-grub 2>&1; echo mira:third-password | chpasswd')
        today = accounts(g)

        # Undo it from the command line. The menu starts the rest by itself.
        g.send(f'a5os-snapshot restore {left} --yes\r')
        if c.phrase:
            g.expect('(?i)passphrase for|enter passphrase', 60)
            time.sleep(.5)
            g.send(c.phrase + '\r')
        g.expect('Going back to the system', 60)
        # Its text login is masked again, as it was. Look from the snapshot side.
        g.expect('THE BROKEN SYSTEM RUNS', 60)
        c.check('undoing brings the broken system back', True)
        g.qmp('system_reset')
        g.choose(BACK, 60)
        g.choose(TODAY)
        g.choose('Cancel')
        g.choose(BACK, 60)
        # The newest entry is what `restore` left: the good system.
        g.choose('left for the system')
        g.choose(GO)
        c.start(g)
        c.check('undo and redo work', g.sh('uname -r') == old and accounts(g) == today and numbers(g.sh(LIST)) == [left + 2, left + 1, left, 1], g.sh(LIST))
        c.check('and leave no extra subvolumes', g.sh("btrfs subvolume list / | grep -c '@snapshots/.*/root$'") == str(len(numbers(g.sh(LIST)))),
                g.sh('btrfs subvolume list /'))
        g.off()


def passed_over(c):
    """Someone plans to go back and then starts the normal system after all."""
    with c.guest() as g:
        c.start(g)
        g.sh(f'{INSTALL} desk=1 two=2')
        pending = 'ls /.snapshots/pending.cfg /boot/a5os-snapshots/pending.cfg 2>/dev/null'
        out = g.sh('echo n >/tmp/n; a5os-snapshot restore 1 </tmp/n')
        c.check('a no changes nothing', 'Nothing was changed' in out and g.sh(pending, check=False) == '', out)
        g.send('a5os-snapshot restore 1 --yes\r')
        g.choose('Cancel, and start the present system', 90)
        c.start(g)
        c.check('the present system starts', g.sh('cat /usr/share/two/version') == '2')
        c.check('the plan is dropped', not g.sh('ls /.snapshots/pending.cfg /boot/a5os-snapshots/pending.cfg 2>/dev/null', check=False) and
                numbers(g.sh(LIST)) == [1], g.sh('systemctl status a5os-snapshot --no-pager | tail -3', check=False))
        # The snapshot is damaged. The menu still offers it.
        g.sh('mv /.snapshots/1/info /root/; sync')
        g.send('systemctl reboot\r')
        g.choose(BACK, 120)
        g.choose(TODAY)
        g.choose(GO)
        c.start(g)
        c.check('a damaged snapshot changes nothing', g.sh('cat /usr/share/two/version') == '2', g.sh('a5os-snapshot list'))
        g.off()


def interrupted_update(c):
    """The power goes while dpkg works. The resume service and going back must not meet."""
    with c.guest() as g:
        c.start(g)
        g.sh('systemd-run --quiet --setenv=DEBIAN_FRONTEND=noninteractive apt-get install -y slow')
        g.sh('until [ -e /run/slow ]; do sleep .2; done; sync', 60)
        g.kill()
    with c.guest(c.disk) as g:
        c.start(g, BACK, TODAY, GO)
        c.check('dpkg is clean in the restored system', g.sh('dpkg --audit; ls /var/lib/dpkg/updates; dpkg-query -W slow', check=False).endswith('slow'))
        looked = g.sh('systemctl show a5os-updates-resume -p ConditionResult -p ConditionTimestampMonotonic')
        c.check('the resume service looks and has nothing to do', 'ConditionResult=no' in looked and
                'ConditionTimestampMonotonic=0' not in looked, looked)
        c.check('and dpkg can install', 'took snapshot 3' in g.sh(f'{INSTALL} two=2'), g.sh(LIST))
        g.off()


def loops(c):
    """Stop the work at each system call. The layout of the guest does not matter here."""
    with c.guest() as g:
        c.start(g)
        out = g.sh('guest.py interrupt', 3000, check=False)
        c.check('interrupted at every step', out.endswith('INTERRUPTIONS PASSED'), out[-1500:])
        g.off()


def power(c):
    """Cut the power at many moments while a slow disk goes back."""
    steps = int(os.environ.get('A5OS_POWER_CUTS', '12'))
    with c.guest() as g:
        c.start(g)
        old = g.sh('uname -r')
        g.sh(f'{INSTALL} linux-image-rt-amd64 linux-image-amd64- linux-image-{old}-', 300)
        new = g.sh("ls /boot/vmlinuz-* | sed 's|.*/vmlinuz-||'")
        g.sh('echo mira:second-password | chpasswd')
        password = accounts(g)
        g.off()
    ready = c.disk
    seen = {'cut before': 0, 'cut after': 0}
    length = None
    for step in range(steps + 1):
        disk = c.work / f'{c.layout}-power.qcow2'
        disk.unlink(missing_ok=True)
        subprocess.run(['qemu-img', 'create', '-q', '-f', 'qcow2', '-F', 'qcow2', '-b', ready, disk], check=True)
        shutil.copyfile(c.work / f'{ready.stem}.fd', c.work / f'{disk.stem}.fd')
        with c.guest(disk) as g:
            for title in (BACK, TODAY, GO):
                g.choose(title)
            if c.phrase:
                g.expect('(?i)passphrase for|enter passphrase', 60)
                time.sleep(.5)
                g.send(c.phrase + '\r')
            g.expect('Going back to the system', 60)
            g.qmp('block_set_io_throttle', id='/machine/peripheral-anon/device[0]/virtio-backend', bps=0, bps_rd=0, bps_wr=0,
                  iops=0, iops_rd=0, iops_wr=40)
            began = time.monotonic()
            if length is None:
                # The console is quiet. The journal knows when it ended.
                g.boot(timeout=300)
                times = g.sh('journalctl -b -u a5os-snapshot-restore.service -o short-monotonic --no-pager').splitlines()
                first, last = (float(re.search(r'\[ *([0-9.]+)\]', next(line for line in lines if word in line))[1])
                               for word, lines in (('Going back', times), ('Finished', times)))
                length = last - first
                print(f'     {c.layout}: going back takes {length:.1f} s on this slow disk', flush=True)
                continue
            time.sleep(max(0, began + length * (step - .5) / steps - time.monotonic()))
            g.kill()
        with c.guest(disk) as g:
            # Nobody touches the menu now.
            c.start(g)
            kernel, version = g.sh('uname -r'), g.sh('cat /usr/share/desk/version')
            before = kernel == new
            seen['cut before' if before else 'cut after'] += 1
            left = numbers(g.sh(LIST))
            holds = {
                'accounts': accounts(g) == password,
                'modules': g.sh(f'test -d /lib/modules/{kernel}/kernel && echo yes', check=False) == 'yes',
                'only its own kernels in /boot': g.sh("ls /boot/vmlinuz-* | sed 's|.*/vmlinuz-||'") == kernel,
                'packages': version == '1' and g.sh('dpkg --audit') == '',
                'nothing pending': not g.sh('ls /.snapshots/{pending.cfg,restoring} /boot/a5os-snapshots/pending.cfg 2>/dev/null', check=False),
                # Work that began again after the cut has a new number.
                'snapshots': left == [1] if before else left in ([2, 1], [3, 1]),
                'no other subvolumes': len(g.sh("btrfs subvolume list / | grep '@snapshots/'").splitlines()) == len(left),
                'services': not g.sh('systemctl --failed --no-legend --plain'),
            }
            wrong = [name for name, passed in holds.items() if not passed]
            c.check(f'power cut {step} of {steps}', not wrong, f'starts {kernel} by itself, snapshots {left}, wrong: {wrong or "nothing"}')
            g.off()
    c.check('the cuts hit both sides of the exchange', all(seen.values()), seen)


def ext4(c):
    """Existing installations. Nothing happens there, and nothing is said about it."""
    disk = c.work / 'first.qcow2'
    overlay(c.work / 'first.raw', disk)
    options = ['-kernel', c.work / 'vmlinuz', '-initrd', c.work / 'initrd', '-append', 'root=/dev/vda rw console=ttyS0']
    with Guest(c.work, disk, options=list(map(str, options))) as g:
        g.boot()
        out = g.sh(f'{INSTALL} one=2; unattended-upgrade -v; pkgcli -y update desk; apt-get remove -y four', 200)
        c.check('APT works and says nothing', g.sh('findmnt -no FSTYPE /') == 'ext4' and
                g.sh('cat /usr/share/{one,two,desk}/version') == '2\n2\n2' and not re.search('A5OS|snapshot', out, re.I), re.findall('.*napshot.*', out))
        c.check('there is no folder and no menu', g.sh('ls -d /.snapshots /boot/a5os-snapshots 2>/dev/null; /etc/grub.d/45_a5os-snapshots', check=False) == '')
        c.check('services stay quiet', g.sh('a5os-snapshot prune; a5os-snapshot settle') == '' and
                g.sh('systemctl --failed --no-legend --plain') == '')
        c.check('a person gets the reason', 'need an A5OS installation on Btrfs' in g.sh('a5os-snapshot list', check=False))
        kernel = g.sh('uname -r')
        out = g.sh('mv /usr/bin/btrfs /root/; apt-get remove -y two; a5os-snapshot prune; a5os-snapshot settle; mv /root/btrfs /usr/bin/')
        c.check('without btrfs-progs too', not re.search('A5OS|snapshot', out, re.I), out[-200:])
        g.sh(f'dracut --quiet --hostonly --force /root/initrd {kernel}', 200)
        c.check('the initramfs stays without it', g.sh('lsinitrd /root/initrd | grep -c a5os-snapshot', check=False) == '0')
        c.check('compressed swap works here too', 'zram0' in g.sh('cat /proc/swaps'), g.sh('cat /proc/swaps'))
        g.off()


def go_back(c, g, *titles):
    """From a running guest through the boot menu. Returns with a shell."""
    g.send('sync; systemctl reboot\r')
    for title in titles or (BACK, TODAY, GO):
        g.choose(title, 90)
    return c.start(g)


def leftovers(c):
    """What the exchange cannot take along, and how long the replaced system stays."""
    with c.guest() as g:
        c.start(g)
        g.sh('mkdir -p /srv/work /srv/backup /srv/data; echo old >/srv/data/file; btrfs -q subvolume create /srv/backup/live; echo 1 >/srv/backup/live/file')
        g.sh(f'{INSTALL} two=2')
        g.sh('echo mine >/srv/work/file; btrfs -q subvolume snapshot -r /srv/backup/live /srv/backup/monday; mv /srv/data /srv/data.old; '
             'btrfs -q subvolume create /srv/data; echo new >/srv/data/file; cp /bin/bash /usr/local/bin/newshell; '
             'useradd -m -s /usr/local/bin/newshell fiona; echo fiona:secret-1 | chpasswd')
        go_back(c, g)
        c.check('a read-only subvolume does not stop it', g.sh('cat /usr/share/two/version') == '1' and
                g.sh(PENDING, check=False) == '', g.sh(PENDING, check=False))
        c.check('it moves along and stays read-only', g.sh('cat /srv/backup/monday/file /srv/backup/live/file; btrfs property get -ts /srv/backup/monday ro',
                                                            check=False).split() == ['1', '1', 'ro=true'], g.sh('ls -l /srv/backup'))
        listed = g.sh('a5os-snapshot list')
        c.check('a folder that became a subvolume goes back, and its newer content is named', g.sh('cat /srv/data/file') == 'old' and
                g.sh('cat /.snapshots/2/root/srv/data/file') == 'new' and '/srv/data' in listed, listed)
        c.check('a shell that does not exist yet stops nobody', g.sh('su - fiona -c id', check=False).startswith('uid='), g.sh('getent passwd fiona'))
        # Undo it, and return again. What stayed in the replaced system has to be there.
        g.send('a5os-snapshot restore 2 --yes\r')
        c.start(g)
        c.check('undoing brings that folder back too', g.sh('cat /srv/data/file /srv/work/file /srv/backup/monday/file', check=False).split() == ['new', 'mine', '1'],
                g.sh('ls -la /srv/data; a5os-snapshot list'))
        c.check('and the shell', g.sh('getent passwd fiona').endswith('newshell'), g.sh('getent passwd fiona'))
        g.send('a5os-snapshot restore 1 --yes\r')
        c.start(g)
        for name in ('one', 'three', 'four'):
            g.sh(f'{INSTALL} {name}=2')
        c.check('the replaced system stays after three installations', 2 in numbers(g.sh(LIST)) and
                g.sh('cat /.snapshots/2/root/srv/work/file', check=False) == 'mine', g.sh(LIST))
        free = "$(( $(stat -f -c '%a*%S' /) / 1048576 ))"
        g.sh(f'fallocate -l $(( {free} - 2300 ))M /home/filler; sync; a5os-snapshot prune')
        listed = g.sh('a5os-snapshot list', 120)
        c.check('and when the disk is nearly full, with its size', 2 in numbers(g.sh(LIST)) and re.search(r'delete snapshot 2, which takes [0-9.]+ [GM]B', listed), listed)
        full = '/var/lib/a5os/snapshots-full'
        g.sh('for id in 3 4; do a5os-snapshot delete $id --yes; done; a5os-snapshot prune', 200)
        c.check('but a single small one is no reason to tell anyone', g.sh(f'ls {full}', check=False).startswith('ls:') and 2 in numbers(g.sh(LIST)), g.sh(LIST))
        g.sh(f'rm /home/filler; fallocate -l 1200M /srv/large; a5os-snapshot create large; rm /srv/large; sync; fallocate -l $(( {free} - 2300 ))M /home/filler; '
             'sync; a5os-snapshot prune', 200)
        large = numbers(g.sh(LIST))[0]
        told = g.sh(f'runuser -u mira -- cat {full}', check=False)
        c.check('a large one is, and everyone can read that', told.startswith('The disk is nearly full.') and f'delete snapshot {large}, which takes 1.1 GB' in told, told)
        g.sh(f'a5os-snapshot delete {large} --yes; rm /home/filler; sync; btrfs subvolume sync /; a5os-snapshot prune', 200)
        c.check('until there is room', g.sh(f'ls {full}', check=False).startswith('ls:'))
        deleted = g.sh('a5os-snapshot delete 2 --yes', check=False)
        out = g.sh(f'{INSTALL} two=2')
        c.check('a person can delete it, also with a subvolume inside', 2 not in numbers(g.sh(LIST)) and
                g.sh('ls -d /.snapshots/2', check=False).startswith('ls:') and 'A5OS took snapshot' in out, deleted)
        g.off()


def plans(c):
    """A plan to go back that was refused or passed over must not happen later."""
    with c.guest() as g:
        c.start(g)
        g.sh(f'{INSTALL} two=2')
        g.sh('systemd-run --quiet --unit=block systemd-inhibit --what=shutdown --mode=block sleep 900; sleep 1')
        out = g.sh('a5os-snapshot restore 1 --yes; echo "exit $?"')
        c.check('a refused restart leaves no plan', 'exit 1' in out and g.sh(PENDING, check=False) == '', out)
        g.sh('systemctl stop block; systemd-run --quiet --unit=slow --setenv=DEBIAN_FRONTEND=noninteractive apt-get install -y slow; '
             'until [ -e /run/slow ]; do sleep .2; done', 60)
        # The restart itself would work. A stand-in shows whether it was asked for.
        g.sh("mkdir -p /run/fake; printf '#!/bin/sh\\necho asked >>/run/asked\\n' >/run/fake/systemctl; chmod 755 /run/fake/systemctl")
        out = g.sh('PATH=/run/fake:$PATH a5os-snapshot restore 1 --yes; echo "exit $?"')
        c.check('there is no plan while APT works', 'exit 1' in out and g.sh(PENDING, check=False) == '' and
                g.sh('ls /run/asked', check=False).startswith('ls:'), out)
        g.sh('systemctl kill --signal=KILL slow; systemctl stop slow; dpkg --purge --force-all slow; dpkg --audit', 60, check=False)
        g.sh('rm -f /.snapshots/pending.cfg /boot/a5os-snapshots/pending.cfg')
        out = g.sh('PATH=/run/fake:$PATH a5os-snapshot restore 1 --yes; ls /run/asked')
        c.check('a plan exists until the restart', g.sh(PENDING, check=False) != '', out)
        out = g.sh('a5os-snapshot delete 1 --yes; echo "exit $?"')
        c.check('it goes with its snapshot', g.sh(PENDING, check=False) == '', out)
        g.send('sync; systemctl reboot\r')
        c.start(g)
        c.check('and the computer starts as usual', g.sh('cat /usr/share/two/version') == '2', g.sh('cat /proc/cmdline'))
        g.off()


def limits(c):
    """The hook of APT has one time limit, and one failure does not stop later runs."""
    with c.guest() as g:
        c.start(g)
        g.sh(f'{INSTALL} two=2')
        g.sh('systemd-run --quiet --unit=hold flock /run/a5os-snapshot/lock sleep 900; sleep 1')
        g.send(f'time {INSTALL} one=2; echo do""ne\r')
        began = time.monotonic()
        try:
            text = g.expect(r'(?s).*done\r', 55)[0]
            took = time.monotonic() - began
        except RuntimeError as error:
            text, took = str(error), 99
            g.sh('systemctl stop hold; sleep 5', 60)
        c.check('a busy disk delays APT by at most 30 seconds', took < 45 and text.count('A5OS could not') == 1 and
                g.sh('cat /usr/share/one/version') == '2', f'{took:.0f} s {re.findall("A5OS.*", text)}')
        # Neither the end of APT nor that of the hook may leave the worker behind, which
        # would wait for the lock and then show a system that is half updated.
        for name in ('apt-get', 'a5os-snapshot'):
            g.sh(f'setsid env {INSTALL} --reinstall one >/dev/null 2>&1 & until pgrep -f "exe take"; do sleep .1; done; '
                 f'pkill -KILL -x {name}; sleep 1')
            c.check(f'the work ends with {name}', g.sh('pgrep -fa "exe take"', check=False) == '', g.sh('ps -eo pid,ppid,args | grep -E "[a]pt|[e]xe"', check=False))
            g.sh('while pgrep -x apt-get; do sleep .5; done')
        g.sh('systemctl stop hold; sleep 1', check=False)
        # A file that cannot be removed, and too little space.
        free = "$(( $(stat -f -c '%a*%S' /) / 1048576 ))"
        g.sh(f'{INSTALL} three=2; chattr +i /.snapshots/1/info; fallocate -l $(( {free} - 2900 ))M /home/filler; sync')
        out = g.sh(f'timeout 50 env {INSTALL} four=2; echo "exit $?"', 80)
        c.check('a snapshot that cannot be deleted does not stop APT', out.endswith('exit 0'), out[-300:])
        g.sh('chattr -i /.snapshots/1/info; rm /home/filler; sync')
        out = g.sh('timeout 60 a5os-snapshot prune; echo "exit $?"', 70)
        c.check('nor the daily check', out.endswith('exit 0'), out)
        g.off()


SECOND = """cat >/etc/grub.d/40_custom <<'END'
#!/bin/sh
exec tail -n +3 $0
menuentry 'Second system' {
  search --no-floppy --fs-uuid --set=root BOOT
  linux PATH/vmlinuz-KERNEL ARGUMENTS second=1
  initrd PATH/initrd.img-KERNEL
}
END
kernel=$(uname -r); line=$(grep -m1 vmlinuz-$kernel /boot/grub/grub.cfg)
path=$(sed -E 's,.*linux[[:space:]]+(.*)/vmlinuz.*,\\1,' <<<"$line"); arguments=$(sed -E 's,.*vmlinuz-[^ ]+ ,,' <<<"$line")
boot=$(findmnt -no UUID -T /boot)
sed -i "s,PATH,$path,g; s,KERNEL,$kernel,g; s|ARGUMENTS|$arguments|; s,BOOT,$boot," /etc/grub.d/40_custom
chmod -x /etc/grub.d/30_uefi-firmware; echo GRUB_DEFAULT=2 >/etc/default/grub.d/98-test.cfg; update-grub 2>&1"""


def menus(c):
    """Numbered defaults, another choice in the middle of the work, and a clean screen."""
    with c.guest() as g:
        c.start(g)
        g.sh(SECOND)
        g.sh(f'{INSTALL} two=2; sync')
        g.send('systemctl reboot\r')
        c.start(g)
        c.check('a system chosen by number still starts', 'second=1' in g.sh('cat /proc/cmdline'), g.sh('cat /proc/cmdline'))
        g.sh('rm /etc/default/grub.d/98-test.cfg; update-grub 2>&1')
        g.off()
    with c.guest() as g:
        c.start(g)
        old = g.sh('uname -r')
        g.sh(f'{INSTALL} linux-image-rt-amd64 linux-image-amd64- linux-image-{old}-', 300)
        what = g.sh("cat /.snapshots/menu.cfg /boot/a5os-snapshots/menu.cfg 2>/dev/null | sed -n 's/.*a5os.snapshot=\\(1:[^ ]*\\).*/\\1/p' | head -1")
        # Which syncfs follows the exchange? The second run also drops what the first one
        # began, as the third will. End that one after the exchange, and cut the power.
        g.sh('cp /usr/bin/a5os-snapshot /run/program')
        stop = 'strace -o /run/trace -e trace=renameat2,syncfs -e inject={}:signal=KILL:when={} /run/program apply ' + what
        for _ in range(2):
            g.sh(stop.format('renameat2', 1) + '; true')
        g.sh(stop.format('syncfs', int(g.sh('grep -c syncfs /run/trace')) + 1) + '; sync')
        c.check('the exchange happened and the rest did not', g.sh('ls /.snapshots/restoring') and g.sh(PENDING, check=False) != '', g.sh('tail -4 /run/trace'))
        time.sleep(1)
        g.kill()
    with c.guest(c.disk) as g:
        # A person presses keys, as people do, and looks for the usual entry.
        try:
            g.choose('A5OS GNU/Linux', 60)
            usual = True
        except RuntimeError:
            usual = False
        try:
            if usual:
                c.start(g)
            else:
                g.send('\x1b')
                g.choose('Finish', 60)
                c.start(g)
            state = g.sh('uname -r; systemctl is-system-running; findmnt -no TARGET /boot/efi', check=False).split()
        except RuntimeError as error:
            state = [str(error)[-200:]]
        c.check('another choice in between does no harm', state == [old, 'running', '/boot/efi'], state)
        g.kill()
    with c.guest() as g:
        c.start(g)
        g.sh(f'{INSTALL} two=2')
        g.send('sync; systemctl reboot\r')
        g.choose(BACK, 90)
        g.choose(TODAY)
        g.choose(GO)
        began, screen = time.monotonic(), ''
        while time.monotonic() - began < 40 and not re.search('Going back to the system|(?i:passphrase for)', g.seen):
            g.read(.5)
        took, screen = time.monotonic() - began, g.seen
        c.check('the entry shows no error', 'error' not in screen, f'{took:.0f} s {re.findall("error.*", screen)}')
        g.kill()


def images(c):
    """A computer that got this through an update still has startup images without it."""
    with c.guest() as g:
        c.start(g)
        old = g.sh('uname -r')
        g.sh(f'dracut --quiet --force --no-hostonly --omit a5os-snapshot /boot/initrd.img-{old} {old}', 200)
        g.sh('apt-get update; rm -f /.snapshots/images')
        out = g.sh(f'{INSTALL} two=2')
        offered = g.sh('cat /.snapshots/menu.cfg /boot/a5os-snapshots/menu.cfg 2>/dev/null', check=False)
        c.check('no snapshot is offered that cannot be used', 'a5os.snapshot=' not in offered and
                'update-initramfs' in out, re.findall('A5OS.*', out))
        # Someone asks for it all the same, with an entry from before.
        g.sh(SECOND.replace('second=1', "a5os.snapshot=1:$(findmnt -no UUID /)").replace("<<'END'", '<<END').replace('$0', '\\$0'))
        g.send('sync; systemctl reboot\r')
        c.start(g)
        told = g.sh('cat /proc/cmdline /var/lib/a5os/snapshot-failed; a5os-snapshot list', check=False)
        c.check('a wish that nothing could fulfil is not passed over in silence', 'a5os.snapshot=1' in told and
                told.count('cannot go back') >= 1 and 'No such file' not in told, told)
        g.sh('rm /etc/default/grub.d/98-test.cfg; for kernel in $(a5os-snapshot images); do update-initramfs -u -k $kernel; done', 200, check=False)
        c.check('one rebuild is enough', g.sh('a5os-snapshot images', check=False) == '' and
                'A5OS took snapshot' in g.sh(f'{INSTALL} one=2'))
        # What a full /boot leaves behind.
        g.sh(f'rm /boot/initrd.img-{old}')
        out = g.sh('a5os-snapshot images; for kernel in $(a5os-snapshot images); do update-initramfs -u -k $kernel >/dev/null 2>&1; done; a5os-snapshot images', 200)
        c.check('a kernel without any image gets one', out == old and g.sh(f'test -s /boot/initrd.img-{old} && echo yes', check=False) == 'yes', out)
        g.off()


def clocks(c):
    """The firmware clock is two hours ahead, as Windows leaves it east of London."""
    with c.guest() as g:
        c.start(g)
        g.sh('useradd -m olga; echo olga:olga-1 | chpasswd; usermod -aG sudo olga; useradd -r -m -d /var/lib/robot robot; passwd -d robot; '
             'mkdir -m700 /var/lib/robot/.ssh; echo old-key >/var/lib/robot/.ssh/authorized_keys')
        g.sh(f'{INSTALL} two=2')
        # Lines that a person or a program can leave in these files.
        g.sh('echo mira:second-password | chpasswd; userdel -r olga; userdel -r robot; echo "# note" >>/etc/group; echo + >>/etc/passwd; echo "odd:x" >>/etc/shadow')
        password = g.sh('grep ^mira: /etc/shadow')
        g.off()
    ahead = time.strftime('%Y-%m-%dT%H:%M:%S', time.gmtime(time.time() + 7200))
    with c.guest(c.disk, options=('-rtc', f'base={ahead}')) as g:
        c.start(g, BACK, TODAY, GO)
        g.sh(f'date -s @{int(time.time())}')
        known = g.sh('grep -hE "^(mira|olga|robot|sudo):" /etc/passwd /etc/shadow /etc/group; ls -A /var/lib/robot', check=False)
        c.check('odd account lines bring no old access back', password in known and 'olga' not in known and
                re.search(r'^robot:!\*:', known, re.M) and '.ssh' not in known, known)
        updates = "python3 -Ic \"import runpy; u = runpy.run_path('/usr/share/a5os/updates.py'); print(bool(u['went_back']()))\""
        c.check('the pause holds once the clock is right', g.sh(updates) == 'True', g.sh('date; stat -c %y /var/lib/a5os/went-back'))
        g.sh('mkdir -p /run/systemd/timesync; touch /run/systemd/timesync/synchronized; a5os-snapshot prune; rm /run/systemd/timesync/synchronized')
        hour = [time.strftime('%H:', time.gmtime(time.time() - late)) for late in (0, 300)]
        c.check('the replaced system gets its real time', any(f', {h}' in g.sh('a5os-snapshot list | grep left') for h in hour), g.sh('a5os-snapshot list; date'))
        c.check('the status names the pause', 'paused' in g.sh('/usr/share/a5os/updates.py status', check=False),
                g.sh('/usr/share/a5os/updates.py status', check=False))
        g.sh(f'{INSTALL} one=2; {INSTALL} three=2')
        before = numbers(g.sh(LIST))
        # The worst case: someone even vouches for it.
        g.sh('mkdir -p /run/systemd/timesync; touch /run/systemd/timesync/synchronized; date -s "2090-01-01 12:00"; a5os-snapshot prune')
        after = numbers(g.sh(LIST))
        c.check('one jump of the clock deletes no more than one snapshot', len(before) - len(after) <= 1 and 2 in after, f'{before} {after}')
        g.off()


def kexec(c):
    """A restart without the firmware repeats the kernel command line."""
    with c.guest() as g:
        c.start(g)
        g.sh(f'{INSTALL} two=2')
        go_back(c, g)
        g.sh('echo later >/srv/later; sync')
        kernel = g.sh('uname -r')
        out = g.sh(f'kexec -s -l /usr/lib/modules/{kernel}/vmlinuz --initrd=/boot/initrd.img-{kernel} --reuse-cmdline && echo loaded', check=False)
        c.check('the kernel can be loaded', out.endswith('loaded'), out)
        g.send('sync; systemctl kexec\r')
        c.start(g)
        c.check('it does not go back a second time', g.sh('cat /srv/later', check=False) == 'later' and numbers(g.sh(LIST)) == [2, 1], g.sh(LIST))
        c.check('and nobody is told that something failed', 'did not' not in g.sh('a5os-snapshot list'))
        g.off()


PLACES = """cd /.snapshots; for id in [0-9]*; do
echo "$id $([ -e $id/boot ] && echo moved) $([ -e /boot/a5os-snapshots/$id ] && echo here) $(grep -q "a5os.snapshot=$id:" /boot/a5os-snapshots/menu.cfg && echo offered)"
done"""


def kernels(c):
    """Kept systems fill the small /boot of an encrypted computer. A new kernel installs
    all the same, and nobody loses a system."""
    with c.guest() as g:
        c.start(g)
        old = g.sh('uname -r')
        # As large as the startup image of a whole desktop, and another one after each build.
        g.sh("echo 'install_items+=\" /usr/local/lib/large \"' >/etc/dracut.conf.d/large.conf")
        build = f'head -c 250M /dev/urandom >/usr/local/lib/large; update-initramfs -u -k {old} 2>&1; sync'
        free = "echo $(( $(stat -f -c '%a*%S' /boot) >> 20 ))"
        for number in (1, 2, 3):
            g.sh(build, 200)
            g.sh(f'echo {number} >/srv/number; a5os-snapshot create "System {number}"')
        saved = f'cd /boot; sha256sum vmlinuz-{old} initrd.img-{old}'
        for number in (1, 2):
            g.sh(build, 200)
            g.send(f'a5os-snapshot restore {number} --yes\r')
            c.start(g)
            if number == 1:
                first = g.sh(saved)
        c.check('it took two returns to get here', g.sh('cat /srv/number') == '2' and
                [i for i in numbers(g.sh(LIST)) if i <= 3] == [3, 2, 1], g.sh(PLACES))
        g.sh(build, 200)
        room, before = g.sh(free), g.sh(PLACES)
        out = g.sh(f'{INSTALL} linux-image-rt-amd64; echo "exit $?"', 400)
        new = g.sh("ls /boot/vmlinuz-* | sed 's|.*/vmlinuz-||' | grep rt", check=False)
        c.check('a new kernel installs', 'exit 0' in out and g.sh(f'dpkg --audit; test -s /boot/initrd.img-{new} && echo complete', check=False) == 'complete',
                f'{room} MB were free. {re.findall("(?i).*(?:no space|A5OS|error|exit).*", out)}')
        after = [line.split() for line in g.sh(PLACES).splitlines()]
        c.check('the hook made room and took its snapshot', 'A5OS took snapshot' in out and
                sum('moved' in line for line in after) > before.count('moved'), f'{before} / {after}')
        c.check('each kept system has its kernels in one place, and the menu knows', len(after) >= 6 and
                all(line[1:] in (['moved'], ['here', 'offered']) for line in after), after)
        listed = g.sh('a5os-snapshot list')
        c.check('the list says how to start one', listed.count('sudo a5os-snapshot restore') == sum('moved' in line for line in after) > 0, listed)
        g.send('sync; systemctl reboot\r')
        g.choose('Advanced options', 90)
        g.choose(f'with Linux {new}')
        c.start(g)
        c.check('the new kernel starts', g.sh('uname -r') == new and g.sh('systemctl --failed --no-legend --plain') == '', g.sh('uname -r'))
        c.check('the oldest one was moved', ['1', 'moved'] in after, after)
        g.send('a5os-snapshot restore 1 --yes\r')
        c.start(g)
        c.check('going back to a moved system works', g.sh('uname -r; cat /srv/number').split() == [old, '1'] and g.sh(saved) == first, g.sh(PLACES))
        # The largest file decides how much has to be free.
        c.check('there is room again right away', g.sh(
            "echo $(( $(stat -f -c '%a*%S' /boot) * 2 >= $(stat -c %s /boot/initrd.img-* | sort -n | tail -1) * 5 ))") == '1', f'{g.sh(free)} MB / {g.sh(PLACES)}')
        # Nothing helps when other files take the room.
        moved = next(line.split()[0] for line in g.sh(PLACES).splitlines() if 'moved' in line)
        fill = 'cat /dev/zero >/boot/filler$RANDOM 2>/dev/null; sync'
        g.sh(f'{fill}; a5os-snapshot prune; {fill}', check=False)
        c.check('kept systems are not the reason then', g.sh('ls /var/lib/a5os/snapshots-full', check=False).startswith('ls:'), g.sh(PLACES))
        before = g.sh(f'cd /.snapshots/{moved}/boot && sha256sum *')
        out = g.sh(f'a5os-snapshot restore {moved} --yes; echo "exit $?"')
        c.check('without room it says what to delete and changes nothing', 'exit 1' in out and 'no room' in out and re.search('Run|sudo', out) and
                g.sh(PENDING, check=False) == '' and g.sh(f'cd /.snapshots/{moved}/boot && sha256sum *') == before and
                g.sh(PLACES).splitlines().count(f'{moved} moved  ') == 1, out)
        g.off()


def moves(c):
    """Stop the program at each system call while it moves kernels."""
    with c.guest() as g:
        c.start(g)
        out = g.sh('guest.py moves', 900, check=False)
        c.check('interrupted at every step of a move', out.endswith('MOVES PASSED'), out[-1500:])
        g.off()


def prepare(c):
    c.check('the disk is ready', c.base().exists())


CHECKS = {f.__name__: f for f in (prepare, ext4, transactions, space, leftovers, plans, limits, menus, images, clocks, kexec, back, passed_over, interrupted_update, kernels, moves, loops, power)}


def main():
    work = Path(sys.argv[1]).resolve()
    names = sys.argv[2:] or list(CHECKS)
    failed = 0
    for layout in LAYOUTS:
        for name in names:
            name, _, only = name.partition(':')
            wrong = {'ext4': 'encrypted', 'loops': 'encrypted', 'kernels': 'plain', 'moves': 'plain'}
            if only and only != layout or wrong.get(name) == layout:
                continue
            c = Checks(work, layout)
            print(f'== {name}, {layout}', flush=True)
            try:
                CHECKS[name](c)
            except Exception as error:  # noqa: BLE001 The next check still says something.
                c.check(name, False, f'{type(error).__name__}: {error}')
            failed += c.failed
    print('Snapshot checks passed.' if not failed else f'{failed} snapshot checks failed.')
    sys.exit(bool(failed))


if __name__ == '__main__':
    main()
