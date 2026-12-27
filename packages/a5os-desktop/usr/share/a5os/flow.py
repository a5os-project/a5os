"""Configure the invoking account and verify Ubuntu's clean-profile defaults."""
import os
import sys
import tempfile

DESKTOP = 'io.flowtorrent.Flow.desktop'
TYPES = ('application/x-bittorrent', 'x-scheme-handler/magnet')


def associations(personal):
    from gi.repository import Gio, GioUnix

    flow = GioUnix.DesktopAppInfo.new(DESKTOP)
    for mime in TYPES:
        current = Gio.AppInfo.get_default_for_type(mime, False)
        if personal and (not current or current.get_id() != DESKTOP):
            flow.set_as_default_for_type(mime)
            current = Gio.AppInfo.get_default_for_type(mime, False)
        if not current or current.get_id() != DESKTOP:
            sys.exit(f'Flow is not the default for {mime}. Check MIME overrides.')


if __name__ == '__main__':
    if sys.argv[1:] == ['apply']:
        if os.geteuid() != 0:
            associations(True)
    elif sys.argv[1:] == ['verify']:
        with tempfile.TemporaryDirectory() as home:
            os.environ.update(HOME=home, XDG_CONFIG_HOME=home, XDG_DATA_HOME=home,
                              XDG_CACHE_HOME=home, XDG_CONFIG_DIRS='/etc/xdg',
                              XDG_CURRENT_DESKTOP='ubuntu:GNOME',
                              XDG_DATA_DIRS='/usr/share/ubuntu:/usr/share/gnome:/usr/share')
            associations(False)
        print('Flow is the Ubuntu default for torrent files and magnet links.')
    else:
        sys.exit('Usage: flow.py apply | verify')
