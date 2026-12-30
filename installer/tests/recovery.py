#!/usr/bin/python3 -I
# SPDX-License-Identifier: MIT
"""Repair an installed system through the recovery entry of the boot menu.

Installs an ISO, replaces the program behind the sign-in screen with one that
fails, and starts the system like that. Chooses the recovery entry with the keyboard, signs in on the text
console, repairs the system with sudo and restarts normally. No root password
and no shell without a password. A network card is connected, without access to
anything outside the guest.
"""
import argparse
from pathlib import Path
import re
import runpy
import subprocess
import tempfile
import time

installed = runpy.run_path(str(Path(__file__).with_name('installed.py')))
target = runpy.run_path(str(Path(__file__).with_name('target.py')))
# What a US keyboard would have to type for the same character on a Danish one.
DANISH = str.maketrans({'-': '/', '/': '&', '=': ')', '_': '?', ':': '>', ';': '<', '"': '@', "'": '\\', '(': '*', ')': '(', '&': '^'})


# On its own line, not in the command that was typed.
DONE = r'(?m)^\s*done\s*$'


class PC(installed['VM']):
    extra = ('-netdev', 'user,id=net,restrict=on', '-device', 'e1000e,netdev=net,romfile=')
    danish = False

    def write(self, text):
        """Type these characters on the installed system's own layout."""
        self.type(text.translate(DANISH) if self.danish else text, delay=.03)

    def run(self, command, *expected, timeout=30, name='command'):
        self.write('clear\n')
        time.sleep(.7)
        self.write(command + '\n')
        self.wait(*expected, timeout=timeout, name=name)


def install(work, disk, args):
    with installed['VM'](work, disk, iso=args.iso.resolve(strict=True), mem=4096) as vm:
        vm.wait('choose a disk', timeout=60, name='disk')
        vm.type('\n')
        if args.keyboard != 'us':
            vm.type('2' + args.keyboard + '\n')
            time.sleep(.5)
            vm.key('down')
        vm.type('\n' + (f' \n{args.passphrase}\n{args.passphrase}\n' if args.encrypt else '\n'))
        if args.encrypt:
            installed['note_key'](vm, args.keyboard)
        vm.type(f'mira\n{args.password}\n{args.password}\n')
        vm.wait('review installation', timeout=30, name='review')
        if bool(re.search('asks at startup', vm.text(), re.I)) != args.encrypt:
            raise RuntimeError('Setup shows another encryption choice')
        vm.key('f10')
        vm.p.wait(timeout=300)
    if 'timing complete' not in (work / 'serial.log').read_text(errors='replace'):
        raise RuntimeError('Setup did not finish')


def boot_menu(disk, output, options):
    """Return the options of the recovery entry. Replace them for an ISO that is older than this test."""
    esp, first, *root = target['partitions'](disk)
    if root:
        # An encrypted system has a separate ext4 /boot, right after the EFI partition.
        image, path = f"{disk}?offset={first['start']}", '/grub/grub.cfg'
        menu = subprocess.check_output(['debugfs', '-R', f'cat {path}', image], text=True, stderr=subprocess.DEVNULL)
    else:
        menu = target['read'](disk, 2, '/@/boot/grub/grub.cfg')
    target['check_menu'](menu)
    pattern = r"(\(recovery mode\)' [^}]*?\n\s+linux\s+\S+ \S+ ro )(.*?)( dis_ucode_ldr)"
    if options:
        menu, count = re.subn(pattern, lambda m: m[1] + options + m[3], menu)
        if not count:
            raise RuntimeError('No recovery entry')
        (output / 'grub.cfg').write_text(menu)
        for request in (f'rm {path}', f"write {output / 'grub.cfg'} {path}"):
            subprocess.run(['debugfs', '-w', '-R', request, image], check=True, capture_output=True)
    return re.search(pattern, menu)[2]


def choose_recovery(vm):
    # Any key stops the countdown. Up keeps the first entry selected.
    end = time.monotonic() + 40
    while not re.search('advanced options', vm.text(), re.I):
        if time.monotonic() > end:
            raise RuntimeError('No boot menu')
        vm.key('up')
    vm.key('home')
    vm.key('down')
    vm.key('ret')
    vm.wait('recovery mode', timeout=15, name='menu')
    vm.key('home')
    vm.key('down')
    vm.key('ret')


def console_sign_in(vm, args):
    vm.type('mira\n')
    vm.wait('password', timeout=15)
    vm.type(args.password + '\n')
    # Starship omits the account and host on a local console. Wait for
    # Debian's login notice and verify the account with the running shell.
    vm.wait('absolutely no warranty', timeout=20)
    vm.run('whoami', r'(?m)^\s*mira\s*$', timeout=20, name='signed-in')


def text_login(vm, args):
    choose_recovery(vm)
    if args.encrypt:
        installed['unlock'](vm, args.passphrase, 'unlock')
    vm.wait('login:', timeout=120, name='login')
    # Late start messages must not leave a prompt that nobody can find.
    time.sleep(8)
    vm.shot('login-later')
    console_sign_in(vm, args)


def check(vm, args):
    vm.run('sudo whoami', 'password for mira')
    vm.type(args.password + '\n')
    vm.wait(r'(?m)^\s*root\s*$', timeout=15, name='sudo')
    vm.run('if systemctl -q is-active greetd plymouth-start; then echo covered; else echo free; fi', r'(?m)^\s*free\s*$', name='services')
    # The address comes from DHCP. The guest can reach only its own virtual router.
    vm.run('if ping -qc3 10.0.2.2; then echo reached; else echo nothing; fi', r'(?m)^\s*reached\s*$', name='network')


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('iso', type=Path)
    parser.add_argument('output', type=Path, help='new directory on disk for screenshots and logs')
    parser.add_argument('--encrypt', action='store_true')
    parser.add_argument('--keyboard', choices=('us', 'dk'), default='us')
    parser.add_argument('--starts', type=int, default=3, help='how often to unlock and sign in through the entry')
    parser.add_argument('--passphrase', default='vault-word-one')
    parser.add_argument('--password', default='sign-in-word')
    parser.add_argument('--options', help='try these kernel options instead of the installed ones')
    args = parser.parse_args()
    if args.options and not args.encrypt:
        parser.error('Nothing can change the menu on a Btrfs disk from outside. Add --encrypt.')
    args.standin = False
    args.output.mkdir(mode=0o700, parents=True)
    output = args.output.resolve()
    PC.danish = args.keyboard == 'dk'
    with tempfile.TemporaryDirectory(dir=output) as temp:
        disk = Path(temp) / 'disk'
        with disk.open('xb') as data:
            data.truncate(40 * 1024**3)
        install(output / 'setup', disk, args)
        options = boot_menu(disk, output, args.options)
        print('recovery entry:', options, flush=True)
        if 'systemd.unit=multi-user.target' not in options:
            raise RuntimeError('The recovery entry does not start the text login')

        # The first normal start. Then break the sign-in screen like a bad update would.
        with PC(output / 'normal', disk, mem=4096) as vm:
            if args.encrypt:
                installed['unlock'](vm, args.passphrase, 'unlock')
            installed['sign_in'](vm, args)
            vm.key('ctrl', 'alt', 'f3')
            vm.wait('login:', timeout=30)
            console_sign_in(vm, args)
            vm.run('sudo mv /usr/sbin/greetd /root/', 'password for mira')
            vm.type(args.password + '\n')
            time.sleep(1)
            vm.run('sudo cp /usr/bin/false /usr/sbin/greetd; echo done', DONE, name='broken')
            vm.write('sudo systemctl reboot\n')
            # Nobody touches the menu. This is what the person sees then.
            if args.encrypt:
                time.sleep(6)
                installed['unlock'](vm, args.passphrase, 'unlock-broken')
            time.sleep(40)
            vm.shot('no-sign-in')
            text = vm.text()
            if re.search('other account', text, re.I):
                raise RuntimeError('The sign-in screen still works')
            if not args.options and not re.search('sign-in could not start', text, re.I):
                raise RuntimeError('No text sign-in replaced the broken sign-in screen')
            vm.shut_down()
            print('broke the sign-in screen', flush=True)

        for number in range(args.starts):
            with PC(output / f'recovery-{number}', disk, mem=4096) as vm:
                text_login(vm, args)
                print(f'recovery start {number}: unlocked and signed in on the text console', flush=True)
                if number == args.starts - 1:
                    check(vm, args)
                    print('sudo works, network is up, neither sign-in screen nor splash runs', flush=True)
                    vm.run('sudo mv /root/greetd /usr/sbin/; echo done', DONE)
                    vm.write('sudo systemctl reboot\n')
                    time.sleep(6)
                    if args.encrypt:
                        installed['unlock'](vm, args.passphrase, 'unlock-repaired')
                    installed['sign_in'](vm, args)
                    print('repaired, and the next normal start signs in to the desktop', flush=True)
                vm.shut_down()


if __name__ == '__main__':
    main()
