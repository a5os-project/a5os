"""Check that the A5OS session and its GNOME Shell components are complete."""
import os
from pathlib import Path
import subprocess
import sys
import sysconfig

SHARE = Path('/usr/share')
SHELL = SHARE / 'gnome-shell'
LOGIN = SHARE / 'wayland-sessions/a5os.desktop'
SESSION = Path(__file__).resolve().parents[2] / 'lib/a5os/session'


def verify():
    subprocess.run([SESSION, 'verify', SHELL], check=True)
    for name, path in (('Dock', '/usr/bin/a5os-dock'), ('Dictation', '/usr/lib/a5os/dictation'),
                       ('Tray', '/usr/lib/a5os/tray')):
        if not os.access(path, os.X_OK):
            sys.exit(f'A5OS {name} is missing.')
    for helper in ('actions', 'agent-actions', 'recognize', 'agent-state', 'agent-sandbox'):
        if not os.access(f'/usr/lib/a5os/{helper}', os.X_OK):
            sys.exit('A5OS agent support is incomplete.')
    lib = Path('/usr/lib') / sysconfig.get_config_var('MULTIARCH')
    for name in ('Tiling', 'Switcher'):
        if not ((lib / f'liba5os_{name.lower()}.so').is_file()
                and (lib / f'girepository-1.0/A5{name}-1.0.typelib').is_file()):
            sys.exit(f'A5OS {name} is missing.')
    if ('Exec=/usr/bin/gnome-session --session=a5os' not in LOGIN.read_text().splitlines()
            or not (SHARE / 'gnome-session/sessions/a5os.session').is_file()
            or not (SHARE / 'xdg-desktop-portal/a5os-portals.conf').is_file()
            or not Path('/usr/lib/systemd/user/gnome-session@a5os.target.d/50-a5os.conf').is_file()):
        sys.exit('The A5OS session is incomplete.')
    print('A5OS session and Shell components verified.')


if __name__ == '__main__':
    if sys.argv[1:] != ['verify']:
        sys.exit('Usage: dock.py verify')
    verify()
