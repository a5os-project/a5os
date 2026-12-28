"""Exercise the native assistant with an ephemeral display, home and settings."""
from contextlib import redirect_stdout
from io import StringIO
import os
from pathlib import Path
import runpy
import subprocess
import sys
import unittest
from unittest.mock import Mock, patch

if os.environ.get('GSETTINGS_BACKEND') != 'memory' or not os.environ.get('A5OS_TEST_HOME'):
    sys.exit('Run via tests/check.sh with an isolated home and GSettings backend.')

source = Path(sys.argv.pop(1))
welcome = runpy.run_path(str(source), run_name="a5os_welcome")
Adw = welcome['Adw']
app = Adw.Application(application_id='org.a5os.Welcome.Test')
app.register(None)
css = welcome['install_style']()


class TestWelcome(unittest.TestCase):
    def setUp(self):
        self.state = Path(welcome['state_path']())
        self.state.unlink(missing_ok=True)
        self.window = welcome['Welcome'](app)
        self.window.present()

    def tearDown(self):
        for window in app.get_windows():
            window.destroy()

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
            ('Additional drivers', ['/usr/bin/python3', '-I', str(source.resolve()), '--drivers']),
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

    def test_driver_scan_declined(self):
        answer = subprocess.CompletedProcess([], 0, stdout='example-driver')
        with patch('subprocess.run', return_value=answer) as run, patch('sys.stdin.isatty', return_value=True), \
                patch('builtins.input', return_value='') as prompt, redirect_stdout(StringIO()) as output:
            self.assertEqual(welcome['drivers'](), 0)
            run.assert_called_once()
            self.assertNotIn('Ubuntu', output.getvalue())
            self.assertEqual(prompt.call_args_list[0].args, ('Install the recommended drivers? [y/N] ',))

    def test_driver_scan_empty(self):
        answer = subprocess.CompletedProcess([], 0, stdout='')
        with patch('subprocess.run', return_value=answer) as run, patch('sys.stdin.isatty', return_value=True), \
                patch('builtins.input', return_value='') as prompt, redirect_stdout(StringIO()) as output:
            self.assertEqual(welcome['drivers'](), 0)
            run.assert_called_once()
            prompt.assert_called_once_with('Press Enter to close. ')
            self.assertIn('No additional drivers are recommended.', output.getvalue())
            self.assertNotIn('Ubuntu', output.getvalue())


if __name__ == '__main__':
    unittest.main()
