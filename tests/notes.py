"""Release notes from a push draft to the signed package index."""
import json
from pathlib import Path
import runpy
import subprocess
import tempfile
import unittest
from unittest.mock import Mock, patch

import apt_pkg

notes = runpy.run_path('packages/notes.py')
client = runpy.run_path('packages/a5os-desktop/usr/share/a5os/updates.py')
version = '0.19.0+debian14.3.5'


class Notes(unittest.TestCase):
    def test_draft_is_bounded_and_separate_from_reviewed_text(self):
        fixes = ['Fix a hang', 'Fix a hang', 'Prevent a delay']
        draft = notes['draft'](['Test the view', 'ci: verify', 'Pin new Files', 'Add a page', *fixes])
        self.assertEqual(draft, {'highlights': ['Add a page'], 'fixes': ['Fix a hang', 'Prevent a delay']})
        self.assertEqual(len(notes['draft']([str(n) for n in range(20)])['highlights']), 6)
        with patch('subprocess.check_output', return_value='Fix <preview> & more\n') as log, patch('builtins.print') as output:
            notes['summary'](version, None, 'a' * 40)
            self.assertIn('a' * 40 + '..HEAD', log.call_args.args[0])
            self.assertIn('Fix &lt;preview&gt; &amp; more', output.call_args.args[0])

    def test_validate(self):
        for value in (None, {}, {'highlights': [], 'fixes': [], 'extra': []}):
            with self.assertRaises(ValueError):
                notes['validate'](value)
        for lines in ([], 1, [1], [''], ['a', 'a'], ['x' * 181], ['x\nPackage: other'], list('abcdefg')):
            with self.assertRaises(ValueError):
                notes['validate']({'highlights': lines, 'fixes': []})
        for path in Path('notes').glob('*.json'):
            notes['validate'](json.loads(path.read_text()))

    def test_round_trip(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            stage = root / 'pkg'
            (stage / 'DEBIAN').mkdir(parents=True)
            share = stage / 'usr/share/a5os'
            share.mkdir(parents=True)
            (root / 'notes').mkdir()
            (root / 'VERSION').write_text(version)
            (stage / 'DEBIAN/control').write_text(
                f'Package: a5os-desktop\nVersion: {version}\nArchitecture: all\n'
                'Maintainer: Test <test@example.invalid>\nDescription: test\n')
            with patch.dict(notes['main'].__globals__, ROOT=root), patch('sys.argv', ['notes', '--stage', tmp + '/pkg']):
                notes['main']()
                self.assertFalse((share / 'whats-new.json').exists())
                reviewed = dict(highlights=['Files & folders'], fixes=['Keep “work” open.'])
                (root / f'notes/{version}.json').write_text(json.dumps(reviewed))
                notes['main']()
            expected = dict(version=version, **reviewed)
            self.assertEqual(json.loads((share / 'whats-new.json').read_text()), expected)
            subprocess.run(['dpkg-deb', '--build', 'pkg', 'app.deb'], cwd=root, check=True, capture_output=True)
            index = subprocess.check_output(['dpkg-scanpackages', '.'], cwd=root, stderr=subprocess.PIPE)
            record = apt_pkg.TagSection(index.decode())
            origin = Mock(trusted=True, origin='A5OS', archive='forky-stable', site='apt.a5os.dev')
            desktop = Mock(version=version, architecture='all', record=record, size=23, origins=[origin])
            cache = {'a5os-desktop': Mock(candidate=desktop),
                     'libfoo:amd64': Mock(candidate=Mock(version='2', architecture='amd64', size=7))}
            packages = [('a5os-desktop', version, 'all'), ('libfoo', '2', 'amd64')]
            review = client['review']
            self.assertEqual(review(cache, packages), dict(notes=expected, bytes=30))
            desktop.origins = [Mock(trusted=False), origin]
            self.assertEqual(review(cache, packages), dict(bytes=30))
            desktop.origins = [origin]
            self.assertEqual(review(cache, [packages[0], ('unknown', '2', 'amd64')]), dict(notes=expected))
            self.assertEqual(review(cache, [('a5os-desktop', 'older', 'all')]), {})
            for raw in ('{', '[]', json.dumps(dict(expected, version='1'))):
                desktop.record = {'X-A5OS-Notes': raw}
                self.assertEqual(review(cache, packages), dict(bytes=30))
            for bad in [('libfoo', '1', 'amd64'), ('libfoo', '2', 'i386'), ('other', '2', 'amd64')]:
                self.assertEqual(review(cache, [packages[0], bad]), {})


if __name__ == '__main__':
    unittest.main()
