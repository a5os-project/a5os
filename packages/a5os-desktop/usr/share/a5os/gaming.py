"""Set up Steam from Flathub and check what games need from this computer.

check     List what is there and what is missing. Changes nothing. Exit code 1
          means that something is missing.
review    Explain the state and offer the setup, in a terminal.
"""
import argparse
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import sys
import textwrap

HERE = Path(__file__).resolve().parent
FLATPAK = '/usr/bin/flatpak'
STEAM = 'com.valvesoftware.Steam'
GRAPHICS = 'org.freedesktop.Platform.GL32.'
RULES = [Path(base, 'udev/rules.d') for base in ('/etc', '/usr/lib')]
NTSYNC = Path('/dev/ntsync')
nvidia = runpy.run_path(str(HERE / 'nvidia.py'))
browser = runpy.run_path(str(HERE / 'browser.py'))
confirm, as_root, installed = (nvidia[name] for name in ('confirm', 'as_root', 'installed'))


def say(text):
    """Print to stderr. The terminal itself would break lines inside words."""
    width = min(shutil.get_terminal_size().columns, 90)
    print(*(textwrap.fill(line, width) for line in text.split('\n')), sep='\n', file=sys.stderr)


def flatpak(*args):
    return subprocess.run([FLATPAK, *args], check=True, stdout=subprocess.PIPE, text=True,
                          env=dict(os.environ, LC_ALL='C')).stdout


def steam():
    """Return where Steam comes from: a Flatpak installation, 'debian' or None."""
    for line in flatpak('list', '--app', '--columns=application,installation').splitlines():
        name, _, place = line.partition('\t')
        if name == STEAM:
            return place
    # Debian's package and Valve's own. Both bring their 32-bit libraries.
    return 'debian' if installed('steam-installer') or installed('steam-launcher') else None


def scope(place):
    return f'--{place}' if place in ('system', 'user') else f'--installation={place}'


def graphics(place):
    """Check Steam's installation, including the runtime branch for Mesa."""
    drivers = flatpak('--gl-drivers').split()
    if not drivers:
        raise ValueError('Flatpak did not report a graphics driver.')
    driver = GRAPHICS + drivers[0]
    location = scope(place)
    # NVIDIA embeds the driver version in its ID. Mesa keeps the same ID
    # across different, incompatible Freedesktop runtime branches.
    branch = None
    if drivers[0] == 'default':
        branch = flatpak('info', location, '--show-runtime', STEAM).strip().rsplit('/', 1)[-1]
    for line in flatpak('list', location, '--runtime', '--columns=application,branch').splitlines():
        name, _, version = line.partition('\t')
        if name == driver and (branch is None or version == branch):
            return None
    return driver


def helpers():
    """Return Debian's packages for what the sandbox cannot set up itself."""
    names = []
    if not any(rule for folder in RULES for rule in folder.glob('*steam-input.rules')):
        names.append('steam-devices')
    if not NTSYNC.exists() and not installed('ntsync-autoload'):
        names.append('ntsync-autoload')
    return names


def report():
    """Print the state. Return the missing packages, Steam's place and its missing driver."""
    packages, place = helpers(), steam()
    driver = graphics(place) if place not in (None, 'debian') else None
    for name, missing in (('Steam', place is None),
                          ('Controller access', 'steam-devices' in packages),
                          ('Kernel support for Windows games (ntsync)', 'ntsync-autoload' in packages)):
        say(f'{"Missing" if missing else "Ready  "}  {name}')
    if 'ntsync-autoload' not in packages and not NTSYNC.exists():
        say('         ntsync starts with the next restart')
    if place not in (None, 'debian'):
        say(f'{"Missing" if driver else "Ready  "}  32-bit graphics driver for Steam')
    cards = [nvidia['bound'](card) for card in nvidia['graphics_devices'](nvidia['PCI'])]
    if cards and 'nvidia' not in cards:
        say('\nNVIDIA’s driver is not running, so most games will be slow or fail to start. Check it in '
            'Settings → About → NVIDIA Driver.')
    return packages, place, driver


def review():
    packages, place, driver = report()
    if not (packages or driver) and place:
        say('\nThis computer is set up for games. Open Steam from Start.')
        return 0
    say('')
    if not place:
        browser['check_remote']()
        say('Steam comes from Flathub, for every account on this computer. The Flathub community packages it, '
            'not Valve. It needs up to 2 GB, before any games.')
    if packages:
        say(f'Debian’s {" and ".join(packages)} will be installed too. That needs your password.')
    if driver:
        say('Steam’s copy of the graphics driver does not match this computer. Flatpak will fetch the right one.')
    if not confirm('Set this up now?'):
        return 0
    if packages:
        # Never remove other software. APT asks if it needs more than these.
        if as_root('/usr/bin/apt-get', '--no-remove', '--no-install-recommends', 'install', *packages):
            say('\nNothing was set up. If APT could not find a file, run sudo apt update and try again.')
            return 1
        if 'ntsync-autoload' in packages:
            # The package loads it at every start. This saves a restart now.
            as_root('/usr/sbin/modprobe', '--quiet', 'ntsync')
    if not place or driver:
        # Either command also fetches the 32-bit libraries and drivers that are missing.
        command = (['install', '--system', '-y', 'flathub', STEAM + '//stable'] if not place else
                   ['update', scope(place), '-y', STEAM])
        if subprocess.run([FLATPAK, *command], check=False).returncode:
            say('\nFlatpak did not finish. Check your connection and free space, then open Gaming Setup again.')
            return 1
    say('')
    packages, place, driver = report()
    if packages or driver or not place:
        say('\nSomething is still missing. Restart the computer and open Gaming Setup again.')
        return 1
    say('\nDone. Open Steam from Start and sign in. It fetches Proton for Windows games by itself.')
    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('action', choices=('check', 'review'))
    action = parser.parse_args().action
    if action == 'review' and not sys.stdin.isatty():
        return 'Run the gaming setup in a terminal.'
    try:
        if action == 'check':
            packages, place, driver = report()
            return int(bool(packages or driver or not place))
        result = review()
    except (OSError, ValueError, subprocess.CalledProcessError, SystemExit) as error:
        say(f'Gaming Setup stopped. {error}')
        result = 1
    if action == 'review':
        input('\nPress Enter to close. ')  # The launcher opens this in its own window.
    return result


if __name__ == '__main__':
    sys.exit(main())
