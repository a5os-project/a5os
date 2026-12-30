"""Apply development minimums on startup without lowering larger host values.

Also tune swapping when all of it is compressed memory. The kernel's defaults are
for disks. A value that someone set stays.
"""
from pathlib import Path

FLOORS = {
    'fs/inotify/max_user_watches': 1048576,
    'fs/inotify/max_user_instances': 1024,
    'vm/max_map_count': 1048576,
}
# Kernel default and ours. Moving an idle page to compressed memory costs less than
# reading a program or source file from the disk again, and reading ahead gains nothing.
ZRAM = {'vm/swappiness': (60, 150), 'vm/page-cluster': (3, 0)}


def apply_minimums(root):
    for key, floor in FLOORS.items():
        path = root / key
        if path.is_file() and int(path.read_text()) < floor:
            path.write_text(f'{floor}\n')


def tune_zram(root):
    swaps = [line.split()[0] for line in (root / 'swaps').read_text().splitlines()[1:]]
    if not swaps or any(not name.startswith('/dev/zram') for name in swaps):
        return
    for key, (default, value) in ZRAM.items():
        path = root / 'sys' / key
        if path.is_file() and int(path.read_text()) == default:
            path.write_text(f'{value}\n')


if __name__ == '__main__':
    apply_minimums(Path('/proc/sys'))
    tune_zram(Path('/proc'))
