#!/usr/bin/python3 -I
"""An update breaks the A5OS desktop, and the boot menu brings the old system back.

BASE is a folder with an installed A5OS that tests/release/verify.py made from an ISO,
such as OUTPUT/base/us-encrypted. It is only read. PACKAGES/now holds the packages to
test, which arrive through APT like any update. PACKAGES/broken holds the update that
breaks the session. Nothing here has a network.
Usage: tests/snapshot/desktop.py WORK BASE PACKAGES
"""
from pathlib import Path
import re
import runpy
import shutil
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / 'tests/release'))
import vm as machine  # noqa: E402

small = runpy.run_path(str(ROOT / 'tests/snapshot/check.py'))
machine.OVMF = small['firmware']('OVMF_CODE_4M.ms.fd').parent
VM = machine.VM
PASSWORD, CHANGED, PHRASE = 'fixture-1', 'changed-2', 'correct horse 7&'
failed = 0


def check(name, passed, detail=''):
    global failed
    failed += not passed
    print('PASS' if passed else 'FAIL', name, '|', str(detail).replace('\n', ' / ')[:500], flush=True)


def unlock(vm, encrypted):
    if encrypted:
        vm.wait('passphrase', timeout=60)
        time.sleep(1)
        vm.type(PHRASE + '\n')


def sign_in(vm, password, name):
    """Type the password. Returns whether the desktop appears."""
    vm.wait('other account', 'password', timeout=90)
    time.sleep(1)
    vm.type(password + '\n')
    try:
        vm.wait('welcome', timeout=45, name=name)
    except RuntimeError:
        vm.shot(name)
        return False
    return True


def main():
    work, base, packages = (Path(value).resolve() for value in sys.argv[1:4])
    encrypted = 'encrypted' in base.name
    work.mkdir(parents=True, exist_ok=True)
    run, extra = work / f'{base.name}.run', work / f'{base.name}.packages'
    shutil.rmtree(run, ignore_errors=True)
    run.mkdir()
    extra.unlink(missing_ok=True)
    subprocess.run(['mkfs.ext4', '-q', '-F', '-d', packages, extra, '900M'], check=True, capture_output=True)
    image = run / 'disk.qcow2'
    small['overlay'](base / 'disk.raw', image)
    shutil.copyfile(base / 'vars.fd', run / 'vars.fd')
    apt = 'DEBIAN_FRONTEND=noninteractive apt-get install -y --allow-downgrades'
    with VM(run, image, extra) as vm:
        unlock(vm, encrypted)
        check('the installed desktop starts', sign_in(vm, PASSWORD, 'before'))
        vm.console('mira', PASSWORD)
        check('the installer made the layout', vm.sh('for at in / /.snapshots; do findmnt -nro FSTYPE,FSROOT $at; done').split() == ['btrfs', '/@', 'btrfs', '/@snapshots'],
              vm.sh('findmnt -nr -t btrfs,ext4,vfat -o TARGET,FSROOT; lsblk -o NAME,FSTYPE'))
        log = vm.sh('mkdir -p /mnt/p; mount -o ro /dev/disk/by-id/virtio-EXTRA0 /mnt/p; '
                    f'{apt} --reinstall /mnt/p/now/*.deb 2>&1', timeout=900)
        check('the packages arrive through APT', vm.sh('dpkg --audit; test -x /usr/bin/a5os-snapshot && echo there') == 'there', log[-300:])
        check('every startup image can go back', vm.sh('a5os-snapshot images') == '', vm.sh('ls -l /boot; a5os-snapshot images'))
        vm.sh('sync')
        vm.poweroff()
    with VM(run, image, extra) as vm:
        unlock(vm, encrypted)
        check('the updated desktop starts', sign_in(vm, PASSWORD, 'updated'))
        vm.console('mira', PASSWORD)
        old = vm.sh('uname -r')
        check('compressed swap is on', 'zram0' in vm.sh('cat /proc/swaps'),
              vm.sh('cat /proc/swaps /sys/block/zram0/comp_algorithm'))
        # Start something in both groups, then read what systemd made of their shares.
        groups = '/sys/fs/cgroup/user.slice/user-1000.slice/user@1000.service'
        limits = vm.sh('for slice in a5osagents.slice user.slice; do runuser -u mira -- env XDG_RUNTIME_DIR=/run/user/1000 '
                       f'systemd-run -q --user --slice=$slice sleep 30; done; sleep 1; cat {groups}/{{a5osagents,user}}.slice/memory.swap.max').split()
        swap = 1024 * int(vm.sh("awk '/^SwapTotal/{print $2}' /proc/meminfo"))
        ram = 1024 * int(vm.sh("awk '/^MemTotal/{print $2}' /proc/meminfo"))
        check('agents and containers together leave swap for the desktop', len(limits) == 2 and 'max' not in limits and
              swap - sum(map(int, limits)) >= ram / 5, f'swap {swap}, limits {limits}, memory {ram}')
        log = vm.sh('mkdir -p /mnt/p; mount -o ro /dev/disk/by-id/virtio-EXTRA0 /mnt/p; '
                    f'{apt} /mnt/p/broken/*.deb linux-image-{old}- 2>&1', timeout=600)
        check('APT takes a snapshot before the update', re.search('A5OS took snapshot [0-9]+', log), re.findall('A5OS.*', log))
        new = vm.sh("ls /boot/vmlinuz-* | sed 's|.*/vmlinuz-||'")
        check('the update replaces the kernel', new != old, new)
        vm.sh(f'echo mira:{CHANGED} | chpasswd; echo mine >/home/mira/after; echo work >/srv/work; sync')
        vm.poweroff()

    with VM(run, image) as vm:
        unlock(vm, encrypted)
        check('the update breaks the desktop', not sign_in(vm, CHANGED, 'broken'))
        vm.qmp('system_reset')
        # The menu waits five seconds. A key stops that. The snapshots come last.
        vm.wait('advanced options', timeout=60)
        vm.key('end')
        time.sleep(1)
        vm.shot('menu')
        vm.key('ret')
        vm.wait(r'changing \d+ packages', timeout=20, name='menu-snapshots')
        vm.key('ret')
        # Cancel is marked, which the text recognition cannot read. This is the line below.
        vm.wait('home folders stay', timeout=20, name='menu-confirm')
        vm.key('down')
        vm.key('ret')
        unlock(vm, encrypted)
        check('the desktop is back, with today’s password', sign_in(vm, CHANGED, 'after'))
        time.sleep(4)
        vm.shot('notification')
        vm.console('mira', CHANGED)
        check('it has its own kernel', vm.sh('uname -r') == old, vm.sh('uname -r'))
        listed = vm.sh('a5os-snapshot list')
        left = re.search('([0-9]+) .*left for the system', listed)[1]
        check('home folders stay, and files from /srv are in the replaced system', vm.sh('cat /home/mira/after') == 'mine' and
              vm.sh(f'ls /srv/work 2>/dev/null; cat /.snapshots/{left}/root/srv/work', check=False) == 'work', listed)
        token = "sed -n 's/^token=//p' /var/lib/a5os/went-back"
        check('a notification explains it', vm.sh('cat ~mira/.local/state/a5os/went-back', check=False) == vm.sh(token) != '')
        check('no unit failed', not vm.sh('systemctl --failed --plain --no-legend'), vm.sh('systemctl --failed --plain --no-legend'))
        check('packages are complete', vm.sh('dpkg --audit; apt-get check >/dev/null && echo good').endswith('good'))
        vm.poweroff()
    print('Desktop snapshot checks passed.' if not failed else f'{failed} desktop snapshot checks failed.')
    sys.exit(bool(failed))


if __name__ == '__main__':
    main()
