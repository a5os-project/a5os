"""Exercise the target driver decision without probing or changing the host."""
from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
from pathlib import Path
import runpy
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import apt_pkg

resolve = runpy.run_path(sys.argv.pop(1))['resolve']
RECOMMENDED = dict(recommended=True, from_distro=True, free=False)


class TestNvidia(unittest.TestCase):
    def setUp(self):
        self.pci = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.errors = self.enterContext(redirect_stderr(StringIO()))
        self.output = self.enterContext(redirect_stdout(StringIO()))
        self.enterContext(patch('apt_pkg.init'))
        self.cache = {}
        self.open_cache = self.enterContext(patch('apt_pkg.Cache', return_value=self.cache))
        depcache = self.enterContext(patch('apt_pkg.DepCache')).return_value
        depcache.get_candidate_ver.side_effect = lambda package: package.candidate
        self.detect = self.enterContext(patch('UbuntuDrivers.detect.system_driver_packages'))
        self.modules = self.enterContext(patch('UbuntuDrivers.detect.get_linux_modules_metapackage'))

    def tearDown(self):
        # The CLI consumes stdout as a package list. Diagnostics belong on stderr.
        self.assertEqual(self.output.getvalue(), '')

    def device(self, vendor='0x10de', device_class='0x030000', driver=None):
        device = self.pci / f'0000:0{len(list(self.pci.iterdir()))}:00.0'
        device.mkdir()
        (device / 'vendor').write_text(vendor + '\n')
        (device / 'class').write_text(device_class + '\n')
        if driver:
            (device / 'driver').symlink_to(Path('../../drivers') / driver)

    def stack(self, series='620-open', dkms=False):
        driver = f'nvidia-driver-{series}'
        modules = f'nvidia-dkms-{series}' if dkms else f'linux-modules-nvidia-{series}-generic'
        self.detect.return_value = {driver: RECOMMENDED}
        self.modules.return_value = modules
        for name in (driver, modules):
            archive = SimpleNamespace(origin='Ubuntu', component='restricted')
            candidate = SimpleNamespace(file_list=[(archive, 0)])
            self.cache[name] = SimpleNamespace(current_state=apt_pkg.CURSTATE_NOT_INSTALLED,
                                               candidate=candidate)
        return [driver, modules]

    def test_no_nvidia_graphics(self):
        self.device(vendor='0x8086')
        self.device(device_class='0x040300')  # HDMI audio
        (self.pci / 'unplugged').mkdir()
        for action in ('plan', 'apply', 'verify'):
            self.assertEqual(resolve(action, self.pci), [])
        self.open_cache.assert_not_called()

    def test_hybrid_graphics(self):
        self.device(vendor='0x8086', driver='i915')
        self.device(device_class='0x030200', driver='nouveau')
        expected = self.stack()
        self.assertEqual(resolve('plan', self.pci), expected)
        self.detect.assert_called_once_with(self.cache, include_oem=False)
        self.modules.assert_called_once_with(self.cache, expected[0])
        self.assertEqual(resolve('apply', self.pci), expected)
        self.assertIn('Secure Boot', self.errors.getvalue())

    def test_proprietary_kernel_module_and_dkms_fallback(self):
        self.device()
        for dkms in (False, True):
            with self.subTest(dkms=dkms):
                expected = self.stack('580', dkms=dkms)
                self.assertEqual(resolve('apply', self.pci), expected)

    def test_no_suitable_recommendation(self):
        self.device()
        for drivers in ({}, {
            'nvidia-driver-620-server-open': RECOMMENDED,
            'nvidia-driver-580': dict(RECOMMENDED, recommended=False),
            'nvidia-driver-595': dict(RECOMMENDED, from_distro=False),
            'nvidia-driver-620': dict(RECOMMENDED, free=True),
            'broadcom-sta-dkms': RECOMMENDED,
        }):
            with self.subTest(drivers=drivers):
                self.detect.return_value = drivers
                self.assertEqual(resolve('apply', self.pci), [])
                self.assertIn('Warning', self.errors.getvalue())
        self.modules.assert_not_called()

    def test_missing_or_third_party_modules(self):
        self.device()
        _, modules = self.stack()
        self.cache[modules].candidate.file_list[0][0].origin = 'PPA'
        self.assertEqual(resolve('apply', self.pci), [])
        self.cache[modules].candidate = None
        self.assertEqual(resolve('apply', self.pci), [])
        self.modules.return_value = None
        self.assertEqual(resolve('verify', self.pci), [])

    def test_active_driver_preserved(self):
        self.device(driver='nvidia')
        for action in ('plan', 'apply', 'verify'):
            self.assertEqual(resolve(action, self.pci), [])
        self.open_cache.assert_not_called()

    def test_installed_awaiting_reboot(self):
        self.device()
        for name in self.stack():
            self.cache[name].current_state = apt_pkg.CURSTATE_INSTALLED
        self.assertEqual(resolve('apply', self.pci), [])
        self.assertEqual(resolve('verify', self.pci), [])
        self.assertIn('Reboot', self.errors.getvalue())

    def test_verify_missing_module(self):
        self.device()
        driver, modules = self.stack()
        self.cache[driver].current_state = apt_pkg.CURSTATE_INSTALLED
        with self.assertRaisesRegex(SystemExit, modules) as error:
            resolve('verify', self.pci)
        self.assertNotIn(driver, str(error.exception))

    def test_detection_error_is_not_a_successful_check(self):
        self.device()
        self.detect.side_effect = RuntimeError('broken package indexes')
        with self.assertRaisesRegex(RuntimeError, 'broken package indexes'):
            resolve('verify', self.pci)


if __name__ == '__main__':
    unittest.main()
