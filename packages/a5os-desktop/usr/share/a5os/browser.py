"""Provision system-wide Chromium from Flathub and check Ubuntu session defaults."""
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
ADMIN = [] if os.geteuid() == 0 else ['/usr/bin/sudo']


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


def check_chromium():
    check_remote()
    origin = subprocess.check_output(
        [FLATPAK, 'info', '--system', '--show-origin', APP, 'stable'], text=True).strip()
    if origin != 'flathub' or not LAUNCHER.is_file():
        sys.exit('Expected stable Chromium from system Flathub and its exported launcher.')
    # The current session can predate Flatpak's environment generator.
    with tempfile.TemporaryDirectory() as home:
        subprocess.run(['/usr/bin/python3', '-I', __file__, 'defaults'], check=True, env={
            'HOME': home, 'PATH': '/usr/bin:/bin', 'XDG_CURRENT_DESKTOP': 'ubuntu:GNOME',
            'XDG_DATA_DIRS': f'/usr/share/ubuntu:/usr/share/gnome:{EXPORTS}:/usr/share',
        })


def associations(personal):
    from gi.repository import Gio, GioUnix

    browser = GioUnix.DesktopAppInfo.new_from_filename(str(LAUNCHER))
    if not browser or browser.get_id() != CHROMIUM or browser.get_executable() != FLATPAK:
        sys.exit('Invalid Chromium Flatpak launcher.')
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
            replacements = {
                'firefox_firefox.desktop': CHROMIUM, 'firefox.desktop': CHROMIUM,
                'chromium_chromium.desktop': CHROMIUM,
                'snap-store_snap-store.desktop': 'org.gnome.Software.desktop',
                'firmware-updater_firmware-updater.desktop': 'org.gnome.Firmware.desktop',
            }
            updated = [replacements.get(name, name) for name in pins]
            if updated != pins:
                shell.set_strv('favorite-apps', list(dict.fromkeys(updated)))
                Gio.Settings.sync()


def apply():
    repo = Path(__file__).with_name('flathub.flatpakrepo')
    subprocess.run([*ADMIN, FLATPAK, 'remote-add', '--system', '--if-not-exists',
                    '--from', 'flathub', str(repo)], check=True)
    check_remote()
    if subprocess.run([FLATPAK, 'info', '--system', APP, 'stable'],
                      stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode:
        subprocess.run([*ADMIN, FLATPAK, 'install', '--system', '--noninteractive',
                        '-y', 'flathub', APP + '//stable'], check=True)
    check_chromium()
    if os.geteuid() != 0:
        data = os.environ.get('XDG_DATA_DIRS') or '/usr/local/share:/usr/share'
        os.environ['XDG_DATA_DIRS'] = f'{data}:{EXPORTS}'
        associations(personal=True)


if __name__ == '__main__':
    try:
        if sys.argv[1:] == ['defaults']:
            associations(personal=False)
        elif sys.argv[1:] == ['apply']:
            apply()
        elif sys.argv[1:] == ['verify']:
            check_chromium()
            print('Flathub Chromium is the Ubuntu session default.')
        else:
            sys.exit('Usage: browser.py apply | verify')
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        sys.exit(f'Browser setup failed. {error}')
