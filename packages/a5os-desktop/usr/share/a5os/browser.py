"""Find the browser for a link, offer Chromium from Flathub and check the defaults.

Chromium is not part of the installation. Until someone installs it, A5OS's own
launcher with the same desktop ID answers links, the shortcut and the dock pin.
Flatpak exports to a directory that comes first, so its launcher then takes over.
"""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

APP = 'org.chromium.Chromium'
CHROMIUM = APP + '.desktop'
EXPORTS = Path('/var/lib/flatpak/exports/share')
LAUNCHER = EXPORTS / 'applications' / CHROMIUM
OFFER = Path('/usr/share/applications') / CHROMIUM
TYPES = ('x-scheme-handler/http', 'x-scheme-handler/https', 'text/html', 'application/xhtml+xml')
FLATPAK = '/usr/bin/flatpak'
PYTHON = '/usr/bin/python3'
WELCOME = Path(__file__).with_name('welcome') / 'welcome.py'


def flatpak(*args):
    return subprocess.check_output([FLATPAK, *args], text=True, env=dict(os.environ, LC_ALL='C'))


def check_remote():
    remotes = json.loads(flatpak('remotes', '--system', '--show-disabled', '--columns=name,url,options', '--json'))
    for remote in remotes:
        if remote['name'] == 'flathub':
            if (remote['url'].rstrip('/') not in ('https://dl.flathub.org/repo', 'https://flathub.org/repo')
                    or any(flag in remote['options'] for flag in ('disabled', 'no-gpg-verify'))):
                raise ValueError('Review the existing system Flathub remote. It was left unchanged.')
            return
    raise ValueError('The system Flathub remote is missing.')


def installed():
    """Whether the system has Chromium. Any copy must be Flathub's stable one."""
    listed = [line.split('\t') for line in
              flatpak('list', '--system', '--app', '--columns=application,branch,origin').splitlines()]
    copies = [entry[1:] for entry in listed if entry[0] == APP]
    if not copies and not os.path.lexists(LAUNCHER):
        return False
    if ['stable', 'flathub'] not in copies or not LAUNCHER.is_file():
        raise ValueError('Expected stable Chromium from system Flathub and its exported launcher.')
    return True


def verify():
    """Return whether Chromium is installed. Fail if it, Flathub or the defaults are wrong."""
    check_remote()
    present = installed()
    with tempfile.TemporaryDirectory() as home:
        subprocess.run([PYTHON, '-I', __file__, 'defaults', str(LAUNCHER if present else OFFER)], check=True, env={
            'HOME': home, 'PATH': '/usr/bin:/bin', 'XDG_CURRENT_DESKTOP': 'A5OS:GNOME',
            'XDG_DATA_DIRS': f'/usr/share/a5os:/usr/share/gnome:{EXPORTS}:/usr/share',
        })
    return present


def defaults(launcher):
    from gi.repository import Gio, GioUnix

    browser = GioUnix.DesktopAppInfo.new_from_filename(launcher)
    if not browser or browser.get_id() != CHROMIUM or browser.get_executable() != (
            FLATPAK if launcher == str(LAUNCHER) else PYTHON):
        sys.exit(f'Invalid Chromium launcher {launcher}.')
    for mime in TYPES:
        current = Gio.AppInfo.get_default_for_type(mime, False)
        if not current or current.get_filename() != launcher:
            sys.exit(f'{launcher} is not the default for {mime}. Check MIME overrides.')


def add_remote():
    """Prepare a system for Flathub. The definition is local, so this works offline."""
    if os.geteuid() != 0:
        sys.exit('Run browser.py remote as root.')
    repo = Path(__file__).with_name('flathub.flatpakrepo')
    subprocess.run([FLATPAK, 'remote-add', '--system', '--if-not-exists',
                    '--from', 'flathub', str(repo)], check=True)
    check_remote()


def chromium():
    """The launcher of an installed Chromium, for everyone or for this account."""
    from gi.repository import GioUnix

    for find, name in ((GioUnix.DesktopAppInfo.new, CHROMIUM),
                       (GioUnix.DesktopAppInfo.new_from_filename, str(LAUNCHER))):
        try:
            app = find(name)
        except TypeError:
            continue
        if app and app.get_executable() in (FLATPAK, 'flatpak'):
            return app
    return None


def other():
    """The browser this account chose, or else any other that is installed."""
    from gi.repository import Gio

    chosen = Gio.AppInfo.get_default_for_type(TYPES[1], False)
    if chosen and chosen.get_id() != CHROMIUM:
        return chosen
    for app in Gio.AppInfo.get_all_for_type(TYPES[1]):
        if app.get_id() != CHROMIUM and 'WebBrowser' in (app.get_categories() or '').split(';'):
            return app
    return None


def open_uris(uris):
    from gi.repository import Gio

    app = chromium() or other()
    if app:
        app.launch_uris(uris, None)
        # Some browsers start through D-Bus. Send the request before this process ends.
        Gio.bus_get_sync(Gio.BusType.SESSION, None).flush_sync(None)
    else:
        os.execv(PYTHON, [PYTHON, '-I', str(WELCOME), '--browser', *uris])


if __name__ == '__main__':
    try:
        if sys.argv[1:2] == ['defaults'] and len(sys.argv) == 3:
            defaults(sys.argv[2])
        elif sys.argv[1:] == ['remote']:
            add_remote()
        elif sys.argv[1:] == ['verify']:
            print('Flathub Chromium is the A5OS session default.' if verify() else
                  'Chromium is not installed. Links and the dock lead to the offer to install it.')
        elif sys.argv[1:2] == ['open']:
            open_uris(sys.argv[2:])
        else:
            sys.exit('Usage: browser.py remote | verify | open [URI...]')
    except (OSError, ValueError, RuntimeError, subprocess.CalledProcessError) as error:
        sys.exit(f'Browser setup failed. {error}')
