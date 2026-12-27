"""Converge Ubuntu Desktop's browser packages on a running, snap-enabled system."""
import os
from pathlib import Path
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


def apply():
    current = snaps()
    if 'chromium' not in current:
        subprocess.run([*ADMIN, '/usr/bin/snap', 'install', 'chromium'], check=True)
        current = snaps()
    check_chromium(current)
    if os.geteuid() != 0:
        associations(personal=True)
    if 'firefox' in current:
        print('Saving a Firefox snapshot for all users before removal.', flush=True)
        subprocess.run([*ADMIN, '/usr/bin/snap', 'save', 'firefox'], check=True)
    if firefox_deb():
        # dpkg refuses to break dependencies. Never let a solver remove other packages.
        subprocess.run([*ADMIN, '/usr/bin/dpkg', '--remove', 'firefox'], check=True)
    if 'firefox' in current:
        subprocess.run([*ADMIN, '/usr/bin/snap', 'remove', 'firefox'], check=True)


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
