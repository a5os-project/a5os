"""Tell the user when an app closed unexpectedly, using local records only.

systemd-coredump keeps the memory image and writes one journal entry per
crash. Users can read the entries of their own programs. a5os-crash.path
starts this helper for each new image. It never sends or uploads anything.
"""
from collections import namedtuple
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time

COREDUMP = 'fc2e22bc6ee647b6b90729ab34a250b1'
FIELDS = ('PID', 'EXE', 'SIGNAL_NAME', 'CGROUP', 'TIMESTAMP', 'PACKAGE_NAME', 'PACKAGE_VERSION', 'FILENAME')
CURSOR = Path(os.environ.get('XDG_RUNTIME_DIR', '/nonexistent')) / 'a5os-crash-cursor'
CGROUPS = Path('/sys/fs/cgroup')
PROC = Path('/proc')
# What each signal means to someone who did not write the program.
CAUSES = {
    'SIGSEGV': 'The app used memory it had no access to.',
    'SIGBUS': 'The app could not read memory or a file it was using.',
    'SIGABRT': 'The app found an internal error and stopped.',
    'SIGFPE': 'The app made an invalid calculation.',
    'SIGILL': 'The app ran an instruction this processor does not support.',
    'SIGTRAP': 'The app found an internal error and stopped.',
    'SIGSYS': 'The app was stopped by its own security rules.',
}
Crash = namedtuple('Crash', 'app times entry')


def records():
    """Return crashes of this user since the last call, oldest first."""
    fields = ['MESSAGE', *('COREDUMP_' + name for name in FIELDS)]
    # The environment and command line can hold passwords and file names.
    # Do not even ask for them. A new session starts with the last minute.
    start = f'--after-cursor={CURSOR.read_text()}' if CURSOR.is_file() else '--since=-1min'
    output = subprocess.run(['/usr/bin/journalctl', '--quiet', start, '--output=json',
                             '--output-fields=' + ','.join(fields), f'MESSAGE_ID={COREDUMP}',
                             f'COREDUMP_UID={os.getuid()}'],
                            stdout=subprocess.PIPE, text=True, check=False).stdout
    result = []
    for line in output.splitlines():
        entry = json.loads(line)
        # journalctl returns other types for binary and repeated fields.
        result.append({name.removeprefix('COREDUMP_'): value for name, value in entry.items()
                       if isinstance(value, str)})
    if result:
        CURSOR.write_text(result[-1]['__CURSOR'])
    return result


def desktop_id(cgroup):
    """Read the app from its unit, such as app-gnome-org.a5os.Preview-4242.scope."""
    for unit in reversed(cgroup.split('/')):
        name, dot, kind = unit.rpartition('.')
        parts = name.split('-')
        if not dot or parts[0] != 'app' or kind not in ('scope', 'service'):
            continue
        if kind == 'scope':
            parts.pop()  # Instance number.
        if len(parts) > 1:
            return parts[-1].split('@')[0].replace('\\x2d', '-') + '.desktop'
    return None


def running(entry):
    """Tell a crashed helper process from an app that is gone."""
    cgroup = entry.get('CGROUP', '')
    if desktop_id(cgroup):
        try:
            return bool((CGROUPS / cgroup.lstrip('/') / 'cgroup.procs').read_text().strip())
        except OSError:
            return False  # The scope ends with its last process.
    for process in PROC.glob('[0-9]*'):
        try:
            if process.name != entry.get('PID') and os.readlink(process / 'exe') == entry.get('EXE'):
                return True
        except OSError:
            continue  # Another user's process, or one that just ended.
    return False


def application(entry):
    """Return the visible desktop app behind a crash, if there is one."""
    from gi.repository import Gio, GioUnix

    app = desktop_id(entry.get('CGROUP', ''))
    if app:
        try:
            info = GioUnix.DesktopAppInfo.new(app)
        except TypeError:
            return None
        return info if info.should_show() else None
    # The session bus starts some apps inside its own unit. Only the program is
    # known then, so leave out interpreters and others that several apps share.
    if not entry.get('CGROUP', '').endswith(('/dbus.service', '/dbus-broker.service')):
        return None
    matches = []
    for info in Gio.AppInfo.get_all():
        program = shutil.which(info.get_executable() or '')
        if info.should_show() and program and os.path.realpath(program) == entry.get('EXE'):
            matches.append(info)
    return matches[0] if len(matches) == 1 else None


def crashes(entries):
    """Combine repeated crashes and leave out everything that is not an app."""
    found = {}
    for entry in entries:
        info = application(entry)
        if info and not running(entry):
            old = found.get(info.get_id())
            found[info.get_id()] = Crash(info, old.times + 1 if old else 1, entry)
    return list(found.values())


def details(crash):
    entry = crash.entry
    lines = [('App', crash.app.get_display_name()), ('Program', entry.get('EXE'))]
    if entry.get('PACKAGE_NAME'):
        lines.append(('Package', f"{entry['PACKAGE_NAME']} {entry.get('PACKAGE_VERSION', '')}".strip()))
    if entry.get('TIMESTAMP', '').isdigit():
        lines.append(('Time', time.strftime('%Y-%m-%d %H:%M:%S', time.localtime(int(entry['TIMESTAMP']) / 1e6))))
    lines += [('Signal', entry.get('SIGNAL_NAME')), ('Saved in', entry.get('FILENAME'))]
    text = '\n'.join(f'{name}: {value}' for name, value in lines if value)
    if entry.get('MESSAGE'):
        text += '\n\n' + entry['MESSAGE'].strip()
    return text


def reopen(app, context):
    if app.get_boolean('DBusActivatable'):
        app.launch([], context)
        return
    # Children of this helper would end with its unit. Give the app its own.
    token = context.get_startup_notify_id(app, []) or ''
    name = app.get_id().removesuffix('.desktop').replace('-', '\\x2d')
    subprocess.Popen(['/usr/bin/systemd-run', '--user', '--scope', '--quiet', '--collect', '--slice=app.slice',
                      f'--unit=app-a5os-{name}-{os.getpid()}{time.monotonic_ns() % 100000}.scope',
                      '/usr/bin/gio', 'launch', app.get_filename()],
                     env=dict(os.environ, XDG_ACTIVATION_TOKEN=token, DESKTOP_STARTUP_ID=token),
                     start_new_session=True)


def show(queue):
    import gi
    gi.require_version('Gtk', '4.0')
    gi.require_version('Adw', '1')
    from gi.repository import Adw, Gio, GLib, Gtk

    def label(text, *styles):
        return Gtk.Label(label=text, wrap=True, justify=Gtk.Justification.CENTER, css_classes=styles)

    class Dialog(Adw.ApplicationWindow):
        def __init__(self, application, crash):
            name = crash.app.get_display_name()
            super().__init__(application=application, title='App Closed', resizable=False, default_width=400)
            self.crash = crash
            body = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=10,
                           margin_top=6, margin_bottom=24, margin_start=24, margin_end=24)
            self.icon = Gtk.Image(gicon=crash.app.get_icon() or Gio.ThemedIcon.new('dialog-error-symbolic'),
                                  pixel_size=64, accessible_role=Gtk.AccessibleRole.PRESENTATION)
            body.append(self.icon)
            again = f'{name} closed unexpectedly {crash.times} times' if crash.times > 1 else \
                f'{name} closed unexpectedly'
            self.heading = label(again, 'title-2')
            self.message = label(CAUSES.get(crash.entry.get('SIGNAL_NAME'), 'The app stopped because of an error.')
                                 + ' Changes you had not saved may be lost.')
            body.append(self.heading)
            body.append(self.message)
            # The buttons share a row and wrap on a narrow screen.
            actions = Adw.WrapBox(child_spacing=10, line_spacing=10, margin_top=10,
                                  justify=Adw.JustifyMode.FILL, justify_last_line=True)
            self.dismiss = Gtk.Button(label='Close', css_classes=['pill'])
            self.dismiss.connect('clicked', lambda _: self.close())
            self.again = Gtk.Button(label='Open Again', css_classes=['pill', 'suggested-action'])
            self.again.connect('clicked', self.restart)
            actions.append(self.dismiss)
            actions.append(self.again)
            body.append(actions)
            self.toggle = Gtk.ToggleButton(label='Show Details', css_classes=['flat'], halign=Gtk.Align.CENTER)
            body.append(self.toggle)
            text = Gtk.TextView(editable=False, cursor_visible=False, monospace=True, top_margin=10,
                                bottom_margin=10, left_margin=10, right_margin=10,
                                wrap_mode=Gtk.WrapMode.WORD_CHAR)
            text.update_property([Gtk.AccessibleProperty.LABEL], ['Crash details'])
            text.get_buffer().set_text(details(crash))
            box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
            box.append(Gtk.ScrolledWindow(child=text, min_content_height=150, css_classes=['card'],
                                          overflow=Gtk.Overflow.HIDDEN))
            box.append(label('These details stay on this computer. Nothing was sent.', 'caption', 'dim-label'))
            copy = Gtk.Button(label='Copy Details', css_classes=['flat'], halign=Gtk.Align.CENTER)
            copy.connect('clicked', lambda _: self.get_clipboard().set(details(crash)))
            box.append(copy)
            self.reveal = Gtk.Revealer(child=box, visible=False)
            body.append(self.reveal)
            self.toggle.connect('toggled', self.show_details)
            view = Adw.ToolbarView(content=Gtk.ScrolledWindow(
                child=body, hscrollbar_policy=Gtk.PolicyType.NEVER, propagate_natural_height=True))
            view.add_top_bar(Adw.HeaderBar(show_title=False))
            self.set_content(view)
            keys = Gtk.ShortcutController()
            keys.add_shortcut(Gtk.Shortcut.new(Gtk.ShortcutTrigger.parse_string('Escape'),
                                               Gtk.CallbackAction.new(lambda *_: self.close() or True)))
            self.add_controller(keys)
            # Opening the app again must be a decision, not a stray Enter.
            self.set_focus(self.dismiss)

        def show_details(self, toggle):
            shown = toggle.get_active()
            toggle.set_label('Hide Details' if shown else 'Show Details')
            # A growing window keeps its top edge. Make room so that the lower
            # buttons stay on small screens.
            for part in (self.icon, self.message):
                part.set_visible(not shown)
            self.reveal.set_visible(shown)
            self.reveal.set_reveal_child(shown)

        def restart(self, _):
            try:
                reopen(self.crash.app, self.get_display().get_app_launch_context())
            except (GLib.Error, OSError):
                self.message.set_label('The app could not be opened again. Try to start it from Lumen.')
                self.again.set_sensitive(False)
                return
            self.close()

    def following(application):
        # One window at a time. Collect crashes that happened meanwhile.
        queue.extend(crashes(records()))
        if queue:
            window = Dialog(application, queue.pop(0))
            window.connect('close-request', lambda _: GLib.idle_add(following, application) and False)
            # present() would also ask for the keyboard focus. Someone may be typing
            # in another app, so only show the window.
            window.set_visible(True)
        else:
            application.release()
        return GLib.SOURCE_REMOVE

    application = Adw.Application(application_id='org.a5os.CrashReport', flags=Gio.ApplicationFlags.NON_UNIQUE)

    def start(app):
        app.hold()
        following(app)

    application.connect('activate', start)
    return application, Dialog


def main():
    # Let the remaining processes of the app end first. This also bounds how
    # often a program that keeps crashing can start this helper.
    time.sleep(1.5)
    queue = crashes(records())
    if queue:
        application, _ = show(queue)
        return application.run([])
    return 0


if __name__ == '__main__':
    sys.exit(main())
