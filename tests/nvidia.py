"""Exercise the driver decision with fixture cards. Never probes or changes the host."""
from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
from pathlib import Path
import runpy
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

# Paths like GPUS resolve next to the helper, as they do when installed.
nvidia = runpy.run_path(sys.argv.pop(1))
ON, OFF = b'\x06\0\0\0\x01', b'\x06\0\0\0\0'


class TestNvidia(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.pci, self.key, self.secure_boot = (self.root / name for name in ('pci', 'mok.pub', 'SecureBoot'))
        self.pci.mkdir()
        self.reason = self.root / 'run/reason'
        self.reason.parent.mkdir()
        self.errors = self.enterContext(redirect_stderr(StringIO()))
        self.output = self.enterContext(redirect_stdout(StringIO()))
        self.packages = set()
        self.replies = {}
        self.commands = []
        self.enterContext(patch('subprocess.run', side_effect=self.run_command))
        self.enterContext(patch.dict(nvidia['plan'].__globals__, KEY=self.key, SECURE_BOOT=self.secure_boot,
                                     REASON=self.reason))

    def run_command(self, command, **_):
        name = Path(command[0]).name
        if name == 'dpkg-query':
            return SimpleNamespace(returncode=0, stdout='installed' if command[-1] in self.packages else '')
        if name != 'udevadm' and '--test-key' not in command:
            self.commands.append([str(part) for part in command])
        reply = self.replies.get('--test-key' if '--test-key' in command else name, ('', 0))
        reply = reply(command) if callable(reply) else reply
        return SimpleNamespace(stdout=reply[0], returncode=reply[1])

    def device(self, gpu=0x2786, vendor='0x10de', device_class='0x030000', driver=None):
        device = self.pci / f'0000:0{len(list(self.pci.iterdir()))}:00.0'
        device.mkdir()
        (device / 'vendor').write_text(vendor + '\n')
        (device / 'device').write_text(f'0x{gpu:04x}\n')
        (device / 'class').write_text(device_class + '\n')
        if driver:
            (device / 'driver').symlink_to(Path('../../drivers') / driver)
        return device

    def plan(self):
        self.errors.seek(0)
        self.errors.truncate()
        return nvidia['plan'](self.pci)

    def said(self, *phrases):
        for phrase in phrases:
            self.assertIn(phrase, self.errors.getvalue())

    def test_no_nvidia_card(self):
        self.device(0xa780, vendor='0x8086')
        self.device(device_class='0x040300')  # HDMI audio of a graphics card
        self.device(driver='vfio-pci')  # Reserved for a virtual machine
        (self.pci / 'unplugged').mkdir()
        self.assertEqual(self.plan(), ([], False))
        self.assertEqual(self.errors.getvalue(), '')

    def test_supported_card_next_to_integrated_graphics(self):
        # The first test computer: Intel UHD 770 and an RTX 4070 with the monitor.
        self.device(0xa780, vendor='0x8086', device_class='0x038000', driver='i915')
        self.device(0x2786, driver='nouveau')
        self.replies['udevadm'] = ('GeForce RTX 4070\n', 0)
        for state in (None, OFF):
            if state:
                self.secure_boot.write_bytes(state)
            self.assertEqual(self.plan(), (['a5os-nvidia'], False))
            self.said('GeForce RTX 4070 (10de:2786)')
            self.assertNotIn('Secure Boot', self.errors.getvalue())
        self.secure_boot.write_bytes(ON)
        self.assertEqual(self.plan(), (['a5os-nvidia'], False))
        self.said('Secure Boot is on', 'nouveau')

    def test_first_and_last_listed_card(self):
        for gpu in (0x1e02, 0x31c3):
            self.device(gpu)
        self.assertEqual(self.plan(), (['a5os-nvidia'], False))

    def test_cards_the_driver_does_not_cover(self):
        for gpu, reason in ((0x1b80, 'too old'), (0x1180, 'too old'), (0x3fff, 'not on the list')):
            device = self.device(gpu, driver='nouveau')
            self.assertEqual(self.plan(), ([], True))
            self.said(f'10de:{gpu:04x}', reason, 'nouveau')
            for path in sorted(device.rglob('*'), reverse=True):
                path.unlink()
            device.rmdir()

    def test_two_cards(self):
        self.device(0x2786)
        self.device(0x2684)
        self.assertEqual(self.plan(), (['a5os-nvidia'], False))
        self.device(0x1b80)  # One old card keeps the whole computer on nouveau.
        self.assertEqual(self.plan(), ([], True))
        self.said('10de:1b80')

    def test_a_working_driver_from_any_source_stays(self):
        self.device(driver='nvidia')
        self.device(0x1b80, driver='nouveau')
        self.assertEqual(self.plan(), ([], False))
        self.said('active')

    def test_installed_but_inactive(self):
        self.device(driver='nouveau')
        self.packages.add('a5os-nvidia')
        self.assertEqual(self.plan(), ([], False))
        self.said('Restart', 'dkms autoinstall')
        self.secure_boot.write_bytes(ON)
        self.plan()
        self.said('was not signed')
        self.key.touch()
        for reply, expected in (('mok.pub is not enrolled', 'enroll'),
                                ('mok.pub is already in the enrollment request', 'Enroll MOK'),
                                ('mok.pub is already enrolled', 'dkms autoinstall')):
            self.replies['--test-key'] = (reply + '\n', 0)
            self.assertEqual(self.plan(), ([], False))
            self.said(expected)

    def test_enrollment_prints_only_the_code(self):
        self.assertEqual(nvidia['enroll'](), 0)
        self.assertEqual(self.commands, [])
        self.secure_boot.write_bytes(ON)
        self.assertEqual(nvidia['enroll'](), 1)  # The driver has no key yet.
        self.key.touch()
        with patch('os.geteuid', return_value=1000), self.assertRaisesRegex(SystemExit, 'sudo'):
            nvidia['enroll']()
        self.assertEqual(self.output.getvalue(), '')
        hashed = self.root / 'hash'
        path = Path
        seen = []
        self.replies['openssl'] = ('$6$salt$digest\n', 0)
        self.replies['mokutil'] = lambda command: seen.append(
            (hashed.read_text(), hashed.stat().st_mode & 0o777)) or ('', self.fail_import)
        target = self.root / 'target.pub'  # A system that the installer has just written.
        target.touch()
        with patch('os.geteuid', return_value=0), patch.dict(
                nvidia['enroll'].__globals__, Path=lambda name: hashed if name == '/run/a5os-enroll' else path(name)):
            self.fail_import = 0
            self.assertEqual(nvidia['enroll'](target), 0)
            self.assertRegex(self.output.getvalue(), r'\A\d{8}\n\Z')
            self.assertEqual(seen, [('$6$salt$digest\n', 0o600)])
            self.assertIn(str(target), self.commands[-1])
            # The code never appears in a command that other users can list.
            self.assertFalse(any(self.output.getvalue().strip() in part for line in self.commands for part in line))
            self.fail_import = 1
            self.assertEqual(nvidia['enroll'](), 1)
        self.assertEqual(self.output.getvalue().count('\n'), 1)
        self.assertFalse(hashed.exists())
        self.said('Enroll MOK', 'not registered')

    def guide(self, *answers):
        self.commands.clear()
        with patch('builtins.input', side_effect=answers):
            return nvidia['review'](self.pci), [command[1:] for command in self.commands]

    def test_guided_installation(self):
        install = ['/usr/bin/apt-get', '--no-remove', 'install', 'a5os-nvidia', 'nvidia-driver-cuda', 'nvidia-settings']
        enroll = ['/usr/bin/python3', '-I', str(nvidia['HELPER']), 'enroll']
        self.assertEqual(self.guide(), (0, []))
        self.said('no NVIDIA graphics')
        self.device()
        for answer in ('', 'n', 'maybe'):
            self.assertEqual(self.guide(answer), (0, []))
        self.said('license')
        self.assertEqual(self.guide('y'), (0, [install]))
        self.replies['sudo'] = ('', 100)
        self.assertEqual(self.guide('y'), (1, [install]))
        self.said('stays in use')
        del self.replies['sudo']
        self.secure_boot.write_bytes(ON)
        self.key.touch()
        self.replies['--test-key'] = ('mok.pub is not enrolled\n', 0)
        self.assertEqual(self.guide('yes', 'n'), (0, [install]))
        self.assertEqual(self.guide('yes', 'y'), (0, [install, enroll]))
        self.packages.add('a5os-nvidia')
        self.assertEqual(self.guide('y'), (0, [enroll]))

    def test_nouveau_starts_when_the_driver_does_not(self):
        def fall_back(works, module='built'):
            self.commands.clear()
            self.reason.unlink(missing_ok=True)
            for entry in self.pci.iterdir():
                (entry / 'driver').unlink(missing_ok=True)

            def modprobe(command):
                if command[-1] == works:
                    for entry in self.pci.iterdir():
                        (entry / 'driver').symlink_to('../../drivers/' + works.split('-')[0])
                return '', 0

            self.replies.update(modprobe=modprobe, modinfo=('', 0 if module else 1))
            result = nvidia['fallback'](self.pci)
            loaded = [command[-1] for command in self.commands if command[0].endswith('modprobe')]
            return result, loaded, self.reason.read_text().strip() if self.reason.exists() else None

        self.assertEqual(fall_back('nouveau'), (0, [], None))
        self.device()
        both = ['nvidia-drm', 'nouveau']
        self.assertEqual(fall_back('nvidia-drm'), (0, both[:1], None))
        self.assertEqual(self.errors.getvalue(), '')
        self.assertEqual(fall_back('nouveau'), (0, both, 'failed'))
        self.assertEqual(fall_back('nouveau', module=None), (0, both, 'missing'))
        self.secure_boot.write_bytes(ON)
        self.assertEqual(fall_back('nouveau'), (0, both, 'secure-boot'))
        self.assertEqual(fall_back('neither'), (1, both, None))
        self.said('older kernel')
        for driver in ('nvidia', 'nouveau', 'vfio-pci'):
            for entry in self.pci.iterdir():
                (entry / 'driver').unlink(missing_ok=True)
                (entry / 'driver').symlink_to('../../drivers/' + driver)
            self.commands.clear()
            self.assertEqual(nvidia['fallback'](self.pci), 0)
            self.assertEqual(self.commands, [])


if __name__ == '__main__':
    unittest.main()
