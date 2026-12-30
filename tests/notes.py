"""Release notes from a push draft to the signed package index."""
import io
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

    @patch('http.client.HTTPConnection')
    def test_validate_inference(self, connect):
        with tempfile.TemporaryDirectory() as temp:
            (Path(temp) / 'key').write_text('fixture')
            with patch.dict(os.environ, CREDENTIALS_DIRECTORY=temp, A5OS_NOTES_MODEL='test'):
                self.check_response(connect)

    def check_response(self, connect):
        response = connect.return_value.getresponse.return_value
        response.status = 200

        def generate(raw, model='test'):
            response.read.return_value = json.dumps(dict(
                model=model, status='completed',
                output=[dict(type='message', content=[dict(type='output_text', text=raw)])]))
            return ai['generate']({'a5os': {'changes': ['Update Files']}})

        expected = {'highlights': ['Files & folders'], 'fixes': []}
        self.assertEqual(generate(json.dumps(expected)), expected)
        connect.assert_called_with('127.0.0.1', 8317, timeout=150)
        method, route, payload, headers = connect.return_value.request.call_args.args
        self.assertEqual((method, route), ('POST', '/v1/responses'))
        self.assertFalse(json.loads(payload)['store'])
        self.assertNotIn('fixture', payload)
        self.assertEqual(headers['Authorization'], 'Bearer fixture')
        self.assertIsNone(generate('{"highlights":[],"fixes":[]}'))
        for invalid in ('', 'not json', '[]', '{"highlights":["same"],"fixes":["same"]}',
                        json.dumps(dict(expected, extra='unknown')), json.dumps(dict(expected, fixes=['x' * 181]))):
            with self.assertRaises(ValueError):
                generate(invalid)
        with self.assertRaises(ValueError):
            generate(json.dumps(expected), 'other')
        response.status = 429
        with self.assertRaisesRegex(ValueError, '429'):
            generate(json.dumps(expected))


class Worker(unittest.TestCase):
    def setUp(self):
        self.worker = runpy.run_path('builder/notes-worker')
        self.env = self.worker['process'].__globals__
        self.run = dict(id=14, run_number=4, head_repository={'full_name': 'a5os-project/a5os'},
                        head_branch='main', status='completed', conclusion='success',
                        event='push', head_sha='b' * 40, display_title='Draft from ' + 'a' * 40)

    def test_only_successful_main_requests_and_matching_source(self):
        request = self.worker['request']
        self.assertEqual(request(self.run)['before'], 'a' * 40)
        self.assertTrue(request(dict(self.run, event='workflow_dispatch')))
        for key, value in dict(head_repository=None, head_branch='testing', status='queued',
                               conclusion='failure', event='pull_request', head_sha='-',
                               display_title='Draft from --all').items():
            self.assertIsNone(request(dict(self.run, **{key: value})))
        with patch.dict(self.env, runs=Mock(return_value=[self.run])):
            self.assertTrue(self.worker['source_passed']('b' * 40))
            self.assertFalse(self.worker['source_passed']('c' * 40))

    def test_create_bare_cache_and_compare_queued_commits(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            repo = root / 'upstream'
            repo.mkdir()
            ai['git'](repo, 'init', '-q')
            pins = {name: {'commit': 'a' * 40} for name in ai['PROJECTS']}
            (repo / 'components.lock').write_text(json.dumps(pins))
            before = commit(repo, 'Start')
            (repo / 'feature.rs').write_text('settings')
            head = commit(repo, 'Add a Settings option')
            (repo / 'README.md').write_text('Documentation')
            last = commit(repo, 'Document this option')
            env = {'GIT_CONFIG_COUNT': '1', 'GIT_CONFIG_KEY_0': f'url.{repo.as_uri()}.insteadOf',
                   'GIT_CONFIG_VALUE_0': 'https://github.com/a5os-project/a5os.git'}
            result = dict(highlights=['New setting'], fixes=[])
            generate = Mock(return_value=result)
            with patch.dict(os.environ, env), patch.dict(self.worker['ai'], generate=generate):
                cache = root / 'cache.git'
                draft = self.worker['draft'](cache, before, head)
                self.assertEqual(draft, dict(notes=result, ranges={'a5os': f'{before}..{head}'}))
                self.assertIsNone(self.worker['draft'](cache, head, last)['notes'])
                generate.assert_called_once()
                self.assertFalse((cache / 'feature.rs').exists())

    def test_queue_retry_and_deduplication(self):
        jobs = [dict(self.run, id=15, run_number=5, head_sha='c' * 40), self.run]
        result = dict(notes={'highlights': ['Settings'], 'fixes': []}, ranges={})
        draft = Mock(side_effect=[OSError('private'), result, dict(notes=None, ranges={})])
        with tempfile.TemporaryDirectory() as temp, patch.dict(
                self.env, runs=Mock(return_value=jobs), source_passed=Mock(return_value=True), draft=draft):
            state = Path(temp)
            self.worker['discover'](state)
            self.worker['discover'](state)
            with patch('sys.stderr', new_callable=io.StringIO) as errors:
                self.assertTrue(self.worker['process'](state))
                self.assertNotIn('private', errors.getvalue())
            self.assertEqual(len(list(state.glob('*/result.json'))), 1)
            self.assertEqual(json.loads((state / 'latest.json').read_text())['notes'], result['notes'])
            self.assertFalse(self.worker['process'](state))
            self.assertEqual(draft.call_count, 2)
            next(state.glob('*/retry')).unlink()
            self.assertFalse(self.worker['process'](state))
            self.worker['discover'](state)
            self.assertFalse(self.worker['process'](state))
            self.assertEqual(draft.call_count, 3)
            self.assertEqual(len(list(state.glob('*/result.json'))), 2)
            self.assertEqual(json.loads((state / 'latest.json').read_text())['notes'], result['notes'])

    def test_read_only_request_by_number(self):
        read = runpy.run_path('builder/notes')['read']
        with patch('subprocess.check_output') as command:
            with self.assertRaises(ValueError):
                read('../other')
            command.assert_not_called()
            command.side_effect = ['builder', '{"run":14,"notes":null}']
            self.assertIsNone(read('14')['notes'])
            self.assertEqual(command.call_args.args[0][-1], 'cat /var/lib/a5os-notes/14/result.json')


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
