"""Provision Chromium from Flathub for all users and check a new account's browser."""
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
TYPES = ('x-scheme-handler/http', 'x-scheme-handler/https', 'text/html', 'application/xhtml+xml')
FLATPAK = '/usr/bin/flatpak'


def check_remote():
    remotes = json.loads(subprocess.check_output(
        [FLATPAK, 'remotes', '--system', '--show-disabled', '--columns=name,url,options', '--json'],
        env=dict(os.environ, LC_ALL='C')))
    for remote in remotes:
        if remote['name'] == 'flathub':
            if (remote['url'].rstrip('/') not in ('https://dl.flathub.org/repo', 'https://flathub.org/repo')
                    or any(flag in remote['options'] for flag in ('disabled', 'no-gpg-verify'))):
                sys.exit('Review the existing system Flathub remote. It was left unchanged.')
            return
    sys.exit('The system Flathub remote is missing.')


def verify():
    check_remote()
    origin = subprocess.check_output(
        [FLATPAK, 'info', '--system', '--show-origin', APP, 'stable'], text=True).strip()
    if origin != 'flathub' or not LAUNCHER.is_file():
        sys.exit('Expected stable Chromium from system Flathub and its exported launcher.')
    with tempfile.TemporaryDirectory() as home:
        subprocess.run(['/usr/bin/python3', '-I', __file__, 'defaults'], check=True, env={
            'HOME': home, 'PATH': '/usr/bin:/bin', 'XDG_CURRENT_DESKTOP': 'A5OS:GNOME',
            'XDG_DATA_DIRS': f'/usr/share/a5os:/usr/share/gnome:{EXPORTS}:/usr/share',
        })


def defaults():
    from gi.repository import Gio, GioUnix

    browser = GioUnix.DesktopAppInfo.new_from_filename(str(LAUNCHER))
    if not browser or browser.get_id() != CHROMIUM or browser.get_executable() != FLATPAK:
        sys.exit('Invalid Chromium Flatpak launcher.')
    for mime in TYPES:
        current = Gio.AppInfo.get_default_for_type(mime, False)
        if not current or current.get_id() != CHROMIUM:
            sys.exit(f'Chromium is not the default for {mime}. Check MIME overrides.')


def apply():
    if os.geteuid() != 0:
        sys.exit('Run browser.py apply as root while preparing the system.')
    repo = Path(__file__).with_name('flathub.flatpakrepo')
    subprocess.run([FLATPAK, 'remote-add', '--system', '--if-not-exists',
                    '--from', 'flathub', str(repo)], check=True)
    check_remote()
    if subprocess.run([FLATPAK, 'info', '--system', APP, 'stable'],
                      stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode:
        subprocess.run([FLATPAK, 'install', '--system', '--noninteractive',
                        '-y', 'flathub', APP + '//stable'], check=True)
    verify()


if __name__ == '__main__':
    try:
        if sys.argv[1:] == ['defaults']:
            defaults()
        elif sys.argv[1:] == ['apply']:
            apply()
        elif sys.argv[1:] == ['verify']:
            verify()
            print('Flathub Chromium is the A5OS session default.')
        else:
            sys.exit('Usage: browser.py apply | verify')
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        sys.exit(f'Browser setup failed. {error}')
