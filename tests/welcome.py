"""Exercise the native assistant with an ephemeral display, home and settings."""
from contextlib import redirect_stdout
from io import StringIO
import os
from pathlib import Path
import runpy
import subprocess
import sys
import unittest
from unittest.mock import patch

if os.environ.get('GSETTINGS_BACKEND') != 'memory' or not os.environ.get('A5OS_TEST_HOME'):
    sys.exit('Run via tests/check.sh with an isolated home and GSettings backend.')

source = Path(sys.argv.pop(1))
welcome = runpy.run_path(str(source), run_name="a5os_welcome")
Adw = welcome['Adw']
app = Adw.Application(application_id='org.a5os.Welcome.Test')
app.register(None)


class TestWelcome(unittest.TestCase):
    def setUp(self):
        self.state = welcome['state_path']()
        self.state.unlink(missing_ok=True)
        self.window = welcome['Welcome'](app)
        self.window.present()

    def tearDown(self):
        for window in app.get_windows():
            window.destroy()

    def test_resume_and_finish(self):
        window = self.window
        self.assertEqual(window.index, 0)
        window.goto(1)
        window.modes[0].emit('clicked')
        self.assertEqual(window.ui.get_string('color-scheme'), 'prefer-light')
        window.wallpaper()
        self.assertTrue(window.background.get_string('picture-uri-dark').endswith('horizon-dusk.jpg'))
        window.advance()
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

    def test_skip(self):
        self.window.finish()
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
