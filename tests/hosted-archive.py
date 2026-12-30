"""Offline checks for files accompanying the signed APT indexes."""
import hashlib
from pathlib import Path
import runpy
from tempfile import TemporaryDirectory
import unittest

check_files = runpy.run_path('builder/check-archive.py')['check_files']


class Inventory(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.directory = Path(temp.name)
        self.payload = self.directory / 'package.deb'
        self.payload.write_bytes(b'published')
        self.manifest = self.directory / 'SHA256SUMS'
        self.line = hashlib.sha256(self.payload.read_bytes()).hexdigest() + '  ./package.deb\n'
        self.manifest.write_text(self.line)

    def verify(self):
        check_files(self.directory, self.manifest, ['SHA256SUMS'])

    def test_exact_files(self):
        self.verify()
        nested = self.directory / 'nvidia/1/LICENSE.txt'
        nested.parent.mkdir(parents=True)
        nested.write_bytes(b'published')
        self.assertRaises(ValueError, self.verify)
        self.manifest.write_text(self.line + self.line.replace('package.deb', 'nvidia/1/LICENSE.txt'))
        self.verify()

    def test_altered_payload(self):
        self.payload.write_bytes(b'other')
        self.assertRaises(ValueError, self.verify)

    def test_missing_or_unlisted(self):
        self.payload.unlink()
        self.assertRaises(ValueError, self.verify)
        self.payload.write_bytes(b'published')
        (self.directory / 'extra').touch()
        self.assertRaises(ValueError, self.verify)

    def test_duplicate_or_invalid_entry(self):
        for text in [self.line * 2, 'bad\n', *(self.line.replace('./', prefix) for prefix in (
                '../', '', '/', './../', './a/../', './/'))]:
            self.manifest.write_text(text)
            self.assertRaises(ValueError, self.verify)

    def test_symlink(self):
        self.payload.unlink()
        self.payload.symlink_to(self.manifest)
        self.assertRaises(ValueError, self.verify)


if __name__ == '__main__':
    unittest.main()
