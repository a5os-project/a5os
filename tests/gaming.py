"""Exercise the gaming setup with a simulated computer. Never installs or changes anything."""
from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

gaming = runpy.run_path(sys.argv.pop(1))
STEAM, DRIVER = gaming['STEAM'], 'nvidia-620-70-10'
APT = ['/usr/bin/sudo', '/usr/bin/apt-get', '--no-remove', '--no-install-recommends', 'install']
LOAD = ['/usr/bin/sudo', '/usr/sbin/modprobe', '--quiet', 'ntsync']
INSTALL = ['/usr/bin/flatpak', 'install', '--system', '-y', 'flathub', STEAM + '//stable']
FLATHUB = '[{"name": "flathub", "url": "https://dl.flathub.org/repo/", "options": "system"}]'


class TestGaming(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.rules, self.ntsync, self.pci = (self.root / name for name in ('rules.d', 'ntsync', 'pci'))
        self.rules.mkdir()
        self.pci.mkdir()
        (self.rules / '50-other.rules').touch()
        self.errors = self.enterContext(redirect_stderr(StringIO()))
        self.enterContext(redirect_stdout(StringIO()))
        self.packages, self.apps, self.runtimes = set(), {}, set()
        self.driver, self.remote, self.fails, self.commands = DRIVER, FLATHUB, set(), []
        self.kernel = True
        self.platform = '25.08'
        self.runtime_place = None
        self.enterContext(patch('subprocess.run', side_effect=self.run_command))
        self.enterContext(patch('subprocess.check_output', side_effect=lambda *_, **__: self.remote))
        self.enterContext(patch.dict(gaming['report'].__globals__, NTSYNC=self.ntsync,
                                     RULES=[self.root / 'missing', self.rules]))
        self.enterContext(patch.dict(gaming['nvidia'], PCI=self.pci))

    def run_command(self, command, **_):
        """Answer queries, and apply an installation to the simulated computer."""
        command = [str(part) for part in command]
        name, args = Path(command[0]).name, command[1:]
        if name == 'dpkg-query':
            return SimpleNamespace(returncode=0, stdout='installed' if args[-1] in self.packages else '')
        if name == 'flatpak' and args[0] in ('list', '--gl-drivers', 'info'):
            if args[0] == '--gl-drivers':
                lines = [self.driver, 'default', 'host']
            elif args[0] == 'info':
                lines = [f'org.freedesktop.Platform/x86_64/{self.platform}']
            elif '--app' in args:
                lines = [f'{app}\t{place}' for app, place in self.apps.items()]
            else:
                lines = self.runtimes
                if self.runtime_place and any(scope in args for scope in ('--system', '--user')):
                    if '--' + self.runtime_place not in args:
                        lines = []
            return SimpleNamespace(returncode=0, stdout='\n'.join(lines) + '\n')
        self.commands.append(command)
        program = 'apt-get' if 'apt-get' in command[1] else Path(command[1]).name if name == 'sudo' else name
        if program in self.fails:
            return SimpleNamespace(returncode=1)
        if program == 'apt-get':
            self.packages.update(command[len(APT):])
            if 'steam-devices' in command:
                (self.rules / '60-steam-input.rules').touch()
        elif program == 'modprobe' and self.kernel:
            self.ntsync.touch()
        elif program == 'flatpak':
            self.apps.setdefault(STEAM, 'system')
            self.runtime_place = self.apps[STEAM]
            self.add_driver()
        return SimpleNamespace(returncode=0)

    def card(self, driver):
        card = self.pci / '0000:01:00.0'
        card.mkdir()
        for name, value in (('vendor', '0x10de'), ('device', '0x2786'), ('class', '0x030000')):
            (card / name).write_text(value + '\n')
        (card / 'driver').symlink_to(Path('../../drivers') / driver)

    def ready(self, place='system'):
        (self.rules / '60-steam-input.rules').touch()
        self.ntsync.touch()
        self.apps[STEAM] = place
        self.add_driver()

    def add_driver(self):
        branch = self.platform if self.driver == 'default' else '1.4'
        self.runtimes.add(f"{gaming['GRAPHICS']}{self.driver}\t{branch}")

    def guide(self, *answers):
        self.commands.clear()
        self.errors.seek(0)
        self.errors.truncate()
        with patch('builtins.input', side_effect=answers):
            return gaming['review'](), self.commands[:]

    def said(self, *phrases):
        for phrase in phrases:
            self.assertIn(phrase, ' '.join(self.errors.getvalue().split()))

    def test_a_new_computer_gets_everything_once(self):
        for answer in ('', 'n', 'maybe'):
            self.assertEqual(self.guide(answer), (0, []))
        self.said('Missing Steam', 'Missing Controller access', 'Missing Kernel support', 'not Valve')
        self.assertEqual(self.guide('y'), (0, [[*APT, 'steam-devices', 'ntsync-autoload'], LOAD, INSTALL]))
        self.said('Done.', 'Ready 32-bit graphics driver')
        # A second run has nothing to ask.
        self.assertEqual(self.guide(), (0, []))
        self.said('set up for games')

    def test_a_driver_update_leaves_steam_without_its_driver(self):
        for place, scope in (('system', '--system'), ('user', '--user'), ('games', '--installation=games')):
            self.driver = DRIVER
            self.ready(place)
            self.driver = 'nvidia-620-85-02'
            self.assertEqual(self.guide('y'), (0, [['/usr/bin/flatpak', 'update', scope, '-y', STEAM]]))
            self.said('does not match this computer', 'Done.')
            self.runtimes.clear()

    def test_another_runtime_does_not_satisfy_steam(self):
        self.driver = 'default'
        self.ready()
        self.platform = '26.08'
        update = ['/usr/bin/flatpak', 'update', '--system', '-y', STEAM]
        self.assertEqual(self.guide('y'), (0, [update]))
        self.runtime_place = 'user'
        self.assertEqual(self.guide('y'), (0, [update]))
        self.assertEqual(self.guide(), (0, []))

    def test_steam_from_debian_or_valve_stays(self):
        for package in ('steam-installer', 'steam-launcher'):
            self.packages = {package}
            self.ntsync.unlink(missing_ok=True)
            (self.rules / '60-steam-input.rules').touch()
            self.assertEqual(self.guide('y'), (0, [[*APT, 'ntsync-autoload'], LOAD]))
            self.assertNotIn('32-bit', self.errors.getvalue())

    def test_failures_stop_and_can_be_repeated(self):
        self.fails = {'apt-get'}
        self.assertEqual(self.guide('y'), (1, [[*APT, 'steam-devices', 'ntsync-autoload']]))
        self.said('Nothing was set up')
        self.fails = {'flatpak'}
        self.assertEqual(self.guide('y')[0], 1)
        self.said('Flatpak did not finish')
        self.fails = set()
        self.assertEqual(self.guide('y'), (0, [INSTALL]))

    def test_a_changed_flathub_is_refused_before_any_change(self):
        self.remote = '[{"name": "flathub", "url": "https://example.invalid/repo/", "options": "system"}]'
        with self.assertRaises((SystemExit, ValueError)):
            self.guide('y')
        self.assertEqual(self.commands, [])

    def test_ntsync_that_cannot_start_now_waits_for_a_restart(self):
        self.kernel = False
        self.assertEqual(self.guide('y')[0], 0)
        self.said('next restart')

    def test_the_nvidia_driver_is_checked(self):
        self.ready()
        self.card('nouveau')
        self.guide()
        self.said('NVIDIA’s driver is not running')
        (self.pci / '0000:01:00.0/driver').unlink()
        (self.pci / '0000:01:00.0/driver').symlink_to('../../drivers/nvidia')
        self.guide()
        self.assertNotIn('NVIDIA', self.errors.getvalue())

    def test_check_reports_and_changes_nothing(self):
        def check():
            with patch('sys.argv', ['gaming.py', 'check']):
                return gaming['main']()
        self.assertEqual(check(), 1)
        self.ready()
        self.assertEqual(check(), 0)
        self.assertEqual(self.commands, [])

    def test_a_broken_flatpak_is_explained(self):
        error = subprocess.CalledProcessError(1, 'flatpak')
        with patch('sys.argv', ['gaming.py', 'check']), patch('subprocess.run', side_effect=error):
            self.assertEqual(gaming['main'](), 1)
        self.said('Gaming Setup stopped')


if __name__ == '__main__':
    unittest.main()
