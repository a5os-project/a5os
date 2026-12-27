"""Exercise the native assistant with an ephemeral display, home and settings."""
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
        self.assertFalse(window.selection())
        window.advance()
        window.advance()
        self.assertEqual(window.index, 5)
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

    def test_software_review(self):
        window = self.window
        with patch.dict(window.goto.__globals__, installed=lambda: {'vlc'}):
            window.goto(3)
            self.assertFalse(window.checks['vlc'].get_sensitive())
            window.checks['gimp'].set_active(True)
            self.assertEqual(window.selection(), ['gimp'])
            window.goto(5)
            self.assertEqual(window.index, 3)
            with patch.object(window, 'run_apt') as action:
                window.advance()
                action.assert_called_once_with(['gimp'], True)
        args = welcome['install_args']
        self.assertNotIn('/usr/bin/pkexec', args(['vlc'], True))
        self.assertEqual(args(['vlc'], False), ['/usr/bin/pkexec', '/usr/bin/apt-get',
                                               '--no-remove', '-y', 'install', 'vlc'])
        with self.assertRaises(ValueError):
            args(['--remove'], False)

    def test_driver_scan_declined(self):
        answer = subprocess.CompletedProcess([], 0, stdout='example-driver')
        with patch('subprocess.run', return_value=answer) as run, patch('sys.stdin.isatty', return_value=True), \
                patch('builtins.input', return_value=''):
            self.assertEqual(welcome['drivers'](), 0)
            run.assert_called_once()


if __name__ == '__main__':
    unittest.main()
