"""Redirect the required GNOME control-center entry point to A5OS Settings."""
from pathlib import Path
import subprocess
import sys

BINARY = Path('/usr/bin/gnome-control-center')
REAL = BINARY.with_suffix('.gnome')
WRAPPER = Path('/usr/lib/a5os/settings')
DATA = Path('/usr/share/a5os/settings')
ABOUT = 'system/about/cc-about-page.ui'
DESKTOP = 'ubuntu/cc-ubuntu-panel.ui'


def divert(action):
    subprocess.run(['/usr/bin/dpkg-divert', '--quiet', '--package', 'a5os-desktop',
                    '--divert', REAL, '--rename', action, BINARY], check=True)


def managed():
    owner = subprocess.check_output(['/usr/bin/dpkg-divert', '--listpackage', BINARY], text=True)
    return owner.strip() == 'a5os-desktop'


def configure():
    if REAL.exists() and not managed():
        sys.exit(f'Refusing to overwrite unrelated {REAL}')
    if not Path('/usr/bin/a5os-settings').is_file():
        sys.exit('Install a5os-apps before configuring Settings.')
    if not REAL.exists():
        divert('--add')
    if not BINARY.is_symlink() and not BINARY.exists():
        BINARY.symlink_to(WRAPPER)
    verify()
    clean_legacy_views()


def restore():
    if not managed():
        return
    if not REAL.is_file():
        sys.exit('Stock Settings executable is missing. Reinstall gnome-control-center.')
    if BINARY.is_symlink() and BINARY.readlink() == WRAPPER:
        BINARY.unlink()
    divert('--remove')
    clean_legacy_views()


def clean_legacy_views():
    # Earlier releases generated these two resource overlays locally.
    for path in (ABOUT, DESKTOP):
        out = DATA / path
        out.unlink(missing_ok=True)
        for directory in out.parents:
            if directory == DATA.parent or not directory.is_dir() or any(directory.iterdir()):
                break
            directory.rmdir()


def verify():
    if not (BINARY.is_symlink() and BINARY.readlink() == WRAPPER and REAL.is_file()
            and Path('/usr/bin/a5os-settings').is_file()):
        sys.exit('A5OS Settings integration unavailable.')


if __name__ == '__main__':
    {'configure': configure, 'restore': restore, 'verify': verify}[sys.argv[1]]()
