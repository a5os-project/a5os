"""A plain window that the wallpaper test can move and maximize."""
import gi
gi.require_version('Gtk', '4.0')
from gi.repository import Gtk

app = Gtk.Application(application_id='org.a5os.BackdropWindow')
app.connect('activate', lambda app: Gtk.ApplicationWindow(application=app, default_width=300, default_height=200).present())
app.run()
