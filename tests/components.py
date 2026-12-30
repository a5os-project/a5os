"""Integration contracts between the OS and the pinned public applications."""
import json
from pathlib import Path
import runpy
import tempfile
import tomllib
import unittest

root = Path(__file__).resolve().parents[1]
components = runpy.run_path(str(root / 'packages/components.py'))
projects = components['PROJECTS']
pins = json.loads(components['LOCK'].read_text())


class Components(unittest.TestCase):
    def test_pins_match_cargo(self):
        components['prepare'](pins, offline=True)
        for folder in projects.values():
            lock = tomllib.loads((root / folder / 'Cargo.lock').read_text())
            for package in lock['package']:
                source = package.get('source', '')
                if source.startswith('git+https://github.com/a5os-project/'):
                    project = source.split('?')[0].split('/')[-1]
                    self.assertEqual(source.split('#')[-1], pins[project]['commit'], folder)

    def test_shared_assets_match(self):
        share = root / 'packages/a5os-desktop/usr/share'
        for name in ('controls.css', 'windows.css'):
            self.assertEqual((root / 'a5os-ui/src' / name).read_bytes(),
                             (share / 'themes/A5OS/gtk-4.0' / name).read_bytes())
        self.assertEqual((root / 'apps/settings/data/wordmark.svg').read_bytes(),
                         (share / 'backgrounds/a5os/wordmark.svg').read_bytes())
        for fixture in ('apps/clients/tests/usr/share/a5os/agents/clients.json',
                        'lumen/crates/ask/tests/clients.json'):
            self.assertEqual((root / fixture).read_bytes(), (share / 'a5os/agents/clients.json').read_bytes())

    def test_local_changes_survive(self):
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            local = {}
            for name, folder in projects.items():
                path = directory / folder
                path.mkdir()
                (path / 'builder').write_text('build')
                local[name] = dict(commit='a' * 40, sha256=components['digest'](path))
            components['prepare'](local, directory, offline=True)
            file = directory / 'apps/builder'
            file.chmod(0o755)
            with self.assertRaises(ValueError):
                components['prepare'](local, directory)
            file.chmod(0o644)
            file.write_text('local edit')
            with self.assertRaises(ValueError):
                components['prepare'](local, directory)
            self.assertEqual(file.read_text(), 'local edit')


if __name__ == '__main__':
    unittest.main()
