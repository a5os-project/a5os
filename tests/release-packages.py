"""Check release payloads without an archive key or installed packages."""
import hashlib
from pathlib import Path
import runpy
from tempfile import TemporaryDirectory
import unittest

package_digest = runpy.run_path('release.py')['package_digest']


class PackageDigest(unittest.TestCase):
    def test_hash_size_and_staged_bytes(self):
        with TemporaryDirectory() as tmp:
            source, staged = Path(tmp) / 'source.deb', Path(tmp) / 'stage.deb'
            payload = bytes(range(256)) * 4096
            for data in (b'', payload, payload + b'x'):
                source.write_bytes(data)
                expected = hashlib.sha256(data).hexdigest(), len(data)
                self.assertEqual(package_digest(source, stage=staged), expected)
                self.assertEqual(staged.read_bytes(), data)
                self.assertEqual(package_digest(staged), expected)

    def test_immutable_through_eof(self):
        with TemporaryDirectory() as tmp:
            source, published = Path(tmp) / 'source.deb', Path(tmp) / 'pool.deb'
            staged = Path(tmp) / 'stage.deb'
            data = bytes(range(256)) * 4096
            source.write_bytes(data)
            published.write_bytes(data)
            self.assertEqual(package_digest(source, stage=staged, published=published),
                             package_digest(source))
            self.assertEqual(staged.read_bytes(), data)
            for changed in (data[:-1], data[:-1] + b'x', data + b'x'):
                published.write_bytes(changed)
                with self.assertRaisesRegex(ValueError, 'immutable'):
                    package_digest(source, stage=staged, published=published)
                self.assertEqual(published.read_bytes(), changed)


if __name__ == '__main__':
    unittest.main()
