"""Test Firefox migration without invoking snap, dpkg or a desktop session."""
import runpy
import subprocess
import sys
import unittest
from unittest.mock import Mock, patch

apply = runpy.run_path(sys.argv.pop(1))['apply']
HEADER = 'Set Snap Age Version Rev Size Notes\n'
ROW = '42 firefox 2026-12-27T16:53:00+01:00 157.0.1-1 9036 298MB -\n'
OLD = HEADER + ROW.replace('42 ', '12 ') + ROW.replace('42 ', '15 ').replace(' -\n', ' auto\n')
EMPTY = 'No snapshots found.\n'
CHECK = 'snap check-snapshot 42 firefox'
REMOVE_DEB = 'dpkg --remove firefox'
PURGE = 'snap remove --purge firefox'
FORGET = 'snap forget 42 firefox'


class BrowserSnapshots(unittest.TestCase):
    def setUp(self):
        self.events = []
        self.inventory = {'chromium': '-', 'firefox': '-'}
        self.deb = True
        self.fail = None
        self.tables = {
            'snap saved --abs-time firefox': OLD,
            'snap save --abs-time firefox': HEADER + ROW,
            'snap saved --abs-time --id=42': HEADER + ROW,
        }
        self.chromium = Mock(side_effect=lambda _: self.events.append('defaults'))
        self.enterContext(patch.dict(apply.__globals__, {
            'os': Mock(geteuid=lambda: 0, environ={}), 'ADMIN': [],
            'subprocess': Mock(run=self.run_command, check_output=self.read_table),
            'snaps': lambda: self.inventory.copy(), 'firefox_deb': lambda: self.deb,
            'check_chromium': self.chromium, 'print': Mock(),
        }))

    def command(self, args):
        command = ' '.join(args).removeprefix('/usr/bin/')
        self.events.append(command)
        if self.fail == command:
            raise subprocess.CalledProcessError(1, args)
        return command

    def read_table(self, args, *, text, env):
        self.assertTrue(text)
        self.assertEqual(env['LC_ALL'], 'C')
        return self.tables[self.command(args)]

    def run_command(self, args, *, check):
        self.assertTrue(check)
        command = self.command(args)
        self.assertIn(command, (CHECK, REMOVE_DEB, PURGE, FORGET))
        if command == REMOVE_DEB:
            self.deb = False
        if command == PURGE:
            self.inventory.pop('firefox')

    def test_only_new_backup_removed_after_verification(self):
        apply()
        self.assertEqual(self.events, [
            'defaults', 'snap saved --abs-time firefox', 'snap save --abs-time firefox',
            CHECK, REMOVE_DEB, PURGE, 'defaults', 'snap saved --abs-time --id=42', FORGET,
        ])
        self.events.clear()
        apply()
        self.assertEqual(self.events, ['defaults'])

    def test_first_migration(self):
        self.tables['snap saved --abs-time firefox'] = EMPTY
        self.deb = False
        apply()
        self.assertEqual(self.events[-1], FORGET)
        self.assertNotIn(REMOVE_DEB, self.events)

    def test_ambiguous_snapshot_blocks_removal(self):
        for result in ('', EMPTY, HEADER, OLD, HEADER + ROW + ROW.replace('firefox', 'other'),
                       HEADER + ROW.replace('42 ', '12 '), HEADER + ROW.replace('42 ', '0 '),
                       HEADER + ROW.replace('42 ', '-1 '), HEADER + ROW.replace('firefox', 'other'),
                       HEADER + ROW.replace(' -\n', ' auto\n'), HEADER + ROW.replace(' -\n', ' broken: error\n')):
            with self.subTest(result=result), self.assertRaises(SystemExit):
                self.tables['snap save --abs-time firefox'] = result
                apply()
        self.assertNotIn(REMOVE_DEB, self.events)
        self.assertNotIn(PURGE, self.events)
        self.assertNotIn(FORGET, self.events)

    def test_failed_migration_retains_backup(self):
        for command in ('snap save --abs-time firefox', CHECK, REMOVE_DEB, PURGE):
            self.fail = command
            self.events.clear()
            with self.subTest(command=command), self.assertRaises(subprocess.CalledProcessError):
                apply()
            if command in ('snap save --abs-time firefox', CHECK):
                self.assertNotIn(REMOVE_DEB, self.events)
                self.assertNotIn(PURGE, self.events)
            self.assertNotIn(FORGET, self.events)

    def test_failed_defaults_check_retains_backup(self):
        self.chromium.side_effect = [None, SystemExit()]
        with self.assertRaises(SystemExit):
            apply()
        self.assertIn(PURGE, self.events)
        self.assertNotIn(FORGET, self.events)

    def test_firefox_still_installed(self):
        with patch.dict(apply.__globals__, firefox_deb=lambda: True), self.assertRaises(SystemExit):
            apply()
        self.assertNotIn(FORGET, self.events)

    def test_changed_set_retained_even_after_retry(self):
        self.tables['snap saved --abs-time --id=42'] += ROW.replace('firefox', 'other')
        with self.assertRaises(SystemExit):
            apply()
        apply()
        self.assertNotIn(FORGET, self.events)


if __name__ == '__main__':
    unittest.main()
