#!/usr/bin/python3 -I
"""Check that every package pool comes with its signed source and notices.

Runs after repo status, which verifies the certificate against the pinned
fingerprint and every package in the current indexes. This covers older pools too.
"""
import hashlib
from pathlib import Path, PurePosixPath
import re
import subprocess
import sys

SIGNED = {'SHA256SUMS', 'SHA256SUMS.asc'}


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def check_files(directory, manifest, extras=()):
    """The manifest must list exactly the files below a directory."""
    expected = set(extras)
    for line in manifest.read_text().splitlines():
        match = re.fullmatch(r'([a-f0-9]{64})  \./(.+)', line)
        name = match and PurePosixPath(match[2])
        if not match or str(name) != match[2] or '..' in name.parts or name.is_absolute() or match[2] in expected:
            raise ValueError(f'Invalid or repeated filename in {manifest}')
        path = directory / name
        if path.is_symlink() or not path.is_file():
            raise ValueError(f'Missing regular file {path}')
        if digest(path) != match[1]:
            raise ValueError(f'Checksum mismatch for {path}')
        expected.add(match[2])
    found = {path.relative_to(directory).as_posix() for path in directory.rglob('*')
             if path.is_symlink() or not path.is_dir()}
    if not expected or expected != found:
        raise ValueError(f'Unexpected file set in {directory}')


def verify(root):
    pools = {path.name for path in (root / 'pool').iterdir()} - {'nvidia'}
    sources = {path.name for path in (root / 'source').iterdir()} if (root / 'source').is_dir() else set()
    if not pools or pools != sources:
        raise ValueError(f'Every pool needs a signed source inventory. Differs for {sorted(pools ^ sources)}')
    for name in sorted(sources):
        source = root / 'source' / name
        subprocess.run(['gpgv', '--quiet', '--keyring', root / 'a5os-archive-keyring.gpg',
                        source / 'SHA256SUMS.asc', source / 'SHA256SUMS'], check=True)
        check_files(source, source / 'SHA256SUMS', SIGNED)
        check_files(root / 'pool' / name, source / 'PACKAGES.sha256')
    # Each driver needs its agreement and the source of its kernel modules.
    for driver in (root / 'pool/nvidia').glob('*'):
        module = f'nvidia/{driver.name}/nvidia-kernel-open-dkms_{driver.name}_amd64.deb'
        published = driver / Path(module).name
        if not any((root / 'source' / name / module).is_file()
                   and digest(root / 'source' / name / module) == digest(published)
                   and (root / 'source' / name / f'nvidia/{driver.name}/LICENSE.txt').is_file() for name in sources):
            raise ValueError(f'No agreement and module source for NVIDIA {driver.name}')
    print(f'Verified {len(sources)} signed source inventories and package pools.')


if __name__ == '__main__':
    try:
        verify(Path(sys.argv[1]).resolve())
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        sys.exit(f'archive check: {error}')
