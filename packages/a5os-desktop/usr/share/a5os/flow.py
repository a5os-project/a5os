"""Check the torrent and magnet handler of a new account."""
import os
import sys
import tempfile

DESKTOP = 'io.flowtorrent.Flow.desktop'
TYPES = ('application/x-bittorrent', 'x-scheme-handler/magnet')


def verify():
    from gi.repository import Gio

    for mime in TYPES:
        current = Gio.AppInfo.get_default_for_type(mime, False)
        if not current or current.get_id() != DESKTOP:
            sys.exit(f'Flow is not the default for {mime}. Check MIME overrides.')


if __name__ == '__main__':
    if sys.argv[1:] != ['verify']:
        sys.exit('Usage: flow.py verify')
    with tempfile.TemporaryDirectory() as home:
        os.environ.update(HOME=home, XDG_CONFIG_HOME=home, XDG_DATA_HOME=home,
                          XDG_CACHE_HOME=home, XDG_CONFIG_DIRS='/etc/xdg',
                          XDG_CURRENT_DESKTOP='A5OS:GNOME',
                          XDG_DATA_DIRS='/usr/share/a5os:/usr/share/gnome:/usr/share')
        verify()
    print('Flow is the A5OS default for torrent files and magnet links.')
