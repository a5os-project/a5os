"""Configure A5OS extensions in the Ubuntu session and replace Ubuntu Dock."""
import json
import os
from pathlib import Path
import subprocess
import sys

SHARE = Path('/usr/share')
SHELL = SHARE / 'gnome-shell'
MODE = SHELL / 'modes/ubuntu.json'
OLD = 'ubuntu-dock@ubuntu.com'
NEW = 'dash-to-dock@micxgx.gmail.com'
STOCK = SHELL / 'extensions' / OLD
DOCK = SHELL / 'extensions' / NEW
OVERRIDE = SHARE / 'glib-2.0/schemas/10_ubuntu-dock.gschema.override'
BACKUP = SHARE / 'a5os/stock'
PACKAGE = 'a5os-desktop'


def saved(path):
    return BACKUP / path.relative_to(SHARE)


def divert(path, remove=False):
    target = saved(path)
    (path if remove else target).parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(['/usr/bin/dpkg-divert', '--quiet', '--package', PACKAGE,
                    '--divert', str(target), '--rename', '--remove' if remove else '--add',
                    str(path)], check=True)


def prune(root):
    # Only remove empty directories. Preserve files added by administrators.
    for directory, _, _ in os.walk(root, topdown=False):
        if not any(Path(directory).iterdir()):
            Path(directory).rmdir()


def session(source):
    mode = json.loads(source.read_text())
    extensions = mode['enabledExtensions']
    mode['enabledExtensions'] = [NEW if item == OLD else item for item in extensions]
    for extension in (NEW, 'screen-capture@a5os'):
        if extension not in mode['enabledExtensions']:
            mode['enabledExtensions'].append(extension)
    return mode


def configure():
    # dpkg cannot divert a directory. Divert the bundled files individually
    # so Ubuntu can update them and the stock session can be restored offline.
    files = subprocess.check_output(['/usr/bin/dpkg-query', '-W', '-f=${db-fsys:Files}',
                                     'gnome-shell-ubuntu-extensions'], text=True)
    for line in files.splitlines():
        path = Path(line.strip())
        if path.is_relative_to(STOCK) and (path.is_file() or path.is_symlink()):
            divert(path)
    prune(STOCK)
    if OVERRIDE.exists():
        divert(OVERRIDE)
    if not saved(MODE).exists():
        # Parse before moving the original session definition.
        session(MODE)
        divert(MODE)
    mode = session(saved(MODE))
    temporary = MODE.with_suffix('.a5os-new')
    temporary.write_text(json.dumps(mode, indent=4) + '\n')
    temporary.replace(MODE)
    verify()


def restore():
    # Include diversions whose target was dropped by a later Ubuntu update.
    lines = subprocess.check_output(['/usr/bin/dpkg-divert', '--list'], text=True,
                                    env=dict(os.environ, LC_ALL='C'))
    for line in lines.splitlines():
        if not line.startswith('diversion of '):
            continue
        path = Path(line.removeprefix('diversion of ').partition(' to ')[0])
        if path not in (MODE, OVERRIDE) and not path.is_relative_to(STOCK):
            continue
        if line != f'diversion of {path} to {saved(path)} by {PACKAGE}':
            continue
        if path == MODE and saved(path).exists():
            path.unlink(missing_ok=True)
        divert(path, remove=True)
    prune(BACKUP)


def verify():
    metadata = json.loads((DOCK / 'metadata.json').read_text())
    if (metadata['uuid'] != NEW or metadata['version'] != 111 or '51' not in metadata['shell-version']
            or not (DOCK / 'extension.js').is_file() or (DOCK / 'schemas').exists()):
        sys.exit('Dash to Dock 111 is missing or incompatible.')
    if STOCK.exists() or OVERRIDE.exists() or json.loads(MODE.read_text()) != session(saved(MODE)):
        sys.exit('Ubuntu Dock replacement is incomplete.')
    print('Dash to Dock 111 is the Ubuntu session dock.')


if __name__ == '__main__':
    actions = {'configure': configure, 'restore': restore, 'verify': verify}
    if len(sys.argv) != 2 or sys.argv[1] not in actions:
        sys.exit('Usage: dock.py configure | restore | verify')
    actions[sys.argv[1]]()
