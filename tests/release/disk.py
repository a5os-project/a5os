#!/usr/bin/python3 -I
"""Prove that installing beside another system left that system untouched.

Works on disk images of powered-off virtual machines. Reads only. Needs sfdisk
and mtools.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

ESP = 'C12A7328-F81F-11D2-BA4B-00A0C93EC93B'
OWN = 'EFI/debian/'
BLOCK = 1 << 20


def content(image, start, size):
    """Hash a byte range. Holes and written zeros are the same content."""
    digest = hashlib.sha256()
    zero = bytes(BLOCK)
    with open(image, 'rb') as disk:
        position, end = start, start + size
        while position < end:
            try:
                data = os.lseek(disk.fileno(), position, os.SEEK_DATA)
            except OSError:
                break
            # Return to the block grid of this range, so that the way a file
            # is allocated on the host never changes the result.
            position += max(0, data - position) // BLOCK * BLOCK
            if position >= end:
                break
            disk.seek(position)
            block = disk.read(min(BLOCK, end - position))
            if block != zero[:len(block)]:
                digest.update((position - start).to_bytes(8) + block)
            position += len(block)
    return digest.hexdigest()


def efi_files(image, start):
    with tempfile.TemporaryDirectory() as tmp:
        subprocess.run(['mcopy', '-s', '-n', '-Q', '-i', f'{image}@@{start}', '::/', tmp],
                       check=True, capture_output=True)
        root = Path(tmp)
        return {path.relative_to(root).as_posix(): hashlib.sha256(path.read_bytes()).hexdigest()
                for path in sorted(root.rglob('*')) if path.is_file()}


def snapshot(image):
    table = json.loads(subprocess.check_output(['sfdisk', '--json', image]))['partitiontable']
    if table['label'] != 'gpt':
        raise ValueError('Expected a GPT disk')
    sector = table['sectorsize']
    result = {'disk': table['id'], 'partitions': []}
    for part in table['partitions']:
        start, size = part['start'] * sector, part['size'] * sector
        entry = {key: part.get(key, '') for key in ('uuid', 'type', 'name', 'attrs')}
        entry.update(number=int(part['node'].removeprefix(str(image)).lstrip('p')), start=start, size=size)
        if part['type'] == ESP:
            entry['files'] = efi_files(image, start)
        else:
            entry['content'] = content(image, start, size)
        result['partitions'].append(entry)
    return result


def changes(before, after):
    """Everything that differs, except new partitions in free space and OWN."""
    problems = []
    if before['disk'] != after['disk']:
        problems.append('The disk identifier changed')
    current = {part['uuid']: part for part in after['partitions']}
    for old in before['partitions']:
        name = f'Partition {old["number"]}'
        new = current.pop(old['uuid'], None)
        if new is None:
            problems.append(f'{name} is gone or has another identifier')
            continue
        for key in ('number', 'start', 'size', 'type', 'name', 'attrs', 'content'):
            if old.get(key) != new.get(key):
                problems.append(f'{name} has a different {key}')
        if 'files' in old:
            for path in sorted(old['files'].keys() | new.get('files', {}).keys()):
                # FAT ignores case, so EFI/Debian is our directory as well.
                ours = path.lower().startswith(OWN.lower())
                if not ours and old['files'].get(path) != new.get('files', {}).get(path):
                    problems.append(f'{name} file {path} was added, removed or changed')
    for new in current.values():
        for old in before['partitions']:
            if new['start'] < old['start'] + old['size'] and old['start'] < new['start'] + new['size']:
                problems.append(f'New partition {new["number"]} overlaps partition {old["number"]}')
    return problems


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('action', choices=('save', 'compare'))
    parser.add_argument('image', type=Path)
    parser.add_argument('record', type=Path)
    args = parser.parse_args()
    current = snapshot(args.image.resolve(strict=True))
    if args.action == 'save':
        with args.record.open('x') as stream:
            json.dump(current, stream, indent=1)
        return
    problems = changes(json.loads(args.record.read_text()), current)
    print('\n'.join(problems) or 'Nothing changed outside the new installation.')
    sys.exit(bool(problems))


if __name__ == '__main__':
    main()
