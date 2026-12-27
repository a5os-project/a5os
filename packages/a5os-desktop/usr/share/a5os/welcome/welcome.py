"""Per-user setup for the Ubuntu GNOME session. Run with the system Python."""
import os
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ART = HERE.parents[1] / 'backgrounds/a5os'
PROFILE = HERE / 'a5os-workstation.deb'
STEPS = ('Welcome', 'Appearance', 'Hardware', 'Software', 'Accounts', 'Finish')
SOFTWARE = {
    'libreoffice': ('LibreOffice', 'Documents, spreadsheets and presentations', 'x-office-document'),
    'vlc': ('VLC', 'Play music and video in most formats', 'applications-multimedia'),
    'gimp': ('GIMP', 'Edit photos and illustrations', 'applications-graphics'),
    'a5os-workstation': ('A5OS Workstation', 'Git, compilers, language runtimes and Podman', 'utilities-terminal'),
}


def state_path():
    root = os.environ.get('XDG_STATE_HOME') or Path.home() / '.local/state'
    return Path(root) / 'a5os' / 'welcome'


def read_state():
    try:
        value = state_path().read_text().strip()
    except (OSError, UnicodeError):
        return 'Welcome'
    return value if value in (*STEPS, 'done') else 'Welcome'


def installed():
    result = subprocess.run(
        ['/usr/bin/dpkg-query', '-W', '-f=${Package} ${db:Status-Status}\\n', *SOFTWARE],
        stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, check=False)
    return {line.split()[0] for line in result.stdout.splitlines() if line.endswith(' installed')}


def install_args(selection, preview):
    if not selection or not set(selection) <= SOFTWARE.keys():
        raise ValueError('Choose software from the catalog.')
    names = [str(PROFILE) if key == 'a5os-workstation' else key for key in selection]
    apt = ['/usr/bin/apt-get', '--no-remove', '-s' if preview else '-y', 'install', *names]
    return apt if preview else ['/usr/bin/pkexec', *apt]


def drivers():
    """Keep driver and Secure Boot questions in a real, interactive terminal."""
    if not sys.stdin.isatty():
        return 1
    tool = '/usr/bin/ubuntu-drivers'
    print('Checking for recommended Ubuntu drivers…', flush=True)
    result = subprocess.run([tool, 'list', '--recommended'], stdout=subprocess.PIPE, text=True)
    if result.returncode:
        print('Driver check failed. Check your connection and package sources.')
    elif not result.stdout.strip():
        print('Ubuntu found no additional recommended drivers.')
    else:
        print('Recommended packages\n', result.stdout)
        print('Installation requires administrator access and may require a restart.')
        if input('Install Ubuntu’s recommended drivers? [y/N] ').strip().lower() in ('y', 'yes'):
            result = subprocess.run(['/usr/bin/sudo', tool, 'install', '--recommended'])
            print('Driver installation failed.' if result.returncode else 'Driver check complete. Restart if needed.')
    input('Press Enter to close. ')
    return result.returncode


if __name__ == '__main__':
    if sys.argv[1:] == ['--drivers']:
        sys.exit(drivers())
    if sys.argv[1:] == ['--autostart']:
        if 'ubuntu' not in os.environ.get('XDG_CURRENT_DESKTOP', '').split(':') or read_state() == 'done':
            sys.exit(0)
    elif sys.argv[1:]:
        sys.exit('Usage: welcome.py [--autostart]')

import gi
gi.require_version('Gtk', '4.0')
gi.require_version('Adw', '1')
from gi.repository import Adw, Gdk, Gio, GioUnix, GLib, Gtk


def column(spacing=0, **kwargs):
    return Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=spacing, **kwargs)


def label(text, style='', **kwargs):
    return Gtk.Label(label=text, xalign=kwargs.pop('xalign', 0), wrap=True, css_classes=style.split(), **kwargs)


def button(text, callback, style=''):
    widget = Gtk.Button(label=text, css_classes=style.split(), valign=Gtk.Align.CENTER)
    widget.connect('clicked', lambda _: callback())
    return widget


def picture(name):
    image = Gtk.Picture.new_for_filename(str(ART / name))
    image.set_content_fit(Gtk.ContentFit.COVER)
    image.set_can_shrink(True)
    return image


def landscape(style):
    overlay = Gtk.Overlay(child=Gtk.Box())
    overlay.add_overlay(picture('horizon-dusk.jpg'))
    overlay.add_overlay(Gtk.Box(css_classes=[style]))
    return overlay


def row(icon, title, detail, action):
    item = Adw.ActionRow(title=title, subtitle=detail, activatable_widget=action)
    item.set_use_markup(False)
    item.add_prefix(Gtk.Image(icon_name=icon + '-symbolic', pixel_size=22))
    item.add_suffix(action)
    return item


class Welcome(Adw.ApplicationWindow):
    def __init__(self, app):
        super().__init__(application=app, title='A5OS Welcome', default_width=876, default_height=574)
        self.set_size_request(360, 370)
        state = read_state()
        self.completed = state == 'done'
        self.busy = False
        self.ui = Gio.Settings.new('org.gnome.desktop.interface')
        self.dock = Gio.Settings.new('org.gnome.shell.extensions.dash-to-dock')
        self.background = Gio.Settings.new('org.gnome.desktop.background')
        self.ui.connect('changed::color-scheme', self.sync_style)
        self.sync_style()
        self.connect('close-request', self.on_close)
        self.toasts = Adw.ToastOverlay()
        self.set_content(self.toasts)
        self.stack = Gtk.Stack()
        self.stack.set_transition_duration(180)
        layout = Gtk.Overlay(child=self.stack)
        self.toasts.set_child(layout)
        # Keep the header draggable with a native close button on every page.
        handle = Gtk.WindowHandle(valign=Gtk.Align.START)
        bar = Gtk.Box(halign=Gtk.Align.END, css_classes=['controls'])
        close = Gtk.Button(icon_name='window-close-symbolic', tooltip_text='Close and resume later',
                           css_classes=['circular', 'dismiss'])
        close.connect('clicked', lambda _: self.close())
        bar.append(close)
        handle.set_child(bar)
        layout.add_overlay(handle)
        self.stack.add_named(self.intro(), 'intro')
        self.stack.add_named(self.wizard(), 'wizard')
        narrow = Adw.Breakpoint.new(Adw.BreakpointCondition.parse('max-width: 700px'))
        narrow.add_setter(self.sidebar, 'visible', False)
        narrow.add_setter(self.counter, 'visible', True)
        narrow.connect('apply', lambda _: self.hero.add_css_class('compact'))
        narrow.connect('unapply', lambda _: self.hero.remove_css_class('compact'))
        self.add_breakpoint(narrow)
        self.goto(0 if self.completed else STEPS.index(state))

    def sync_style(self, *_):
        scheme = {'prefer-dark': Adw.ColorScheme.FORCE_DARK,
                  'prefer-light': Adw.ColorScheme.FORCE_LIGHT,
                  'default': Adw.ColorScheme.DEFAULT}[self.ui.get_string('color-scheme')]
        Adw.StyleManager.get_default().set_color_scheme(scheme)

    def toast(self, message):
        self.toasts.add_toast(Adw.Toast(title=message, timeout=3))

    def intro(self):
        hero = landscape('shade')
        self.hero = hero
        panel = column(0, halign=Gtk.Align.START, valign=Gtk.Align.CENTER, css_classes=['greeting'])
        panel.append(label('Welcome to', 'hello'))
        title = Gtk.Overlay(child=Gtk.Box(), halign=Gtk.Align.START, css_classes=['wordmark'])
        title.set_size_request(240, 80)
        logo = picture('wordmark.svg')
        logo.set_content_fit(Gtk.ContentFit.CONTAIN)
        logo.set_alternative_text('A5OS')
        title.add_overlay(logo)
        panel.append(title)
        panel.append(label('Choose your desktop style, check your hardware, and add the apps you need.',
                           'tagline', max_width_chars=32))
        actions = Gtk.Box(spacing=8, css_classes=['greeting-actions'])
        actions.append(button('Get started', lambda: self.goto(1), 'primary pill'))
        actions.append(button('Skip setup', self.finish, 'flat pill skip'))
        panel.append(actions)
        scroll = Gtk.ScrolledWindow(hscrollbar_policy=Gtk.PolicyType.NEVER, child=panel)
        hero.add_overlay(scroll)
        return hero

    def wizard(self):
        container = Gtk.Box()
        self.sidebar = landscape('rail-shade')
        self.sidebar.set_size_request(214, -1)
        self.sidebar.set_hexpand(False)
        side = column(6, css_classes=['rail'])
        mark = Gtk.Overlay(child=Gtk.Box())
        logo = picture('wordmark.svg')
        logo.set_content_fit(Gtk.ContentFit.CONTAIN)
        mark.add_overlay(logo)
        mark.set_size_request(106, 40)
        mark.set_halign(Gtk.Align.START)
        mark.set_margin_bottom(22)
        side.append(mark)
        self.nav = []
        for i, name in enumerate(STEPS[1:], 1):
            item = button('', lambda n=i: self.goto(n), 'flat nav')
            line = Gtk.Box(spacing=12)
            line.append(label(str(i), 'number', justify=Gtk.Justification.CENTER, xalign=0.5))
            line.append(label(name))
            item.set_child(line)
            self.nav.append(item)
            side.append(item)
        self.sidebar.add_overlay(side)
        container.append(self.sidebar)
        main = column(hexpand=True)
        self.counter = label('', 'counter', visible=False)
        main.append(self.counter)
        self.pages = Gtk.Stack(vexpand=True, vhomogeneous=False, hhomogeneous=False)
        self.pages.set_transition_duration(150)
        for name, builder in zip(STEPS[1:], (self.appearance, self.hardware, self.software,
                                             self.accounts, self.summary)):
            page = builder()
            scroll = Gtk.ScrolledWindow(hscrollbar_policy=Gtk.PolicyType.NEVER)
            scroll.set_child(Adw.Clamp(child=page, maximum_size=640, tightening_threshold=590))
            self.pages.add_named(scroll, name)
        main.append(self.pages)
        main.append(Gtk.Separator())
        self.footer = Gtk.Box(spacing=8, css_classes=['footer'])
        self.footer.append(button('Back', lambda: self.goto(self.index-1), 'pill'))
        self.status = label('', 'dim-label', hexpand=True, halign=Gtk.Align.CENTER)
        self.footer.append(self.status)
        self.next = button('Continue', self.advance, 'primary pill')
        self.footer.append(self.next)
        main.append(self.footer)
        container.append(main)
        return container

    def page(self, title, hint):
        page = column(14, css_classes=['page'])
        heading = column(5)
        heading.append(label(title, 'setup-heading'))
        heading.append(label(hint, 'hint'))
        page.append(heading)
        return page

    def save(self, value):
        try:
            path = state_path()
            path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
            GLib.file_set_contents(str(path), value.encode())
            return True
        except (OSError, GLib.Error):
            self.toast('Could not save your progress. Check your home folder.')
            return False

    def goto(self, index):
        if self.busy:
            return
        if index > 3 and self.selection():
            self.goto(3)
            self.toast('Review or uncheck your software choices to continue.')
            return
        self.index = index
        self.stack.set_visible_child_name('intro' if not index else 'wizard')
        if not index:
            return
        self.pages.set_visible_child_name(STEPS[index])
        self.counter.set_label(f'Step {index} of {len(STEPS)-1}')
        for i, item in enumerate(self.nav, 1):
            if i == index:
                item.add_css_class('current')
            else:
                item.remove_css_class('current')
        if index == 3:
            self.refresh_packages()
        if index == 4:
            self.github.set_visible(Path('/usr/bin/gh').is_file())
        if index == 5:
            self.summary_text.set_label(self.summary_details())
        self.update_footer()

    def on_close(self, *_):
        if self.busy:
            self.toast('Wait for the package operation to finish.')
            return True
        if not self.completed:
            self.save(STEPS[self.index])
        return False

    def finish(self):
        if self.completed or self.save('done'):
            self.completed = True
            self.close()

    def advance(self):
        if self.index == 5:
            self.finish()
        elif self.index == 3 and self.selection():
            self.review()
        else:
            self.goto(self.index+1)

    def update_footer(self, *_):
        if not hasattr(self, 'next'):
            return
        count = len(self.selection()) if self.index == 3 else 0
        self.next.set_label('Finish setup' if self.index == 5 else
                            f'Review install ({count})' if count else 'Continue')

    def appearance(self):
        page = self.page('Make it yours', 'Changes apply immediately to your account.')
        options = Gtk.Box(spacing=14, homogeneous=True)
        page.append(options)
        self.modes = []
        for mode, name, filename in [('prefer-light', 'Light', 'horizon-day.jpg'),
                                     ('prefer-dark', 'Dark', 'horizon-dusk.jpg')]:
            preview = column(0)
            frame = Gtk.Overlay(child=Gtk.Box(), overflow=Gtk.Overflow.HIDDEN, css_classes=['sample'])
            frame.set_size_request(-1, 136)
            frame.add_overlay(picture(filename))
            preview.append(frame)
            preview.append(label(name, 'option-label', halign=Gtk.Align.CENTER))
            choice = Gtk.ToggleButton(child=preview, css_classes=['preview'])
            if self.modes:
                choice.set_group(self.modes[0])
            choice.set_active(self.ui.get_string('color-scheme') == mode)
            choice.set_sensitive(self.ui.is_writable('color-scheme'))
            choice.connect('clicked', lambda _, value=mode: self.change(self.ui, 'color-scheme', value))
            options.append(choice)
            self.modes.append(choice)
        group = Adw.PreferencesGroup()
        page.append(group)
        positions = ['LEFT', 'BOTTOM', 'RIGHT', 'TOP']
        position = Adw.ComboRow(title='Dock position', model=Gtk.StringList.new([p.title() for p in positions]))
        position.set_selected(positions.index(self.dock.get_string('dock-position')))
        position.set_sensitive(self.dock.is_writable('dock-position'))
        position.connect('notify::selected', lambda widget, _: self.change(
            self.dock, 'dock-position', positions[widget.get_selected()]))
        group.add(position)
        group.add(row('preferences-desktop-wallpaper', 'A5OS wallpaper',
                      'Use the day and dusk pair shown above.', button('Apply', self.wallpaper)))
        return page

    def change(self, settings, key, value):
        if not settings.set_string(key, value):
            self.toast('This setting is managed by your administrator.')

    def wallpaper(self):
        keys = {'picture-uri': 'horizon-day.jpg', 'picture-uri-dark': 'horizon-dusk.jpg'}
        if not all(self.background.is_writable(k) for k in keys):
            self.toast('Your wallpaper is managed by your administrator.')
            return
        for key, name in keys.items():
            self.change(self.background, key, (ART / name).as_uri())
        self.toast('A5OS wallpaper applied.')

    def launch(self, argv):
        try:
            if isinstance(argv, Gio.AppInfo):
                argv.launch([], self.get_display().get_app_launch_context())
            else:
                Gio.Subprocess.new(argv, Gio.SubprocessFlags.NONE)
        except GLib.Error:
            self.toast('Could not open this tool. Check that it is installed.')

    def link(self, group, icon, name, hint, argv):
        action = Gtk.Button(icon_name='go-next-symbolic', tooltip_text=name,
                            valign=Gtk.Align.CENTER, css_classes=['flat', 'circular'])
        action.connect('clicked', lambda _: self.launch(argv))
        item = row(icon, name, hint, action)
        group.add(item)
        return item

    def hardware(self):
        page = self.page('Set up your hardware', 'Open any tool you need, then return here to continue.')
        group = Adw.PreferencesGroup()
        page.append(group)
        self.link(group, 'video-display', 'Displays', 'Resolution, scaling and monitor layout',
                  ['/usr/bin/gnome-control-center', 'display'])
        self.link(group, 'preferences-system-network', 'Network', 'Check your connection before downloading apps',
                  ['/usr/bin/gnome-control-center', 'network'])
        self.link(group, 'computer', 'Additional drivers', 'Check Ubuntu recommendations in Terminal',
                  ['/usr/bin/ptyxis', '--standalone', '--', '/usr/bin/python3', '-I', str(HERE / 'welcome.py'), '--drivers'])
        if Path('/snap/bin/firmware-updater').exists():
            self.link(group, 'application-x-firmware', 'Firmware', 'Check for device updates',
                      ['/snap/bin/firmware-updater'])
        self.link(group, 'software-update-available', 'Software Updater', 'Review system and security updates',
                  ['/usr/bin/update-manager'])
        return page

    def software(self):
        page = self.page('Choose your software', 'Optional installs apply to everyone on this computer.')
        group = Adw.PreferencesGroup()
        page.append(group)
        self.checks = {}
        for key, (name, detail, icon) in SOFTWARE.items():
            check = Gtk.CheckButton(valign=Gtk.Align.CENTER)
            check.connect('toggled', self.update_footer)
            check.set_tooltip_text(name)
            group.add(row(icon, name, detail, check))
            self.checks[key] = check
        if Path('/snap/bin/snap-store').exists():
            page.append(button('Browse App Center', lambda: self.launch(['/snap/bin/snap-store']), 'flat'))
        return page

    def refresh_packages(self):
        self.present_packages = installed()
        for key, check in self.checks.items():
            if key in self.present_packages:
                check.set_active(True)
                check.set_sensitive(False)
                check.set_tooltip_text('Already installed')
            elif not check.get_sensitive():
                check.set_active(False)
                check.set_sensitive(True)
                check.set_tooltip_text(SOFTWARE[key][0])

    def selection(self):
        return [k for k, check in self.checks.items() if check.get_active() and check.get_sensitive()]

    def accounts(self):
        page = self.page('Connect your accounts', 'Use Settings or the app itself to sign in. You can also do this later.')
        group = Adw.PreferencesGroup()
        page.append(group)
        self.link(group, 'system-users', 'Online Accounts', 'Connect calendars, mail and cloud storage',
                  ['/usr/bin/gnome-control-center', 'online-accounts'])
        self.link(group, 'user-info', 'Local users', 'Manage profiles and passwords on this computer',
                  ['/usr/bin/gnome-control-center', 'system', 'users'])
        self.github = self.link(group, 'utilities-terminal', 'GitHub CLI', 'Authorize the command line in your browser',
                                ['/usr/bin/ptyxis', '--standalone', '--', '/usr/bin/gh', 'auth', 'login', '--web'])
        for desktop, name in [('chatgpt', 'ChatGPT'), ('com.anthropic.Claude', 'Claude'),
                              ('t3code', 'T3 Code'), ('p2-signins', 'Workstation Sign-ins')]:
            try:
                info = GioUnix.DesktopAppInfo.new(desktop + '.desktop')
            except TypeError:
                continue
            self.link(group, 'user-available', name, 'Open the installed app to sign in', info)
        return page

    def summary(self):
        page = self.page('Your desktop is ready', 'You can reopen A5OS Welcome from Applications at any time.')
        frame = Gtk.Overlay(child=Gtk.Box(), overflow=Gtk.Overflow.HIDDEN, css_classes=['summary'])
        frame.set_size_request(-1, 210)
        self.finish_image = picture('horizon-dusk.jpg')
        frame.add_overlay(self.finish_image)
        page.append(frame)
        self.summary_text = label('', 'hint')
        page.append(self.summary_text)
        return page

    def summary_details(self):
        mode = {'prefer-dark': 'Dark', 'prefer-light': 'Light', 'default': 'System'}[self.ui.get_string('color-scheme')]
        self.finish_image.set_filename(str(ART / ('horizon-day.jpg' if mode == 'Light' else 'horizon-dusk.jpg')))
        dock = self.dock.get_string('dock-position').lower()
        apps = ', '.join(SOFTWARE[k][0] for k in SOFTWARE if k in installed())
        return f'{mode} appearance  ·  Dock on the {dock}' + (f'\nInstalled tools  ·  {apps}' if apps else '')

    def run_apt(self, selection, preview):
        self.busy = True
        self.stack.set_sensitive(False)
        self.status.set_label('Checking packages…' if preview else 'Installing…')
        launcher = Gio.SubprocessLauncher(flags=Gio.SubprocessFlags.STDOUT_PIPE | Gio.SubprocessFlags.STDERR_MERGE)
        launcher.setenv('LC_ALL', 'C.UTF-8', True)
        try:
            process = launcher.spawnv(install_args(selection, preview))
        except GLib.Error as error:
            self.operation_finished()
            self.problem(error.message)
            return
        process.communicate_utf8_async(None, None, self.apt_result, (selection, preview))

    def operation_finished(self):
        self.busy = False
        self.stack.set_sensitive(True)
        self.status.set_label('')

    def review(self):
        self.run_apt(self.selection(), True)

    def apt_result(self, process, result, context):
        selection, preview = context
        self.operation_finished()
        try:
            _, output, _ = process.communicate_utf8_finish(result)
        except GLib.Error as error:
            self.problem(error.message)
            return
        if not preview:
            self.refresh_packages()
            self.update_footer()
        if not process.get_successful():
            if not preview and process.get_if_exited() and process.get_exit_status() == 126:
                self.toast('Installation canceled.')
            else:
                self.problem(output.strip()[-600:])
        elif preview:
            names = ', '.join(SOFTWARE[k][0] for k in selection)
            summary = next((s for s in output.splitlines() if 'newly installed' in s), '')
            dialog = Adw.AlertDialog(heading='Install software?', body=f'{names}\n\n{summary}\n\nAdministrator approval is required.')
            dialog.add_response('cancel', 'Cancel')
            dialog.add_response('install', 'Install')
            dialog.set_response_appearance('install', Adw.ResponseAppearance.SUGGESTED)
            dialog.set_close_response('cancel')
            dialog.connect('response', lambda _, answer: self.run_apt(selection, False) if answer == 'install' else None)
            dialog.present(self)
        elif set(selection) <= self.present_packages:
            self.toast('Software installed.')
            self.goto(4)
        else:
            self.problem('Some packages are still missing. Review your selection and retry.')

    def problem(self, detail):
        dialog = Adw.AlertDialog(heading='Could not install software',
                                 body=detail or 'Check your connection and package sources, then retry.')
        dialog.add_response('close', 'Close')
        dialog.present(self)


def activate(app):
    window = app.get_active_window()
    if not window:
        css = Gtk.CssProvider()
        css.load_from_path(str(HERE / 'style.css'))
        Gtk.StyleContext.add_provider_for_display(Gdk.Display.get_default(), css, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)
        window = Welcome(app)
    window.present()


if __name__ == '__main__':
    application = Adw.Application(application_id='org.a5os.Welcome')
    application.connect('activate', activate)
    sys.exit(application.run([sys.argv[0]]))
