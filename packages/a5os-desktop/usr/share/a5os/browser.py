"""Converge Ubuntu Desktop's browser packages on a running, snap-enabled system."""
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

CHROMIUM = 'chromium_chromium.desktop'
LAUNCHER = Path('/var/lib/snapd/desktop/applications') / CHROMIUM
TYPES = ('x-scheme-handler/http', 'x-scheme-handler/https', 'text/html', 'application/xhtml+xml')
ADMIN = [] if os.geteuid() == 0 else ['/usr/bin/sudo']


def snaps():
    result = subprocess.check_output(['/usr/bin/snap', 'list'], text=True, env=dict(os.environ, LC_ALL='C'))
    return {parts[0]: parts[-1] for line in result.splitlines()[1:] if (parts := line.split())}


def firefox_deb():
    query = subprocess.run(['/usr/bin/dpkg-query', '-W', '-f=${db:Status-Status}', 'firefox'],
                           text=True, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    if query.returncode not in (0, 1):
        sys.exit('Could not check the Firefox package.')
    return query.stdout == 'installed'


def check_chromium(inventory):
    if ('chromium' not in inventory or 'disabled' in inventory['chromium']
            or not LAUNCHER.is_file() or not os.access('/snap/bin/chromium', os.X_OK)):
        sys.exit('Chromium or its launcher is unavailable. Check snapd and retry.')
    # Query the Ubuntu session defaults with a clean profile even from a root shell.
    with tempfile.TemporaryDirectory() as home:
        subprocess.run(['/usr/bin/python3', '-I', __file__, 'defaults'], check=True, env={
            'HOME': home, 'PATH': '/usr/bin:/bin', 'XDG_CURRENT_DESKTOP': 'ubuntu:GNOME',
            'XDG_DATA_DIRS': '/usr/share/ubuntu:/usr/share/gnome:/usr/share:/var/lib/snapd/desktop',
        })


def associations(personal):
    from gi.repository import Gio, GioUnix

    browser = GioUnix.DesktopAppInfo.new_from_filename(str(LAUNCHER))
    for mime in TYPES:
        current = Gio.AppInfo.get_default_for_type(mime, False)
        if current and current.get_id() == CHROMIUM:
            continue
        if personal and browser.set_as_default_for_type(mime):
            current = Gio.AppInfo.get_default_for_type(mime, False)
            if current and current.get_id() == CHROMIUM:
                continue
        sys.exit(f'Chromium is not the default for {mime}. Check MIME overrides.')
    if personal:
        shell = Gio.Settings.new('org.gnome.shell')
        favorites = shell.get_user_value('favorite-apps')
        if favorites is not None:
            pins = favorites.unpack()
            updated = [CHROMIUM if name in ('firefox_firefox.desktop', 'firefox.desktop') else name
                       for name in pins]
            if updated != pins:
                shell.set_strv('favorite-apps', list(dict.fromkeys(updated)))
                Gio.Settings.sync()


def snapshot_rows(command, selector):
    output = subprocess.check_output(
        [*ADMIN, '/usr/bin/snap', command, '--abs-time', selector],
        text=True, env=dict(os.environ, LC_ALL='C'))
    if output.strip() == 'No snapshots found.':
        return []
    table = [line.split() for line in output.splitlines() if line.strip()]
    if (len(table) < 2 or table[0] != 'Set Snap Age Version Rev Size Notes'.split()
            or any(len(row) < 7 or not re.fullmatch(r'[1-9][0-9]*', row[0]) for row in table[1:])):
        sys.exit('Could not identify Firefox snapshots. No snapshots were deleted.')
    return table[1:]


def save_firefox():
    previous = {row[0] for row in snapshot_rows('saved', 'firefox')}
    # snap save lists the new set. Never infer ownership from the latest set ID.
    rows = snapshot_rows('save', 'firefox')
    if len(rows) != 1:
        sys.exit('Expected one new Firefox snapshot. Firefox was left installed.')
    snapshot = rows[0]
    if (snapshot[0] in previous or snapshot[1] != 'firefox'
            or len(snapshot) != 7 or snapshot[-1] != '-'):
        sys.exit('Could not identify the new Firefox snapshot. Firefox was left installed.')
    subprocess.run([*ADMIN, '/usr/bin/snap', 'check-snapshot', snapshot[0], 'firefox'], check=True)
    return snapshot


def apply():
    current = snaps()
    if 'chromium' not in current:
        subprocess.run([*ADMIN, '/usr/bin/snap', 'install', 'chromium'], check=True)
        current = snaps()
    check_chromium(current)
    if os.geteuid() != 0:
        associations(personal=True)
    if 'firefox' in current:
        print('Saving a temporary Firefox snapshot for all users until migration succeeds.', flush=True)
        snapshot = save_firefox()
    if firefox_deb():
        # dpkg refuses to break dependencies. Never let a solver remove other packages.
        subprocess.run([*ADMIN, '/usr/bin/dpkg', '--remove', 'firefox'], check=True)
    if 'firefox' in current:
        # Avoid a second automatic snapshot. Keep the checked backup on any failure.
        subprocess.run([*ADMIN, '/usr/bin/snap', 'remove', '--purge', 'firefox'], check=True)
        verify()
        if snapshot_rows('saved', f'--id={snapshot[0]}') != [snapshot]:
            sys.exit('Firefox snapshot changed during migration. Skipping snapshot cleanup.')
        subprocess.run([*ADMIN, '/usr/bin/snap', 'forget', snapshot[0], 'firefox'], check=True)


def verify():
    current = snaps()
    check_chromium(current)
    if 'firefox' in current or firefox_deb():
        sys.exit('Firefox is still installed. Close Firefox and retry the transformation.')
    print('Chromium is the Ubuntu session default. Firefox is absent.')


if __name__ == '__main__':
    try:
        if sys.argv[1:] == ['defaults']:
            associations(personal=False)
        elif sys.argv[1:] == ['apply']:
            apply()
        elif sys.argv[1:] == ['verify']:
            verify()
        else:
            sys.exit('Usage: browser.py apply | verify')
    except (OSError, subprocess.CalledProcessError) as error:
        sys.exit(f'Browser setup failed. {error}')
