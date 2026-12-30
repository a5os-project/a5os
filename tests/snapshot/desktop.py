#!/usr/bin/python3 -I
"""An update breaks the A5OS desktop, and the boot menu brings the old system back.

DISK is an installed A5OS on ext4, from tests/release/verify.py. It is only read. The
small guest of tests/snapshot/run copies it into the Btrfs layout and installs what is
in PACKAGES/now, which needs a5os-desktop, a5os-apps, btrfs-progs and
systemd-zram-generator. PACKAGES/broken holds the update that breaks the session.
WORK is the folder that tests/snapshot/run used, given to it as A5OS_TEST_VM.
Usage: tests/snapshot/desktop.py WORK DISK PACKAGES [encrypted]
"""
from pathlib import Path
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
PASSWORD, CHANGED, PHRASE = 'fixture-1', 'changed-2', small['PHRASE']
failed = 0


def check(name, passed, detail=''):
    global failed
    failed += not passed
    print('PASS' if passed else 'FAIL', name, '|', str(detail).replace('\n', ' / ')[:500], flush=True)


def convert(work, source, packages, encrypted):
    """Let the small guest build the disk. The host has no right to mount one."""
    disk = work / f'desktop-{"encrypted" if encrypted else "plain"}.raw'
    done = disk.with_suffix('.done')
    if done.exists():
        return disk
    disk.unlink(missing_ok=True)
    with disk.open('wb') as stream:
        stream.truncate(40 << 30)
    first, copy, extra = work / 'first.qcow2', work / 'source.qcow2', work / 'packages.ext4'
    small['overlay'](work / 'first.raw', first)
    small['overlay'](source, copy)
    extra.unlink(missing_ok=True)
    subprocess.run(['mkfs.ext4', '-q', '-F', '-d', packages, extra, '900M'], check=True, capture_output=True)
    options = ['-kernel', work / 'vmlinuz', '-initrd', work / 'initrd', '-append', 'root=/dev/vda rw console=ttyS0']
    with small['Guest'](work, first, disk, copy, extra, options=list(map(str, options))) as guest:
        guest.boot()
        guest.sh('mkdir -p /mnt/{system,packages}; mount /dev/vdc2 /mnt/system; mount -o ro /dev/vdd /mnt/packages')
        phrase = repr(PHRASE) if encrypted else "''"
        guest.sh(f'layout /dev/vdb {phrase} /mnt/system /mnt/packages/now', 600)
        guest.off()
    done.touch()
    return disk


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
    work, source, packages = (Path(value).resolve() for value in sys.argv[1:4])
    encrypted = sys.argv[4:] == ['encrypted']
    base = convert(work, source, packages, encrypted)
    run = base.with_suffix('.run')
    shutil.rmtree(run, ignore_errors=True)
    run.mkdir()
    image = run / 'disk.qcow2'
    small['overlay'](base, image)
    # The class writes no firmware entries. The loader in EFI/BOOT does.
    with VM(run, image, work / 'packages.ext4') as vm:
        unlock(vm, encrypted)
        check('the desktop starts', sign_in(vm, PASSWORD, 'before'))
        vm.console('mira', PASSWORD)
        old = vm.sh('uname -r')
        check('compressed swap is on', 'zram0' in vm.sh('cat /proc/swaps'),
              vm.sh('cat /proc/swaps /sys/block/zram0/comp_algorithm; sysctl vm.swappiness vm.page-cluster 2>&1 || cat /proc/sys/vm/swappiness'))
        # Start something in both groups, then read what systemd made of their shares.
        groups = '/sys/fs/cgroup/user.slice/user-1000.slice/user@1000.service'
        limits = vm.sh('for slice in a5osagents.slice user.slice; do runuser -u mira -- env XDG_RUNTIME_DIR=/run/user/1000 '
                       f'systemd-run -q --user --slice=$slice sleep 30; done; sleep 1; cat {groups}/{{a5osagents,user}}.slice/memory.swap.max').split()
        swap = 1024 * int(vm.sh("awk '/^SwapTotal/{print $2}' /proc/meminfo"))
        ram = 1024 * int(vm.sh("awk '/^MemTotal/{print $2}' /proc/meminfo"))
        check('agents and containers together leave swap for the desktop', len(limits) == 2 and 'max' not in limits and
              swap - sum(map(int, limits)) >= ram / 5, f'swap {swap}, limits {limits}, memory {ram}')
        log = vm.sh('mkdir -p /mnt/p; mount -o ro /dev/disk/by-id/virtio-EXTRA0 /mnt/p; '
                    f'DEBIAN_FRONTEND=noninteractive apt-get install -y --allow-downgrades /mnt/p/broken/*.deb linux-image-{old}- 2>&1', timeout=300)
        check('APT takes a snapshot before the update', 'A5OS took snapshot 1' in log, log[-600:])
        new = vm.sh("ls /boot/vmlinuz-* | sed 's|.*/vmlinuz-||'")
        check('the update replaces the kernel', new != old, new)
        vm.sh(f'echo mira:{CHANGED} | chpasswd; echo mine >/home/mira/after; sync')
        vm.poweroff()

    with VM(run, image) as vm:
        unlock(vm, encrypted)
        check('the update breaks the desktop', not sign_in(vm, CHANGED, 'broken'))
        vm.qmp('system_reset')
        # The menu waits five seconds. An arrow key stops that.
        vm.wait('advanced options', timeout=60)
        vm.key('down')
        vm.key('down')
        vm.shot('menu')
        vm.key('ret')
        vm.wait(r'changing \d+ packages', timeout=20, name='menu-snapshots')
        vm.key('ret')
        # Cancel is marked, which the text recognition cannot read. This is the line below.
        vm.wait('flatpak apps stay', timeout=20, name='menu-confirm')
        vm.key('down')
        vm.key('ret')
        unlock(vm, encrypted)
        check('the desktop is back, with today’s password', sign_in(vm, CHANGED, 'after'))
        time.sleep(4)
        vm.shot('notification')
        vm.console('mira', CHANGED)
        check('it has its own kernel', vm.sh('uname -r') == old, vm.sh('uname -r'))
        check('files stay', vm.sh('cat /home/mira/after') == 'mine')
        check('the system that was left can be undone', '2 ' in vm.sh('a5os-snapshot list'), vm.sh('a5os-snapshot list'))
        token = "sed -n 's/^token=//p' /var/lib/a5os/went-back"
        check('a notification explains it', vm.sh('cat ~mira/.local/state/a5os/went-back', check=False) == vm.sh(token) != '')
        check('no unit failed', not vm.sh('systemctl --failed --plain --no-legend'), vm.sh('systemctl --failed --plain --no-legend'))
        check('packages are complete', vm.sh('dpkg --audit; apt-get check >/dev/null && echo good').endswith('good'))
        vm.poweroff()
    print('Desktop snapshot checks passed.' if not failed else f'{failed} desktop snapshot checks failed.')
    sys.exit(bool(failed))


if __name__ == '__main__':
    main()
