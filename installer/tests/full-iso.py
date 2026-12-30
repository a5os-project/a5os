#!/usr/bin/python3 -I
# SPDX-License-Identifier: MIT
"""Time a trusted, complete installation ISO on fresh offline Secure Boot guests."""
import argparse
from contextlib import contextmanager
import hashlib
import json
import math
from pathlib import Path
import re
import runpy
import secrets
import shutil
import subprocess
import tempfile
import time

OVMF = Path('/usr/share/OVMF')
READING = runpy.run_path(str(Path(__file__).with_name('reading.py')))
note = runpy.run_path(str(Path(__file__).resolve().parents[2] / 'tests/release/recovery_key.py'))['note']
TARGET = runpy.run_path(str(Path(__file__).with_name('target.py')))
VENTOY = runpy.run_path(str(Path(__file__).with_name('ventoy.py')))


def command(vm, name, **args):
    vm.stdin.write(json.dumps({'execute': name, 'arguments': args}) + '\n')
    vm.stdin.flush()
    while line := vm.stdout.readline():
        result = json.loads(line)
        if 'error' in result:
            raise RuntimeError(result['error'])
        if 'return' in result:
            return result['return']
    raise RuntimeError('QEMU stopped unexpectedly')


@contextmanager
def guest(work, media, dvd=False, media_format='raw', extra=(), memory=4096, ventoy=False):
    # The only writable storage devices are a fresh sparse file and a
    # private copy of the UEFI variables. No host paths in QMP. A Ventoy stick
    # is a private copy too, writable like a real one. Its loader has no key in
    # this firmware, so Secure Boot is off with it.
    firmware = 'secboot' if ventoy else 'ms'
    args = [
        'qemu-system-x86_64', '-machine', 'q35,accel=kvm,smm=on', '-cpu', 'host',
        '-smp', '8', '-m', str(memory), '-nic', 'none', '-display', 'none', '-vga', 'virtio',
        '-global', 'driver=cfi.pflash01,property=secure,value=on', '-qmp', 'stdio',
        '-drive', f'if=pflash,unit=0,format=raw,readonly=on,file={OVMF}/OVMF_CODE_4M.{firmware}.fd',
        '-drive', 'if=pflash,unit=1,format=raw,file=vars.fd',
        '-object', 'iothread,id=target',
        '-drive', 'if=none,id=os,format=raw,file=disk,cache=none,aio=native',
        '-device', 'virtio-blk-pci,drive=os,serial=A5VM0001,iothread=target,bootindex=2',
    ]
    if media and ventoy:
        args += ['-drive', f'if=none,id=iso,format=raw,file={media},cache=none,aio=native', '-device', 'qemu-xhci',
                 '-device', 'usb-storage,drive=iso,serial=VENTOY1,removable=on,bootindex=1',
                 '-fw_cfg', 'name=opt/a5os/timing,string=1', '-serial', 'file:timings']
    elif media:
        if not dvd:
            args += ['-object', 'iothread,id=source']
        args += [
            '-drive', f'if=none,id=iso,format={media_format},file={media},readonly=on,cache=none,aio=native',
            '-device', ('ide-cd,drive=iso,bootindex=1' if dvd else
                        'virtio-blk-pci,drive=iso,serial=A5MEDIA1,iothread=source,bootindex=1'),
            '-fw_cfg', 'name=opt/a5os/timing,string=1', '-serial', 'file:timings',
        ]
    args += extra
    with subprocess.Popen(args, cwd=work, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          text=True) as vm:
        try:
            command(vm, 'qmp_capabilities')
            yield vm
        finally:
            vm.terminate()
            try:
                vm.wait(timeout=5)
            except subprocess.TimeoutExpired:
                vm.kill()


def key(vm, code):
    # Deliver the release in the same QMP request. A stalled VM can repeat
    # a key if a separate timer is responsible for sending its release.
    events = [{'type': 'key', 'data': {'down': down,
               'key': {'type': 'qcode', 'data': code}}} for down in (True, False)]
    command(vm, 'input-send-event', events=events)


# Physical keys, named after their US symbols. With another layout the same
# keys type other characters, in setup and again on the installed system.
KEYS = {'\n': 'ret', ' ': 'spc', '-': 'minus', '/': 'slash', '[': 'bracket_left', ';': 'semicolon'}


def type_keys(vm, value, delay):
    for char in value:
        key(vm, KEYS.get(char, char))
        time.sleep(delay)


def capture(vm, work):
    # Holds the recovery key of a disposable disk. It goes with the directory.
    command(vm, 'screendump', filename='recovery.png', format='png')
    return work / 'recovery.png'


def screen(vm, work, output, expected, label):
    # Text recognition can miss one of several words on a page.
    wanted = (expected,) if isinstance(expected, str) else expected
    end = time.monotonic() + 75
    frame = work / 'frame.png'
    while time.monotonic() < end:
        time.sleep(0.25)
        command(vm, 'screendump', filename=frame.name, format='png')
        text = READING['read_screen'](frame)
        if any(word in text.lower() for word in wanted):
            shutil.copyfile(frame, output / f'{label}.png')
            return
        if 'installation stopped' in text.lower():
            break
    # Pages with account details never get here. These only show prompts.
    if label in ('disk', 'accounts', 'sign-in', 'unlock', 'unlock-retry', 'welcome'):
        shutil.copyfile(frame, output / f'{label}-error.png')
    raise RuntimeError(f'Could not confirm {expected!r} in the guest')


def read_times(work):
    data = (work / 'timings').read_bytes()
    return [(phase.decode(), int(us)) for phase, us in
            re.findall(rb'A5OS timing ([a-zA-Z_-]+) (\d+)[\r\n]', data)]


def check_target(vm, disk):
    # A discard or zero-write can leave a sparse file unallocated. Check
    # QEMU's counters too, before sending the only destructive keystroke.
    devices = command(vm, 'query-blockstats')
    target, = [d['stats'] for d in devices if d['device'] == 'os']
    if disk.stat().st_blocks or target['wr_operations'] or target['unmap_operations']:
        raise RuntimeError('Target writes or discards before confirmation')


def wait_for_install(vm, work, output, start, capture_progress):
    last = []
    while vm.poll() is None:
        times = read_times(work)
        if times != last:
            for phase, us in times[len(last):]:
                print(f'  {phase} at {us / 1e6:.6f} s', flush=True)
            last = times
        if times and times[-1][0] == 'complete':
            break
        elapsed = time.monotonic() - start
        # Opt in separately from standard timing runs. Capturing the display
        # can briefly occupy QEMU's main thread. Never capture account input.
        if (capture_progress and times and times[-1][0] == 'copy'
                and elapsed > times[-1][1] / 1e6 + 1):
            command(vm, 'screendump', filename='copy.png', format='png')
            shutil.copyfile(work / 'copy.png', output / 'copy.png')
            capture_progress = False
        if (times and times[-1][0] == 'failed') or (not times and elapsed > 15) or elapsed > 300:
            command(vm, 'screendump', filename='failed.png', format='png')
            shutil.copyfile(work / 'failed.png', output / 'failed.png')
            raise RuntimeError('Missing timing data or installation failed')
        time.sleep(0.02)
    host_elapsed = time.monotonic() - start
    if vm.wait(timeout=30):
        raise RuntimeError('Abnormal VM exit')
    times = read_times(work)
    if not times or times[0][0] != 'start' or times[-1][0] != 'complete':
        raise RuntimeError('Installation did not produce a complete timing record')
    if any(b[1] < a[1] for a, b in zip(times, times[1:])) or not times[-1][1]:
        raise RuntimeError('Invalid timing record')
    return {'phases_us': times, 'install_seconds': times[-1][1] / 1e6,
            'host_seconds_to_complete': host_elapsed,
            'host_seconds_to_poweroff': time.monotonic() - start}


def inspect_install(disk, output, encrypted):
    # QEMU has powered off. Read only the disposable disk without mounting
    # the filesystem on the host. Keep a reusable menu for this payload.
    esp, *boot, root = TARGET['partitions'](disk)
    if esp['size'] != 1024**3 or len(boot) != encrypted:
        raise RuntimeError('Unexpected disk layout')

    if encrypted:
        # Nothing but the container's own header may be recognizable here.
        with disk.open('rb') as data:
            data.seek(root['start'])
            header = data.read(4096)
        uuid = header[168:208].rstrip(b'\0').decode()
        if header[:8] != b'LUKS\xba\xbe\0\2' or not re.fullmatch('[0-9a-f-]{36}', uuid):
            raise RuntimeError('Expected a LUKS2 root')
        menu = subprocess.check_output(['debugfs', '-R', 'cat /grub/grub.cfg', f"{disk}?offset={boot[0]['start']}"],
                                       stderr=subprocess.DEVNULL, text=True, timeout=15)
        TARGET['check_menu'](menu)
        if f'rd.luks.name={uuid}=a5os-root' not in menu:
            raise RuntimeError('The boot menu cannot unlock the disk')
        return {'root_uuid': uuid, 'root_bytes': root['size'], 'encrypted': True}

    uuid = TARGET['filesystem'](disk, root)
    TARGET['check_mounts'](TARGET['read'](disk, 2, '/@/etc/fstab'), uuid)
    menu = TARGET['read'](disk, 2, '/@/boot/grub/grub.cfg')
    TARGET['check_menu'](menu, uuid)
    if '@A5OS_ROOT_UUID@' in menu or '/dev/vd' in menu:
        raise RuntimeError('Invalid installed boot menu')
    if not re.search(r"^menuentry 'A5OS(?: GNU/Linux)?' .*'gnulinux-simple-", menu, re.M):
        raise RuntimeError('Missing A5OS entry in the installed GRUB menu')
    (output / 'grub.cfg.in').write_text(menu.replace(uuid, '@A5OS_ROOT_UUID@'))
    return {'root_uuid': uuid, 'root_bytes': root['size'], 'root_clean': True}


def exercise(args, work, output, first_boot):
    ventoy = bool(args.ventoy)
    shutil.copyfile(OVMF / ('OVMF_VARS_4M.fd' if ventoy else 'OVMF_VARS_4M.ms.fd'), work / 'vars.fd')
    disk = work / 'disk'
    with disk.open('xb') as data:
        data.truncate(40 * 1024**3)
    # Include keys that differ between layouts. The last key types + in
    # Danish and - in US English, so a layout mismatch fails at the next prompt.
    password = secrets.token_hex(8) + '-'
    passphrase = secrets.token_hex(8) + '-'
    media = args.iso
    if ventoy:
        media = work / 'stick'
        VENTOY['stick'](media, args.ventoy, args.iso)
        unchanged = VENTOY['digest'](media)
    boot = time.monotonic()
    with guest(work, media, args.dvd, memory=args.memory, ventoy=ventoy) as vm:
        if ventoy:
            def shot(name):
                command(vm, 'screendump', filename=f'{name}.png', format='png')
                return work / f'{name}.png'
            VENTOY['choose'](shot, lambda code: key(vm, code), args.iso)
        screen(vm, work, output, 'choose a disk', 'disk')
        setup = time.monotonic()
        print('Disk selection visible', flush=True)
        type_keys(vm, '\n', args.delay)
        if args.keyboard:
            type_keys(vm, '2' + args.keyboard + '\n', args.delay)
            key(vm, 'down')
            screen(vm, work, output, 'this keyboard', 'region')
        type_keys(vm, '\n', args.delay)
        if args.encrypt:
            type_keys(vm, f' \n{passphrase}\n{passphrase}\n', args.delay)
            note(lambda: capture(vm, work), lambda text: type_keys(vm, text, args.delay),
                 '/' if args.keyboard == 'dk' else '-')
        else:
            type_keys(vm, '\n', args.delay)
        type_keys(vm, f'mira\n{password}\n{password}\n', args.delay)
        screen(vm, work, output, 'review installation', 'review')
        check_target(vm, disk)
        print('Confirmed zero writes, discards and allocated blocks before F10', flush=True)
        start = time.monotonic()
        key(vm, 'f10')
        result = wait_for_install(vm, work, output, start, args.capture_progress)
        if not disk.stat().st_blocks:
            raise RuntimeError('No target disk writes')
    if ventoy:
        if VENTOY['digest'](media) != unchanged:
            raise RuntimeError('The installation wrote to the Ventoy stick')
        media.unlink()
    result.update(inspect_install(disk, output, args.encrypt))
    result.update(boot_to_wizard_seconds=setup - boot, setup_seconds=start - setup,
                  allocated_bytes=disk.stat().st_blocks * 512)
    path = output / 'result.json'
    path.write_text(json.dumps(result, indent=2) + '\n')
    if first_boot:
        print('Starting the installed system with media detached', flush=True)
        boot = time.monotonic()
        with guest(work, None, memory=args.memory, ventoy=ventoy) as vm:
            if args.encrypt:
                screen(vm, work, output, 'passphrase', 'unlock')
                type_keys(vm, 'wrong-guess\n', 0.08)
                time.sleep(4)
                screen(vm, work, output, 'passphrase', 'unlock-retry')
                type_keys(vm, passphrase + '\n', 0.08)
            if args.standin:
                # GDM lists accounts first. A5OS sign-in asks for the password.
                screen(vm, work, output, ('mira', 'not listed'), 'accounts')
                key(vm, 'ret')
            # Startup messages can mention passwords. Only sign-in offers this.
            screen(vm, work, output, 'password' if args.standin else 'sign in as', 'sign-in')
            result['boot_to_sign_in_seconds'] = time.monotonic() - boot
            time.sleep(1)
            login = time.monotonic()
            type_keys(vm, password + '\n', 0.08)
            screen(vm, work, output, 'welcome', 'welcome')
            result['login_to_welcome_seconds'] = time.monotonic() - login
            path.write_text(json.dumps(result, indent=2) + '\n')
            command(vm, 'system_powerdown')
    return result['install_seconds']


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('iso', type=Path)
    parser.add_argument('output', type=Path, help='New directory on disk for screenshots and timings')
    parser.add_argument('--dvd', action='store_true', help='Use El Torito instead of the hybrid disk')
    parser.add_argument('--ventoy', type=Path, metavar='RELEASE',
                        help='Start from a virtual Ventoy USB stick made from this unpacked release')
    parser.add_argument('--capture-progress', action='store_true',
                        help='Capture the desktop copy once during long transfers')
    parser.add_argument('--repeats', type=int, default=3)
    parser.add_argument('--first-boot', action='store_true', help='Sign in on the first disk')
    parser.add_argument('--standin', action='store_true', help='Expect the stand-in desktop with GDM')
    parser.add_argument('--memory', type=int, default=4096, help='Guest memory in MiB')
    parser.add_argument('--encrypt', action='store_true', help='Encrypt the disk and unlock it on first boot')
    parser.add_argument('--keyboard', help='Choose this layout by its code, such as dk')
    parser.add_argument('--delay', type=float, default=0.08, help='Seconds between setup keys')
    parser.add_argument('--budget', type=float, help='Require all installations under this many seconds')
    args = parser.parse_args()
    if args.budget is not None and not (0 < args.budget < math.inf):
        parser.error('Expected a positive time budget')
    args.iso = args.iso.resolve(strict=True)
    if args.ventoy:
        args.ventoy = args.ventoy.resolve(strict=True)
        if args.dvd:
            parser.error('Choose either a DVD or a Ventoy stick')
    if args.keyboard and not re.fullmatch('[a-z]{2,8}', args.keyboard):
        parser.error('Expected a layout code')
    if not args.iso.is_file() or args.memory < 2048 or args.repeats < 1 or not 0.01 <= args.delay <= 5:
        parser.error('Expected an ISO file, positive repeats, and 0.01 to 5 seconds between keys')
    args.output.mkdir(mode=0o700, parents=True)
    if subprocess.check_output(['stat', '-f', '-c', '%T', args.output], text=True).strip() == 'tmpfs':
        parser.error('Use disk-backed storage for the guest')
    with args.iso.open('rb') as stream:
        digest = hashlib.file_digest(stream, 'sha256').hexdigest()
    summary = {'iso_sha256': digest, 'media': 'dvd' if args.dvd else 'ventoy' if args.ventoy else 'virtio', 'key_delay_seconds': args.delay,
               'capture_progress': args.capture_progress, 'encrypted': args.encrypt,
               'keyboard': args.keyboard or 'us', 'install_seconds': []}
    roots = set()
    for i in range(args.repeats):
        print(f'Installation {i + 1} of {args.repeats}', flush=True)
        output = args.output / f'run-{i + 1}'
        output.mkdir()
        with tempfile.TemporaryDirectory(dir=args.output) as temp:
            duration = exercise(args, Path(temp), output, i == 0 and args.first_boot)
        root = json.loads((output / 'result.json').read_text())['root_uuid']
        if root in roots:
            raise RuntimeError('Repeated root filesystem UUID')
        roots.add(root)
        summary['install_seconds'].append(duration)
        (args.output / 'summary.json').write_text(json.dumps(summary, indent=2) + '\n')
    slowest = max(summary['install_seconds'])
    print(f'Slowest install took {slowest:.6f} s')
    if args.budget is not None and slowest >= args.budget:
        raise SystemExit(f'At least one install reached or exceeded {args.budget:g} s')


if __name__ == '__main__':
    main()
