"""Install Chromium from Flathub when a person asks for it.

Setup does the work and knows nothing about windows, so another app could take it
over. BrowserGroup shows it in Welcome. Offer is the window that links, the
shortcut and the dock pin lead to while the computer has no browser.
"""
from pathlib import Path
import runpy
from threading import Thread
from types import SimpleNamespace

import gi
gi.require_version('Gtk', '4.0')
gi.require_version('Adw', '1')
from gi.repository import Adw, Gio, GLib, GObject, Gtk

browser = SimpleNamespace(**runpy.run_path(str(Path(__file__).with_name('browser.py'))))
ACTION = 'org.freedesktop.Flatpak.app-install'
# Flatpak states the size of all languages of a language pack, but fetches a few.
LANGUAGES = 10_000_000
UNREACHABLE = [Gio.IOErrorEnum[name] for name in (
    'HOST_NOT_FOUND', 'HOST_UNREACHABLE', 'NETWORK_UNREACHABLE', 'CONNECTION_REFUSED', 'NOT_CONNECTED',
    'CONNECTION_CLOSED', 'TIMED_OUT', 'PROXY_FAILED')]


def direct_install():
    # Older desktops already have Software, but may lack these bindings.
    try:
        gi.require_version('Flatpak', '1.0')
        gi.require_version('Polkit', '1.0')
    except (ImportError, ValueError):
        return False
    return True


def libraries():
    # Load the libraries on demand, off the UI thread.
    from gi.repository import Flatpak, Polkit
    return Flatpak, Polkit


def weight(operation):
    size = operation.get_download_size()
    return max(min(size, LANGUAGES) if operation.get_subpaths() else size, 1)


def amount(size):
    """A rounded size. More digits would promise too much."""
    return f'{size / 1e9:.1f} GB' if size >= 995e6 else f'{max(round(size / 1e7), 1) * 10} MB'


def explain(error, online):
    """Say what went wrong and what helps, without Flatpak's vocabulary."""
    if isinstance(error, ValueError):
        return 'Flathub is missing, switched off or changed on this computer. An administrator has to review it.'
    domain, code = getattr(error, 'domain', ''), getattr(error, 'code', None)
    if (isinstance(error, PermissionError) or (domain == 'g-dbus-error-quark' and code == Gio.DBusError.ACCESS_DENIED)
            or (domain == 'g-io-error-quark' and code == Gio.IOErrorEnum.PERMISSION_DENIED)
            or (domain == 'flatpak-error-quark' and code in (22, 24))):
        return ('Only an administrator can install apps for everyone on this computer. '
                'Ask one to approve it here or to install Chromium from their account.')
    if (domain == 'flatpak-error-quark' and code == 18) or (
            domain == 'g-io-error-quark' and code == Gio.IOErrorEnum.NO_SPACE):
        return 'There is not enough free space on the disk. Remove something large and try again.'
    if domain == 'flatpak-error-quark' and code == 12:
        return 'The download did not carry Flathub’s signature, so it was not installed.'
    if not online:
        return 'There is no network connection. Connect and try again, now or later.'
    if domain == 'g-resolver-error-quark' or (domain == 'g-io-error-quark' and code in UNREACHABLE):
        return 'Flathub could not be reached. Check your connection and try again.'
    return f'Chromium could not be installed. {getattr(error, "message", error)}'


class Setup(GObject.Object):
    """One installation per process. Emits changed on the main thread."""
    __gsignals__ = {'changed': (GObject.SignalFlags.RUN_FIRST, None, ())}

    def __init__(self, app):
        super().__init__()
        self.app = app
        self.running = None  # The cancellable of an installation.
        self.inhibitor = 0
        self.measuring = self.measured = False
        self.approval = False
        self.direct = direct_install()
        self.size = 0
        self.fraction = 0.0
        self.problem = ''
        self.canceled = False
        self.network = Gio.NetworkMonitor.get_default()
        self.network.connect('network-changed', lambda *_: self.reconsider())
        # Software or another account may install a browser meanwhile.
        self.monitor = Gio.AppInfoMonitor.get()
        self.monitor.connect('changed', lambda _: self.refresh())
        self.refresh()

    @property
    def online(self):
        return self.network.get_network_available()

    @property
    def stopping(self):
        return bool(self.running and self.running.is_cancelled())

    def refresh(self):
        self.chromium, self.other = browser.chromium(), browser.other()
        self.emit('changed')

    def reconsider(self):
        # An earlier answer says nothing about a new connection.
        self.measured = False
        self.update(problem='')

    def update(self, **values):
        for name, value in values.items():
            setattr(self, name, value)
        self.emit('changed')

    def post(self, **values):
        GLib.idle_add(lambda: self.update(**values))

    def measure(self):
        """Ask for the size once. This reads Flathub's catalog and downloads no app."""
        if (not self.direct or self.measuring or self.measured or self.size or self.running or self.chromium
                or not self.online or self.network.get_network_metered()):
            return
        self.measuring = self.measured = True

        def work():
            size, approval = 0, False
            try:
                Flatpak, Polkit = libraries()
                approval = not Polkit.Permission.new_sync(ACTION, None, None).get_allowed()
                size = self.transact(Flatpak, None, dry=True)
            except (GLib.Error, ImportError, OSError, ValueError, browser.subprocess.CalledProcessError):
                pass  # The offer also works without a size.
            self.post(measuring=False, size=size or self.size, approval=approval)

        Thread(target=work, daemon=True).start()

    def install(self):
        if self.running or self.chromium:
            return
        running = Gio.Cancellable()
        # Closing the window keeps the download. Signing out asks first.
        self.app.hold()
        self.inhibitor = self.app.inhibit(None, Gtk.ApplicationInhibitFlags.LOGOUT | Gtk.ApplicationInhibitFlags.SUSPEND,
                                          'Installing Chromium')

        def work():
            error = None
            try:
                browser.check_remote()
                if not browser.installed():
                    running.set_error_if_cancelled()
                    if not self.direct:
                        Gio.Subprocess.new(['/usr/bin/gnome-software', f'--details={browser.APP}'],
                                           Gio.SubprocessFlags.NONE)
                        return
                    Flatpak, Polkit = libraries()
                    # Ask before the download instead of after it.
                    permission = Polkit.Permission.new_sync(ACTION, None, running)
                    if not permission.get_allowed():
                        try:
                            permission.acquire(running)
                        except GLib.Error as refusal:
                            # A dismissed prompt arrives as an ordinary I/O error.
                            raise PermissionError from refusal
                    self.transact(Flatpak, running)
                    if not browser.installed():
                        raise RuntimeError('Flatpak did not add it.')
            except Exception as problem:  # Every failure has to end in the window.
                error = problem
            finally:
                GLib.idle_add(self.finish, running, error)

        self.update(running=running, fraction=0.0, problem='', canceled=False)
        Thread(target=work, daemon=True).start()

    def cancel(self):
        if self.running:
            self.running.cancel()
            self.emit('changed')

    def transact(self, Flatpak, cancellable, dry=False):
        """Install with Flatpak's own checks, or only return the size of the download."""
        transaction = Flatpak.Transaction.new_for_installation(Flatpak.Installation.new_system(cancellable), cancellable)
        app = f'app/{browser.APP}/{Flatpak.get_default_arch()}/stable'
        weights, needed, finished, errors = {}, {app}, [], []

        def share(ref=None, percent=0):
            done = sum(weights[name] for name in finished) + weights.get(ref, 0) * percent / 100
            self.post(fraction=min(done / max(sum(weights.values()), 1), 1.0))

        def ready(_):
            for operation in transaction.get_operations():
                weights[operation.get_ref()] = weight(operation)
                if operation.get_ref() == app:
                    needed.add('runtime/' + operation.get_metadata().get_string('Application', 'runtime'))
            if not dry:
                self.post(size=sum(weights.values()))
            return not dry

        def start(_, operation, progress):
            progress.set_update_frequency(250)
            progress.connect('changed', lambda p: share(operation.get_ref(), p.get_progress()))

        def done(_, operation, *_rest):
            finished.append(operation.get_ref())
            share()

        def fail(_, operation, error, _details):
            # Continue without an optional extension, like Flatpak itself. PyGObject
            # cannot read its flag for that, so tell by what Chromium needs to run.
            if operation.get_ref() not in needed and not (cancellable and cancellable.is_cancelled()):
                return True
            errors.append(error)
            return False

        for signal, handler in (('ready', ready), ('new-operation', start), ('operation-done', done),
                                ('operation-error', fail)):
            transaction.connect(signal, handler)
        transaction.add_install('flathub', app, None)
        try:
            transaction.run(cancellable)
        except GLib.Error as error:
            if not (dry and weights):
                raise errors[0] if errors else error
        return sum(weights.values())

    def finish(self, running, error):
        canceled = running.is_cancelled() and error is not None
        self.running = None
        self.canceled = canceled
        self.problem = '' if canceled or not error else explain(error, self.online)
        self.refresh()
        if self.inhibitor:
            self.app.uninhibit(self.inhibitor)
        if self.direct and not canceled and not self.app.get_windows():
            note = Gio.Notification.new('Chromium was not installed' if self.problem else 'Chromium is ready')
            note.set_body(f'{self.problem} Web Browser in the dock leads back to the offer.' if self.problem
                          else 'Open it from the dock or click any link.')
            self.app.send_notification('browser', note)
        self.app.release()

    def open(self, uris=()):
        launcher = self.chromium or self.other
        if launcher:
            launcher.launch_uris(list(uris), None)
        return bool(launcher)

    def describe(self):
        size = f' About {amount(self.size)} to download.' if self.size else ''
        if self.stopping:
            return 'Stopping…'
        if self.running and not self.direct:
            return 'Opening Software…'
        if self.running:
            return (f'Installing from Flathub, about {amount(self.size)}. You can continue meanwhile.'
                    if self.size and self.fraction else 'Preparing the download…')
        if self.chromium:
            return 'Installed and ready to use.'
        if self.problem:
            return self.problem
        if self.canceled:
            return 'Canceled. Parts that were complete are kept for the next try.'
        if not self.online:
            return 'You are offline. Connect to a network to install it, now or later.'
        if not self.direct:
            return 'Choose Chromium from Flathub in Software to install it.'
        approval = ' An administrator has to approve it.' if self.approval else ''
        if self.other:
            return f'{self.other.get_display_name()} is ready to use. Chromium is optional.{size}{approval}'
        return f'Installs from Flathub for everyone on this computer.{size}{approval}'


def shared(app):
    """The installation of this process, whichever window shows it."""
    if not hasattr(app, 'browser_setup'):
        app.browser_setup = Setup(app)
    return app.browser_setup


class BrowserGroup(Adw.PreferencesGroup):
    """What the browser's state is, with the one action that fits it."""

    def __init__(self, setup):
        super().__init__()
        self.setup = setup
        self.handler = 0
        self.action = Gtk.Button(valign=Gtk.Align.CENTER)
        self.action.connect('clicked', lambda _: self.act())
        self.row = Adw.ActionRow(title='Chromium web browser', activatable_widget=self.action)
        self.row.set_use_markup(False)
        self.row.add_prefix(Gtk.Image(icon_name='web-browser-symbolic', pixel_size=22))
        self.row.add_suffix(self.action)
        self.bar = Gtk.ProgressBar(show_text=True, margin_top=10, margin_bottom=10, margin_start=14, margin_end=14)
        self.bar.update_property([Gtk.AccessibleProperty.LABEL], ['Chromium installation'])
        self.progress = Adw.PreferencesRow(child=self.bar, activatable=False, focusable=False)
        self.add(self.row)
        self.add(self.progress)
        # Follow the installation only while the page is visible.
        self.connect('map', self.on_map)
        self.connect('unmap', self.on_unmap)

    def on_map(self, _):
        self.handler = self.setup.connect('changed', self.sync)
        self.setup.measured = False
        self.setup.refresh()

    def on_unmap(self, _):
        self.setup.disconnect(self.handler)

    def act(self):
        if self.setup.running:
            self.setup.cancel()
        elif self.setup.chromium:
            self.setup.open()
        else:
            self.setup.install()

    def sync(self, *_):
        setup = self.setup
        setup.measure()
        self.action.set_label('Cancel' if setup.running else 'Open' if setup.chromium
                              else 'Open in Software' if not setup.direct else 'Try again' if setup.problem else 'Install')
        self.action.set_sensitive(not setup.stopping)
        self.row.set_subtitle(setup.describe())
        self.progress.set_visible(bool(setup.running))
        self.bar.set_fraction(setup.fraction)


class Offer(Adw.ApplicationWindow):
    """Shown instead of nothing when a link has no browser to open it."""

    def __init__(self, app):
        super().__init__(application=app, title='Web Browser', default_width=500, default_height=420)
        self.set_size_request(320, 300)
        self.setup = shared(app)
        self.uris = []
        self.group = BrowserGroup(self.setup)
        self.page = Adw.StatusPage(icon_name='web-browser', child=self.group, css_classes=['compact'])
        view = Adw.ToolbarView(content=self.page)
        view.add_top_bar(Adw.HeaderBar())
        self.set_content(view)
        keys = Gtk.ShortcutController()
        keys.add_shortcut(Gtk.Shortcut.new(Gtk.ShortcutTrigger.parse_string('Escape'),
                                           Gtk.CallbackAction.new(lambda *_: self.close() or True)))
        self.add_controller(keys)
        self.handler = self.setup.connect('changed', self.sync)
        self.connect('close-request', self.on_close)
        self.sync()
        self.set_focus(self.group.action)

    def on_close(self, _):
        self.setup.disconnect(self.handler)
        return False

    def wait_for(self, uris):
        self.uris += [uri for uri in uris if uri not in self.uris]
        self.sync()

    def sync(self, *_):
        ready = self.setup.chromium or self.setup.other
        self.page.set_title('Your browser is ready' if ready else 'No web browser yet')
        self.page.set_description(
            None if ready else 'Your link opens as soon as Chromium is installed.' if self.uris
            else 'Install Chromium here. Software has other browsers.' if self.setup.direct
            else 'Choose a browser in Software.')
        if ready and self.uris and not self.setup.running:
            uris, self.uris = self.uris, []
            self.setup.open(uris)
            self.close()


def offer(app, uris):
    window = next((w for w in app.get_windows() if isinstance(w, Offer)), None) or Offer(app)
    window.present()
    window.wait_for(uris)
