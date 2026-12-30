"""Read the disk of an installed system without mounting it on this computer.

GRUB's own code reads the Btrfs root, from the image builder's container. What
it finds here is what the boot loader finds on the computer.
"""
import json
from pathlib import Path
import struct
import subprocess
import uuid

HERE = Path(__file__).resolve().parent
SUBVOLUMES = {'@': '/', '@home': '/home', '@log': '/var/log', '@flatpak': '/var/lib/flatpak', '@snapshots': '/.snapshots'}
OPTIONS = 'noatime,compress=zstd:1'


def partitions(disk):
    """The GPT entries in order, with their start and size in bytes."""
    table = json.loads(subprocess.check_output(['sfdisk', '--json', disk]))['partitiontable']
    if table['label'] != 'gpt':
        raise RuntimeError('Unexpected partition table')
    sector = table['sectorsize']
    return [{'start': entry['start'] * sector, 'size': entry['size'] * sector} for entry in table['partitions']]


def read(disk, number, path):
    """A file on the partition with this number. Start at the top level, as in /@/etc/fstab."""
    image = subprocess.check_output([HERE.parent / 'image/build', '--image-name'], text=True).strip()
    return subprocess.check_output(
        ['podman', 'run', '--rm', '--network=none', '--memory=1g', '--security-opt=label=disable',
         '-v', f'{Path(disk).resolve()}:/disk:ro', image, 'grub-fstest', '/disk', 'cat', f'(loop0,gpt{number}){path}'],
        text=True, timeout=60)


def filesystem(disk, part):
    """The UUID of a Btrfs root that was unmounted cleanly and fills its partition."""
    found = set()
    with open(disk, 'rb') as data:
        for offset in (64 << 10, 64 << 20, 256 << 30):
            if offset + 4096 > part['size']:
                break
            data.seek(part['start'] + offset)
            block = data.read(4096)
            log, = struct.unpack_from('<Q', block, 0x60)
            total, = struct.unpack_from('<Q', block, 0x70)
            if block[0x40:0x48] != b'_BHRfS_M' or struct.unpack_from('<Q', block, 0x30)[0] != offset:
                raise RuntimeError(f'No Btrfs superblock at {offset}')
            if log or total != part['size'] // 4096 * 4096:
                raise RuntimeError(f'Unclean filesystem, or {total} bytes in a partition of {part["size"]}')
            found.add(str(uuid.UUID(bytes=block[0x20:0x30])))
    if len(found) != 1:
        raise RuntimeError(f'The superblocks belong to different filesystems: {found}')
    return found.pop()


def check_mounts(fstab, identity):
    """Compare every Btrfs line. Everything is mounted by name, never by number."""
    lines = [line for line in fstab.splitlines() if ' btrfs ' in line]
    wanted = [f'UUID={identity} {place} btrfs {OPTIONS},subvol=/{name} 0 0' for name, place in SUBVOLUMES.items()]
    if lines != wanted:
        raise RuntimeError(f'Unexpected mounts: {lines}')


def check_menu(menu, identity=None):
    """Every Linux entry has to find the system, also the one for recovery mode."""
    entries = [line.split() for line in menu.splitlines() if line.split()[:1] == ['linux']]
    if len(entries) < 3 or any('rootflags=subvol=@' not in words for words in entries):
        raise RuntimeError(f'The boot menu does not lead to @: {entries}')
    if identity and any(f'root=UUID={identity}' not in words or not words[1].startswith('/@/boot/') for words in entries):
        raise RuntimeError(f'The boot menu does not name this filesystem: {entries}')
