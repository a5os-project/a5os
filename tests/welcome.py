"""Exercise the native assistant with an ephemeral display, home and settings."""
import os
from pathlib import Path
import runpy
import subprocess
import sys
import threading
import time
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch
import warnings

if os.environ.get('GSETTINGS_BACKEND') != 'memory' or not os.environ.get('A5OS_TEST_HOME'):
    sys.exit('Run via tests/check.sh with an isolated home and GSettings backend.')

source = Path(sys.argv.pop(1))
welcome = runpy.run_path(str(source), run_name="a5os_welcome")
Adw = welcome['Adw']
app = Adw.Application(application_id='org.a5os.Welcome.Test')
app.register(None)
css = welcome['install_style']()
Gio, GLib = welcome['Gio'], welcome['GLib']
setup_module = welcome['browser_setup']
browser = setup_module['browser']


class TestWelcome(unittest.TestCase):
    def setUp(self):
        self.state = Path(welcome['state_path']())
        self.state.unlink(missing_ok=True)
        self.window = welcome['Welcome'](app)
        self.window.present()

    def tearDown(self):
        for window in app.get_windows():
            window.destroy()

    def test_mark_follows_the_desktop_accent(self):
        prefs = self.window.ui
        mark = welcome['wordmark'](110, prefs)
        picture = mark.get_last_child()
        self.assertEqual(picture.get_alternative_text(), 'A5OS')
        for color in ('orange', 'slate'):
            prefs.set_string('accent-color', color)
            self.assertEqual(picture.get_file().get_basename(), color + '.svg')
            self.assertIsNotNone(picture.get_paintable())
        prefs.reset('accent-color')

    def test_resume_and_finish(self):
        window = self.window
        self.assertEqual(window.index, 0)
        window.start.emit('clicked')
        self.assertEqual(window.pages.get_visible_child_name(), 'Appearance')
        self.assertEqual(window.get_focus(), window.next)
        window.modes[0].emit('clicked')
        self.assertEqual(window.ui.get_string('color-scheme'), 'prefer-light')
        window.background.set_string('picture-uri', 'file:///custom.jpg')
        self.assertTrue(window.apply_wallpaper.get_sensitive())
        with patch.object(window, 'toast') as toast:
            window.apply_wallpaper.emit('clicked')
            toast.assert_not_called()
        self.assertTrue(window.background.get_string('picture-uri-dark').endswith('horizon-dusk.jpg'))
        self.assertTrue(window.background.get_string('picture-uri').endswith('horizon-day.jpg'))
        self.assertFalse(window.apply_wallpaper.get_sensitive())
        self.assertEqual(window.apply_wallpaper.get_label(), 'Applied')
        window.next.emit('clicked')
        window.close()
        self.assertEqual(self.state.read_text(), 'Hardware')
        window = welcome['Welcome'](app)
        window.present()
        self.assertEqual(window.index, 2)
        window.advance()
        self.assertEqual(window.pages.get_visible_child_name(), 'Accounts')
        self.assertEqual(window.counter.get_label(), 'Step 3 of 4')
        window.advance()
        self.assertEqual(window.pages.get_visible_child_name(), 'Finish')
        self.assertEqual(window.counter.get_label(), 'Step 4 of 4')
        self.assertEqual(window.next.get_label(), 'Finish setup')
        window.advance()
        self.assertEqual(self.state.read_text(), 'done')
        subprocess.run(['/usr/bin/python3', '-I', str(source), '--autostart'],
                       check=True, timeout=5, env=dict(os.environ, DISPLAY=''))
        reopened = welcome['Welcome'](app)
        self.assertEqual(reopened.index, 0)
        reopened.present()
        reopened.close()
        self.assertEqual(self.state.read_text(), 'done')

    def test_preview_palette(self):
        self.window.start.emit('clicked')
        scheme = welcome['Gtk'].InterfaceColorScheme
        for index, expected in ((0, scheme.LIGHT), (1, scheme.DARK)):
            self.window.modes[index].emit('clicked')
            self.assertEqual(css.props.prefers_color_scheme, expected)

    def test_skip(self):
        self.window.skip.emit('clicked')
        self.assertEqual(self.state.read_text(), 'done')

    def test_build_pages_on_first_visit(self):
        window = self.window
        self.assertEqual(list(window.pending_pages), list(welcome['STEPS'][1:]))
        self.assertNotIn('day', vars(window))
        window.start.emit('clicked')
        day = window.day
        positions = window.positions
        window.back.emit('clicked')
        window.start.emit('clicked')
        self.assertIs(window.positions, positions)
        window.nav[-1].emit('clicked')
        self.assertIs(window.day, day)
        self.assertEqual(list(window.pending_pages), ['Hardware', 'Accounts'])

    def test_resume_finish_before_appearance(self):
        self.window.close()
        self.state.write_text('Finish')
        window = welcome['Welcome'](app)
        window.present()
        self.assertEqual(window.pages.get_visible_child_name(), 'Finish')
        window.ui.set_string('color-scheme', 'prefer-light')
        window.dock.set_string('dock-position', 'TOP')
        self.assertEqual(window.summary_text.get_label(), 'Light appearance  ·  Dock on the top')
        window.nav[0].emit('clicked')
        self.assertTrue(window.modes[0].get_active())
        self.assertEqual(window.positions.get_active_name(), 'TOP')

    def test_account_apps_arrive_once_and_ignore_close(self):
        window = self.window
        thread = Mock()
        with patch.dict(window.accounts.__globals__, Thread=thread):
            window.goto(3)
            window.goto(2)
            window.goto(3)
            thread.return_value.start.assert_called_once()
            callback, = thread.call_args.kwargs['args']
        app_info = object()
        with patch.object(window, 'link') as link:
            callback([('Example', app_info)])
            self.assertEqual(link.call_args.args[1:], ('user-available', 'Example', '', app_info))
            window.close()
            callback([('Late', app_info)])
            link.assert_called_once()

    def test_dock_and_summary(self):
        window = self.window
        window.start.emit('clicked')
        Gtk = welcome['Gtk']
        for edge, horizontal, vertical in [
            ('RIGHT', Gtk.Align.END, Gtk.Align.CENTER),
            ('TOP', Gtk.Align.CENTER, Gtk.Align.START),
            ('LEFT', Gtk.Align.START, Gtk.Align.CENTER),
            ('BOTTOM', Gtk.Align.CENTER, Gtk.Align.END),
        ]:
            with self.subTest(edge=edge):
                window.positions.set_active_name(edge)
                self.assertEqual(window.dock.get_string('dock-position'), edge)
                for dock in window.dock_previews:
                    self.assertEqual((dock.get_halign(), dock.get_valign()), (horizontal, vertical))

        window.modes[0].emit('clicked')
        window.nav[-1].emit('clicked')
        self.assertEqual(window.finish_image.get_visible_child_name(), 'day')
        self.assertEqual(window.summary_text.get_label(), 'Light appearance  ·  Dock on the bottom')
        window.back.emit('clicked')
        self.assertEqual(window.pages.get_visible_child_name(), 'Accounts')
        window.nav[0].emit('clicked')
        window.dock.set_string('dock-position', 'RIGHT')
        self.assertEqual(window.positions.get_active_name(), 'RIGHT')
        window.modes[1].emit('clicked')
        window.nav[-1].emit('clicked')
        self.assertEqual(window.finish_image.get_visible_child_name(), 'dusk')
        self.assertEqual(window.summary_text.get_label(), 'Dark appearance  ·  Dock on the right')
        window.ui.set_string('color-scheme', 'prefer-light')
        self.assertTrue(window.modes[0].get_active())
        self.assertEqual(window.finish_image.get_visible_child_name(), 'day')

    def test_back_and_retry_skip(self):
        window = self.window
        window.start.emit('clicked')
        window.back.emit('clicked')
        self.assertEqual(window.stack.get_visible_child_name(), 'intro')
        self.assertEqual(window.get_focus(), window.start)
        with patch.object(welcome['GLib'], 'file_set_contents', side_effect=OSError), \
                patch.object(window, 'toast') as toast:
            window.skip.emit('clicked')
            toast.assert_called_once()
            self.assertTrue(window.get_visible())
            self.assertFalse(window.completed)
        window.skip.emit('clicked')
        self.assertEqual(self.state.read_text(), 'done')

    def test_resume_after_removed_step(self):
        self.window.close()
        self.state.write_text('Software')
        window = welcome['Welcome'](app)
        window.present()
        self.assertEqual(window.pages.get_visible_child_name(), 'Accounts')
        self.assertEqual(window.counter.get_label(), 'Step 3 of 4')
        self.assertEqual(window.next.get_label(), 'Continue')
        window.close()
        self.assertEqual(self.state.read_text(), 'Accounts')

    def test_launch_actions(self):
        def buttons(widget):
            if isinstance(widget, welcome['Gtk'].Button):
                yield widget
            child = widget.get_first_child()
            while child is not None:
                yield from buttons(child)
                child = child.get_next_sibling()

        self.window.start.emit('clicked')
        self.window.next.emit('clicked')
        self.window.next.emit('clicked')
        actions = {button.get_tooltip_text(): button for button in buttons(self.window)}
        for name, command in [
            ('Additional drivers', ['/usr/bin/python3', '-I', str(source.resolve().parents[1] / 'nvidia.py'), 'review']),
            ('GitHub CLI', ['/usr/bin/gh', 'auth', 'login', '--web']),
        ]:
            with self.subTest(name=name), patch.object(self.window, 'launch') as launch:
                actions[name].emit('clicked')
                launch.assert_called_once_with(['/usr/bin/ghostty', '--gtk-single-instance=false', '-e', *command])

        for name, command in [
            ('Displays', ['/usr/bin/a5os-settings', 'display']),
            ('Network', ['/usr/bin/a5os-settings', 'network']),
            ('Firmware', ['/usr/bin/gnome-firmware']),
            ('Software Updater', ['/usr/bin/a5os-settings', 'updates']),
            ('My account', ['/usr/bin/a5os-settings', 'system', 'users']),
            ('Online Accounts', ['/usr/bin/gnome-online-accounts-gtk']),
        ]:
            with self.subTest(name=name), patch.object(self.window, 'launch') as launch:
                actions[name].emit('clicked')
                launch.assert_called_once_with(command)


class Operation:
    def __init__(self, ref, size, subpaths=()):
        self.ref, self.size, self.subpaths = ref, size, subpaths

    def get_ref(self):
        return self.ref

    def get_download_size(self):
        return self.size

    def get_subpaths(self):
        return self.subpaths

    def get_metadata(self):
        return Mock(get_string=lambda *key: {('Application', 'runtime'): 'org.example.Platform/x86_64/1'}[key])


class Progress:
    percent = 0

    def set_update_frequency(self, _):
        pass

    def connect(self, _, handler):
        self.handler = handler

    def get_progress(self):
        return self.percent


class FakeFlatpak:
    """Stands in for libflatpak and polkit. Each test decides how a run goes."""
    operations = [Operation('runtime/org.example.Platform/x86_64/1', 300_000_000),
                  Operation('runtime/org.example.Platform.Locale/x86_64/1', 400_000_000, ['/en']),
                  Operation('app/org.chromium.Chromium/x86_64/stable', 190_000_000)]

    def __init__(self):
        self.present, self.remote, self.allowed = False, True, True
        self.errors, self.approve, self.installs = [], None, 0
        self.step = threading.Semaphore(0)  # Released once for each half of an operation.
        self.reached = threading.Semaphore(0)
        fake = self

        class Transaction:
            @classmethod
            def new_for_installation(cls, *_):
                return cls()

            def __init__(self):
                self.handlers = {}

            def connect(self, signal, handler):
                self.handlers[signal] = handler

            def add_install(self, *wanted):
                assert wanted == ('flathub', 'app/org.chromium.Chromium/x86_64/stable', None), wanted

            def get_operations(self):
                return fake.operations

            def run(self, cancellable):
                if not self.handlers['ready'](self):
                    raise GLib.Error('Aborted by user', 'flatpak-error-quark', 4)
                fake.installs += 1
                for operation in fake.operations:
                    progress = Progress()
                    self.handlers['new-operation'](self, operation, progress)
                    progress.percent = 50
                    progress.handler(progress)
                    fake.reached.release()
                    assert fake.step.acquire(timeout=10)
                    error = fake.errors.pop(0) if fake.errors else None
                    if cancellable.is_cancelled():
                        error = GLib.Error('Operation was cancelled', 'g-io-error-quark', Gio.IOErrorEnum.CANCELLED)
                    if not error:
                        self.handlers['operation-done'](self, operation, 'commit', 0)
                    # PyGObject always passes 0 for the details.
                    elif not self.handlers['operation-error'](self, operation, error, 0):
                        raise GLib.Error('Aborted due to failure', 'flatpak-error-quark', 4)
                fake.present = True

        class Permission:
            @staticmethod
            def new_sync(action, *_):
                assert action == 'org.freedesktop.Flatpak.app-install'
                return SimpleNamespace(get_allowed=lambda: fake.allowed, acquire=fake.acquire)

        self.Flatpak = SimpleNamespace(Transaction=Transaction, get_default_arch=lambda: 'x86_64',
                                       Installation=SimpleNamespace(new_system=lambda _: None))
        self.Polkit = SimpleNamespace(Permission=Permission)

    def acquire(self, _):
        if self.approve is not True:
            # What polkit reports when someone closes its prompt.
            raise GLib.Error('User dismissed authentication dialog', 'g-io-error-quark', Gio.IOErrorEnum.CANCELLED)

    def check_remote(self):
        if not self.remote:
            raise ValueError('The system Flathub remote is missing.')

    def launcher(self):
        return self.app if self.present else None


class TestBrowser(unittest.TestCase):
    """The offer to install Chromium, without a network or a real Flatpak."""

    def setUp(self):
        self.fake = fake = FakeFlatpak()
        fake.app = Mock(get_display_name=lambda: 'Chromium')
        self.online, self.metered, self.elsewhere = True, False, None
        network = self.network = Mock(get_network_available=lambda: self.online, get_network_metered=lambda: self.metered)
        for name, value in dict(check_remote=fake.check_remote, installed=lambda: fake.present,
                                chromium=fake.launcher, other=lambda: self.elsewhere).items():
            patcher = patch.object(browser, name, value)
            patcher.start()
            self.addCleanup(patcher.stop)
        scope = patch.dict(setup_module['Setup'].install.__globals__,
                           direct_install=lambda: True, libraries=lambda: (fake.Flatpak, fake.Polkit))
        scope.start()
        self.addCleanup(scope.stop)
        self.app = Mock(get_windows=lambda: [object()], inhibit=Mock(return_value=7))
        with patch.object(Gio.NetworkMonitor, 'get_default', lambda: network):
            self.setup = setup_module['Setup'](self.app)
        app.browser_setup = self.setup
        self.addCleanup(lambda: delattr(app, 'browser_setup'))
        state = Path(welcome['state_path']())
        state.parent.mkdir(parents=True, exist_ok=True)
        state.write_text('Accounts')
        self.window = welcome['Welcome'](app)
        self.window.present()
        self.addCleanup(lambda: [window.destroy() for window in app.get_windows()])
        self.group = self.window.browser
        self.wait(self.group.get_mapped)

    def wait(self, condition):
        end = time.monotonic() + 5
        with warnings.catch_warnings():
            # PyGObject's own use of asyncio.
            warnings.simplefilter('ignore', DeprecationWarning)
            while not condition():
                self.assertLess(time.monotonic(), end, 'Timed out')
                GLib.MainContext.default().iteration(False)
                time.sleep(.002)

    def settle(self):
        self.wait(lambda: not self.setup.running)

    def click(self, label):
        self.assertEqual(self.group.action.get_label(), label)
        self.group.action.emit('clicked')

    @property
    def text(self):
        return self.group.row.get_subtitle()

    def test_offers_without_starting(self):
        self.wait(lambda: self.setup.size)
        # The language pack counts with what is really fetched.
        self.assertEqual(self.setup.size, 500_000_000)
        self.assertIn('for everyone on this computer', self.text)
        self.assertIn('500', self.text)
        self.assertEqual(self.group.action.get_label(), 'Install')
        self.assertFalse(self.group.progress.get_visible())
        self.assertEqual(self.fake.installs, 0)
        self.app.hold.assert_not_called()

    def test_older_desktop_uses_software(self):
        self.wait(lambda: not self.setup.measuring)
        with patch.object(setup_module['gi'], 'require_version', side_effect=ValueError('Namespace Flatpak not available')):
            self.assertFalse(setup_module['direct_install']())
        self.setup.update(direct=False, size=0, measured=False)
        self.assertFalse(self.setup.measuring)
        with patch.object(Gio.Subprocess, 'new') as launch:
            self.fake.remote = False
            self.click('Open in Software')
            self.settle()
            launch.assert_not_called()
            self.assertIn('Flathub is missing', self.text)
            self.fake.remote = True
            self.app.get_windows = lambda: []
            self.click('Open in Software')
            self.settle()
            launch.assert_called_once_with(['/usr/bin/gnome-software', '--details=org.chromium.Chromium'],
                                           Gio.SubprocessFlags.NONE)
        self.assertFalse(self.setup.chromium)
        self.app.send_notification.assert_not_called()
        self.fake.present = True
        self.setup.monitor.emit('changed')
        self.click('Open')
        self.fake.app.launch_uris.assert_called_once_with([], None)

    def test_installs_with_progress(self):
        self.wait(lambda: self.setup.size)
        self.click('Install')
        self.app.hold.assert_called_once()
        self.assertTrue(self.group.progress.get_visible())
        seen = []
        for _ in self.fake.operations:
            self.assertTrue(self.fake.reached.acquire(timeout=5))
            self.wait(lambda: self.setup.fraction > (seen[-1] if seen else 0))
            seen.append(self.group.bar.get_fraction())
            self.assertIn('You can continue', self.text)
            self.fake.step.release()
        self.settle()
        self.assertEqual([round(value, 2) for value in seen], [.3, .61, .81])
        self.assertEqual(self.text, 'Installed and ready to use.')
        self.assertFalse(self.group.progress.get_visible())
        self.app.release.assert_called_once()
        self.app.uninhibit.assert_called_once_with(7)
        self.app.send_notification.assert_not_called()
        self.click('Open')
        self.fake.app.launch_uris.assert_called_once_with([], None)
        self.assertEqual(self.fake.installs, 1)

    def test_cancels_and_continues(self):
        self.click('Install')
        self.assertTrue(self.fake.reached.acquire(timeout=5))
        self.click('Cancel')
        self.assertEqual(self.text, 'Stopping…')
        self.assertFalse(self.group.action.get_sensitive())
        self.fake.step.release()
        self.settle()
        self.assertIn('Canceled', self.text)
        self.assertFalse(self.setup.problem)
        self.app.release.assert_called_once()
        for _ in self.fake.operations:
            self.fake.step.release()
        self.click('Install')
        self.settle()
        self.assertEqual(self.group.action.get_label(), 'Open')

    def test_offline_then_online(self):
        self.wait(lambda: self.setup.size)
        self.window.goto(4)
        self.online = False
        self.setup.size = 0
        self.window.goto(3)
        self.wait(self.group.get_mapped)
        self.assertIn('You are offline', self.text)
        self.fake.errors = [GLib.Error('Could not resolve hostname', 'g-io-error-quark', Gio.IOErrorEnum.HOST_NOT_FOUND)]
        self.fake.step.release()
        self.click('Install')
        self.settle()
        self.assertIn('no network connection', self.text)
        self.assertEqual(self.group.action.get_label(), 'Try again')
        self.online, self.setup.size = True, 0
        self.network.connect.call_args.args[1]()  # The connection is back.
        self.wait(lambda: self.setup.size)
        self.assertIn('to download', self.text)
        for _ in self.fake.operations:
            self.fake.step.release()
        self.click('Install')
        self.settle()
        self.assertEqual(self.text, 'Installed and ready to use.')

    def test_only_the_essential_parts_can_fail_it(self):
        broken = GLib.Error('Odd', 'flatpak-error-quark', 11)
        for step, complete in enumerate((False, True, False)):  # Runtime, extension, app.
            with self.subTest(part=self.fake.operations[step].get_ref()):
                self.fake.present, self.fake.errors = False, [None] * step + [broken]
                self.setup.refresh()
                while self.fake.step.acquire(blocking=False):
                    pass
                for _ in self.fake.operations:
                    self.fake.step.release()
                self.setup.install()
                self.settle()
                self.assertEqual(bool(self.setup.chromium), complete)
                self.assertEqual('Odd' in self.text, not complete)

    def test_unknown_size_is_asked_once(self):
        self.wait(lambda: self.setup.size)
        self.window.goto(4)
        self.setup.size, asked = 0, []
        with patch.object(self.setup, 'transact', side_effect=lambda *_, **__: asked.append(1) or 0):
            self.window.goto(3)
            self.wait(lambda: asked and not self.setup.measuring)
            self.setup.refresh()
            self.assertEqual(len(asked), 1)
        self.assertNotIn('to download', self.text)
        self.assertEqual(self.group.action.get_label(), 'Install')

    def test_metered_network_is_left_alone(self):
        self.wait(lambda: self.setup.size)
        self.window.goto(4)
        self.metered, self.setup.size = True, 0
        self.window.goto(3)
        self.wait(self.group.get_mapped)
        self.assertFalse(self.setup.measuring)

    def test_needs_an_administrator(self):
        self.wait(lambda: not self.setup.measuring)
        self.fake.allowed, self.setup.size, self.setup.measured = False, 0, False
        self.setup.measure()
        self.wait(lambda: self.setup.approval)
        self.assertIn('An administrator has to approve it', self.text)
        self.click('Install')
        self.settle()
        self.assertIn('Only an administrator', self.text)
        self.assertEqual(self.fake.installs, 0)  # Refused before the download.
        self.fake.approve = True
        for _ in self.fake.operations:
            self.fake.step.release()
        self.click('Try again')
        self.settle()
        self.assertEqual(self.group.action.get_label(), 'Open')

    def test_explains_failures(self):
        explain = setup_module['explain']
        io = Gio.IOErrorEnum
        for error, words in [
            (GLib.Error('x', 'flatpak-error-quark', 18), 'free space'),
            (GLib.Error('x', 'g-io-error-quark', io.NO_SPACE), 'free space'),
            (GLib.Error('x', 'flatpak-error-quark', 12), 'signature'),
            (GLib.Error('x', 'g-io-error-quark', io.TIMED_OUT), 'could not be reached'),
            (GLib.Error('x', 'g-dbus-error-quark', 9), 'Only an administrator'),
            (GLib.Error('Odd', 'flatpak-error-quark', 11), 'Odd'),
            (ValueError('remote'), 'Flathub is missing'),
        ]:
            with self.subTest(words=words):
                self.assertIn(words, explain(error, True))
        self.fake.remote = False
        self.click('Install')
        self.settle()
        self.assertIn('Flathub is missing', self.text)
        self.assertEqual(self.fake.installs, 0)

    def test_knows_the_present_state(self):
        self.fake.present = True
        self.setup.monitor.emit('changed')
        self.assertEqual(self.text, 'Installed and ready to use.')
        self.fake.present = False
        self.elsewhere = Mock(get_display_name=lambda: 'Firefox')
        self.setup.refresh()
        self.assertIn('Firefox is ready to use. Chromium is optional.', self.text)

    def test_finish_and_close_keep_the_download(self):
        self.window.goto(4)
        self.assertIn('No web browser yet', self.window.browser_note.get_label())
        self.window.goto(3)
        self.click('Install')
        self.window.goto(4)
        self.assertIn('still installing', self.window.browser_note.get_label())
        self.app.get_windows = lambda: []
        self.window.next.emit('clicked')
        self.assertTrue(self.window.completed)
        self.assertTrue(self.setup.running)
        for _ in self.fake.operations:
            self.fake.step.release()
        self.settle()
        self.app.send_notification.assert_called_once()

    def test_link_waits_for_the_browser(self):
        setup_module['offer'](app, ['https://example.org/'])
        setup_module['offer'](app, ['https://example.org/', 'file:///tmp/page.html'])
        window, = [w for w in app.get_windows() if isinstance(w, setup_module['Offer'])]
        self.assertIn('as soon as Chromium is installed', window.page.get_description())
        self.wait(window.group.get_mapped)
        for _ in self.fake.operations:
            self.fake.step.release()
        window.group.action.emit('clicked')
        self.settle()
        self.fake.app.launch_uris.assert_called_once_with(['https://example.org/', 'file:///tmp/page.html'], None)
        self.assertNotIn(window, app.get_windows())


if __name__ == '__main__':
    unittest.main()
