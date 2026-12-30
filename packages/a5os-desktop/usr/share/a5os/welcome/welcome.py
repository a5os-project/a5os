"""Per-user setup for the A5OS GNOME session. Run with the system Python."""
import json
import os
import sys

STEPS = ('Welcome', 'Appearance', 'Hardware', 'Accounts', 'Finish')


def state_path():
    root = os.environ.get('XDG_STATE_HOME') or os.path.expanduser('~/.local/state')
    return os.path.join(root, 'a5os', 'welcome')


def read_state():
    try:
        with open(state_path()) as state:
            value = state.read().strip()
    except (OSError, UnicodeError):
        return 'Welcome'
    if value == 'Software':
        return 'Accounts'
    return value if value in (*STEPS, 'done') else 'Welcome'


if __name__ == '__main__':
    if sys.argv[1:] == ['--autostart']:
        if 'A5OS' not in os.environ.get('XDG_CURRENT_DESKTOP', '').split(':') or read_state() == 'done':
            sys.exit(0)
    elif sys.argv[1:] and sys.argv[1] != '--browser':
        sys.exit('Usage: welcome.py [--autostart | --browser [URI...]]')

from functools import cached_property
from pathlib import Path
import runpy
from threading import Thread

import gi
gi.require_version('GdkPixbuf', '2.0')
gi.require_version('Gtk', '4.0')
gi.require_version('Adw', '1')
from gi.repository import Adw, Gdk, GdkPixbuf, Gio, GioUnix, GLib, GObject, Gtk


HERE = Path(__file__).resolve().parent
browser_setup = runpy.run_path(str(HERE.parent / 'browser_setup.py'), run_name='a5os_browser')
ART = HERE.parents[1] / 'backgrounds/a5os'
WALLPAPERS = {'picture-uri': (ART / 'horizon-day.jpg').as_uri(),
              'picture-uri-dark': (ART / 'horizon-dusk.jpg').as_uri()}


def column(spacing=0, **kwargs):
    return Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=spacing, **kwargs)


def label(text, style='', **kwargs):
    return Gtk.Label(label=text, xalign=kwargs.pop('xalign', 0), wrap=True, css_classes=style.split(), **kwargs)


def button(text, callback, style=''):
    widget = Gtk.Button(label=text, css_classes=style.split(), valign=Gtk.Align.CENTER)
    widget.connect('clicked', lambda _: callback())
    return widget


def wordmark(width, settings):
    mark = Gtk.Overlay(child=Gtk.Box(), halign=Gtk.Align.START)
    mark.set_size_request(width, round(width * 72 / 104))
    logo = Gtk.Picture(alternative_text='A5OS')

    def update(*_):
        accent = settings.get_string('accent-color')
        logo.set_filename(str(ART / 'wordmarks' / f'{accent}.svg'))

    settings.connect('changed::accent-color', update)
    update()
    mark.add_overlay(logo)
    return mark


def load_preview(filename, target):
    # Decode each 4K background once off the UI thread, at preview resolution.
    try:
        pixels = GdkPixbuf.Pixbuf.new_from_file_at_scale(str(ART / filename), 1920, -1, True)
    except GLib.Error:
        return  # Keep the solid background if the optional artwork is missing.
    texture = Gdk.MemoryTexture.new(pixels.get_width(), pixels.get_height(), Gdk.MemoryFormat.R8G8B8,
                                    pixels.read_pixel_bytes(), pixels.get_rowstride())
    GLib.idle_add(target.set_paintable, texture)


def start_preview(filename):
    target = Gtk.Picture()
    Thread(target=load_preview, args=(filename, target), daemon=True).start()
    return target


def find_account_apps(callback):
    # Lookups may scan desktop files under the user's XDG data directories.
    apps = []
    for desktop, name in [('chatgpt', 'ChatGPT'), ('com.anthropic.Claude', 'Claude'),
                          ('t3code', 'T3 Code'), ('p2-signins', 'Workstation Sign-ins')]:
        try:
            info = GioUnix.DesktopAppInfo.new(desktop + '.desktop')
        except TypeError:
            continue
        apps.append((name, info))
    GLib.idle_add(callback, apps)


def picture(source):
    image = Gtk.Picture(content_fit=Gtk.ContentFit.COVER)
    source.bind_property('paintable', image, 'paintable', GObject.BindingFlags.SYNC_CREATE)
    return image


def landscape(source, style):
    overlay = Gtk.Overlay(child=Gtk.Box(), css_classes=['landscape'])
    overlay.add_overlay(picture(source))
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
        self.ui = Gio.Settings.new('org.gnome.desktop.interface')
        self.dock = Gio.Settings.new('org.a5os.dock')
        self.connect('close-request', self.on_close)
        self.toasts = Adw.ToastOverlay()
        self.set_content(self.toasts)
        self.dock_previews = []
        self.setup = browser_setup['shared'](app)
        self.modes = []
        self.finish_image = None
        self.dusk = start_preview('horizon-dusk.jpg')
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
        narrow = Adw.Breakpoint.new(Adw.BreakpointCondition.parse('max-width: 700px'))
        short = Adw.Breakpoint.new(Adw.BreakpointCondition.parse('max-height: 480px'))
        self.stack.add_named(self.wizard(short), 'wizard')
        for rule in (narrow, short):
            rule.add_setter(self.sidebar, 'visible', False)
            rule.add_setter(self.counter, 'visible', True)
            rule.connect('apply', lambda _: self.add_css_class('compact'))
            rule.connect('unapply', lambda _: self.remove_css_class('compact'))
            self.add_breakpoint(rule)
        short.connect('apply', lambda _: self.add_css_class('short'))
        short.connect('unapply', lambda _: self.remove_css_class('short'))
        self.sync_style()
        self.ui.connect('changed::color-scheme', self.sync_style)
        self.dock.connect('changed::dock-position', self.sync_dock)
        self.goto(0 if self.completed else STEPS.index(state))

    @cached_property
    def day(self):
        return start_preview('horizon-day.jpg')

    def sync_style(self, *_):
        value = self.ui.get_string('color-scheme')
        scheme = {'prefer-dark': Adw.ColorScheme.FORCE_DARK,
                  'prefer-light': Adw.ColorScheme.FORCE_LIGHT,
                  'default': Adw.ColorScheme.DEFAULT}[value]
        Adw.StyleManager.get_default().set_color_scheme(scheme)
        if self.modes:
            for choice, mode in zip(self.modes, ('prefer-light', 'prefer-dark'), strict=True):
                choice.set_active(value == mode)
        self.sync_summary()

    def toast(self, message):
        self.toasts.add_toast(Adw.Toast(title=message, timeout=3))

    def intro(self):
        hero = landscape(self.dusk, 'shade')
        panel = column(0, halign=Gtk.Align.START, valign=Gtk.Align.CENTER, css_classes=['greeting'])
        panel.append(label('Welcome to', 'hello'))
        mark = wordmark(110, self.ui)
        mark.set_margin_start(6)
        panel.append(mark)
        panel.append(label('Choose a look, check your devices and connect your accounts.',
                           'tagline', max_width_chars=32))
        actions = Adw.WrapBox(child_spacing=8, line_spacing=4, css_classes=['greeting-actions'])
        self.start = button('Get started', lambda: self.goto(1), 'primary pill')
        actions.append(self.start)
        self.skip = button('Skip setup', self.finish, 'flat pill skip')
        actions.append(self.skip)
        panel.append(actions)
        scroll = Gtk.ScrolledWindow(hscrollbar_policy=Gtk.PolicyType.NEVER, child=panel)
        hero.add_overlay(scroll)
        return hero

    def wizard(self, short):
        container = Gtk.Box()
        self.sidebar = landscape(self.dusk, 'rail-shade')
        self.sidebar.set_size_request(214, -1)
        self.sidebar.set_hexpand(False)
        side = column(6, css_classes=['rail'])
        mark = wordmark(58, self.ui)
        mark.set_margin_start(3)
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
        # Register empty pages for responsive spacing before a breakpoint can
        # apply. Populate each only on its first visit, including on resume.
        self.pending_pages = {}
        builders = (self.appearance, self.hardware, self.accounts, self.summary)
        for name, builder in zip(STEPS[1:], builders, strict=True):
            page = column(16, css_classes=['page'])
            self.pending_pages[name] = (page, builder)
            short.add_setter(page, 'spacing', 10)
            scroll = Gtk.ScrolledWindow(hscrollbar_policy=Gtk.PolicyType.NEVER)
            scroll.set_child(Adw.Clamp(child=page, maximum_size=640, tightening_threshold=590))
            self.pages.add_named(scroll, name)
        main.append(self.pages)
        main.append(Gtk.Separator())
        self.footer = Gtk.Box(spacing=8, css_classes=['footer'])
        self.back = button('Back', lambda: self.goto(self.index - 1), 'pill')
        self.footer.append(self.back)
        self.footer.append(Gtk.Box(hexpand=True))
        self.next = button('Continue', self.advance, 'primary pill')
        self.footer.append(self.next)
        main.append(self.footer)
        container.append(main)
        return container

    def heading(self, page, title, hint):
        heading = column(5)
        heading.append(label(title, 'setup-heading'))
        heading.append(hint)
        page.append(heading)

    def save(self, value):
        try:
            path = Path(state_path())
            path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
            GLib.file_set_contents(str(path), value.encode())
            return True
        except (OSError, GLib.Error):
            self.toast('Could not save your progress. Check your home folder.')
            return False

    def goto(self, index):
        self.index = index
        self.stack.set_visible_child_name('intro' if not index else 'wizard')
        if not index:
            self.start.grab_focus()
            return
        step = STEPS[index]
        if step in self.pending_pages:
            page, build = self.pending_pages.pop(step)
            build(page)
        self.pages.set_visible_child_name(step)
        self.counter.set_label(f'Step {index} of {len(STEPS)-1}')
        for i, item in enumerate(self.nav, 1):
            if i == index:
                item.add_css_class('current')
            else:
                item.remove_css_class('current')
        if step == 'Accounts':
            self.github.set_visible(Path('/usr/bin/gh').is_file())
        self.next.set_label('Finish setup' if step == 'Finish' else 'Continue')
        self.next.grab_focus()

    def on_close(self, *_):
        if not self.completed:
            self.save(STEPS[self.index])
        return False

    def finish(self):
        if self.completed or self.save('done'):
            self.completed = True
            self.close()

    def advance(self):
        if STEPS[self.index] == 'Finish':
            self.finish()
        else:
            self.goto(self.index + 1)

    def desktop_preview(self, image, style):
        frame = Gtk.Overlay(child=Gtk.Box(), overflow=Gtk.Overflow.HIDDEN, css_classes=[style])
        frame.add_overlay(image)
        dock = Gtk.Box(spacing=3, css_classes=['mini-dock'])
        for _ in range(5):
            dock.append(Gtk.Box())
        frame.add_overlay(dock)
        self.dock_previews.append(dock)
        return frame

    def sync_dock(self, *_):
        edge = self.dock.get_string('dock-position')
        for dock in self.dock_previews:
            dock.set_orientation(Gtk.Orientation.VERTICAL if edge in ('LEFT', 'RIGHT')
                                 else Gtk.Orientation.HORIZONTAL)
            dock.set_halign({'LEFT': Gtk.Align.START, 'RIGHT': Gtk.Align.END}.get(edge, Gtk.Align.CENTER))
            dock.set_valign({'TOP': Gtk.Align.START, 'BOTTOM': Gtk.Align.END}.get(edge, Gtk.Align.CENTER))
        self.sync_summary()

    def appearance(self, page):
        self.heading(page, 'Make it yours', label('Changes apply to your desktop right away.', 'hint'))
        options = Gtk.Box(spacing=12, homogeneous=True)
        page.append(options)
        for mode, name, source in [('prefer-light', 'Light', self.day), ('prefer-dark', 'Dark', self.dusk)]:
            preview = column()
            preview.append(self.desktop_preview(picture(source), 'sample'))
            caption = Gtk.Overlay(child=label(name, 'option-label', xalign=0.5))
            check = Gtk.Image(icon_name='object-select-symbolic', halign=Gtk.Align.END,
                              css_classes=['selected-mark'])
            caption.add_overlay(check)
            preview.append(caption)
            choice = Gtk.ToggleButton(child=preview, css_classes=['preview'])
            choice.bind_property('active', check, 'visible', GObject.BindingFlags.SYNC_CREATE)
            if self.modes:
                choice.set_group(self.modes[0])
            choice.set_sensitive(self.ui.is_writable('color-scheme'))
            choice.connect('clicked', lambda _, value=mode: self.change(self.ui, 'color-scheme', value))
            options.append(choice)
            self.modes.append(choice)

        position = column(5)
        title = label('Dock position', 'heading')
        position.append(title)
        self.positions = Adw.ToggleGroup(homogeneous=True, css_classes=['positions'])
        title.set_mnemonic_widget(self.positions)
        for edge in ('LEFT', 'BOTTOM', 'RIGHT', 'TOP'):
            self.positions.add(Adw.Toggle(name=edge, label=edge.title()))
        self.dock.bind('dock-position', self.positions, 'active-name', Gio.SettingsBindFlags.DEFAULT)
        position.append(self.positions)
        page.append(position)

        group = Adw.PreferencesGroup()
        page.append(group)
        self.apply_wallpaper = button('Apply', self.wallpaper, 'wallpaper')
        group.add(row('preferences-desktop-wallpaper', 'A5OS wallpaper',
                      'Day and dusk pair', self.apply_wallpaper))
        self.background = Gio.Settings.new('org.gnome.desktop.background')
        for key in WALLPAPERS:
            self.background.connect('changed::' + key, self.sync_wallpaper)
        self.sync_wallpaper()
        self.sync_style()
        self.sync_dock()

    def change(self, settings, key, value):
        if not settings.set_string(key, value):
            self.toast('This setting is managed by your administrator.')

    def sync_wallpaper(self, *_):
        applied = all(self.background.get_string(k) == uri for k, uri in WALLPAPERS.items())
        self.apply_wallpaper.set_label('Applied' if applied else 'Apply')
        self.apply_wallpaper.set_sensitive(not applied)

    def wallpaper(self):
        if not all(self.background.is_writable(k) for k in WALLPAPERS):
            self.toast('Your wallpaper is managed by your administrator.')
            return
        for key, uri in WALLPAPERS.items():
            self.change(self.background, key, uri)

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

    def hardware(self, page):
        self.heading(page, 'Check your hardware', label('All checks are optional.', 'hint'))
        group = Adw.PreferencesGroup()
        page.append(group)
        self.link(group, 'video-display', 'Displays', 'Adjust scale and resolution',
                  ['/usr/bin/a5os-settings', 'display'])
        self.link(group, 'preferences-system-network', 'Network', 'Check your connection',
                  ['/usr/bin/a5os-settings', 'network'])
        self.link(group, 'computer', 'Additional drivers', 'Check the NVIDIA driver in Terminal',
                  ['/usr/bin/ghostty', '--gtk-single-instance=false', '-e', '/usr/bin/python3', '-I', str(HERE.parent / 'nvidia.py'), 'review'])
        self.link(group, 'application-x-firmware', 'Firmware', 'Check for device updates',
                  ['/usr/bin/gnome-firmware'])
        self.link(group, 'software-update-available', 'Software Updater', 'Check for system and security updates',
                  ['/usr/bin/a5os-settings', 'updates'])

    def accounts(self, page):
        self.heading(page, 'Your accounts', label('Sign in through each app now or later.', 'hint'))
        # Most sign-ins open a web page, so the browser comes first.
        self.browser = browser_setup['BrowserGroup'](self.setup)
        page.append(self.browser)
        group = Adw.PreferencesGroup()
        page.append(group)
        self.link(group, 'system-users', 'Online Accounts', 'Mail, calendars and cloud storage',
                  ['/usr/bin/gnome-online-accounts-gtk'])
        self.link(group, 'user-info', 'My account', 'Manage your profile and password',
                  ['/usr/bin/a5os-settings', 'system', 'users'])
        self.github = self.link(group, 'utilities-terminal', 'GitHub CLI', 'Sign in using your browser',
                                ['/usr/bin/ghostty', '--gtk-single-instance=false', '-e', '/usr/bin/gh', 'auth', 'login', '--web'])

        def add_apps(apps):
            if self.get_application():
                for name, info in apps:
                    self.link(group, 'user-available', name, '', info)

        Thread(target=find_account_apps, args=(add_apps,), daemon=True).start()

    def summary(self, page):
        self.summary_text = label('', 'hint')
        self.heading(page, 'Your desktop is ready', self.summary_text)
        self.finish_image = Gtk.Stack()
        self.finish_image.add_named(picture(self.day), 'day')
        self.finish_image.add_named(picture(self.dusk), 'dusk')
        page.append(self.desktop_preview(self.finish_image, 'summary'))
        page.append(label('Press Super and search for A5OS Welcome to return here.', 'hint'))
        self.browser_note = label('', 'hint')
        page.append(self.browser_note)
        self.summary_text.connect('map', self.follow_browser)
        self.summary_text.connect('unmap', lambda _: self.setup.disconnect(self.browser_change))
        self.sync_browser()
        self.sync_dock()

    def follow_browser(self, _):
        self.browser_change = self.setup.connect('changed', self.sync_browser)
        self.setup.refresh()

    def sync_browser(self, *_):
        self.browser_note.set_label(
            'Chromium is still installing. It continues after you finish.' if self.setup.running
            else '' if self.setup.chromium or self.setup.other
            else 'No web browser yet. Open Web Browser from the dock whenever you want to install one.')
        self.browser_note.set_visible(bool(self.browser_note.get_label()))

    def sync_summary(self):
        if self.finish_image is None:
            return
        mode = {'prefer-dark': 'Dark', 'prefer-light': 'Light', 'default': 'System'}[self.ui.get_string('color-scheme')]
        self.finish_image.set_visible_child_name('day' if mode == 'Light' else 'dusk')
        dock = self.dock.get_string('dock-position').lower()
        self.summary_text.set_label(f'{mode} appearance  ·  Dock on the {dock}')


def install_style():
    css = Gtk.CssProvider()
    # Follow the live preview, including a choice made inside Welcome.
    style = Adw.StyleManager.get_for_display(Gdk.Display.get_default())

    def update_palette(style, *_):
        css.props.prefers_color_scheme = (Gtk.InterfaceColorScheme.DARK if style.get_dark()
                                          else Gtk.InterfaceColorScheme.LIGHT)
        css.props.prefers_contrast = (Gtk.InterfaceContrast.MORE if style.get_high_contrast()
                                      else Gtk.InterfaceContrast.NO_PREFERENCE)

    update_palette(style)
    style.connect('notify::dark', update_palette)
    style.connect('notify::high-contrast', update_palette)
    css.load_from_path(str(HERE / 'style.css'))
    Gtk.StyleContext.add_provider_for_display(Gdk.Display.get_default(), css, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)

    colors = json.loads((HERE.parent / 'accents.json').read_text())
    prefs = Gio.Settings.new('org.gnome.desktop.interface')
    accents = Gtk.CssProvider()

    def update_accent(*_):
        name = prefs.get_string('accent-color')
        day, dusk = colors.get(name, colors['orange'])
        color, ink = (dusk, '#17171f') if style.get_dark() else (day, 'white')
        accents.load_from_string('' if style.get_high_contrast() else
                                 f'window {{ --a5os-tint: {dusk}; --accent-color: {color}; '
                                 f'--accent-bg-color: {color}; --accent-fg-color: {ink}; }}')

    prefs.connect('changed::accent-color', update_accent)
    style.connect('notify::dark', update_accent)
    style.connect('notify::high-contrast', update_accent)
    update_accent()
    Gtk.StyleContext.add_provider_for_display(Gdk.Display.get_default(), accents, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)
    return css


def activate(app):
    window = next((w for w in app.get_windows() if isinstance(w, Welcome)), None) or Welcome(app)
    window.present()


def command_line(app, command):
    # The first instance also receives the requests of later ones.
    if command.get_arguments()[1:2] == ['--browser']:
        browser_setup['offer'](app, command.get_arguments()[2:])
    else:
        activate(app)
    return 0


if __name__ == '__main__':
    application = Adw.Application(application_id='org.a5os.Welcome', flags=Gio.ApplicationFlags.HANDLES_COMMAND_LINE)
    application.connect('startup', lambda _: install_style())
    application.connect('command-line', command_line)
    sys.exit(application.run([sys.argv[0], *(sys.argv[1:] if sys.argv[1:2] == ['--browser'] else [])]))
