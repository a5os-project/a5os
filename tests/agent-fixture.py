"""A small GTK window for the desktop tools tests. Prints nothing private."""
import sys

import gi
gi.require_version('Gtk', '4.0')
from gi.repository import Gdk, Gio, GLib, Gtk  # noqa: E402


def build(app):
    css = Gtk.CssProvider()
    css.load_from_string('.deep { padding: 14px; border: 2px solid red; }')
    Gtk.StyleContext.add_provider_for_display(Gdk.Display.get_default(), css, 600)
    window = Gtk.ApplicationWindow(application=app, title='Fixture', default_width=640, default_height=800)
    box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
    window.set_child(box)
    status = Gtk.Label(label='Ready')

    # Each press replaces the button, as many apps do when they refresh.
    slot = Gtk.Box()
    presses = [0]

    def save(*_):
        presses[0] += 1
        status.set_label(f'Saved {presses[0]}')
        slot.remove(slot.get_first_child())
        rebuild()

    def rebuild():
        button = Gtk.Button(label='Save')
        button.connect('clicked', save)
        slot.append(button)

    rebuild()
    rename = Gtk.Button(label='Rename')
    rename.connect('clicked', lambda button: button.set_label('Renamed'))
    later = Gtk.Button(label='Later')
    later.connect('clicked', lambda _: GLib.timeout_add(700, lambda: status.set_label('Arrived') and False))
    hang = Gtk.Switch()
    hang.update_property([Gtk.AccessibleProperty.LABEL], ['Hang'])
    hang.connect('notify::active', lambda *_: GLib.usleep(3_500_000))
    # GTK answers a press of this one only after the handler returns.
    freeze = Gtk.Expander(label='Freeze')
    freeze.connect('notify::expanded', lambda *_: GLib.usleep(2_500_000))
    leave = Gtk.Button(label='Leave')
    leave.connect('clicked', lambda _: app.quit())
    title = Gtk.Entry(text='hello')
    title.update_property([Gtk.AccessibleProperty.LABEL], ['Title'])
    title.connect('activate', lambda _: status.set_label('Submitted'))
    password = Gtk.PasswordEntry(text='s3cret')
    password.update_property([Gtk.AccessibleProperty.LABEL], ['Password'])
    masked = Gtk.Entry(text='s3cret', visibility=False)
    masked.update_property([Gtk.AccessibleProperty.LABEL], ['Code'])
    short = Gtk.Entry(max_length=3)
    short.update_property([Gtk.AccessibleProperty.LABEL], ['Short'])
    for widget in (status, slot, rename, later, hang, freeze, leave, Gtk.Button(label='Off', sensitive=False),
                   Gtk.Button(label='Twin'), Gtk.Button(label='Twin'), title, password, masked, short,
                   Gtk.DrawingArea(content_height=20)):
        box.append(widget)

    menu = Gio.Menu()
    menu.append('Archive', 'app.archive')
    archive = Gio.SimpleAction.new('archive')
    archive.connect('activate', lambda *_: status.set_label('Archived'))
    app.add_action(archive)
    box.append(Gtk.MenuButton(label='More', menu_model=menu))

    # GTK reports these rows 48 pixels away from where it draws them.
    deep = box
    for _ in range(3):
        inner = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        inner.add_css_class('deep')
        deep.append(inner)
        deep = inner
    other = Gtk.ListBox()
    for name in ('Red', 'Green'):
        other.append(Gtk.Label(label=name))
    other.connect('row-activated', lambda *_: status.set_label('Wrong list'))
    deep.append(other)
    rows = Gtk.ListBox()
    for name in ('Alpha', 'Beta', 'Gamma'):
        rows.append(Gtk.Label(label=name))
    rows.connect('row-activated', lambda _, row: status.set_label(f'Opened {row.get_child().get_label()}'))
    deep.append(rows)
    check = Gtk.CheckButton(label='Remember')
    deep.append(check)
    size = Gtk.DropDown.new_from_strings(['Small', 'Medium', 'Large'])
    size.connect('notify::selected', lambda *_: status.set_label(f'Size {size.get_selected()}'))
    deep.append(size)
    window.present()


app = Gtk.Application(application_id='org.a5os.AgentFixture', flags=Gio.ApplicationFlags.NON_UNIQUE)
app.connect('activate', build)
app.run(sys.argv[:1])
