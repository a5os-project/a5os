"""A window that stands in for a terminal with a client inside."""
from pathlib import Path
import subprocess
import sys

import gi
gi.require_version('Gtk', '4.0')
from gi.repository import Gtk  # noqa: E402

name = sys.argv[1]
app = Gtk.Application(application_id=f'org.a5os.AgentsTest.{name}')


def activate(_):
    window = Gtk.ApplicationWindow(application=app, title=name, default_width=300, default_height=200)
    window.present()
    # The client is a grandchild of the window, like a program in a shell.
    child = subprocess.Popen(['sh', '-c', 'sleep 60 & echo $!; wait'], stdout=subprocess.PIPE, text=True)
    pid = child.stdout.readline().strip()
    Path.home().joinpath(f'{name}.pid').write_text(pid)


app.connect('activate', activate)
app.run()
