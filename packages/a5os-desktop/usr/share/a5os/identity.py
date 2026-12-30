"""Give the installed system the A5OS identity, and undo it on removal.

base-files, desktop-base and Nautilus own the stock files. dpkg diversions
keep their updates next to ours. Every change is one atomic rename, so boot
tools and package scripts never find a missing or partial os-release.
"""
import os
from pathlib import Path
import shutil
import subprocess
import sys

PACKAGE = 'a5os-desktop'
DATA = Path('/usr/share/a5os')
OS_RELEASE = Path('/usr/lib/os-release')
FILES = {
    OS_RELEASE: DATA / 'os-release',
    # The user bus starts before login scripts can extend its search path.
    # Nautilus can still be installed next to Files.
    Path('/usr/share/dbus-1/services/org.freedesktop.FileManager1.service'):
        DATA / 'dbus-1/services/org.freedesktop.FileManager1.service',
}
# Every wallpaper in these catalogs carries Debian artwork. The images stay.
CATALOGS = Path('/usr/share/gnome-background-properties')


def saved(path):
    return path.with_name(path.name + '.debian')


def owner(path):
    return subprocess.check_output(['/usr/bin/dpkg-divert', '--listpackage', path], text=True).strip()


def divert(path, action, rename):
    subprocess.run(['/usr/bin/dpkg-divert', '--quiet', '--package', PACKAGE, '--divert', saved(path),
                    '--rename' if rename else '--no-rename', action, path], check=True)


def claim(path):
    current = owner(path)
    if current and current != PACKAGE:
        sys.exit(f'{path} is already diverted by {current}. It was left unchanged.')
    return not current


def replace(path, data):
    temporary = path.with_name(path.name + '.a5os-new')
    temporary.write_bytes(data)
    temporary.chmod(0o644)
    os.replace(temporary, path)


def configure():
    for path, source in FILES.items():
        if claim(path):
            # Copy first. A repeated run after an interruption is harmless.
            if path.is_file():
                shutil.copy2(path, saved(path))
            divert(path, '--add', rename=False)
        path.parent.mkdir(parents=True, exist_ok=True)
        replace(path, source.read_bytes())
    for path in sorted(CATALOGS.glob('debian-*.xml')):
        if claim(path):
            divert(path, '--add', rename=True)
    verify()


def restore():
    for path in FILES:
        if owner(path) != PACKAGE:
            continue
        if saved(path).is_file():
            os.replace(saved(path), path)
        else:
            path.unlink(missing_ok=True)
        divert(path, '--remove', rename=False)
    listing = subprocess.check_output(['/usr/bin/dpkg-divert', '--list', f'{CATALOGS}/debian-*.xml'],
                                      text=True, env=dict(os.environ, LC_ALL='C'))
    for line in listing.splitlines():
        path = Path(line.removeprefix('diversion of ').partition(' to ')[0])
        if line == f'diversion of {path} to {saved(path)} by {PACKAGE}':
            divert(path, '--remove', rename=True)


def verify():
    for path, source in FILES.items():
        if owner(path) != PACKAGE or path.read_bytes() != source.read_bytes():
            sys.exit(f'{path} does not match the A5OS version.')
    if any(CATALOGS.glob('debian-*.xml')):
        sys.exit('Debian wallpapers are still listed.')
    print('A5OS identity verified.')


if __name__ == '__main__':
    actions = {'configure': configure, 'restore': restore, 'verify': verify}
    if len(sys.argv) != 2 or sys.argv[1] not in actions:
        sys.exit('Usage: identity.py configure | restore | verify')
    try:
        actions[sys.argv[1]]()
    except (OSError, subprocess.CalledProcessError) as error:
        sys.exit(f'A5OS identity setup failed: {error}')
