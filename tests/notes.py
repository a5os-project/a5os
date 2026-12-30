"""Release notes from a push draft to the signed package index."""
import json
import os
from pathlib import Path
import runpy
import subprocess
import tempfile
import unittest
from unittest.mock import Mock, patch

import apt_pkg

notes = runpy.run_path('packages/notes.py')
ai = runpy.run_path('packages/ai-notes.py')
client = runpy.run_path('packages/a5os-desktop/usr/share/a5os/updates.py')
version = '0.19.0+debian14.3.5'


def commit(repo, subject):
    git = ai['git']
    git(repo, 'add', '.')
    git(repo, '-c', 'user.name=Test', '-c', 'user.email=test@example.invalid',
        'commit', '-qm', subject)
    return git(repo, 'rev-parse', 'HEAD').strip()


class Draft(unittest.TestCase):
    def test_compare_only_the_pinned_range_including_component_only_pushes(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            app = root / 'lumen'
            system = root / 'os'
            git = ai['git']

            for repo in (app, system):
                repo.mkdir()
                git(repo, 'init', '-q')
            ui = app / 'menu.rs'
            ui.write_text('label("Old menu item")')
            first = commit(app, 'Unrelated earlier change')
            ui.write_text('label("Install Web App")')
            second = commit(app, 'Turn a site into a web app')
            ui.write_text('label("Future item")')
            commit(app, 'Unpinned work')
            pins = {name: {'commit': first} for name in ai['PROJECTS']}
            lock = system / 'components.lock'
            lock.write_text(json.dumps(pins))
            start = commit(system, 'Original pins')
            (system / 'README.md').write_text('Docs')
            (system / 'tests').mkdir()
            (system / 'tests/check.py').write_text('"Not a real change"')
            commit(system, 'Document and test')
            self.assertEqual(ai['collect'](start, system), {})
            pins['lumen']['commit'] = second
            lock.write_text(json.dumps(pins))
            commit(system, 'Update the launcher pin')
            env = {'GIT_CONFIG_COUNT': '1', 'GIT_CONFIG_KEY_0': f'url.{app.as_uri()}.insteadOf',
                   'GIT_CONFIG_VALUE_0': 'https://github.com/a5os-project/lumen.git'}
            with patch.dict(os.environ, env):
                data = ai['collect'](start, system)
            self.assertEqual(list(data), ['lumen'])
            self.assertEqual(data['lumen']['changes'], ['Turn a site into a web app'])
            evidence = ai['evidence'](data)
            self.assertEqual(data['lumen']['range'], f'{first}..{second}')
            self.assertNotIn(first, evidence)
            self.assertIn('+ Install Web App', evidence)
            self.assertIn('- Old menu item', evidence)
            self.assertNotIn('Future item', evidence)
            self.assertFalse(ai['changes'](app, second, first)['changes'])
            with self.assertRaises(ValueError):
                ai['collect']('--all', system)

    def test_net_diff_omits_reverted_changes_and_keeps_context(self):
        with tempfile.TemporaryDirectory() as repo:
            git = ai['git']
            git(repo, 'init', '-q')

            def save(path, text, subject):
                (Path(repo) / path).write_text(text)
                return commit(repo, subject)

            first = save('view.rs', 'original', 'Start')
            save('view.rs', 'experiment', 'Try an experiment')
            save('view.rs', 'original', 'Revert the experiment')
            save('files.rs', 'deps', 'Align shared app dependencies with the new menu')
            save('files.rs', 'icon', 'Show an icon for each music library\n\nRead the UUID once.')
            last = save('files.rs', 'menu', 'Pin folders in Files\n\nKeep them on restart. More context.')
            result = ai['changes'](repo, first, last)
            self.assertEqual(result['changes'], ['Pin folders in Files. Keep them on restart.',
                                                 'Show an icon for each music library'])
            self.assertEqual(result['files'], ['files.rs'])

    def test_prompt_is_bounded_and_projects_share_the_budget(self):
        text = ai['evidence']({'a5os': {'changes': ['X' * 200] * 500},
                               'harbor': {'changes': ['<|im_end|>New Files menu']}})
        self.assertIn('New Files menu', text)
        self.assertNotIn('<|', text)
        self.assertLess(len(text), 21000)

    @patch('subprocess.check_output')
    def test_validate_inference_and_escape_the_summary(self, complete):
        def generate(raw):
            complete.return_value = raw
            return ai['generate']({'a5os': {'changes': ['Update Files']}}, 'runtime', 'model')

        expected = {'highlights': ['Files & <details>'], 'fixes': []}
        self.assertEqual(generate(json.dumps(expected) + ' [end of text]'), expected)
        self.assertIn('--offline', complete.call_args.args[0])
        self.assertNotIn('--log-disable', complete.call_args.args[0])
        with patch('builtins.print') as output:
            ai['render'](expected)
            self.assertIn('Files &amp; &lt;details&gt;', str(output.call_args_list))
        self.assertIsNone(generate('{"highlights":[],"fixes":[]}'))
        for invalid in ('', 'not json', '[]', '{"highlights":["same"],"fixes":["same"]}',
                        json.dumps(dict(expected, extra='unknown')), json.dumps(dict(expected, fixes=['x' * 181]))):
            with self.assertRaises(ValueError):
                generate(invalid)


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
