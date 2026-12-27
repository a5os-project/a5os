"""Exercise the actual Ubuntu user directory updater in temporary accounts."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

helper = Path(sys.argv.pop(1)).resolve()


class UserDirs(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.home = Path(tmp.name)
        self.config = self.home / '.config'
        self.dirs = self.config / 'user-dirs.dirs'
        self.env = dict(HOME=tmp.name, XDG_CONFIG_HOME=str(self.config), LANG='C.UTF-8')

    def login(self):
        subprocess.run(['/usr/bin/python3', '-I', helper], env=self.env, check=True)
        subprocess.run(['/usr/bin/xdg-user-dirs-update'], env=self.env, check=True)
        return Path(subprocess.check_output(['/usr/bin/xdg-user-dir', 'DESKTOP'],
                                            env=self.env, text=True).strip())

    def test_new(self):
        for _ in range(2):
            self.assertEqual(self.login(), self.home)
            self.assertFalse((self.home / 'Desktop').exists())
            self.assertTrue((self.home / 'Downloads').is_dir())

    def test_existing(self):
        self.config.mkdir()
        for folder in ('Desktop', 'My workspace'):
            file = self.home / folder / 'keep'
            file.parent.mkdir()
            file.write_text('safe')
            link = self.home / 'My docs'
            link.mkdir(exist_ok=True)
            self.dirs.write_text(f'XDG_DESKTOP_DIR="$HOME/{folder}"\nXDG_DOCUMENTS_DIR="$HOME/My docs"\n')
            for _ in range(2):
                self.assertEqual(self.login(), self.home if folder == 'Desktop' else file.parent)
                self.assertEqual(file.read_text(), 'safe')
                self.assertIn('XDG_DOCUMENTS_DIR="$HOME/My docs"', self.dirs.read_text())

    def test_disabled(self):
        self.config.mkdir()
        (self.config / 'user-dirs.conf').write_text('enabled=False\n')
        subprocess.run(['/usr/bin/python3', '-I', helper], env=self.env, check=True)
        self.assertFalse(self.dirs.exists())

    def test_symlink(self):
        self.config.mkdir()
        source = self.home / 'managed'
        source.write_text('XDG_DESKTOP_DIR="$HOME/Desktop"\n')
        self.dirs.symlink_to(source)
        subprocess.run(['/usr/bin/python3', '-I', helper], env=self.env, check=True)
        self.assertTrue(self.dirs.is_symlink())
        self.assertIn('/Desktop', source.read_text())


unittest.main()
