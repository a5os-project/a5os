#!/usr/bin/python3 -I
# SPDX-License-Identifier: MIT
"""Install an ISO with encryption, then maintain the installed system.

Detaches the ISO, unlocks the disk and signs in. Then, as root, it rebuilds the
initramfs the way a kernel update does, lets the boot loader package reinstall
itself, changes the passphrase and restarts. The old passphrase must fail and the
recovery key from setup must work. Then it replaces the recovery key and restarts.
The one from setup must fail and the new passphrase must work.
"""
import argparse
import json
from pathlib import Path
import re
import runpy
import socket
import subprocess
import tempfile
import time

HERE = Path(__file__).resolve().parent
VM = runpy.run_path(str(HERE / 'reading.py'))['readable'](
    runpy.run_path(str(HERE.parents[1] / 'tests/release/vm.py'))['VM'])
note = runpy.run_path(str(HERE.parents[1] / 'tests/release/recovery_key.py'))['note']
# The US name of the key that types a hyphen.
HYPHEN = {'dk': '/'}
TARGET = runpy.run_path(str(HERE / 'target.py'))
SHELL = ' systemd.debug_shell=1 systemd.default_debug_tty=ttyS0'


def boot_partition(disk):
    table = json.loads(subprocess.check_output(['sfdisk', '--json', disk]))['partitiontable']
    esp, boot, root = table['partitions']
    return boot['start'] * table['sectorsize']


def open_debug_shell(disk, work):
    """Add a root shell on the serial port. /boot is not encrypted."""
    image = f'{disk}?offset={boot_partition(disk)}'
    menu = subprocess.check_output(['debugfs', '-R', 'cat /grub/grub.cfg', image], text=True, stderr=subprocess.DEVNULL)
    patched, count = re.subn(r'^(\s+linux\s.*)$', lambda m: m[1] + SHELL, menu, flags=re.M)
    if not count:
        raise RuntimeError('No kernel in the installed boot menu')
    (work / 'grub.cfg').write_text(patched)
    for request in ('rm /grub/grub.cfg', f"write {work / 'grub.cfg'} /grub/grub.cfg"):
        subprocess.run(['debugfs', '-w', '-R', request, image], check=True, capture_output=True)


def attach_shell(vm):
    vm.ser = socket.socket(socket.AF_UNIX)
    vm.ser.connect(str(vm.serial_path))
    end = time.monotonic() + 40
    while time.monotonic() < end:
        vm.ser.sendall(b"\nstty -echo; PS1=; PS2=; bind 'set enable-bracketed-paste off' 2>/dev/null; "
                       b'export TERM=dumb PAGER=cat LC_ALL=C.UTF-8; echo ready-$((40+2))\n')
        time.sleep(1)
        if b'ready-42' in vm._drain():
            return
    raise RuntimeError('No root shell on the serial port')


def install(work, disk, iso, args):
    with VM(work, disk, iso=iso, mem=4096) as vm:
        vm.wait('choose a disk', timeout=60, name='disk')
        vm.type('\n')
        if args.keyboard != 'us':
            vm.type('2' + args.keyboard + '\n')
            time.sleep(.5)
            vm.key('down')
        vm.type('\n \n')
        # The same physical keys go to setup, the unlock prompt and sign-in.
        vm.type(f'{args.passphrase}\n{args.passphrase}\n')
        recovery = note_key(vm, args.keyboard)
        vm.type(f'mira\n{args.password}\n{args.password}\n')
        vm.wait('review installation', timeout=30, name='review')
        vm.key('f10')
        vm.p.wait(timeout=240)
    if 'timing complete' not in (work / 'serial.log').read_text(errors='replace'):
        raise RuntimeError('Setup did not finish')
    print('installed with encryption and keyboard', args.keyboard, flush=True)
    return recovery


def note_key(vm, keyboard):
    """Pass both pages of the recovery key. Returns the keys that type it."""
    return note(lambda: vm.shot('recovery'), vm.type, HYPHEN.get(keyboard, '-'))


def unlock(vm, passphrase, name):
    vm.wait('passphrase', timeout=60, name=name)
    vm.type(passphrase + '\n')


def sign_in(vm, args):
    if args.standin:
        vm.wait('mira', 'not listed', timeout=90)
        vm.key('ret')
    vm.wait('password' if args.standin else 'other account', timeout=90, name='sign-in')
    time.sleep(1)
    vm.type(args.password + '\n')
    vm.wait('welcome', timeout=60, name='welcome')


def layout(vm):
    """The mounted system has the fixed subvolumes and nothing below @ that a snapshot would leave out."""
    found = vm.sh('btrfs subvolume list / | cut -d" " -f5- | grep -v " path @snapshots/"').splitlines()
    if sorted(found) != sorted(f'top level 5 path {name}' for name in TARGET['SUBVOLUMES']):
        raise RuntimeError(f'Unexpected subvolumes: {found}')
    if not vm.sh('btrfs subvolume get-default /').startswith('ID 5 '):
        raise RuntimeError('The default subvolume changed')
    TARGET['check_mounts'](vm.sh('cat /etc/fstab'), vm.sh('findmnt -no UUID /'))
    for name, place in TARGET['SUBVOLUMES'].items():
        options = vm.sh(f'findmnt -no FSROOT,OPTIONS {place}').split()
        wanted = {'rw', 'noatime', 'compress=zstd:1', 'discard=async'}
        if options[0] != f'/{name}' or not wanted <= set(options[1].split(',')):
            raise RuntimeError(f'{place} is mounted as {options}')
    if vm.sh('stat -c "%a %U" /.snapshots') != '700 root' or vm.sh('btrfs device stats --check / >/dev/null && echo clean') != 'clean':
        raise RuntimeError('Snapshots are not private, or the filesystem has errors')


def console_keys(vm):
    """Early boot can fail to load the keys and still report success. Repeat that state on purpose."""
    found = vm.sh('''printf 'keycode 12 = minus underscore\\n' | loadkeys -C /dev/tty3 -
mkdir -p /run/console-setup; touch /run/console-setup/keymap_loaded
systemctl restart keyboard-setup console-setup
dumpkeys -C /dev/tty3 | grep -E "^keycode +12 "''')
    if not re.search(r'= plus\b', found):
        raise RuntimeError(f'The text consoles keep the wrong keys: {found[:60]}')


def check_slots(vm):
    """One passphrase and one recovery key, whatever changed before."""
    kinds = vm.sh('systemd-cryptenroll "$(blkid -t TYPE=crypto_LUKS -o device)"').split()
    if sorted(kinds[3::2]) != ['password', 'recovery']:
        raise RuntimeError(f'Unexpected key slots: {kinds}')


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('iso', type=Path)
    parser.add_argument('output', type=Path, help='new directory on disk for screenshots and logs')
    parser.add_argument('--keyboard', default='us')
    parser.add_argument('--standin', action='store_true', help='expect the stand-in desktop with GDM')
    # Keys whose symbols differ between layouts: - is + in Danish.
    parser.add_argument('--passphrase', default='vault-word-one')
    parser.add_argument('--password', default='sign-in-word')
    args = parser.parse_args()
    args.output.mkdir(mode=0o700, parents=True)
    output = args.output.resolve()
    changed = 'second-word-two'
    with tempfile.TemporaryDirectory(dir=output) as temp:
        disk = Path(temp) / 'disk'
        with disk.open('xb') as data:
            data.truncate(40 * 1024**3)
        recovery = install(output / 'setup', disk, args.iso.resolve(strict=True), args)
        open_debug_shell(disk, output)

        with VM(output / 'first', disk, mem=4096) as vm:
            unlock(vm, 'wrong-guess', 'unlock')
            time.sleep(4)
            unlock(vm, args.passphrase, 'unlock-again')
            sign_in(vm, args)
            attach_shell(vm)
            facts = vm.sh('''set -e
cat /etc/default/keyboard /etc/locale.conf /etc/crypttab
mokutil --sb-state
efibootmgr
ls /boot/efi/EFI /boot/efi/EFI/*
dpkg-query -W initramfs-tools live-boot 2>&1 || true
apt-get check
cat /proc/swaps
systemctl is-system-running || systemctl --failed --no-legend
''')
            (output / 'installed.txt').write_text(facts + '\n')
            if 'SecureBoot enabled' not in facts:
                raise RuntimeError('Secure Boot is not active')
            if not args.standin and '/dev/zram0' not in facts:
                raise RuntimeError('Compressed swap is not active')
            names = re.findall(r'^Boot[0-9A-F]{4}\*? (.+?)\t.*shimx64', facts, re.M)
            if names != ['A5OS']:
                raise RuntimeError(f"The firmware's menu names the system {names}")
            print('unlocked, signed in, Secure Boot active, ISO detached', flush=True)
            layout(vm)
            print('the subvolumes are the fixed ones and discard reaches the disk', flush=True)
            if args.keyboard == 'dk' and not args.standin:
                console_keys(vm)
                print('text consoles recover the Danish keys', flush=True)
            before = vm.sh('sha256sum /boot/efi/EFI/debian/*.efi /boot/efi/EFI/BOOT/*')
            # What a kernel update and a boot loader update run.
            vm.sh('update-initramfs -u -k all', timeout=240)
            vm.sh('lsinitrd /boot/initrd.img-$(uname -r) >/tmp/new-initrd; '
                  'grep -q systemd-cryptsetup /tmp/new-initrd && grep -q dm-crypt /tmp/new-initrd && grep -q /btrfs.ko /tmp/new-initrd')
            vm.sh('mkdir /tmp/kept; cp -a /boot/efi/EFI /tmp/kept/; '
                  'rm /boot/efi/EFI/BOOT/BOOTX64.EFI /boot/efi/EFI/debian/grubx64.efi')
            vm.sh('dpkg-reconfigure -f noninteractive grub-efi-amd64 </dev/null', timeout=120)
            after = vm.sh('sha256sum /boot/efi/EFI/debian/*.efi /boot/efi/EFI/BOOT/*')
            folders = vm.sh('ls /boot/efi/EFI').split()
            (output / 'loader.txt').write_text(f'{before}\n\n{after}\n\n{folders}\n')
            if before != after or sorted(folders) != ['BOOT', 'debian']:
                raise RuntimeError('A boot loader update does not maintain the installed loaders')
            # Type the new passphrase as the same physical keys would.
            symbol = vm.sh(f"printf %s '{'+' if args.keyboard == 'dk' else '-'}'")
            old, new = (value.replace('-', symbol) for value in (args.passphrase, changed))
            vm.sh(f'''printf %s '{old}' >/run/old; printf %s '{new}' >/run/new
device=$(blkid -t TYPE=crypto_LUKS -o device)
cryptsetup luksChangeKey --key-file /run/old "$device" /run/new; rm /run/old /run/new''', timeout=120)
            check_slots(vm)
            print('rebuilt initramfs, reinstalled loaders, changed passphrase', flush=True)
            vm.shut_down()

        # The loader update wrote a new boot menu, without the shell.
        open_debug_shell(disk, output)
        with VM(output / 'second', disk, mem=4096) as vm:
            unlock(vm, args.passphrase, 'old-passphrase')
            time.sleep(4)
            unlock(vm, recovery, 'recovery-key')
            sign_in(vm, args)
            print('old passphrase refused, recovery key unlocks after the rebuild', flush=True)
            attach_shell(vm)
            # As in the guide, which asks for the passphrase instead.
            symbol = '+' if args.keyboard == 'dk' else '-'
            answer = vm.sh(f'''printf %s '{changed.replace('-', symbol)}' >/run/new; chmod 600 /run/new
device=$(blkid -t TYPE=crypto_LUKS -o device)
systemd-cryptenroll --unlock-key-file=/run/new --wipe-slot=recovery --recovery-key "$device" 2>/dev/null | wc -c; rm /run/new''', timeout=120)
            if answer.split()[-1] != '72':
                raise RuntimeError('No new recovery key')
            check_slots(vm)
            print('replaced the recovery key', flush=True)
            vm.shut_down()

        with VM(output / 'third', disk, mem=4096) as vm:
            unlock(vm, recovery, 'old-recovery-key')
            time.sleep(4)
            unlock(vm, changed, 'new-passphrase')
            sign_in(vm, args)
            attach_shell(vm)
            layout(vm)
            print('old recovery key refused, new passphrase unlocks', flush=True)
            vm.shut_down()


if __name__ == '__main__':
    main()
