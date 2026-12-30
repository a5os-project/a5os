#!/usr/bin/python3 -I
# SPDX-License-Identifier: MIT
"""Start an installer ISO from a virtual Ventoy USB stick, the way people do it.

RELEASE is an unpacked ventoy-X.Y.Z-linux.tar.gz whose digest you checked. None of
its programs run on this computer. Its boot files go into a disk image laid out like
Ventoy2Disk does it, with the ISO as an ordinary file on an exFAT partition. An
offline guest boots that image over USB, and keys choose the ISO in Ventoy's menu.

This stops at the page that chooses a disk. full-iso.py --ventoy RELEASE continues
from there, on a fresh virtual disk, and starts the installed system without the stick.
"""
import argparse
import hashlib
import lzma
import os
from pathlib import Path
import re
import runpy
import shutil
import struct
import subprocess
import tempfile
import time

from PIL import Image

HERE = Path(__file__).resolve().parent
VM = runpy.run_path(str(HERE.parents[1] / 'tests/release/vm.py'))['VM']
SECTOR, CLUSTER, FIRST = 512, 128 << 10, 2048
BOOT_SECTORS = 65536  # Ventoy checks the size and place of its second partition.


def exfat(out, start, sectors, name, source):
    """Write an exFAT volume with one file, in one piece as on a fresh stick."""
    per = CLUSTER // SECTOR
    fat, fat_length = 2048, 4096
    heap = fat + fat_length
    count = (sectors - heap) // per
    assert count + 2 <= fat_length * SECTOR // 4, 'The volume is too large for its table.'
    size = source.stat().st_size
    # Clusters start at 2: allocation bitmap, upper case table, root directory, file.
    bitmap_size = (count + 7) // 8
    bitmap_clusters = -(-bitmap_size // CLUSTER)
    upcase_at, root_at = 2 + bitmap_clusters, 3 + bitmap_clusters
    file_at, file_clusters = root_at + 1, -(-size // CLUSTER)
    used = file_at + file_clusters - 2
    assert used <= count, 'The ISO does not fit.'

    boot = bytearray(SECTOR)
    boot[:11] = b'\xeb\x76\x90EXFAT   '
    struct.pack_into('<QQIIIIIIHHBBBBB', boot, 64, start, sectors, fat, fat_length, heap, count, root_at,
                     0xA505A505, 0x100, 0, 9, 8, 1, 0x80, 100 * used // count)
    boot[510:] = b'\x55\xaa'
    extended = bytearray(SECTOR)
    extended[508:] = b'\0\0\x55\xaa'
    region = bytes(boot) + bytes(extended) * 8 + bytes(SECTOR * 2)
    total = 0
    for i, byte in enumerate(region):
        if i not in (106, 107, 112):
            total = ((total << 31 | total >> 1) + byte) & 0xffffffff
    region += struct.pack('<I', total) * (SECTOR // 4)

    # The kernel reads the table for names, so it has to be complete.
    upcase = b''.join(struct.pack('<H', c - 32 if 97 <= c <= 122 else c) for c in range(128))
    upcase += struct.pack('<HH', 0xffff, 0x10000 - 128)
    upcase_sum = 0
    for byte in upcase:
        upcase_sum = ((upcase_sum << 31 | upcase_sum >> 1) + byte) & 0xffffffff

    chain = [0xfffffff8, 0xffffffff] + [n + 1 for n in range(2, 1 + bitmap_clusters)] + [0xffffffff] * 3
    text = name.encode('utf-16-le')
    name_hash = 0
    for byte in name.upper().encode('utf-16-le'):
        name_hash = ((name_hash << 15 | name_hash >> 1) + byte) & 0xffff
    parts = -(-len(text) // 30)
    entry = bytearray(struct.pack('<BBHHH', 0x85, 1 + parts, 0, 0x20, 0) + bytes(24))
    # Flag 3: allocated, without a chain in the table because it is in one piece.
    entry += struct.pack('<BBBBHHQIIQ', 0xC0, 3, 0, len(name), name_hash, 0, size, 0, file_at, size)
    for i in range(parts):
        entry += b'\xc1\0' + text[30 * i:30 * (i + 1)].ljust(30, b'\0')
    entry_sum = 0
    for i, byte in enumerate(entry):
        if i not in (2, 3):
            entry_sum = ((entry_sum << 15 | entry_sum >> 1) + byte) & 0xffff
    struct.pack_into('<H', entry, 2, entry_sum)
    label = 'Ventoy'
    root = struct.pack('<BB22s8x', 0x83, len(label), label.encode('utf-16-le'))
    root += struct.pack('<BB18xIQ', 0x81, 0, 2, bitmap_size)
    root += struct.pack('<B3xI12xIQ', 0x82, upcase_sum, upcase_at, len(upcase)) + entry

    base = start * SECTOR
    where = lambda cluster: base + (heap + (cluster - 2) * per) * SECTOR
    bits = bytearray(bitmap_size)
    bits[:used // 8] = b'\xff' * (used // 8)
    if used % 8:
        bits[used // 8] = (1 << used % 8) - 1
    for at, data in ((base, region * 2), (base + fat * SECTOR, struct.pack(f'<{len(chain)}I', *chain)),
                     (where(2), bits), (where(upcase_at), upcase), (where(root_at), root)):
        out.seek(at)
        out.write(data)
    out.seek(where(file_at))
    with source.open('rb') as data:
        shutil.copyfileobj(data, out, 8 << 20)


def stick(path, release, iso):
    """Lay out the image like tool/VentoyWorker.sh does with an MBR."""
    room = (iso.stat().st_size + (512 << 20)) // SECTOR
    second = FIRST + room - room % 2048
    with path.open('wb') as out:
        out.truncate((second + BOOT_SECTORS) * SECTOR)
        first = bytearray((release / 'boot/boot.img').read_bytes()[:446])
        first[384:400] = os.urandom(16)
        first[440:444] = os.urandom(4)
        for active, kind, at, size in ((0x80, 7, FIRST, second - FIRST), (0, 0xEF, second, BOOT_SECTORS)):
            first += struct.pack('<B3sB3sII', active, b'\xfe\xff\xff', kind, b'\xfe\xff\xff', at, size)
        out.write(first + bytes(32) + b'\x55\xaa')
        core = lzma.decompress((release / 'boot/core.img.xz').read_bytes())
        assert len(core) <= 2047 * SECTOR
        out.write(core)
        exfat(out, FIRST, second - FIRST, iso.name, iso)
        out.seek(second * SECTOR)
        boot = lzma.decompress((release / 'ventoy/ventoy.disk.img.xz').read_bytes())
        assert len(boot) == BOOT_SECTORS * SECTOR
        out.write(boot)


def digest(path):
    with path.open('rb') as data:
        return hashlib.file_digest(data, 'sha256').hexdigest()


def menu(shot, needle, timeout):
    """Read the light text of Ventoy's menu, which has a picture behind it."""
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        path = shot('menu-frame')
        with Image.open(path) as frame:
            if frame.size == (1024, 768):
                light = frame.convert('L').crop((102, 240, 921, 614)).point(lambda v: 0 if v > 215 else 255)
                large = path.with_name('menu-text.png')
                light.resize((light.width * 3, light.height * 3)).save(large)
                text = subprocess.run(['tesseract', large, 'stdout', '--psm', '6'], text=True, capture_output=True,
                                      timeout=60, env={**os.environ, 'OMP_THREAD_LIMIT': '1'}).stdout
                if re.search(needle, text, re.I):
                    return
        time.sleep(.5)
    raise RuntimeError(f'{needle} is not in the menu.')


def choose(shot, press, iso, grub2=False, seen=lambda name: None):
    """Start the only ISO on the stick with keys. Its name can be read with one wrong letter."""
    menu(shot, '|'.join(word for word in re.split(r'\W+', iso.stem) if len(word) > 3), 120)
    seen('menu')
    press('ret')
    menu(shot, 'normal mode', 30)
    seen('mode')
    if grub2:
        press('down')
        time.sleep(.5)
    press('ret')


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('iso', type=Path)
    parser.add_argument('release', type=Path)
    parser.add_argument('output', type=Path)
    parser.add_argument('--grub2', action='store_true', help="choose Ventoy's GRUB2 mode instead of the normal one")
    parser.add_argument('--sata', action='store_true', help='attach the stick as an internal disk')
    parser.add_argument('--memory', type=int, default=4096)
    args = parser.parse_args()
    iso, release, output = args.iso.resolve(), args.release.resolve(), args.output.resolve()
    output.mkdir(parents=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        work = Path(tmp)
        disk, usb = work / 'disk', work / 'stick'
        with disk.open('wb') as out:
            out.truncate(40 << 30)
        stick(usb, release, iso)
        before = digest(usb)
        # Writable like a real stick, so that a stray write would show.
        attach = (['-device', 'ide-hd,drive=stick,bus=ide.0,serial=VENTOY1,bootindex=1'] if args.sata else
                  ['-device', 'qemu-xhci', '-device', 'usb-storage,drive=stick,serial=VENTOY1,removable=on,bootindex=1'])
        more = ['-drive', f'if=none,id=stick,format=raw,file={usb},cache=none', *attach,
                '-fw_cfg', 'name=opt/a5os/timing,string=1']
        # Ventoy's own loader is not signed by Microsoft. Its key has to be enrolled
        # once per computer when Secure Boot is on, so that is off here.
        with VM(work / 'guest', disk, secure=False, mem=args.memory, more=more) as vm:
            def keep(name):
                shutil.copyfile(vm.shot(name), output / f'{name}.png')
            try:
                choose(vm.shot, vm.key, iso, args.grub2, keep)
                vm.wait('could not start', 'choose a disk', timeout=150)
                time.sleep(2)
                keep('setup')
                seen = vm.text()
                print(seen, flush=True)
                if 'could not start' in seen.lower():
                    raise SystemExit('FAIL the installer did not find its medium')
            except BaseException:
                keep('failed')
                shutil.copyfile(vm.work / 'serial.log', output / 'serial.log')
                raise
            stats = {d['device']: d['stats'] for d in vm.qmp('query-blockstats')}
            for name in ('os', 'stick'):
                assert not stats[name]['wr_operations'] and not stats[name]['unmap_operations'], f'{name} was written'
        assert disk.stat().st_blocks == 0, 'The target was written before confirmation.'
        assert digest(usb) == before, 'The stick was changed.'
    print('PASS Ventoy started the installer. Neither the stick nor the disk was written.')


if __name__ == '__main__':
    main()
