"""XEmbed client on the test compositor's private XWayland display."""
import os
import gi

assert os.environ['WAYLAND_DISPLAY'] == 'a5os-tray-test'
assert os.environ['DISPLAY'] and os.environ['XAUTHORITY'].startswith(os.environ['XDG_RUNTIME_DIR'])
gi.require_version('Gtk', '3.0')
from gi.repository import Gtk

icon = Gtk.StatusIcon.new_from_icon_name('mail-unread')
icon.connect('activate', lambda *_: Gtk.main_quit())
icon.set_visible(True)
Gtk.main()
