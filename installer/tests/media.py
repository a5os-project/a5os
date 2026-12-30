#!/usr/bin/python3 -I
# SPDX-License-Identifier: MIT
"""Boot a complete ISO and prove that setup leaves disks and networks alone.

untouched  Cancel on Review with two disks attached. One holds a filesystem
           whose journal still needs replaying. The other looks like another
           system's installation medium. A network card is connected.
console    Damage the installer console on the medium.
desktop    Damage the desktop image on the medium.
Every scenario requires both disks to stay identical, byte for byte.
"""
import argparse
import hashlib
import json
from pathlib import Path
import runpy
import shutil
import struct
import subprocess
import tempfile
import time

iso_test = runpy.run_path(str(Path(__file__).with_name('full-iso.py')))
command, screen, key, type_keys = (iso_test[name] for name in ('command', 'screen', 'key', 'type_keys'))
SCENARIOS = ('untouched', 'console', 'desktop')


def largest_file(iso, folder):
    """Return the byte offset and size of the largest file in an ISO9660 folder."""
    def entries(lba, size):
        iso.seek(lba * 2048)
        data = iso.read(size)
        position = 0
        while position < len(data):
            length = data[position]
            if not length:
                position = (position // 2048 + 1) * 2048
                continue
            record = data[position:position + length]
            name = record[33:33 + record[32]].decode('ascii', 'replace')
            yield name, struct.unpack_from('<I', record, 2)[0], struct.unpack_from('<I', record, 10)[0], record[25]
            position += length

    iso.seek(16 * 2048)
    root = iso.read(2048)[156:190]
    top = entries(struct.unpack_from('<I', root, 2)[0], struct.unpack_from('<I', root, 10)[0])
    directory, = [(lba, size) for name, lba, size, flags in top if name == folder and flags & 2]
    extents = {}
    for name, lba, size, flags in entries(*directory):
        if not flags & 2:
            # Level 3 splits files beyond 4 GiB into consecutive extents.
            start, total = extents.get(name, (lba, 0))
            extents[name] = (min(start, lba), total + size)
    lba, size = max(extents.values(), key=lambda extent: extent[1])
    return lba * 2048, size


def damaged(work, iso, folder):
    with iso.open('rb') as data:
        offset, size = largest_file(data, folder)
        middle = offset + size // 2 // 4096 * 4096
        data.seek(middle)
        original = data.read(4096)
    image = work / 'live.qcow2'
    subprocess.run(['qemu-img', 'create', '-q', '-f', 'qcow2', '-F', 'raw', '-b', iso, image], check=True)
    pattern = 0x5a if original != b'\x5a' * 4096 else 0xa5
    subprocess.run(['qemu-io', '-f', 'qcow2', '-c', f'write -q -P {pattern} {middle} 4096', image], check=True)
    return image, 'qcow2'


def dirty_disk(path):
    """Make a filesystem that a normal mount, even read-only, would write to."""
    with path.open('xb') as data:
        data.truncate(40 * 1024**3)
    subprocess.run(['mkfs.ext4', '-q', '-F', '-L', 'live', '-O', '^metadata_csum', path], check=True)
    # needs_recovery is incompatible feature 0x4 at byte 96 of the superblock.
    with path.open('r+b') as data:
        data.seek(1024 + 96)
        flags, = struct.unpack('<I', data.read(4))
        data.seek(1024 + 96)
        data.write(struct.pack('<I', flags | 4))
    if 'needs_recovery' not in subprocess.check_output(['dumpe2fs', '-h', path], text=True, stderr=subprocess.DEVNULL):
        raise RuntimeError('The test filesystem does not need recovery')


def other_medium(path):
    """The first disk offers its own menu, as a stick with another system does."""
    with tempfile.TemporaryDirectory() as temp:
        tree = Path(temp)
        for folder in ('.disk', 'boot/grub'):
            (tree / folder).mkdir(parents=True)
        (tree / '.disk/info').write_text('Another system\n')
        (tree / 'boot/grub/grub.cfg').write_text('echo Wrong system\nsleep 600\n')
        subprocess.run(['mkfs.ext4', '-q', '-F', '-d', tree, path], check=True)


def fingerprint(path):
    """Hash every block that is not zero with its position. Skip holes."""
    block = 1 << 20
    digest, last = hashlib.sha256(), -1
    ranges = subprocess.check_output(['qemu-img', 'map', '--output=json', '-f', 'raw', path])
    with path.open('rb') as data:
        for entry in json.loads(ranges):
            if not entry['data']:
                continue
            first, end = entry['start'] // block, (entry['start'] + entry['length'] - 1) // block
            for number in range(max(first, last + 1), end + 1):
                data.seek(number * block)
                content = data.read(block)
                if content.count(0) != len(content):
                    digest.update(number.to_bytes(8, 'big') + content)
            last = max(last, end)
    return digest.hexdigest()


def require_no_writes(vm):
    # Zero writes and discards may not change the contents. Count them too.
    for device in command(vm, 'query-blockstats'):
        stats = device['stats']
        if device['device'] in ('os', 'other') and (stats['wr_operations'] or stats['unmap_operations']):
            raise RuntimeError(f"Setup wrote to {device['device']}: {stats}")


def check(scenario, iso, output):
    with tempfile.TemporaryDirectory(dir=output) as temp:
        work = Path(temp)
        shutil.copyfile(iso_test['OVMF'] / 'OVMF_VARS_4M.ms.fd', work / 'vars.fd')
        with (work / 'disk').open('xb') as data:
            data.truncate(40 * 1024**3)
        if scenario == 'untouched':
            other_medium(work / 'disk')
        dirty_disk(work / 'other')
        before = {name: fingerprint(work / name) for name in ('disk', 'other')}
        source, kind = (iso, 'raw') if scenario == 'untouched' else damaged(
            work, iso, {'console': 'LIVE', 'desktop': 'A5OS'}[scenario])
        extra = [
            '-drive', 'if=none,id=other,format=raw,file=other,cache=none,aio=native',
            '-device', 'virtio-blk-pci,drive=other,serial=A5VM0002',
            '-netdev', 'user,id=net', '-device', 'e1000e,netdev=net,romfile=',
            '-object', 'filter-dump,id=dump,netdev=net,file=net.pcap',
        ]
        started = time.monotonic()
        with iso_test['guest'](work, source, media_format=kind, extra=extra) as vm:
            if scenario == 'console':
                screen(vm, work, output, 'no disk was changed', scenario)
                require_no_writes(vm)
                key(vm, 'ret')
            elif scenario == 'desktop':
                screen(vm, work, output, 'media check failed', scenario)
                require_no_writes(vm)
                command(vm, 'quit')
            else:
                # The first disk holds a filesystem. Enter alone only goes back
                # and forth. Erasing takes the word.
                screen(vm, work, output, 'choose a disk', 'disks')
                for _ in range(3):
                    type_keys(vm, '\n', 0.05)
                    screen(vm, work, output, 'keep everything and go back', 'held')
                    type_keys(vm, '\n', 0.05)
                    screen(vm, work, output, 'choose a disk', 'disks')
                type_keys(vm, '\n', 0.05)
                key(vm, 'down')
                type_keys(vm, '\n', 0.05)
                screen(vm, work, output, 'type the word', 'erase')
                type_keys(vm, 'erase\n\n\nmira\nsecret\nsecret\n', 0.05)
                screen(vm, work, output, 'review installation', 'review')
                command(vm, 'input-send-event', events=[
                    {'type': 'key', 'data': {'down': down, 'key': {'type': 'qcode', 'data': code}}}
                    for down, codes in ((True, ('ctrl', 'c')), (False, ('c', 'ctrl'))) for code in codes])
                screen(vm, work, output, 'no changes were made', 'cancelled')
                require_no_writes(vm)
                command(vm, 'quit')
            vm.wait(timeout=20)
        for name, value in before.items():
            if fingerprint(work / name) != value:
                raise RuntimeError(f'{scenario}: setup changed {name}')
        # A capture without packets holds only its 24 byte file header.
        if (work / 'net.pcap').stat().st_size != 24:
            shutil.copyfile(work / 'net.pcap', output / f'{scenario}.pcap')
            raise RuntimeError(f'{scenario}: the guest used the network')
        print(f'{scenario}: both disks unchanged, no network packets, {time.monotonic() - started:.0f} s', flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('iso', type=Path)
    parser.add_argument('output', type=Path, help='new directory on disk for screenshots')
    parser.add_argument('--only', choices=SCENARIOS, action='append')
    args = parser.parse_args()
    args.iso = args.iso.resolve(strict=True)
    args.output.mkdir(mode=0o700, parents=True)
    for scenario in args.only or SCENARIOS:
        check(scenario, args.iso, args.output)


if __name__ == '__main__':
    main()
