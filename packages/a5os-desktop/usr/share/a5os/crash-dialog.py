"""Style Ubuntu's automatic Apport GTK dialog without a second crash watcher."""
import os
import runpy
import subprocess

from gi.repository import Gio, GLib

NOTIFIER = '/usr/lib/update-notifier/update-notifier-crash'
FRONTEND = '/usr/share/apport/apport-gtk'


def enabled():
    # Query the running session, including per-user opt-outs and lock mode.
    bus = Gio.bus_get_sync(Gio.BusType.SESSION)
    info, = bus.call_sync(
        'org.gnome.Shell', '/org/gnome/Shell', 'org.gnome.Shell.Extensions',
        'GetExtensionInfo', GLib.Variant('(s)', ('system@a5os',)),
        GLib.VariantType.new('(a{sv})'), Gio.DBusCallFlags.NO_AUTO_START, 1000, None,
    ).unpack()
    return info.get('state') == 1


def pending():
    # Match update-notifier-crash on Ubuntu 26.10. Leave system reports and
    # every other path to that script. Never log checkreports' output.
    return (os.access('/usr/bin/whoopsie', os.X_OK)
            and subprocess.run(['/usr/bin/systemctl', '-q', 'is-enabled', 'whoopsie'],
                               check=False).returncode == 0
            and subprocess.run(['/usr/share/apport/apport-checkreports'],
                               stdout=subprocess.DEVNULL, check=False).returncode == 0)


def decorate(app, gtk, gdk):
    # Keep Apport's translated messages, buttons, default focus, details and
    # consent handling. Only change the arrangement of its existing widgets.
    from gi.repository import Atk, Pango

    window = app.w('dialog_crash_new')
    display = window.get_display()
    areas = [display.get_monitor(i).get_workarea() for i in range(display.get_n_monitors())]
    compact = any(area.width < 490 for area in areas)
    if any(area.height < 740 for area in areas):
        app.w('details_scrolledwindow').set_size_request(-1, 120)
    width = 24 if compact else 36
    title = window.get_title()
    window.set_border_width(14 if compact else 20)

    def present(widget):
        widget.set_title(title)
        icon = app.w('application_icon')
        icon.set_from_icon_name('dialog-error-symbolic', gtk.IconSize.DIALOG)
        icon.set_pixel_size(34)

    def dismiss(widget, event):
        if event.keyval != gdk.KEY_Escape:
            return False
        widget.close()
        return True

    # Apply before GTK measures the first window, and on reuse for later reports.
    window.connect('realize', present)
    window.connect('show', present)
    window.connect('key-press-event', dismiss)
    for name in ('box4', 'box2'):
        app.w(name).set_orientation(gtk.Orientation.VERTICAL)
    for name in ('application_icon', 'box6', 'box7'):
        app.w(name).set_halign(gtk.Align.CENTER)
    for name in ('title_label', 'subtitle_label', 'send_problem_notice_label'):
        label = app.w(name)
        label.set_justify(gtk.Justification.CENTER)
        label.set_xalign(0.5)
        label.set_max_width_chars(width)
        label.set_line_wrap_mode(Pango.WrapMode.WORD_CHAR)
    for name in ('remember_send_report_choice', 'ignore_future_problems', 'relaunch_app'):
        label = app.w(name).get_child()
        label.set_line_wrap(True)
        label.set_max_width_chars(width)
    app.w('box3').set_homogeneous(True)
    app.w('box3').set_spacing(12)
    app.w('show_details').set_relief(gtk.ReliefStyle.NONE)
    window.get_accessible().set_role(Atk.Role.DIALOG)
    app.w('application_icon').get_style_context().add_class('a5os-crash-icon')
    window.get_style_context().add_class('a5os-crash')
    settings = gtk.Settings.get_default()
    a11y = Gio.Settings.new('org.gnome.desktop.a11y.interface')
    if settings.props.gtk_theme_name == 'A5OS' and not a11y.get_boolean('high-contrast'):
        desktop = Gio.Settings.new('org.gnome.desktop.interface')
        dark = desktop.get_string('color-scheme') == 'prefer-dark'
        settings.props.gtk_application_prefer_dark_theme = dark
        window.get_style_context().add_class('error-dark' if dark else 'error-light')
    css = gtk.CssProvider()
    css.load_from_data(b"""
        .a5os-crash button { border-radius: 10px; min-height: 34px; font-weight: 600; }
        .a5os-crash { border-radius: 0 0 16px 16px; }
        .a5os-crash decoration {
            border-radius: 16px;
            box-shadow: 0 4px 10px rgba(0,0,0,.20);
        }
        .a5os-crash headerbar { min-height: 40px; border-radius: 16px 16px 0 0; }
        .a5os-crash.error-dark { background-color: #17171f; color: #f7f7fa; }
        .a5os-crash.error-light { background-color: #f7f7fa; color: #24242e; }
        .a5os-crash.error-dark .a5os-crash-icon { color: #ff9566; }
        .a5os-crash.error-light .a5os-crash-icon { color: #aa4922; }
    """)
    gtk.StyleContext.add_provider_for_screen(window.get_screen(), css,
                                             gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)


def prepare():
    # apport-gtk is a Python entry point, not an importable module. Construct
    # its actual UI before letting it process any report.
    frontend = runpy.run_path(FRONTEND)
    gtk, gdk = frontend['Gtk'], frontend['Gdk']
    if not gdk.Display.get_default():
        return None
    app = frontend['GTKUserInterface']([FRONTEND])
    decorate(app, gtk, gdk)
    return app


def main():
    try:
        app = prepare() if enabled() and pending() else None
    except (Exception, SystemExit):
        # A missing session or changed Apport UI should still get Ubuntu's flow.
        app = None
    if app is None:
        return os.execl(NOTIFIER, NOTIFIER)
    # Never restart the notifier after Apport has begun handling a report.
    app.run_argv()


if __name__ == '__main__':
    main()
