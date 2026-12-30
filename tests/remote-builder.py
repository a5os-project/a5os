"""Offline checks for trusted push selection and downloaded build artifacts."""
import hashlib
from io import BytesIO
from pathlib import Path
import runpy
import tarfile
import tempfile
import unittest

builder = Path(__file__).resolve().parents[1] / 'builder'
github = runpy.run_path(str(builder / 'github'))
remote = runpy.run_path(str(builder / 'remote'))
approved, unpack = github['approved'], remote['unpack']


class Builder(unittest.TestCase):
    def test_debian_builder_watches_main(self):
        base = '/srv/a5os-builder-forky'
        self.assertEqual((str(github['BASE']), remote['BASE'], github['BRANCH']), (base, base, 'main'))
        self.assertIn('branch=main&', github['URL'])
        for unit in builder.glob('*.service'):
            self.assertNotRegex(unit.read_text(), '/srv/a5os-builder(?!-forky)')
        self.assertFalse([path for path in builder.glob('*.*') if path.stem == 'a5os-github'])

    def test_only_successful_branch_pushes(self):
        run = dict(head_repository={'full_name': 'a5os-project/a5os'}, event='push',
                   head_branch='main', status='completed', conclusion='success', head_sha='a' * 40)
        self.assertTrue(approved(run))
        for key, value in dict(head_repository={'full_name': 'fork/a5os'}, event='pull_request',
                               head_branch='experimental', status='in_progress', conclusion='failure',
                               head_sha='bad').items():
            with self.subTest(key=key):
                self.assertFalse(approved({**run, key: value}))

    def download(self, extra=None, corrupt=False):
        data = BytesIO()
        with tarfile.open(fileobj=data, mode='w') as archive:
            def add(name, payload):
                entry = tarfile.TarInfo(name)
                entry.size = len(payload)
                archive.addfile(entry, BytesIO(payload))

            digest = hashlib.sha256(b'package').hexdigest()
            files = sorted(f'./package-{n}.deb' for n in range(13))
            for name in files:
                add(name, b'bad' if corrupt and name == files[-1] else b'package')
            add('SHA256SUMS', ''.join(f'{digest}  {name}\n' for name in files).encode())
            if extra:
                add(extra, b'unexpected')
        data.seek(0)
        with tempfile.TemporaryDirectory() as work:
            unpack(data, Path(work))
            self.assertEqual(len(list(Path(work).rglob('*.deb'))), 13)

    def test_delivery(self):
        self.download()
        with self.assertRaises(ValueError):
            self.download(corrupt=True)
        for extra in ('../outside.deb', 'upgrade/nested.deb', './package-1.deb', 'unexpected.deb'):
            with self.subTest(extra=extra), self.assertRaises(ValueError):
                self.download(extra)


if __name__ == '__main__':
    unittest.main()
