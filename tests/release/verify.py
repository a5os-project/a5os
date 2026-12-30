#!/usr/bin/python3 -I
"""Install and use one release candidate in disposable virtual machines.

One check, or several in a row:
  tests/release/verify.py CANDIDATE OUTPUT plain dk
All of them side by side, each started through a command that waits for a free slot:
  tests/release/verify.py CANDIDATE OUTPUT --previous OLD --slots "vm-slot agent-job" all
Every result goes to OUTPUT/CHECK.json as soon as it is known, and the output of
each check with its duration to OUTPUT/CHECK.log.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor, as_completed
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import runpy
import shlex
import shutil
import signal
import subprocess
import sys
import threading
import time
import traceback

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import archive  # noqa: E402
import desktop  # noqa: E402
import recovery_key  # noqa: E402
import relock  # noqa: E402
import updates  # noqa: E402
import upgrade  # noqa: E402
from vm import VM  # noqa: E402

disk = runpy.run_path(str(HERE / 'disk.py'))
PASSWORD = 'fixture-1'
# Physical keys, written as on a US keyboard. On other layouts they type other
# characters, the same ones in setup, at startup and at sign-in.
PHRASES = {'us': 'correct horse 7&', 'dk': 'correct horse 7-&', 'ru': 'correct horse 7-&'}
# Installations that several checks share: keyboard, encryption, language.
KINDS = {'us-plain': ('us', False, None), 'us-encrypted': ('us', True, None), 'dk-encrypted': ('dk', True, None),
         'ru-encrypted': ('ru', True, None), 'chinese': ('us', False, 'zh_CN'), 'previous': ('us', False, None)}


class Failed(Exception):
    pass


class Report:
    def __init__(self, output, name, previous=None):
        self.previous, self.output = previous, output
        self.work = output / name
        self.work.mkdir(parents=True)
        self.path, self.results = output / f'{name}.json', []

    def check(self, name, passed, detail='', stop=False):
        self.results.append({'check': name, 'pass': bool(passed), 'detail': str(detail)[:2000]})
        self.path.write_text(json.dumps(self.results, indent=1) + '\n')
        print('PASS' if passed else 'FAIL', name, '|', str(detail).replace('\n', ' / ')[:300], flush=True)
        if stop and not passed:
            raise Failed(name)


def isos_in(directory):
    return sorted(directory.glob('*.iso'))


def candidate(directory):
    """Only complete, unmodified candidates count."""
    listed = {}
    for line in (directory / 'SHA256SUMS').read_text().splitlines():
        digest, name = line.split(maxsplit=1)
        listed[name.lstrip('*').removeprefix('./')] = digest
    present = {p.relative_to(directory).as_posix() for p in directory.rglob('*') if p.is_file()}
    missing, extra = listed.keys() - present, present - listed.keys() - {'SHA256SUMS', 'CANDIDATE.txt'}
    if missing or extra or 'CANDIDATE.txt' not in present:
        raise SystemExit(f'Incomplete candidate. Missing {sorted(missing)}, unlisted {sorted(extra)}')
    for name, digest in listed.items():
        with (directory / name).open('rb') as stream:
            if hashlib.file_digest(stream, 'sha256').hexdigest() != digest:
                raise SystemExit(f'{name} does not match SHA256SUMS')
    isos = isos_in(directory)
    if len(isos) != 1:
        raise SystemExit('Expected exactly one ISO')
    return isos[0], hashlib.sha256((directory / 'SHA256SUMS').read_bytes()).hexdigest()


def unchanged(output, directory):
    """Read all four gigabytes once per run. Later checks only look for changes since."""
    stamp = output / 'candidate.json'
    files = {path.relative_to(directory).as_posix(): [(info := path.stat()).st_size, info.st_mtime_ns, info.st_ino]
             for path in sorted(directory.rglob('*')) if path.is_file()}
    with (output / 'candidate.lock').open('w') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        known = json.loads(stamp.read_text()) if stamp.exists() else None
        if known and known['directory'] != str(directory):
            raise SystemExit(f"{output} holds results for {known['directory']}. Use a new output directory.")
        if not known or known['files'] != files:
            if known:
                raise SystemExit('The candidate changed during the run. That makes it a new candidate.')
            known = {'directory': str(directory), 'files': files, 'identity': candidate(directory)[1]}
            stamp.write_text(json.dumps(known) + '\n')
    return known['identity']


def new_disk(path, gib=40):
    with path.open('xb') as stream:
        stream.truncate(gib << 30)
    return path


def installation(report, iso, kind):
    """One finished installation of this kind, shared by all checks that need it."""
    base = report.output / 'base' / kind
    base.mkdir(parents=True, exist_ok=True)
    with (base / 'lock').open('w') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        if not (base / 'done').exists():
            (base / 'disk.raw').unlink(missing_ok=True)
            install(report, iso, new_disk(base / 'disk.raw'), *KINDS[kind], work=base)
            (base / 'done').touch()
    return base


def installed(report, iso, kind='us-plain'):
    """A copy that this check may change."""
    base, image = installation(report, iso, kind), report.work / 'disk.qcow2'
    subprocess.run(['qemu-img', 'create', '-q', '-f', 'qcow2', '-F', 'raw', '-b', base / 'disk.raw', image], check=True)
    shutil.copyfile(base / 'vars.fd', report.work / 'vars.fd')
    return image


def install(report, iso, image, keyboard='us', encrypt=False, language=None, work=None, used=False):
    phrase, work = PHRASES[keyboard], work or report.work
    with VM(work, image, iso=iso) as vm:
        vm.wait('choose a disk', timeout=90)
        vm.type('\n')
        if used:
            # A disk that holds anything is erased only after the typed word.
            vm.wait('keep everything and go back')
            vm.key('down')
            vm.type('\nerase\n')
        if language:
            vm.type(f'1{language}\n')
            vm.key('down')
            vm.key('down')
        if keyboard != 'us':
            vm.type('2' + {'dk': 'danish', 'ru': 'russian'}[keyboard] + '\n')
            vm.wait('type with us keys' if keyboard == 'ru' else 'now use this keyboard')
            vm.key('down')
        vm.type('\n' + (f' \n{phrase}\n{phrase}' if encrypt else '') + '\n')
        if encrypt:
            key = recovery_key.note(lambda: vm.shot('recovery'), vm.type, '/' if keyboard == 'dk' else '-')
            (work / 'recovery-key').write_text(key)
        vm.type(f'mira\n{PASSWORD}\n{PASSWORD}\n')
        vm.wait('review installation', name='review')
        vm.key('f10')
        vm.p.wait(300)
    log = (work / 'serial.log').read_text(errors='replace')
    report.check('installation finishes', 'A5OS timing complete' in log, log[-300:], stop=True)


def unlock(vm, phrase):
    vm.wait('passphrase', timeout=90)
    vm.type(phrase + '\n')


def sign_in(vm, name=None, password=PASSWORD):
    vm.wait('other account', 'password', timeout=90)
    time.sleep(1)
    vm.type(password + '\n')
    vm.wait('welcome', 'skip setup', timeout=90, name=name)  # A small window can cover the first.
    time.sleep(2)
    vm.console('mira', password)


def session(vm):
    for number in vm.sh("loginctl list-sessions --no-legend | awk '{print $1}'").split():
        show = vm.sh(f'loginctl show-session {number} -p Service -p Class', check=False)
        if 'Service=a5os-greetd' in show and 'Class=user' in show:
            return number
    raise Failed('No A5OS session')


def locks(report, vm, label):
    number = session(vm)

    def locked():
        return vm.sh(f'loginctl show-session {number} -p LockedHint --value')

    seen = [locked()]
    vm.key('meta_l', 'ctrl', 'l')
    time.sleep(3)
    seen.append(locked())
    vm.type('wrong-guess\n')
    time.sleep(4)
    seen.append(locked())
    vm.shot(re.sub(r'\W+', '-', label))
    vm.type('partial')
    vm.key('esc')
    time.sleep(1)
    vm.type(PASSWORD + '\n')
    began = time.monotonic()
    while locked() != 'no' and time.monotonic() - began < 30:
        time.sleep(.3)
    seen.append(locked())
    took = time.monotonic() - began
    if took > 6:
        print(f'NOTE {label}: unlocking took {took:.0f} s', flush=True)
    report.check(f'{label}: lock, wrong password, Escape, unlock', seen == ['no', 'yes', 'yes', 'no'], f'{seen}, unlocked after {took:.1f} s')


def console_keyboard(report, vm):
    """The text console gets its keyboard even if the start screen holds the keys.

    Early startup can fail to load the map at that moment and still notes that it
    did. The desktop holds the keys in the same way, which repeats it every time.
    """
    plus = vm.sh('''printf 'keycode 12 = minus underscore\\n' | loadkeys -C /dev/tty3 -
mkdir -p /run/console-setup; touch /run/console-setup/keymap_loaded; systemctl restart keyboard-setup console-setup
dumpkeys -C /dev/tty3 | grep -E '^keycode +12 ' | cut -c1-40''')
    report.check('the text console recovers its keyboard', re.search(r'= plus\b', plus), plus)


def healthy(report, vm):
    report.check('the text console has the chosen keyboard', not vm.wrong_console)
    units = vm.sh('systemctl --failed --no-legend --plain', check=False)
    if units:  # Say why, since the guest is gone afterwards.
        units += '\n' + vm.sh("for unit in $(systemctl --failed --no-legend --plain | cut -d' ' -f1); do echo \"== $unit\"; "
                              "systemctl show $unit -p Result --value; journalctl -b -q --no-pager -o short-monotonic -u $unit | tail -25; done", check=False)
        print(units, flush=True)
    report.check('no failed units', not units, units)
    log = vm.sh("journalctl -b -q --no-pager | grep -E 'JS ERROR|Unreviewed' | head -5", check=False)
    report.check('no desktop errors in the journal', not log, log)
    if vm.sh('findmnt -no FSTYPE /') == 'btrfs':  # Older candidates have ext4.
        nested = vm.sh('btrfs subvolume list / | grep " path @/"', check=False)
        report.check('snapshots leave nothing out', not nested, nested)
    report.check('no GDM', vm.sh('test -e /usr/sbin/gdm3 && echo present', check=False) != 'present')


def whole_disk(keyboard='us', encrypt=False):
    def run(report, iso):
        image = installed(report, iso, f'{keyboard}-{"encrypted" if encrypt else "plain"}')
        with VM(report.work, image, layout='dk' if keyboard == 'dk' else 'us') as vm:
            if encrypt:
                unlock(vm, 'wrong guess')
                time.sleep(5)
                report.check('a wrong passphrase is refused', vm.wait('passphrase', timeout=30))
                vm.type(PHRASES[keyboard] + '\n')
            sign_in(vm, 'welcome')
            report.check('sign-in', True)
            locks(report, vm, 'first boot')
            healthy(report, vm)
            if keyboard == 'dk':
                console_keyboard(report, vm)
            vm.poweroff()
    return run


def lifetime(report, iso):
    """An encrypted system after an idle prompt, a new initramfs and a new passphrase.
    The recovery key from setup outlives all of it."""
    image, old, new = installed(report, iso, 'ru-encrypted'), PHRASES['ru'], 'battery staple 9&'
    with VM(report.work, image) as vm:
        vm.wait('passphrase', timeout=90)
        time.sleep(130)
        report.check('the prompt waits longer than two minutes', vm.wait('passphrase', timeout=10))
        vm.type(old + '\n')
        sign_in(vm)
        # Reconfiguring the kernel runs the same hooks as a kernel update.
        report.check('boot files rebuild', vm.sh(
            'dpkg-reconfigure "$(dpkg-query -W -f=\'${Package}\\n\' "linux-image-$(uname -r)")" 2>&1 | tail -3;'
            'lsinitrd "/boot/initrd.img-$(uname -r)" | grep -c systemd-cryptsetup', timeout=240)[-1:] != '0')
        part = vm.sh("blkid -t TYPE=crypto_LUKS -o device")
        vm.sh(f"cd /dev/shm; printf %s '{old}' >o; printf %s '{new}' >n;"
              f'cryptsetup luksChangeKey {part} --key-file o n; r=$?; rm o n; sync; (exit $r)', timeout=90)
        vm.poweroff()
    with VM(report.work, image) as vm:
        unlock(vm, old)
        time.sleep(6)
        report.check('the old passphrase stops working', vm.wait('passphrase', 'other account', timeout=30) == 'passphrase')
        vm.type(new + '\n')
        sign_in(vm)
        report.check('the new passphrase works after the rebuild', True)
        vm.poweroff()
    with VM(report.work, image) as vm:
        unlock(vm, (report.output / 'base/ru-encrypted/recovery-key').read_text())
        sign_in(vm)
        report.check('the recovery key works after the rebuild', True)
        vm.poweroff()


def relocking(trigger):
    def run(report, iso):
        image = installed(report, iso)
        relock_guest(report, image, trigger)
    return run


def relock_guest(report, image, trigger, password=PASSWORD):
    with VM(report.work, image, vga='std') as vm:
        sign_in(vm, password=password)
        relock.prepare(vm, trigger)
        vm.sh('sync')
        vm.poweroff()
    with VM(report.work, image, vga='std') as vm:
        sign_in(vm, password=password)
        relock.cycles(vm, session(vm), trigger, password, report.check)


def discarded(report, iso):
    """Nothing from the previous owner of the disk survives encryption."""
    image, marker = new_disk(report.work / 'disk.raw'), b'A5OS-OLD-SECRET-' * 256
    places = [position << 20 for position in (*range(0, 64, 4), *range(64, 40 << 10, 256), (40 << 10) - 1)]
    with image.open('r+b') as stream:
        for position in places:
            stream.seek(position)
            stream.write(marker)
    install(report, iso, image, encrypt=True, used=True)
    with image.open('rb') as stream:
        left = [position >> 20 for position in places
                if stream.seek(position) is not None and marker[:16] in stream.read(len(marker))]
    report.check(f'none of {len(places)} old markers remain', not left, f'found at MiB {left[:20]}')


def updating(report, iso):
    image = installed(report, iso)
    with VM(report.work, image, updates.media(report.work / 'probes.img')) as vm:
        sign_in(vm)
        updates.run(vm, report.check)


def kernel(report, iso):
    """Another kernel arrives through APT, and an encrypted disk starts with both."""
    image, phrase = installed(report, iso, 'dk-encrypted'), PHRASES['dk']
    with VM(report.work, image, net=True, layout='dk') as vm:
        unlock(vm, phrase)
        sign_in(vm)
        stock = vm.sh('uname -r')
        # An older signed kernel takes the same path as a newer one, and Debian's
        # snapshot archive always has it. Only the date check is relaxed.
        out = vm.sh(f'''for i in $(seq 30); do getent hosts snapshot.debian.org >/dev/null && break; sleep 1; done
echo "deb [check-valid-until=no signed-by=/usr/share/keyrings/debian-archive-keyring.gpg] {SNAPSHOT} forky main" >/etc/apt/sources.list.d/snapshot.list
apt-get update 2>&1 | tail -2
name=$(apt-cache search --names-only '^linux-image-[0-9.]+\\+deb14-amd64$' | cut -d' ' -f1 | grep -v "$(uname -r)$" | sort -V | tail -1)
DEBIAN_FRONTEND=noninteractive apt-get install -y "$name" 2>&1 | tail -4; echo "kernel ${{name#linux-image-}}"''', timeout=420)
        other = out.rsplit('kernel ', 1)[-1].strip()
        report.check('another kernel installs', re.match(r'[0-9.]+\+deb14-amd64$', other) and other != stock, out[-500:], stop=True)
        report.check('its boot image can unlock the disk', vm.sh(
            f'lsinitrd /boot/initrd.img-{other} | grep -cE "systemd-cryptsetup$|/dm-crypt|symbols/dk$"') >= '3')
        entry = vm.sh(f"grep -oE 'gnulinux-(advanced-[^ ]*|{re.escape(other)}-advanced-[^ ]*)' /boot/grub/grub.cfg | tr -d \"'\" | sort -u")
        menu, item = (next(l for l in entry.splitlines() if l.startswith(start))
                      for start in ('gnulinux-advanced-', f'gnulinux-{other}'))
        vm.sh(f"grub-reboot '{menu}>{item}'; sync")
        vm.poweroff()
    for wanted in (other, stock):
        with VM(report.work, image, layout='dk') as vm:
            unlock(vm, phrase)
            sign_in(vm)
            running = vm.sh('uname -r')
            report.check(f'the encrypted system starts with {wanted}', running == wanted, running)
            healthy(report, vm)
            vm.poweroff()


def accounts(report, iso):
    """Two people share a computer and cannot reach each other."""
    image = installed(report, iso)
    with VM(report.work, image) as vm:
        sign_in(vm)
        vm.sh(f"useradd -m -s /bin/bash -c Leo leo; echo 'leo:other-2' | chpasswd; echo private >/home/mira/note; chown mira: /home/mira/note; sync")
        vm.poweroff()
    with VM(report.work, image) as vm:
        vm.wait('username', timeout=90, name='two-accounts')
        report.check('with two accounts the prompt asks for a name', True)
        time.sleep(1)
        vm.type('leo\n')
        vm.wait('password', timeout=30)
        time.sleep(1)
        vm.type(PASSWORD + '\n')
        report.check("the other person's password is refused", vm.wait('failed', 'welcome', timeout=30) == 'failed')
        time.sleep(1)
        vm.type('other-2\n')
        vm.wait('welcome', timeout=90, name='second-account')
        time.sleep(2)
        vm.console('mira', PASSWORD)
        report.check('the second account signs in with its own Welcome', 'leo' in vm.sh('loginctl list-sessions --no-legend | grep tty7'))
        report.check('home folders are private', vm.sh('runuser -u leo -- cat /home/mira/note 2>&1', check=False).endswith('Permission denied'))
        report.check('the second account is no administrator', 'sudo' not in vm.sh('id -nG leo').split(), vm.sh('id -nG leo'))
        healthy(report, vm)


def dead_keys(report, iso):
    """A symbol that setup drops must never end up missing from a secret unnoticed."""
    image = new_disk(report.work / 'disk.raw')
    for symbol in (None, '~', 'å'):
        with VM(report.work, image, iso=iso) as vm:
            vm.wait('choose a disk', timeout=90)
            vm.type('\n2danish\n')
            vm.wait('now use this keyboard')
            vm.key('down')
            vm.type('\n \n')
            vm.wait('have paper ready')
            if symbol:
                desktop.dropped(vm, symbol, report.check)
            else:
                desktop.refused(vm, report.check)
    report.check('nothing was written to the disk', image.stat().st_blocks == 0, image.stat().st_blocks)


def idle(report, iso):
    with VM(report.work, installed(report, iso)) as vm:
        sign_in(vm)
        desktop.idle(vm, session(vm), PASSWORD, report.check)
        healthy(report, vm)


def chinese(report, iso):
    with VM(report.work, installed(report, iso, 'chinese')) as vm:
        sign_in(vm, 'chinese')
        desktop.chinese(vm, report.check)
        healthy(report, vm)


def next_candidate(report, iso):
    """The disk with the new packages, and what an installed system must end up with."""
    if not report.previous:
        raise Failed('Name the previous candidate with --previous')
    packages = iso.parent / 'packages'
    wanted = upgrade.newer(report.previous / 'packages', packages)
    return wanted, archive.media(packages, report.work / 'archive.img')


def upgrading(report, iso):
    """The computer moves to the next candidate by itself, while someone uses it."""
    wanted, media = next_candidate(report, iso)
    image = installed(report, isos_in(report.previous)[0], 'previous')
    with VM(report.work, image, media, net=True) as vm:
        vm.link(False)
        sign_in(vm)
        upgrade.prepare(vm)
        before = upgrade.outdated(vm, wanted)
        log = upgrade.daily(vm)
        report.check('the new version is offered', before and upgrade.offered(vm, wanted), log[:900], stop=True)
        report.check('updates wait until someone allows them', upgrade.outdated(vm, wanted) == before)
        upgrade.automatic(vm)
        log = upgrade.daily(vm)
        left, status = upgrade.outdated(vm, wanted), vm.sh(f'{upgrade.TOOL} status')
        accepted = report.previous.name in KEPT_BACK
        if left and accepted:
            missing, plan = upgrade.new_dependencies(vm)
            print(f'NOTE the automatic updater keeps back {sorted(left)}. New from Debian: {missing}. Accepted: {KEPT_BACK[report.previous.name]}')
            report.check('only new packages keep something back', missing, plan[-900:])
            report.check('the person is told what was kept back', 'kept-back' in status, status)
            log = upgrade.by_hand(vm)
            vm.link(False)
            left = upgrade.outdated(vm, wanted)
        report.check('every A5OS package moves to the new version', not left, f'{left} {log[-1500:]}')
        report.check('packages are in order', not (audit := vm.sh('dpkg --audit; apt-get check 2>&1 | grep ^E', check=False)), audit)
        locks(report, vm, 'after the update')
        healthy(report, vm)
        vm.poweroff()
    with VM(report.work, image, media) as vm:
        sign_in(vm)
        report.check('files and settings are kept', upgrade.kept(vm))
        locks(report, vm, 'after the restart')
        healthy(report, vm)
        vm.poweroff()


def power_cut(label, again=None, offline=False):
    """The power fails during an update. The next normal start finishes it, without anyone's help."""
    def run(report, iso):
        wanted, media = next_candidate(report, iso)
        with VM(report.work, installed(report, isos_in(report.previous)[0], 'previous'), media, net=True) as vm:
            vm.link(False)
            sign_in(vm)
            steps = upgrade.printed_steps(vm)
            upgrade.prepare(vm)
            upgrade.daily(vm)
            report.check('the new version is offered', upgrade.offered(vm, wanted), stop=True)
            if report.previous.name in KEPT_BACK:
                # With these in place the automatic updater does what it does in any later update.
                missing, _ = upgrade.new_dependencies(vm)
                if missing:
                    vm.sh('DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends ' + ' '.join(missing), timeout=400)
                vm.link(False)
            upgrade.automatic(vm)
            upgrade.slow_repair(vm)
            if offline:
                vm.sh('systemctl disable test-server.service')
            upgrade.cut(vm, upgrade.CUTS[label], again and upgrade.CUTS[again])
            screen = vm.wait('other account', 'password', 'could not start', 'check failed', timeout=120, name='after-the-cut')
            by_hand = screen in ('could not start', 'check failed')
            report.check('the computer starts and offers sign-in', not by_hand, screen)
            if by_hand:
                if screen == 'check failed':
                    vm.key('ctrl', 'alt', 'f3')
                report.check('the printed steps repair it', True, upgrade.repair(vm, PASSWORD, steps))
            sign_in(vm)
            signed_in = int(vm.sh(f'loginctl show-session {session(vm)} -p TimestampMonotonic --value')) / 1e6
            began = float(vm.sh("cut -d' ' -f1 /proc/uptime"))
            locks(report, vm, 'right after sign-in')
            locked = float(vm.sh("cut -d' ' -f1 /proc/uptime"))
            repair = upgrade.resumed(vm)
            if offline:
                server = vm.sh('systemctl is-active test-server; systemctl show test-server -p ActiveEnterTimestampMonotonic --value; '
                               'curl -sS -m 5 https://apt.a5os.dev/debian/ 2>&1 | tail -1', check=False)
                report.check('the update server was never there', server.splitlines()[:2] == ['inactive', '0'], server)
            # Without a network the repair starts a few seconds later, sometimes after the sign-in.
            report.check('the lock was tested while the repair ran', 0 < repair['start'] < began and locked < repair['end'],
                         f"sign-in at {signed_in:.0f} s, lock {began:.0f} to {locked:.0f} s, repair {repair['start']:.0f} to {repair['end']:.0f} s")
            left, audit = upgrade.outdated(vm, wanted), vm.sh('dpkg --audit', check=False)
            log = vm.sh(f'journalctl -b -q --no-pager -o cat -u {upgrade.RESUME}', check=False)
            report.check('the update is finished by the start alone',
                         not left and not audit and repair['Result'] == 'success' and repair['start'] and not by_hand,
                         f'{repair} {left} {audit} {log[-1200:]}')
            report.check('files and settings are kept', upgrade.kept(vm))
            locks(report, vm, 'after the repair')
            healthy(report, vm)
            vm.sh('sync')
            vm.poweroff()
        with VM(report.work, report.work / 'disk.qcow2', media) as vm:
            sign_in(vm)
            repair = upgrade.resumed(vm)
            report.check('the next start repairs nothing', repair['ConditionResult'] == 'no' and not repair['start'], repair)
            locks(report, vm, 'after another start')
            healthy(report, vm)
            vm.poweroff()
    return run


def recovery(report, iso):
    """Sign-in is broken for good. The steps on the screen bring it back."""
    with VM(report.work, installed(report, iso), archive.media(iso.parent / 'packages', report.work / 'archive.img')) as vm:
        sign_in(vm)
        steps = upgrade.printed_steps(vm)
        archive.serve(vm)
        upgrade.daily(vm)
        report.check('the server has the packages', upgrade.offered(vm, archive.packages(iso.parent / 'packages')), stop=True)
        vm.sh('rm /usr/bin/a5os-greeter /etc/pam.d/a5os-greetd; sync')
        vm.poweroff()
    with VM(report.work, report.work / 'disk.qcow2', report.work / 'archive.img') as vm:
        report.check('a text sign-in with instructions appears',
                     vm.wait('could not start', timeout=120, name='instructions') == 'could not start')
        log = upgrade.repair(vm, PASSWORD, steps)
        vm.wait('other account', 'password', timeout=90, name='repaired')
        report.check('the printed steps bring the sign-in back', True, log)
        sign_in(vm)
        locks(report, vm, 'after the repair')
        healthy(report, vm)


def agents(report, iso):
    """Nothing of the agent features runs, asks or calls out before someone sets a client up."""
    image = installed(report, iso)
    for start in ('first', 'second'):
        with VM(report.work, image, net=True) as vm:
            sign_in(vm, f'{start}-start')
            desktop.agents(vm, start, report.check)
            healthy(report, vm)
            vm.poweroff()


def session_end(report, iso):
    """Alt+Tab, an app that crashes while someone types elsewhere, and signing out with apps open."""
    with VM(report.work, installed(report, iso)) as vm:
        sign_in(vm)
        desktop.switching(vm, report.check)
        desktop.crash(vm, report.check)
        for number in (1, 2):
            desktop.sign_out(vm, number, report.check)
            vm.wait('other account', 'password', timeout=60)
            time.sleep(1)
            vm.type(PASSWORD + '\n')
            vm.until_session(session)
            vm.wait('welcome', 'make it yours', timeout=60)
            time.sleep(3)
        locks(report, vm, 'after signing in again')
        healthy(report, vm)


def early_end(way, slow=False):
    """Someone signs in and leaves within the first minute, twice. The next desktop is complete."""
    def run(report, iso):
        image = installed(report, iso)
        with VM(report.work, image) as vm:
            sign_in(vm)
            desktop.open_x11_app(vm)
            vm.qmp('quit')  # Everything is saved. This session's own end is not the test.
        vm = VM(report.work, image)
        try:
            for number, pause in enumerate((3, 25), 1):
                vm.wait('other account', 'password', timeout=120)
                time.sleep(1)
                vm.type(PASSWORD + '\n')
                vm.wait('welcome', 'skip setup', timeout=90)
                began = time.monotonic()
                if slow:
                    time.sleep(2)
                    vm.console('mira', PASSWORD)
                    desktop.hang(vm)
                if way == 'off':
                    time.sleep(0 if slow else pause)
                    vm.poweroff(120)
                    vm = VM(report.work, image)
                else:
                    if not slow:
                        time.sleep(2)
                        vm.console('mira', PASSWORD)
                        time.sleep(max(0, pause - (time.monotonic() - began)))
                    vm.sh(f'({desktop.USER} gnome-session-quit --{way} --no-prompt &) >/dev/null 2>&1', check=False)
                    if way == 'reboot':
                        vm.lost_power()
                    else:
                        time.sleep(12 if slow else 3)
                took = time.monotonic() - began
                if not slow:  # hang() already refuses to start later than that.
                    report.check(f'{number}: the session ended within its first minute', took < 58, f'{took:.0f} s after Welcome')
                if way == 'logout':  # The root shell on the serial port outlives the session.
                    vm.wait('other account', 'password', timeout=90)
                    time.sleep(1)
                    vm.type(PASSWORD + '\n')
                    vm.wait('welcome', 'skip setup', timeout=90)
                    time.sleep(3)
                else:
                    sign_in(vm)
                killed = desktop.was_killed(vm, 0 if way == 'logout' else -1)
                if slow:
                    report.check(f'{number}: the desktop really had to be killed', 'timed out' in killed, killed)
                else:
                    report.check(f'{number}: the desktop ended by itself', not killed, killed)
                report.check(f'{number}: an X11 program was open', desktop.x11_open(vm))
                desktop.own_extensions(vm, f'{number}, after {way}', report.check)
                if number == 1:
                    # Leave late this time, so that the second round starts clean.
                    time.sleep(65)
                    vm.poweroff()
                    vm = VM(report.work, image)
            locks(report, vm, 'at the end')
            healthy(report, vm)
        finally:
            vm.__exit__()
    return run


# Updates that nobody will make this way, so new dependencies may hold them up.
KEPT_BACK = {'0.19.0-1-17adc042': 'nobody has the first candidate'}
SNAPSHOT = 'https://snapshot.debian.org/archive/debian/20261215T000000Z/'
# Each check, and the shared installation it starts from. The slowest come first.
CHECKS = {**{f'power-cut-{label}': (power_cut(label), 'previous') for label in upgrade.CUTS},
          'power-cut-offline': (power_cut('greeter', offline=True), 'previous'),
          'power-cut-twice': (power_cut('base', again='greeter'), 'previous'), 'lifetime': (lifetime, 'ru-encrypted'), 'kernel': (kernel, 'dk-encrypted'),
          'upgrade': (upgrading, 'previous'), 'recovery': (recovery, 'us-plain'), 'relock-suspend': (relocking('suspend'), 'us-plain'),
          'relock-lid': (relocking('lid'), 'us-plain'), 'relock-lock': (relocking('lock'), 'us-plain'),
          'accounts': (accounts, 'us-plain'), 'updates': (updating, 'us-plain'), 'idle': (idle, 'us-plain'),
          'chinese': (chinese, 'chinese'), 'agents': (agents, 'us-plain'), 'session-end': (session_end, 'us-plain'),
          **{f'early-{way}': (early_end(way), 'us-plain') for way in ('off', 'reboot', 'logout')},
          **{f'early-slow-{way}': (early_end(way, slow=True), 'us-plain') for way in ('off', 'logout')}, 'dk': (whole_disk('dk', True), 'dk-encrypted'), 'ru': (whole_disk('ru', True), 'ru-encrypted'),
          'plain': (whole_disk(), 'us-plain'), 'encrypted': (whole_disk(encrypt=True), 'us-encrypted'),
          'discard': (discarded, None), 'dead-keys': (dead_keys, None)}


def source(directory, previous, kind):
    return isos_in(previous if kind == 'previous' else directory)[0]


def side_by_side(args, names):
    """Start every check in its own slot. Shared installations come first."""
    def start(name):
        command = [*shlex.split(args.slots), sys.executable, '-I', __file__, args.candidate, args.output, name,
                   *(['--previous', args.previous] if args.previous else [])]
        with room, (args.output / f'{name}.log').open('w') as log:
            return name, subprocess.run(command, stdout=log, stderr=subprocess.STDOUT, check=False).returncode

    failed, clock, room = [], time.monotonic(), threading.Semaphore(args.jobs)
    waiting = {name: CHECKS[name][1] for name in names}
    kinds = [kind for kind in dict.fromkeys(waiting.values()) if kind]
    with ThreadPoolExecutor(len(names) + len(kinds)) as pool:
        running = {pool.submit(start, f'install-{kind}') for kind in kinds}
        running |= {pool.submit(start, name) for name, kind in waiting.items() if not kind}
        while running:
            job = next(as_completed(running))
            running.remove(job)
            name, status = job.result()
            log = (args.output / f'{name}.log').read_text(errors='replace')
            took = next((line for line in log.splitlines() if line.startswith('TIME ')), f'TIME {name} unknown')
            print('FAILED' if status else 'passed', took.removeprefix('TIME '), flush=True)
            for line in log.splitlines():
                if line.startswith(('FAIL', 'NOTE')):
                    print('   ', line[:300], flush=True)
            if status:
                failed.append(name)
            if name.startswith('install-'):
                ready = [check for check, kind in waiting.items() if f'install-{kind}' == name]
                if status:
                    failed += ready
                    print('    not run:', *ready, flush=True)
                else:
                    running |= {pool.submit(start, check) for check in ready}
    for kind in kinds:
        if not any(waiting.get(name) == kind for name in failed):
            shutil.rmtree(args.output / 'base' / kind)
    print(f'{len(names)} checks in {time.monotonic() - clock:.0f} s.', 'Failed: ' + ', '.join(failed) if failed else 'All passed.')
    return failed


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('candidate', type=Path)
    parser.add_argument('output', type=Path)
    parser.add_argument('checks', nargs='+', choices=[*CHECKS, *(f'install-{kind}' for kind in KINDS), 'all'], metavar='CHECK',
                        help='all, or any of ' + ', '.join(CHECKS))
    parser.add_argument('--previous', type=Path, help='The candidate that upgrade and the power cuts start from')
    parser.add_argument('--slots', metavar='COMMAND', help='Run the checks side by side, each through this command')
    parser.add_argument('--jobs', type=int, default=3, help='At most this many side by side (default 3)')
    args = parser.parse_args()
    args.candidate, args.output = args.candidate.resolve(strict=True), args.output.resolve()
    args.previous = args.previous and args.previous.resolve(strict=True)
    args.output.mkdir(parents=True, exist_ok=True)
    signal.signal(signal.SIGTERM, lambda *_: sys.exit('Stopped from outside.'))  # Leaves no guest behind.
    names = [name for name in CHECKS if 'all' in args.checks or name in args.checks]
    if args.slots:
        unchanged(args.output, args.candidate)
        sys.exit(bool(side_by_side(args, names)))
    names += [name for name in args.checks if name.startswith('install-')]
    identity = unchanged(args.output, args.candidate)
    print(f'Candidate {args.candidate.name}, manifest {identity}', flush=True)
    bad = []
    for name in names:
        report, began = Report(args.output, name, args.previous), time.monotonic()
        VM.worst = 0.0
        report.check('candidate', True, identity)
        try:
            if name.startswith('install-'):
                kind = name.removeprefix('install-')
                installation(report, source(args.candidate, args.previous, kind), kind)
            else:
                CHECKS[name][0](report, source(args.candidate, None, None))
        except Exception as error:  # A broken check is a failed check, with its place.
            if not isinstance(error, (Failed, RuntimeError)):
                traceback.print_exc()
            report.check('finished', False, repr(error))
        if not all(result['pass'] for result in report.results):
            bad.append(name)
        for leftover in (*report.work.glob('disk.*'), *report.work.glob('*.img')):
            leftover.unlink()
        if VM.worst > 5:
            print(f'NOTE this computer was short of memory, {VM.worst:.0f}% of the time at worst. Do not trust the timing.', flush=True)
        print(f'TIME {name} {time.monotonic() - began:.0f} s', flush=True)
    print('Failed: ' + ', '.join(bad) if bad else 'All selected checks passed.')
    sys.exit(bool(bad))


if __name__ == '__main__':
    main()
