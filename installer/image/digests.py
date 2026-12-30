#!/usr/bin/python3 -I
"""Write the digests of a packed desktop. Usage: digests.py IMAGE DIRECTORY

The console keeps DIRECTORY: one digest of the whole file and one for every
8 MiB, so that setup can check the medium with several threads.
"""
import hashlib
from pathlib import Path
import sys

image, desktop = map(Path, sys.argv[1:])
digest = hashlib.sha256()
with image.open('rb') as src, (desktop / 'blocks.sha256').open('xb') as hashes:
    while data := src.read(8 * 1024 * 1024):
        digest.update(data)
        hashes.write(hashlib.sha256(data).digest())
for path in (desktop / 'sha256', image.with_name(image.name + '.sha256')):
    path.write_text(digest.hexdigest() + '\n')
