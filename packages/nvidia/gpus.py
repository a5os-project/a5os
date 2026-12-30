"""List the graphics cards that an NVIDIA driver package supports."""
import gzip
import json
from pathlib import Path
import subprocess
import sys
import tempfile


def listing(package):
    version = subprocess.check_output(['dpkg-deb', '--field', package, 'Version'], text=True)
    with tempfile.TemporaryDirectory() as tmp:
        subprocess.run(['dpkg-deb', '--extract', package, tmp], check=True)
        source, = Path(tmp).glob('usr/share/doc/nvidia-driver/supported-gpus.json*')
        chips = json.loads(gzip.decompress(source.read_bytes()))['chips']
    # An older branch in this field means that the current driver dropped it.
    ids = sorted({int(chip['devid'], 16) for chip in chips if 'legacybranch' not in chip})
    rows = [' '.join(f'{value:04x}' for value in ids[i:i + 16]) for i in range(0, len(ids), 16)]
    return (f'# PCI device IDs that NVIDIA {version.strip()} supports, from its supported-gpus.json\n'
            '# (zlib license). Regenerate with packages/nvidia/gpus.py for a new driver.\n'
            + '\n'.join(rows) + '\n')


if __name__ == '__main__':
    if len(sys.argv) != 2:
        sys.exit('Usage: gpus.py NVIDIA_DRIVER_DEB')
    sys.stdout.write(listing(sys.argv[1]))
