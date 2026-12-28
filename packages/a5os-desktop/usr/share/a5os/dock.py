"""Configure and restore the A5OS session, dock and wallpaper catalog."""
import json
import os
from pathlib import Path
import subprocess
import sys

SHARE = Path('/usr/share')
SHELL = SHARE / 'gnome-shell'
MODE = SHELL / 'modes/ubuntu.json'
LOGIN = SHARE / 'wayland-sessions/ubuntu.desktop'
CATALOGS = tuple(SHARE / 'gnome-background-properties' / name for name in (
    'ubuntu-wallpapers.xml', 'stonking-wallpapers.xml'))
DING = 'ding@rastersoft.com'
PROMPT = 'snapd-prompting@canonical.com'
SEARCH = 'snapd-search-provider@canonical.com'
OMITTED = (DING, 'tiling-assistant@ubuntu.com', 'web-search-provider@ubuntu.com',
           SEARCH)
OLD = 'ubuntu-dock@ubuntu.com'
PREVIOUS = 'dash-to-dock@micxgx.gmail.com'
NEW = 'dock@a5os'
SHELL_COMPONENTS = (NEW, 'screen-capture@a5os', 'terminal@a5os',
                    'panel@a5os', 'controls@a5os', 'calendar@a5os',
                    'shortcuts@a5os', 'overview@a5os', 'tiling@a5os',
                    'switcher@a5os', 'osd@a5os', 'power@a5os', 'system@a5os')
STOCK = tuple(SHELL / 'extensions' / uuid for uuid in (OLD, DING, SEARCH, PROMPT))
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


def session(source, prompting=False):
    mode = json.loads(source.read_text())
    extensions = mode['enabledExtensions']
    omitted = OMITTED if prompting else (*OMITTED, PROMPT)
    # Upgrades and staged tests may start from an already transformed mode.
    mode['enabledExtensions'] = list(dict.fromkeys(
        NEW if item in (OLD, PREVIOUS) else item for item in extensions if item not in omitted))
    for extension in SHELL_COMPONENTS:
        if extension not in mode['enabledExtensions']:
            mode['enabledExtensions'].append(extension)
    return mode


def login_entry(source):
    # GDM remembers the desktop filename. Keep that ID, the actual session
    # command and DesktopNames so existing accounts and Ubuntu APIs work.
    entry = source.read_text()
    if 'Name=Ubuntu' not in entry.splitlines():
        return entry
    lines = []
    for line in entry.splitlines():
        if line.startswith(('Name[', 'Comment[')):
            continue
        if line == 'Name=Ubuntu':
            line = 'Name=A5OS'
        elif line == 'Comment=This session logs you into Ubuntu':
            line = 'Comment=Sign in to A5OS'
        lines.append(line)
    return '\n'.join(lines) + '\n'


def replace(path, text):
    temporary = path.with_suffix('.a5os-new')
    temporary.write_text(text)
    temporary.replace(path)


def configure():
    # Keep permission dialogs working during an APT-only upgrade or a
    # cancelled migration. Removing /usr/bin/snap triggers configuration again.
    prompting = Path('/usr/bin/snap').exists()
    # dpkg cannot divert a directory. Divert the bundled files individually
    # so Ubuntu can update them and the stock session can be restored offline.
    files = subprocess.check_output(['/usr/bin/dpkg-query', '-W', '-f=${db-fsys:Files}',
                                     'gnome-shell-ubuntu-extensions'], text=True)
    for line in files.splitlines():
        path = Path(line.strip())
        if prompting and path.is_relative_to(SHELL / 'extensions' / PROMPT):
            if saved(path).is_file():
                divert(path, remove=True)
        elif any(path.is_relative_to(root) for root in STOCK) and (path.is_file() or path.is_symlink()):
            divert(path)
    for root in STOCK:
        prune(root)
    if OVERRIDE.exists():
        divert(OVERRIDE)
    if not saved(MODE).exists():
        # Parse before moving the original session definition.
        session(MODE)
        divert(MODE)
    replace(MODE, json.dumps(session(saved(MODE), prompting), indent=4) + '\n')
    if not saved(LOGIN).exists():
        divert(LOGIN)
    replace(LOGIN, login_entry(saved(LOGIN)))
    # Only the catalog indexes are hidden. Existing wallpaper URIs keep working.
    for path in CATALOGS:
        if path.is_file() and not saved(path).exists():
            divert(path)
    verify()


def restore():
    # Include diversions whose target was dropped by a later Ubuntu update.
    lines = subprocess.check_output(['/usr/bin/dpkg-divert', '--list'], text=True,
                                    env=dict(os.environ, LC_ALL='C'))
    for line in lines.splitlines():
        if not line.startswith('diversion of '):
            continue
        path = Path(line.removeprefix('diversion of ').partition(' to ')[0])
        if path not in (MODE, LOGIN, OVERRIDE, *CATALOGS) and not any(path.is_relative_to(root) for root in STOCK):
            continue
        if line != f'diversion of {path} to {saved(path)} by {PACKAGE}':
            continue
        if path in (MODE, LOGIN) and saved(path).exists():
            path.unlink(missing_ok=True)
        divert(path, remove=True)
    prune(BACKUP)


def verify_components(root):
    for uuid in (*SHELL_COMPONENTS, 'lock@a5os'):
        directory = root / uuid
        try:
            metadata = json.loads((directory / 'metadata.json').read_text())
            if (metadata['uuid'] == uuid and '51' in metadata['shell-version']
                    and (directory / 'extension.js').is_file()):
                continue
        except (OSError, ValueError, KeyError, TypeError):
            pass
        sys.exit(f'A5OS Shell component {uuid} is missing or incompatible with GNOME 51.')


def verify():
    verify_components(SHELL / 'extensions')
    if not os.access('/usr/bin/a5os-dock', os.X_OK):
        sys.exit('A5OS Dock is missing.')
    prompting = Path('/usr/bin/snap').exists()
    if (any(root.exists() for root in STOCK if not (prompting and root.name == PROMPT)) or OVERRIDE.exists()
            or json.loads(MODE.read_text()) != session(saved(MODE), prompting)):
        sys.exit('Ubuntu Shell extension retirement is incomplete.')
    if LOGIN.read_text() != login_entry(saved(LOGIN)) or any(path.exists() for path in CATALOGS):
        sys.exit('A5OS session or wallpaper catalog is incomplete.')
    print('A5OS Dock is the Ubuntu session dock.')


if __name__ == '__main__':
    actions = {'configure': configure, 'restore': restore, 'verify': verify}
    if len(sys.argv) != 2 or sys.argv[1] not in actions:
        sys.exit('Usage: dock.py configure | restore | verify')
    actions[sys.argv[1]]()
