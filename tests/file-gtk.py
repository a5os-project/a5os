"""Ensure an ordinary GTK attachment request reaches the staged chooser."""
import sys
import gi
gi.require_version("Gtk", "4.0")
from gi.repository import GLib, Gtk

_, method, title, source = sys.argv
assert method == 'OpenFile'
loop = GLib.MainLoop()
result = []


def selected(dialog, response):
    try:
        files = dialog.open_multiple_finish(response)
        result.extend(file.get_path() for file in files)
    finally:
        loop.quit()


Gtk.init()
dialog = Gtk.FileDialog(title=title)
dialog.open_multiple(None, None, selected)
GLib.timeout_add_seconds(12, loop.quit)
loop.run()
assert result == [source], result
