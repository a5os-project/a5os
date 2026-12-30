"""Three isolated native Ayatana clients sharing one bus connection."""
import ctypes as c
import os
from pathlib import Path

assert os.environ['WAYLAND_DISPLAY'] == 'a5os-tray-test'
assert os.environ['GSETTINGS_BACKEND'] == 'keyfile'
gtk = c.CDLL('libgtk-3.so.0')
lib = c.CDLL('libayatana-appindicator3.so.1')
gobject = c.CDLL('libgobject-2.0.so.0')
gtk.gtk_init(None, None)
gtk.gtk_menu_new.restype = c.c_void_p
gtk.gtk_menu_item_new_with_label.restype = c.c_void_p
lib.app_indicator_new.restype = c.c_void_p
indicators = []


@c.CFUNCTYPE(None, c.c_void_p, c.c_void_p)
def activate(*_):
    Path.home().joinpath('activated').touch()
    for indicator in indicators:
        lib.app_indicator_set_status(indicator, 0)


for i, icon in enumerate([b'mail-unread-symbolic', b'folder-symbolic', b'audio-x-generic-symbolic']):
    ind = c.c_void_p(lib.app_indicator_new(f'tray-fixture-{i}'.encode(), icon, 0))
    indicators.append(ind)
    menu = c.c_void_p(gtk.gtk_menu_new())
    item = c.c_void_p(gtk.gtk_menu_item_new_with_label(b'Hide examples'))
    gobject.g_signal_connect_data(item, b'activate', activate, None, None, 0)
    gtk.gtk_menu_shell_append(menu, item)
    gtk.gtk_widget_show_all(menu)
    lib.app_indicator_set_menu(ind, menu)
    lib.app_indicator_set_status(ind, 1)
gtk.gtk_main()
