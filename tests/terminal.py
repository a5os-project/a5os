"""Exercise the dock migration without accessing the desktop user's settings."""
import os
from pathlib import Path
import runpy
import subprocess
import tempfile
import sys
import unittest

os.environ['GSETTINGS_BACKEND'] = 'memory'
from gi.repository import Gio
from unittest.mock import patch

source = Path(sys.argv.pop(1))
terminal = runpy.run_path(str(source))
old, new = terminal['PTYXIS'], terminal['GHOSTTY']


class TerminalPins(unittest.TestCase):
    def test_manual_ptyxis_is_preserved(self):
        with patch.dict(terminal['main'].__globals__, check_default=lambda: None), \
                patch('subprocess.run') as run, patch('subprocess.check_output', return_value='ptyxis\n'):
            run.return_value = subprocess.CompletedProcess([], 0, stdout='installed')
            terminal['main']('verify')
            with patch('os.geteuid', return_value=0):
                terminal['main']('apply')
            for call in run.call_args_list:
                self.assertNotIn('--remove', call.args[0])

    def test_pins(self):
        shell = Gio.Settings.new('org.gnome.shell')
        for before, after in [
            (None, None),
            ([], []),
            (['other.desktop'], ['other.desktop']),
            (['a.desktop', old, 'b.desktop'], ['a.desktop', new, 'b.desktop']),
            ([old, 'a.desktop', new], ['a.desktop', new]),
        ]:
            with self.subTest(before=before):
                shell.reset('favorite-apps')
                if before is not None:
                    shell.set_strv('favorite-apps', before)
                terminal['migrate_pins']()
                terminal['migrate_pins']()
                value = shell.get_user_value('favorite-apps')
                self.assertEqual(value.unpack() if value is not None else None, after)


class Profile(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.home = Path(tmp.name)
        env = patch.dict(os.environ, {'HOME': tmp.name, 'PATH': '/usr/bin:/bin', 'LANG': 'C.UTF-8'}, clear=True)
        env.start()
        self.addCleanup(env.stop)
        self.rc = self.home / '.bashrc'
        self.config = self.home / '.config/ghostty/config.ghostty'

    def test_login_skips_initialized_profile(self):
        os.environ['XDG_RUNTIME_DIR'] = str(self.home)
        service = source.parents[2] / 'lib/systemd/user/a5os-terminal.service'
        condition = next(line for line in service.read_text().splitlines()
                         if line.startswith('ConditionPathExists='))
        command = ['systemd-analyze', '--user', 'condition', condition]
        for state in (None, self.home / 'custom-state'):
            with self.subTest(state=state):
                if state:
                    os.environ['XDG_STATE_HOME'] = str(state)
                subprocess.run(command, check=True, capture_output=True)
                terminal['profile']()
                self.assertEqual(subprocess.run(command, capture_output=True).returncode, 1)

    def test_once(self):
        original = Path('/etc/skel/.bashrc').read_text() + '\nexport CUSTOM=keep\n'
        self.rc.write_text(original)
        terminal['profile']()
        self.assertEqual((self.home / '.local/state/a5os/terminal/bashrc.before').read_text(), original)
        updated = self.rc.read_text()
        self.assertIn('HISTFILESIZE=100000', updated)
        self.assertIn('export CUSTOM=keep', updated)
        self.assertIn('config-file = ?local.ghostty', self.config.read_text())
        self.assertEqual(subprocess.check_output(['git', 'config', 'pager.diff'], cwd=self.home, text=True), 'delta\n')
        self.config.unlink()
        terminal['profile']()
        self.assertFalse(self.config.exists())
        self.assertEqual(self.rc.read_text(), updated)

    def test_custom(self):
        self.rc.write_text('PS1=custom\n')
        self.config.parent.mkdir(parents=True)
        self.config.write_text('font-size = 15\n')
        subprocess.run(['git', 'config', '--global', 'core.pager', 'less'], check=True)
        terminal['profile']()
        self.assertEqual(self.rc.read_text(), 'PS1=custom\n')
        self.assertEqual(self.config.read_text(), 'font-size = 15\n')
        self.assertNotIn('include', (self.home / '.gitconfig').read_text())


if __name__ == '__main__':
    unittest.main()
