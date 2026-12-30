#!/usr/bin/python3 -I
"""Runs inside the guest of tests/snapshot/check.py, as root.

repository    write the test packages, while the image is built
interrupt     stop `a5os-snapshot apply` at each of its system calls, on loop devices
"""
from concurrent.futures import ThreadPoolExecutor
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys

REPOSITORY = Path('/srv/apt')
WORK = Path(f'/var/tmp/loop-{os.getpid()}')
WORKERS = 4
CALLS = 'rename,renameat2,unlink,unlinkat,link,linkat,mkdir,mkdirat,rmdir,write,ioctl,mount,syncfs,fsync'


def run(*command, **options):
    return subprocess.run(list(map(str, command)), check=True, capture_output=True, text=True, **options).stdout


def package(folder, name, version, depends='', files=None, script=None):
    tree = Path('/tmp/tree')
    shutil.rmtree(tree, ignore_errors=True)
    (tree / 'DEBIAN').mkdir(parents=True)
    control = f'Package: {name}\nVersion: {version}\nArchitecture: amd64\nMaintainer: Test <test@a5os.invalid>\n'
    (tree / 'DEBIAN/control').write_text(control + (f'Depends: {depends}\n' if depends else '') + 'Description: Test\n')
    if script:
        (tree / 'DEBIAN/postinst').write_text(script)
        (tree / 'DEBIAN/postinst').chmod(0o755)
    for path, data in (files or {}).items():
        path = tree / path
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
    folder.mkdir(parents=True, exist_ok=True)
    run('dpkg-deb', '--root-owner-group', '-Znone', '--build', tree, folder)


def repository():
    for suite, label in (('forky', 'Debian'), ('forky-security', 'Debian-Security')):
        pool, index = REPOSITORY / suite / 'pool', REPOSITORY / suite / f'dists/{suite}/main/binary-amd64'
        index.mkdir(parents=True)
        if suite == 'forky':
            for name in ('one', 'two', 'three', 'four', 'desk'):
                package(pool, name, 1, files={f'usr/share/{name}/version': b'1\n'})
            package(pool, 'desk', 2, files={'usr/share/desk/version': b'2\n', 'usr/lib/systemd/system/desk.service':
                    b'[Service]\nType=oneshot\nExecStart=/bin/echo THE BROKEN SYSTEM RUNS\nStandardOutput=journal+console\n'},
                    script='#!/bin/sh\nset -e\n# An update that breaks the text login.\n[ "$1" = configure ] || exit 0\n'
                           'ln -sf /dev/null /etc/systemd/system/getty.target\n'
                           'ln -sf /usr/lib/systemd/system/desk.service /etc/systemd/system/multi-user.target.wants/\n')
            package(pool, 'slow', 1, script='#!/bin/sh\ntouch /run/slow\nsleep 600\n')
            package(pool, 'large', 1, files={'usr/share/large/data': os.urandom(200 << 20)})
            for deb in Path('/srv/kernel').glob('*.deb'):
                deb.rename(pool / deb.name)
        else:
            # Without a dependency on each other, unattended-upgrade installs these one by one.
            for name in ('one', 'two', 'three', 'four'):
                package(pool, name, 2, files={f'usr/share/{name}/version': b'2\n'})
        packages = run('dpkg-scanpackages', '--multiversion', 'pool', cwd=REPOSITORY / suite)
        (index / 'Packages').write_text(packages)
        digest = run('sha256sum', index / 'Packages').split()[0]
        size = (index / 'Packages').stat().st_size
        (index.parents[1] / 'Release').write_text(
            f'Origin: Debian\nLabel: {label}\nSuite: {suite}\nCodename: {suite}\nArchitectures: amd64\nComponents: main\n'
            f'Date: {run("date", "-Ru").strip()}\nSHA256:\n {digest} {size} main/binary-amd64/Packages\n')
        Path(f'/etc/apt/sources.list.d/{suite}.list').write_text(
            f'deb [trusted=yes] file:{REPOSITORY / suite} {suite} main\n')
    run('apt-get', 'update')
    run('apt-get', 'install', '-y', *(f'{name}=1' for name in ('one', 'two', 'three', 'four', 'desk')))


class Loop:
    """A small copy of the layout on loop devices, with files instead of kernels."""

    def __init__(self, separate):
        self.separate, self.devices, self.mounts = separate, [], []
        shutil.rmtree(WORK, ignore_errors=True)
        WORK.mkdir(parents=True)
        self.root, self.root_uuid = self.device('root', 'mkfs.btrfs', '-q')
        self.top = self.mount(self.root, 'top', 'subvolid=5')
        for name in ('@', '@home', '@log', '@flatpak', '@snapshots'):
            run('btrfs', 'subvolume', 'create', self.top / name)
        system = self.top / '@'
        for folder in ('etc', 'boot/grub', 'var/lib/dpkg/updates', 'usr/lib/modules'):
            (system / folder).mkdir(parents=True)
        self.boot, self.boot_uuid = system / 'boot', self.root_uuid
        if separate:
            device, self.boot_uuid = self.device('boot', 'mkfs.ext4', '-q')
            self.boot = self.mount(device, 'boot', 'rw')
            (self.boot / 'grub').mkdir()
        self.fill(1, 'old')
        run('btrfs', 'subvolume', 'create', system / 'var/lib/machines')
        (system / 'var/lib/machines/image').write_text('data')
        # The snapshot, in the form that the program writes. create() needs a running system.
        saved = self.top / '@snapshots/1'
        saved.mkdir()
        run('btrfs', 'subvolume', 'snapshot', '-r', system, saved / 'root')
        if separate:
            folder = self.boot / 'a5os-snapshots/1'
            folder.mkdir(parents=True)
            for path in self.boot.iterdir():
                if path.is_file():
                    os.link(path, folder / path.name)
            shutil.copy(self.boot / 'grub/grub.cfg', folder)
        (saved / 'info').write_text('kind=update\nkeep=false\ntime=1\ndate=1 May 2026, 10:00\ntext=before\nkernel=1-old\n'
                                    f'arguments=ro\nboot={self.boot_uuid if separate else ""}\n')
        for name in ('vmlinuz-1-old', 'initrd.img-1-old'):
            (self.boot / name).unlink()
        self.fill(2, 'new')
        run('sync')

    def device(self, name, *make):
        path = WORK / name
        path.touch()
        os.truncate(path, 300 << 20)
        run(*make, path)
        device = run('losetup', '--find', '--show', path).strip()
        self.devices.append(device)
        run('udevadm', 'trigger', '--settle', device)
        return device, run('blkid', '-s', 'UUID', '-o', 'value', path).strip()

    def mount(self, device, name, options):
        target = WORK / f'{name}.mount'
        target.mkdir()
        run('mount', '-o', options, device, target)
        self.mounts.append(target)
        return target

    def close(self):
        for target in self.mounts:
            subprocess.run(['umount', '-l', target], check=True)
        for device in self.devices:
            subprocess.run(['losetup', '-d', device], check=True)

    def fill(self, number, word):
        """A system with its own accounts, packages and kernel."""
        system = self.top / '@'
        (system / 'usr/version').write_text(word)
        (system / 'etc/passwd').write_text('root:x:0:0:root:/root:/bin/bash\nmira:x:1000:1000::/home/mira:/bin/bash\n')
        (system / 'etc/shadow').write_text(f'root:!:1::::::\nmira:$y${word}:1:0:99999:7:::\n')
        (system / 'etc/group').write_text('root:x:0:\nmira:x:1000:\n')
        (system / 'etc/gshadow').write_text('root:*::\nmira:!::\n')
        kernel = f'{number}-{word}'
        (system / f'usr/lib/modules/{kernel}').mkdir()
        for kind in ('vmlinuz', 'initrd.img', 'config', 'System.map'):
            (self.boot / f'{kind}-{kernel}').write_text(kernel)
        new = self.boot / 'grub/grub.cfg.new'
        new.write_text(f"menuentry 'A5OS' {{\n\tlinux\t/vmlinuz-{kernel} ro\n}}\n")
        new.replace(self.boot / 'grub/grub.cfg')

    def version(self):
        return (self.top / '@/usr/version').read_text()

    def kernels(self):
        return sorted(p.name.split('-', 1)[1] for p in self.boot.glob('vmlinuz-*'))

    def pending(self):
        folder = self.boot / 'a5os-snapshots' if self.separate else self.top / '@snapshots'
        return (folder / 'pending.cfg').exists()

    def snapshots(self):
        return sorted(path for path in (self.top / '@snapshots').iterdir() if path.name.isdigit())


def calls(separate):
    """Every call that the program itself makes in one undisturbed run, as (name, number)."""
    loop, log = Loop(separate), WORK / 'calls'
    try:
        run('strace', '-o', log, '-e', f'trace={CALLS}', 'a5os-snapshot', 'apply', f'1:{loop.root_uuid}')
        names = re.findall(r'^(\w+)\(', log.read_text(), re.M)
        if problems := verify(loop):
            raise SystemExit(f'undisturbed: {problems}')
    finally:
        loop.close()
    return [(name, number) for name in sorted(set(names)) for number in range(1, names.count(name) + 1)]


def interrupt(separate, name, number):
    """Stop the program once, look at what a restart would find, and run it again.

    It is killed at the start of a system call, which then does not happen. For the name
    `command`, a program that it starts fails instead, before or after doing its work.
    Returns the system that was in place, or None if there are fewer commands.
    """
    loop = Loop(separate)
    try:
        command = ['a5os-snapshot', 'apply', f'1:{loop.root_uuid}']
        if name == 'command':
            folder = WORK / 'bin'
            folder.mkdir()
            for program in ('btrfs', 'cp'):
                (folder / program).write_text(
                    f'#!/bin/bash\necho x >>{folder}/count\nnow=$(wc -l <{folder}/count)\n'
                    f'if (( now == {number // 2 + 1} && {number % 2} == 0 )); then exit 1; fi\n/usr/bin/{program} "$@" || exit\n'
                    f'if (( now == {number // 2 + 1} )); then exit 1; fi\n')
                (folder / program).chmod(0o755)
            first = subprocess.run(command, capture_output=True, text=True, timeout=60, env={**os.environ, 'PATH': f'{folder}:/usr/bin:/usr/sbin'})
            if len((folder / 'count').read_text().split()) <= number // 2:
                return None
            if first.returncode == 0:
                # After the exchange a failure is only a message. Nothing may be lost, but
                # the subvolume can be in either system.
                if problems := verify(loop, strict=False):
                    raise SystemExit(f'{name} {number}, finished: {problems}')
                return loop.version()
        else:
            first = subprocess.run(['strace', '-o', '/dev/null', '-e', f'trace={name}', '-e', f'inject={name}:signal=KILL:when={number}',
                                    *command], capture_output=True, text=True, timeout=60)
            if first.returncode == 0:
                raise SystemExit(f'{name} {number} was never reached')
        # One whole system is always in place. Its kernels are there, or the menu continues.
        version = loop.version()
        expected = {'old': ['1-old'], 'new': ['2-new']}[version]
        if loop.kernels() != expected and not loop.pending():
            raise SystemExit(f'{name} {number}: {version} system, kernels {loop.kernels()} and nothing pending')
        named = re.findall(r'/vmlinuz-(\S+)', (loop.boot / 'grub/grub.cfg').read_text())
        if missing := set() if loop.pending() else set(named) - set(loop.kernels()):
            raise SystemExit(f'{name} {number}: the menu names {missing}, which are gone')
        # Without the menu entry and the journal, all of it was done and the computer just starts.
        done = version == 'old' and not loop.pending() and not (loop.top / '@snapshots/restoring').exists()
        second = subprocess.run(['true'] if done else command, capture_output=True, text=True, timeout=60)
        if problems := verify(loop) if second.returncode == 0 else second.stdout + second.stderr:
            raise SystemExit(f'{name} {number}, {version} system: {problems}')
        return version
    finally:
        loop.close()


def lost_mark(separate):
    """After the exchange, the replaced system lies where the copy was. If the restored
    system lost its mark, nothing says so any more. Then nothing may be deleted."""
    loop = Loop(separate)
    try:
        run('a5os-snapshot', 'apply', f'1:{loop.root_uuid}')
        mark = loop.top / '@/var/lib/a5os/went-back'
        token = re.search('^token=(.*)$', mark.read_text(), re.M)[1]
        mark.unlink()
        (loop.top / '@snapshots/restoring').write_text(f'1 2 {token}\n')
        subprocess.run(['a5os-snapshot', 'apply', f'1:{loop.root_uuid}'], capture_output=True, text=True, timeout=60)
        if (loop.top / '@snapshots/2/root/usr/version').read_text() != 'new' or not (loop.top / '@snapshots/2/info').exists():
            raise SystemExit('The replaced system was deleted')
    finally:
        loop.close()


def worker(separate, first):
    """Every fourth case. The program's folder is private, since one lock would order all workers."""
    os.unshare(os.CLONE_NEWNS)
    run('mount', '--make-rprivate', '/')
    Path('/run/a5os-snapshot').mkdir(exist_ok=True)
    run('mount', '-t', 'tmpfs', 'tmpfs', '/run/a5os-snapshot')
    if first == 0:
        lost_mark(separate)
    for name, number in calls(separate)[first::WORKERS]:
        print('call', interrupt(separate, name, number), flush=True)
    number = first
    while version := interrupt(separate, 'command', number):
        print('command', version, flush=True)
        number += WORKERS


def interrupt_all():
    for separate in (False, True):
        with ThreadPoolExecutor(WORKERS) as pool:
            jobs = [pool.submit(subprocess.run, [sys.argv[0], 'worker', str(int(separate)), str(first)],
                                capture_output=True, text=True) for first in range(WORKERS)]
            results = [job.result() for job in jobs]
        if problems := [result.stderr[-900:] for result in results if result.returncode]:
            sys.exit('\n'.join(problems))
        seen = [line for result in results for line in result.stdout.splitlines()]
        print(f'{"separate /boot" if separate else "one filesystem"}: ' + ', '.join(
            f'{seen.count(kind)} {kind.split()[0]}s with the {"replaced" if kind.endswith("new") else "restored"} system in place'
            for kind in sorted(set(seen))))
        if not {'call old', 'call new', 'command old', 'command new'} <= set(seen):
            sys.exit('The cases did not cover both sides of the exchange')


def verify(loop, strict=True):
    """What must be true once the work is done, however often it was interrupted."""
    system, left = loop.top / '@', loop.snapshots()
    shadow = (system / 'etc/shadow').read_text()
    checks = {
        'system': loop.version() == 'old',
        'kernels': loop.kernels() == ['1-old'],
        'modules': [p.name for p in (system / 'usr/lib/modules').iterdir()] == ['1-old'],
        'password': '$y$new' in shadow and '$y$old' not in shadow,
        'nested subvolume': (system / 'var/lib/machines/image').is_file() or
        not strict and (left[-1] / 'root/var/lib/machines/image').is_file(),
        'nothing pending': not loop.pending() and not (loop.top / '@snapshots/restoring').exists(),
        'one snapshot of the system that was left': len(left) == 2 and (left[1] / 'root/usr/version').read_text() == 'new',
        'original unchanged': (left[0] / 'root/usr/version').read_text() == 'old'
        and '$y$old' in (left[0] / 'root/etc/shadow').read_text(),
        'menu': 'grub.cfg' in (menu := (left[0].parent if not loop.separate else loop.boot / 'a5os-snapshots')
                               .joinpath('menu.cfg').read_text()) and all(f'a5os.snapshot={p.name}:' in menu for p in left),
    }
    if loop.separate:
        saved = loop.boot / 'a5os-snapshots' / left[1].name
        checks['kernels of the system that was left'] = (saved / 'vmlinuz-2-new').is_file()
        checks['no leftovers'] = not list(loop.boot.glob('*a5os-new'))
    return [name for name, passed in checks.items() if not passed]


if __name__ == '__main__':
    if sys.argv[1:] == ['repository']:
        repository()
    elif sys.argv[1:] == ['interrupt']:
        interrupt_all()
        print('INTERRUPTIONS PASSED')
    elif sys.argv[1:2] == ['worker']:
        worker(sys.argv[2] == '1', int(sys.argv[3]))
    else:
        sys.exit(__doc__)
