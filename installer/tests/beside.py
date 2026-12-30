#!/usr/bin/python3 -I
# SPDX-License-Identifier: MIT
"""Install A5OS beside another system and prove that the other one is untouched.

Builds a sparse replica of a real 1 TB disk: an EFI partition with the
neighbour's loader, a large ext4 system and free space at the end. Firmware
variables persist between restarts, as on a computer.

install     Use the free space. Compare every old byte, table entry, startup
            file and firmware entry. Start both systems, then restart again.
power-cut   Cut the power at several points. The neighbour must still start.
            Then open setup again and press nothing but Enter. It has to say
            what it found and must never get past the disk.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import runpy
import shutil
import subprocess
import tempfile
import time

HERE = Path(__file__).resolve().parent
VM = runpy.run_path(str(HERE / 'reading.py'))['readable'](
    runpy.run_path(str(HERE.parents[1] / 'tests/release/vm.py'))['VM'])
note = runpy.run_path(str(HERE.parents[1] / 'tests/release/recovery_key.py'))['note']
OVMF = Path('/usr/share/OVMF')
DISK, ESP_BYTES, ROOT_START, ROOT_SECTORS = 1_024_209_543_168, 1_127_219_200, 2_203_648, 1_509_922_816


def container(args, *command, mounts=()):
    image = subprocess.check_output([HERE.parent / 'image/build', '--image-name'], text=True).strip()
    binds = [part for mount in mounts for part in ('-v', mount)]
    return subprocess.run(['podman', 'run', '--rm', '--network=none', '--memory=4g', '--security-opt=label=disable',
                           '-v', f'{args.build}:/work:ro', '-v', f'{HERE.parent}:/installer:ro', *binds, image, *command],
                          check=True, capture_output=True, text=True).stdout


def neighbour(args, work):
    mounts = [f'{work}:/out', f'{args.neighbour}:/neighbour:ro']
    if args.from_disk:
        mounts.append(f'{args.iso}:/installer.iso:ro')
    container(args, 'bash', '/installer/tests/neighbour.sh', *map(str, (DISK, ESP_BYTES, ROOT_START, ROOT_SECTORS)),
              mounts=mounts)


def raw_view(disk, work):
    """A raw file with the same contents. A power-cut disk is an overlay."""
    if disk.suffix != '.qcow2':
        return disk
    view = work / 'view.raw'
    view.unlink(missing_ok=True)
    subprocess.run(['qemu-img', 'convert', '-f', 'qcow2', '-O', 'raw', disk, view], check=True)
    return view


def content(disk, start, size):
    """Hash each block that is not zero, with its position. Holes read as zero."""
    block = 1 << 20
    digest, last = hashlib.sha256(), -1
    for entry in json.loads(subprocess.check_output(['qemu-img', 'map', '--output=json', '-f', 'raw', disk])):
        first, end = max(entry['start'], start), min(entry['start'] + entry['length'], start + size)
        if not entry['data'] or first >= end:
            continue
        with disk.open('rb') as data:
            for number in range(max((first - start) // block, last + 1), (end - start - 1) // block + 1):
                data.seek(start + number * block)
                part = data.read(min(block, size - number * block))
                if part.count(0) != len(part):
                    digest.update(number.to_bytes(8, 'big') + part)
                last = number
    return digest.hexdigest()


def startup_files(args, disk):
    listing = container(args, 'bash', '-c', f'''mkdir /tmp/esp
mcopy -s -n -i /disk/{disk.name}@@1048576 "::*" /tmp/esp/ && cd /tmp/esp && find . -type f -exec sha256sum {{}} + | sort -k2''',
                        mounts=(f'{disk.parent}:/disk:ro',))
    return dict(reversed(line.split(maxsplit=1)) for line in listing.splitlines())


def table(disk):
    found = json.loads(subprocess.check_output(['sfdisk', '--json', disk], stderr=subprocess.DEVNULL))['partitiontable']
    for entry in found['partitions']:
        entry['node'] = entry['node'].removeprefix(str(disk))
    return found


def snapshot(args, disk, work):
    raw = raw_view(disk, work)
    return {'root': content(raw, ROOT_START * 512, ROOT_SECTORS * 512), 'files': startup_files(args, raw), 'table': table(raw)}


def compare(before, after, installed):
    if after['root'] != before['root']:
        raise RuntimeError('The other system changed')
    old, new = before['table'], after['table']
    if any(old[key] != new[key] for key in ('id', 'label', 'firstlba', 'lastlba')):
        raise RuntimeError('The partition table changed')
    if [entry for entry in new['partitions'] if entry in old['partitions']] != old['partitions']:
        raise RuntimeError('An existing partition entry changed')
    end = ROOT_START + ROOT_SECTORS
    for entry in new['partitions']:
        if entry not in old['partitions'] and (entry['start'] < end or not entry.get('name', '').startswith('A5OS')):
            raise RuntimeError(f'Unexpected partition {entry}')
    shared = {name: value for name, value in after['files'].items() if not name.startswith('./EFI/debian/')}
    if shared != before['files']:
        changed = {name for name in shared.keys() | before['files'].keys() if shared.get(name) != before['files'].get(name)}
        raise RuntimeError(f"The other system's startup files changed: {changed}")
    if installed and './EFI/debian/shimx64.efi' not in after['files']:
        raise RuntimeError('Missing A5OS loader')


def grub_state(args, disk):
    """Where the other system keeps GRUB's 1 KiB of state on the disk."""
    block = container(args, 'debugfs', '-R', 'blocks /boot/grub/grubenv', f'/disk/{disk.name}?offset={ROOT_START * 512}',
                      mounts=(f'{disk.parent}:/disk:ro',)).split()
    if len(block) != 1:
        raise RuntimeError(f'Unexpected blocks {block}')
    return ROOT_START * 512 + int(block[0]) * 4096


def start_neighbour(work, disk, secure, name, *extra):
    """Start whatever the firmware prefers and read the neighbour's report."""
    with VM(work, disk, *extra, mem=2048, smp=4, secure=secure) as vm:
        end = time.monotonic() + 60
        while vm.p.poll() is None and time.monotonic() < end:
            if 'Kernel panic' in (work / 'serial.log').read_text(errors='replace'):
                break
            time.sleep(.5)
        vm.shot('neighbour') if vm.p.poll() is None else None
    log = (work / 'serial.log').read_text(errors='replace')
    (work / f'{name}.log').write_text(log)
    if 'NEIGHBOUR-STARTED' not in log or 'NEIGHBOUR-FILES-OK' not in log:
        raise RuntimeError(f'The other system does not start: {log[-600:]}')
    order = re.search(r'NEIGHBOUR-ORDER ([0-9A-F ]+)', log)[1].split()
    entries = dict(re.findall(r'NEIGHBOUR-ENTRY Boot([0-9A-F]{4}) ([^\r\n]*)', log))
    return order, entries


def copied(vm, args):
    """Follow the copy to memory. A busy test machine is slow, but a stalled copy is a fault."""
    size = args.iso.stat().st_size
    started = moved = time.monotonic()
    read = 0
    while read < size:
        now = sum(device['stats']['rd_bytes'] for device in vm.qmp('query-blockstats') if device.get('device') == 'os')
        if now > read:
            read, moved = now, time.monotonic()
        elif time.monotonic() - moved > 45:
            raise RuntimeError(f'The copy to memory stopped after {read >> 20} of {size >> 20} MiB')
        time.sleep(.5)
    print(f'open: read the {size >> 20} MiB installer from the disk in {time.monotonic() - started:.0f} s', flush=True)


def setup(vm, args):
    vm.wait('choose a disk', timeout=60, name='disk')
    vm.type('\n')
    vm.wait('keep or erase', timeout=20, name='choice')
    if not re.search('erases nothing', vm.text(), re.I):
        raise RuntimeError('The choice does not say what is kept')
    vm.type('\n')
    if args.keyboard != 'us':
        vm.type('2' + args.keyboard + '\n')
        time.sleep(.5)
        vm.key('down')
    vm.type('\n')
    if args.encrypt:
        vm.type(' \n' + 'vault-word-one\n' * 2)
        note(lambda: vm.shot('recovery'), vm.type, '/' if args.keyboard == 'dk' else '-')
    else:
        vm.type('\n')
    vm.type('mira\nsign-in-word\nsign-in-word\n')
    vm.wait('review installation', timeout=30, name='review')
    text = vm.text().lower()
    if 'nothing is erased' not in text or 'will be lost' in text:
        raise RuntimeError('The review page does not describe a shared disk')


def phases(work):
    return re.findall(r'A5OS timing ([a-z]+) \d+', (work / 'serial.log').read_text(errors='replace'))


def install(args, base, output, secure):
    label = 'secure' if secure else 'open'
    work = output / label
    disk = base / 'disk'
    before = snapshot(args, disk, base)
    order, entries = start_neighbour(work, disk, secure, 'before')
    print(f'{label}: neighbour starts first, entries {sorted(entries.values())}', flush=True)
    if args.from_disk:
        # What "grub-reboot 'Install A5OS'" does. GRUB overwrites the same place.
        place = grub_state(args, disk)
        with disk.open('r+b') as data:
            data.seek(place)
            empty = data.read(1024)
            if not empty.startswith(b'# GRUB Environment Block\n'):
                raise RuntimeError('This is not the state of GRUB')
            # Prefer the exact bytes that the real computer's grub-reboot writes.
            chosen = args.neighbour / 'grubenv-next'
            choice = (chosen.read_bytes() if chosen.is_file()
                      else b'# GRUB Environment Block\nnext_entry=Install A5OS\n'.ljust(1024, b'#'))
            if len(choice) != 1024 or b'\nnext_entry=Install A5OS\n' not in choice:
                raise RuntimeError('Unexpected one-time entry')
            data.seek(place)
            data.write(choice)
    with VM(work, disk, iso=None if args.from_disk else args.iso, mem=args.memory, secure=secure) as vm:
        if args.from_disk:
            copied(vm, args)
        setup(vm, args)
        vm.key('f10')
        vm.wait('installation complete', timeout=240, name='complete')
        if 'still starts first' not in ' '.join(vm.text().lower().split()) or 'often f12' not in ' '.join(vm.text().lower().split()):
            raise RuntimeError('The closing advice is missing')
        # The first key can end the closing animation. The next one powers off.
        vm.key('ret')
        try:
            vm.p.wait(timeout=8)
        except subprocess.TimeoutExpired:
            vm.key('ret')
            vm.p.wait(timeout=60)
    if args.from_disk:
        # The choice was for one start. Apart from it, every byte must be the same.
        with disk.open('r+b') as data:
            data.seek(place)
            if b'Install A5OS' in data.read(1024):
                raise RuntimeError('The installer would start again')
            data.seek(place)
            data.write(empty)
    compare(before, snapshot(args, disk, base), True)
    print(f'{label}: old partition, table entries and startup files are identical', flush=True)
    after_order, after_entries = start_neighbour(work, disk, secure, 'after')
    new = [number for number in after_entries if number not in entries]
    if len(new) != 1 or after_entries[new[0]] != 'A5OS 2' or after_order[0] != order[0]:
        raise RuntimeError(f'Unexpected boot order {after_order} {after_entries}')
    # Firmware may group entries by disk, but the old ones keep their order.
    if new[0] not in after_order or [number for number in after_order if number != new[0]] != order:
        raise RuntimeError(f'The old entries moved from {order} to {after_order}')
    if any(after_entries.get(number) != name for number, name in entries.items()):
        raise RuntimeError(f'A firmware entry changed: {entries} {after_entries}')
    print(f'{label}: the neighbour still starts first, "A5OS 2" was added after it', flush=True)
    # Ask for A5OS once, like the startup menu, and sign in.
    with NextVM(work, disk, mem=4096, secure=secure) as vm:
        if args.encrypt:
            vm.wait('passphrase', timeout=90, name='unlock')
            vm.type('vault-word-one\n')
        if args.standin:
            vm.wait('mira', 'not listed', timeout=120)
            vm.key('ret')
        vm.wait('password' if args.standin else 'other account', timeout=120, name='sign-in')
        time.sleep(1)
        vm.type('sign-in-word\n')
        vm.wait('welcome', timeout=90, name='welcome')
        vm.shut_down()
    compare(before, snapshot(args, disk, base), True)
    start_neighbour(work, disk, secure, 'again')
    print(f'{label}: A5OS starts and signs in, then the neighbour starts by itself again', flush=True)


class NextVM(VM):
    """Tell the neighbour to hand over to A5OS once."""
    extra = ('-fw_cfg', 'name=opt/a5os/next,string=1')


def enter_alone(work, disk, args, reached):
    """What someone sees who starts setup again after a power cut and only presses Enter."""
    with VM(work, disk, iso=args.iso, mem=4096) as vm:
        vm.wait('choose a disk', timeout=60, name='again-disk')
        text = ' '.join(vm.text().lower().split())
        if 'and free space' in text:
            return 'the free space is still offered'
        for number in range(5):
            vm.type('\n')
            vm.wait('keep everything and go back', timeout=15, name='again-held')
            text = ' '.join(vm.text().lower().split())
            # Setup takes its mark away once everything is on the disk, a moment before
            # it reports the end. A cut in between leaves a complete system.
            finished = reached == 'complete' or reached == 'sync' and 'already on this disk' in text
            wanted = ('already on this disk',) if finished else ('was interrupted', 'delete the partitions named', 'folder efi/debian')
            missing = [needle for needle in wanted if needle not in text]
            if missing:
                raise RuntimeError(f'Setup does not say {missing}: {text}')
            vm.type('\n')
            vm.wait('choose a disk', timeout=15)
        for _ in range(20):
            vm.key('ret')
        time.sleep(1)
        text = vm.text()
        if re.search('set your region|encrypt this disk|create your account|review installation|type the word', text, re.I):
            raise RuntimeError(f'Enter alone went on: {text}')
        return 'setup names the finished system' if finished else 'setup names the interrupted installation'


def power_cuts(args, base, output):
    before = snapshot(args, base / 'disk', base)
    for phase, delay in (('partition', 0), ('copy', 2), ('configure', 0), ('boot', 0), ('boot', 1.2), ('account', 0), ('sync', 0), ('sync', .1), ('sync', .2)):
        name = f'cut-{phase}-{delay}'
        work = output / name
        disk = base / f'{name}.qcow2'
        subprocess.run(['qemu-img', 'create', '-q', '-f', 'qcow2', '-F', 'raw', '-b', base / 'disk', disk], check=True)
        work.mkdir()
        shutil.copyfile(output / 'secure-vars.fd', work / 'vars.fd')
        with VM(work, disk, iso=args.iso, mem=4096) as vm:
            setup(vm, args)
            vm.key('f10')
            end = time.monotonic() + 240
            while phase not in phases(work):
                if time.monotonic() > end or vm.p.poll() is not None:
                    raise RuntimeError(f'Setup never reached {phase}')
                time.sleep(.01)
            time.sleep(delay)
            vm.p.kill()
            vm.p.wait()
        reached = phases(work)[-1]
        after = snapshot(args, disk, base)
        after['files'] = {k: v for k, v in after['files'].items() if not k.startswith('./EFI/debian/')}
        compare(before, after, False)
        order, entries = start_neighbour(work, disk, True, 'neighbour')
        shown = enter_alone(work, disk, args, reached)
        compare(before, snapshot(args, disk, base) | {'files': after['files']}, False)
        if 'finished' in shown:
            # Whatever setup calls finished has to start. A firmware entry can be missing.
            with NextVM(work, disk, mem=4096) as vm:
                vm.wait('sign in as', timeout=120, name='finished-sign-in')
                time.sleep(1)
                vm.type('sign-in-word\n')
                vm.wait('welcome', timeout=90, name='finished-welcome')
                vm.shut_down()
            shown += ', and that starts and signs in'
        print(f'power cut in {reached}: nothing old changed and the neighbour starts. Enter alone: {shown}', flush=True)
        disk.unlink()


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('iso', type=Path)
    parser.add_argument('output', type=Path, help='new directory on disk for screenshots and logs')
    parser.add_argument('--build', type=Path, required=True, help='output directory of the image build')
    parser.add_argument('--neighbour', type=Path, required=True,
                        help="directory with the other system's signed loaders, vmlinuz and modules, and optionally "
                             'its grub.cfg with @UUID@, unicode.pf2 and grubenv-next')
    parser.add_argument('--only', choices=('install', 'power-cut'))
    parser.add_argument('--open', action='store_true', help='turn Secure Boot off for the installation')
    parser.add_argument('--from-disk', action='store_true',
                        help="start the installer from an ISO file on the other system's partition")
    parser.add_argument('--memory', type=int, default=4096, help='guest memory in MiB for setup')
    parser.add_argument('--encrypt', action='store_true')
    parser.add_argument('--keyboard', default='us')
    parser.add_argument('--standin', action='store_true')
    args = parser.parse_args()
    if args.from_disk and not args.open:
        parser.error("Secure Boot rejects Debian's kernel under another system's loader. Add --open.")
    for name in ('iso', 'build', 'neighbour'):
        setattr(args, name, getattr(args, name).resolve(strict=True))
    args.output.mkdir(mode=0o700, parents=True)
    output = args.output.resolve()
    with tempfile.TemporaryDirectory(dir=output) as temp:
        base = Path(temp)
        neighbour(args, base)
        if args.only != 'install':
            work = output / 'first'
            start_neighbour(work, base / 'disk', True, 'first')
            shutil.copyfile(work / 'vars.fd', output / 'secure-vars.fd')
            power_cuts(args, base, output)
        if args.only != 'power-cut':
            install(args, base, output, not args.open)


if __name__ == '__main__':
    main()
