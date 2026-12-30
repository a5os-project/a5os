"""Apply development minimums on startup without lowering larger host values."""
from pathlib import Path

FLOORS = {
    'fs/inotify/max_user_watches': 1048576,
    'fs/inotify/max_user_instances': 1024,
    'vm/max_map_count': 1048576,
}


def apply_minimums(root):
    for key, floor in FLOORS.items():
        path = root / key
        if path.is_file() and int(path.read_text()) < floor:
            path.write_text(f'{floor}\n')


if __name__ == '__main__':
    apply_minimums(Path('/proc/sys'))
