"""Relabel only the standard active GPT Debian shim entry of this installation.

Debian's signed GRUB reads its configuration from EFI/debian, so only the
visible name changes. A later GRUB update looks for its own label and adds a
second entry named debian. Both start the same loader.
"""
from pathlib import Path
import struct
import subprocess
import sys
import uuid

EFI = Path('/sys/firmware/efi/efivars')
GUID = '8be4df61-93ca-11d2-aa0d-00e098032b8c'
ESP = Path('/boot/efi')
SHIM = 'EFI/debian/shimx64.efi'
STOCK = 'debian'  # grub-install names the entry after its directory.


def option(data, partuuid, old, new):
    # efivarfs attributes, active EFI_LOAD_OPTION, GPT hard drive node,
    # shim file path, end node. Reject optional data and unfamiliar layouts.
    path = ('\\' + SHIM.replace('/', '\\') + '\0').encode('utf-16-le')
    tail = struct.pack('<BBH', 4, 4, len(path) + 4) + path + b'\x7f\xff\x04\x00'
    header = struct.pack('<IIH', 7, 1, 42 + len(tail))
    prefix = header + (old + '\0').encode('utf-16-le')
    drive = data[len(prefix):len(prefix) + 42]
    if (not data.startswith(prefix) or not drive.startswith(b'\x04\x01\x2a\x00')
            or drive[24:] != partuuid.bytes_le + b'\x02\x02'
            or data != prefix + drive + tail):
        return None
    return header + (new + '\0').encode('utf-16-le') + drive + tail


def target():
    current = EFI / f'BootCurrent-{GUID}'
    if (not current.is_file() or not (ESP / SHIM).is_file()
            or 'boot=live' in Path('/proc/cmdline').read_text().split()
            or Path('/run/.containerenv').exists()):
        return None
    number = struct.unpack('<IH', current.read_bytes())[1]
    entry = EFI / f'Boot{number:04X}-{GUID}'
    grub = ESP / 'EFI/debian/grub.cfg'
    if not entry.is_file() or not grub.is_file():
        return None
    part = subprocess.check_output(['/usr/bin/findmnt', '-rn', '-o', 'PARTUUID', '-M', ESP], text=True)
    boot = subprocess.check_output(['/usr/bin/findmnt', '-rn', '-o', 'UUID', '-T', '/boot/grub'], text=True)
    if not boot.strip() or not grub.read_text().startswith('search.fs_uuid ' + boot.strip() + ' '):
        return None
    return entry, uuid.UUID(part.strip())


def main(action):
    try:
        match = target()
    except (ValueError, OSError, struct.error, subprocess.CalledProcessError):
        match = None
    if not match:
        print('No matching local UEFI shim entry. Leaving firmware unchanged.')
        return
    entry, partuuid = match
    before = entry.read_bytes()
    old, new = ('A5OS', STOCK) if action == 'restore' else (STOCK, 'A5OS')
    after = option(before, partuuid, old, new)
    if after is None:
        print('No boot label change needed.')
        return
    print(f'{entry.name[:8]} label: {old} → {new}. Keep the loader and boot order.', flush=True)
    if action == 'plan':
        return
    if entry.read_bytes() != before:
        sys.exit('Boot entry changed during preparation.')
    # One SetVariable write, never unlink, truncate or recreate boot entries.
    with entry.open('r+b', buffering=0) as variable:
        if variable.write(after) != len(after):
            sys.exit('Short firmware write. Check the boot entry.')
    if entry.read_bytes() != after:
        sys.exit('Could not confirm the updated firmware label.')


if __name__ == '__main__':
    if sys.argv[1:] not in (['plan'], ['apply'], ['restore']):
        sys.exit('Usage: boot-label.py plan | apply | restore')
    main(sys.argv[1])
