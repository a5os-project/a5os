"""Exercise terminal initialization without accessing the desktop user's files."""
import os
from pathlib import Path
import runpy
import subprocess
import tempfile
import sys
import unittest

from unittest.mock import patch

source = Path(sys.argv.pop(1))
terminal = runpy.run_path(str(source))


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

    def test_prompt_precedence(self):
        # A stock account with no system Starship still gets the packaged prompt.
        # An explicit CLI, personal config or running prompt takes precedence.
        tools = self.home / 'bin'
        tools.mkdir()
        os.environ.update(PATH=str(tools), TERM='xterm-256color')
        staged = self.home / 'terminal'
        staged.mkdir()
        rc = staged / 'bashrc'
        bundled = staged / 'starship'
        rc.write_text((source.with_name('terminal') / 'bashrc').read_text().replace(
            '/usr/lib/a5os/starship', str(bundled)))

        def stub(path):
            path.write_text('#!/bin/sh\ntest "$*" = "init bash" || exit 1\n'
                            'echo "echo $0 >> $HOME/started"\n')
            path.chmod(0o755)

        def start(setup=''):
            # No real hooks, user configuration or history in this fixture.
            script = ('z() { :; }; fzf-file-widget() { :; }; ' + setup +
                      'source "$1"; source "$1"; echo "${STARSHIP_CONFIG-unset}"')
            return subprocess.run(['/bin/bash', '--noprofile', '--norc', '-ic', script, 'bash', str(rc)],
                                  cwd=self.home, check=True, capture_output=True, text=True).stdout.strip()

        stub(bundled)
        started = self.home / 'started'
        self.assertEqual(start(), str(staged / 'starship.toml'))
        self.assertEqual(started.read_text().splitlines(), [str(bundled)])
        personal = tools / 'starship'
        stub(personal)
        (self.home / '.config').mkdir()
        (self.home / '.config/starship.toml').touch()
        self.assertEqual(start(), 'unset')
        self.assertEqual(start('export STARSHIP_CONFIG=/custom; '), '/custom')
        start('starship_precmd() { :; }; ')
        self.assertEqual(started.read_text().splitlines(), [str(bundled), str(personal), str(personal)])

    def test_custom(self):
        self.rc.write_text('PS1=custom\n')
        self.config.parent.mkdir(parents=True)
        self.config.write_text('font-size = 15\n')
        subprocess.run(['git', 'config', '--global', 'core.pager', 'less'], cwd=self.home, check=True)
        terminal['profile']()
        self.assertEqual(self.rc.read_text(), 'PS1=custom\n')
        self.assertEqual(self.config.read_text(), 'font-size = 15\n')
        self.assertNotIn('include', (self.home / '.gitconfig').read_text())


if __name__ == '__main__':
    unittest.main()
