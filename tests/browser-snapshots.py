"""Test the migration without calling system package managers or changing a desktop."""
from pathlib import Path
import runpy
import subprocess
import tempfile
import unittest
from unittest.mock import patch

root = Path(__file__).resolve().parents[1] / 'packages/a5os-desktop/usr/share/a5os'
browser = runpy.run_path(str(root / 'browser.py'))
migration = runpy.run_path(str(root / 'snap_migration.py'))
migrate = migration['migrate']
HEADER = 'Set Snap Age Version Rev Size Notes\n'
OLD = '12 firefox 2026-01-01T10:00:00Z 150.0 8 42MB auto\n'
ROWS = ('42 firefox 2026-12-27T16:53:00Z 157.0 9 10MB -\n'
        '42 chromium 2026-12-27T16:53:00Z 159.0 7 11MB -\n')
LIST = 'Name Version Rev Tracking Publisher Notes\nfirefox 157.0 9 stable test -\nchromium 159.0 7 stable test disabled\n'


class SnapMigration(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.commands = []
        self.saved = HEADER + OLD
        self.new = HEADER + ROWS
        self.inventory = LIST
        self.fail = None
        self.enterContext(patch('os.geteuid', return_value=0))
        self.enterContext(patch('os.sync'))
        self.confirm = self.enterContext(patch('builtins.input', return_value='REMOVE SNAP'))
        self.enterContext(patch('builtins.print'))
        self.enterContext(patch.dict(migrate.__globals__, BACKUPS=Path(tmp.name),
                                     snap=self.snap, export_snapshot=self.export))
        self.enterContext(patch('subprocess.run', side_effect=self.record))

    def snap(self, *args):
        if args == ('list',):
            return self.inventory
        if args == ('saved', '--abs-time'):
            return self.saved
        self.assertEqual(args, ('save', '--abs-time', 'firefox', 'chromium'))
        self.commands.append('save')
        self.saved += ROWS
        return self.new

    def export(self, number, count, destination):
        self.commands.append('export ' + number)
        self.assertEqual(count, 1 if number == '12' else 2)
        self.assertEqual(destination.parent.stat().st_mode & 0o777, 0o700)
        if self.fail == number:
            raise OSError('disk full')

    def record(self, cmd, check):
        self.assertTrue(check)
        if '--no-act' in cmd:
            self.commands.append('preview')
        elif 'verify' in cmd:
            self.commands.append('browser')
        elif 'remove' in cmd:
            self.assertEqual(cmd, ['/usr/bin/snap', 'remove', '--purge', 'firefox', 'chromium'])
            self.commands.append('remove')
            self.inventory = 'No snaps are installed yet.'
            if self.fail == 'new snapshot':
                self.saved += OLD.replace('12 firefox', '45 firefox')
        else:
            self.assertEqual(cmd, ['/usr/bin/dpkg', '--purge', 'snapd'])
            self.commands.append('purge')
        if self.fail == self.commands[-1]:
            raise subprocess.CalledProcessError(1, cmd)

    def test_order_and_repeat(self):
        migrate(['snapd'])
        migrate([])
        self.assertEqual(self.commands, ['preview', 'browser', 'save', 'export 12', 'export 42', 'remove', 'purge'])

    def test_explicit_consent(self):
        self.confirm.return_value = 'no'
        with self.assertRaises(SystemExit):
            migrate(['snapd'])
        self.assertEqual(self.commands, ['preview'])

    def test_failure_leaves_snapd(self):
        for failure in ('preview', 'browser', '12', '42', 'remove'):
            with self.subTest(failure=failure), self.assertRaises((OSError, subprocess.CalledProcessError)):
                self.saved = HEADER + OLD
                self.fail = failure
                migrate(['snapd'])
            self.assertNotIn('purge', self.commands)

    def test_bad_or_reused_snapshot_never_removes(self):
        for output in ('', HEADER, HEADER + OLD, HEADER + ROWS.splitlines()[0],
                       HEADER + ROWS.replace('42 ', '12 '), HEADER + ROWS.replace(' 9 ', ' 3 ')):
            self.saved = HEADER + OLD
            self.new = output
            with self.subTest(output=output), self.assertRaises(SystemExit):
                migrate(['snapd'])
            self.assertNotIn('remove', self.commands)

    def test_inventory_changed(self):
        with patch.dict(migrate.__globals__, inventory=unittest.mock.Mock(
                side_effect=[{'firefox': '9', 'chromium': '7'}, {'other': '1'}])), self.assertRaises(SystemExit):
            migrate(['snapd'])
        self.assertNotIn('remove', self.commands)

    def test_no_daemon_needed_for_empty_machine(self):
        with patch.dict(migrate.__globals__, snap=unittest.mock.Mock(side_effect=AssertionError)):
            migrate([])
        self.confirm.assert_not_called()

    def test_silent_inventory_and_concurrent_snapshot_stop_purge(self):
        self.inventory = ''
        with self.assertRaises(SystemExit):
            migrate(['snapd'])
        self.confirm.assert_not_called()
        self.inventory = LIST
        self.fail = 'new snapshot'
        with self.assertRaises(SystemExit):
            migrate(['snapd'])
        self.assertNotIn('purge', self.commands)

    def test_preserve_administrator_preference(self):
        root = migrate.__globals__['BACKUPS']
        pref = root / 'a5os-no-snap.pref'
        pref.write_text('local policy')
        with patch.dict(migrate.__globals__, SNAP=root / 'snap', DAEMON=root / 'snapd', PREFERENCE=pref):
            migration['protect']()
            self.assertEqual(pref.read_text(), 'local policy')


class Chromium(unittest.TestCase):
    def test_untrusted_or_disabled_remote(self):
        with patch('subprocess.check_output') as output:
            for url, options in [('https://other.invalid/repo', ''), ('https://dl.flathub.org/repo/', 'disabled'),
                                 ('https://dl.flathub.org/repo/', 'no-gpg-verify')]:
                output.return_value = '[{"name":"flathub","url":"%s","options":"%s"}]' % (url, options)
                with self.assertRaises(SystemExit):
                    browser['check_remote']()

    def test_wrong_origin_rejected(self):
        with patch.dict(browser['check_chromium'].__globals__, check_remote=lambda: None), \
                patch('subprocess.check_output', return_value='elsewhere'), self.assertRaises(SystemExit):
            browser['check_chromium']()


if __name__ == '__main__':
    unittest.main()
