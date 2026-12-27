"""Check Linux idle accounting without assuming the test machine is idle."""
from pathlib import Path
import runpy
import tempfile
import unittest
from unittest.mock import patch


class IdleAccounting(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.proc = Path(directory.name)
        self.idle = runpy.run_path(str(Path(__file__).with_name('idle.py')))
        self.idle['sample'].__globals__['PROC'] = self.proc

    def test_guest_time_and_reclaimable_memory(self):
        # The guest columns repeat user and nice. I/O wait and steal are
        # part of elapsed CPU time but do not represent work in this OS.
        (self.proc / 'stat').write_text('cpu  10 5 3 70 4 1 1 6 8 2\n')
        self.assertEqual(self.idle['cpu'](), (20, 100))
        (self.proc / 'meminfo').write_text(
            'MemTotal: 4096 kB\nMemFree: 512 kB\nMemAvailable: 3072 kB\n'
            'SwapTotal: 2048 kB\nSwapFree: 1536 kB\n')
        self.assertEqual(self.idle['memory'](), (4, 1, .5))

    def test_process_identity_and_shared_pages(self):
        pid = self.proc / '21'
        pid.mkdir()
        (self.proc / '22').mkdir()  # A process disappeared during enumeration.
        (pid / 'stat').write_text('21 (a ) b) S ' + '0 ' * 10 + '30 20 ' + '0 ' * 6 + '900\n')
        (pid / 'smaps_rollup').write_text('Rss: 8192 kB\nPss: 1536 kB\n')
        with patch('os.sysconf', return_value=100):
            result = self.idle['leaders']({(pid, b'900'): 10}, 2, 1)
            recycled = self.idle['leaders']({(pid, b'899'): 10}, 2, 1)
        self.assertEqual(result['top_pss_mib'], [(1.5, 'a ) b')])
        self.assertEqual(result['top_cpu_pct_one_core'], [(20, 'a ) b')])
        self.assertEqual(recycled['top_cpu_pct_one_core'], [])


if __name__ == '__main__':
    unittest.main()
