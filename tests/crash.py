"""Check which crashes reach the user, without a display or real crashes."""
import json
import os
from pathlib import Path
import runpy
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

# GLib reads its data directories once, at the first lookup.
root = tempfile.TemporaryDirectory()
data = Path(root.name)
os.environ.update(XDG_DATA_HOME=str(data / 'home'), XDG_DATA_DIRS=str(data), XDG_RUNTIME_DIR=str(data))
(data / 'applications').mkdir()
for name, program, extra in (
        ('org.a5os.Preview', 'env', 'DBusActivatable=true'), ('my-editor', 'true', ''),
        ('hidden', 'env', 'NoDisplay=true'), ('script-one', 'python3 one.py', ''), ('script-two', 'python3 two.py', '')):
    (data / f'applications/{name}.desktop').write_text(
        f'[Desktop Entry]\nType=Application\nName={name}\nExec=/usr/bin/{program}\n{extra}\n')
os.environ['PATH'] = '/usr/bin:/bin'
helper = runpy.run_path(sys.argv.pop(1))
SCOPE = '/user.slice/user-1000.slice/user@1000.service/app.slice/'


def entry(cgroup='app-gnome-org.a5os.Preview-4242.scope', **fields):
    return {'PID': '4242', 'EXE': '/usr/bin/a5os-preview', 'SIGNAL_NAME': 'SIGSEGV', 'CGROUP': SCOPE + cgroup,
            'TIMESTAMP': '1798578785000000', 'FILENAME': '/var/lib/systemd/coredump/core.fixture.zst',
            'MESSAGE': 'Process 4242 dumped core.\n\nStack trace of thread 4242:\n#0 main', **fields}


class Crash(unittest.TestCase):
    def setUp(self):
        tmp = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.cgroups, self.proc = tmp / 'cgroup', tmp / 'proc'
        self.proc.mkdir()
        self.enterContext(patch.dict(helper['main'].__globals__, CGROUPS=self.cgroups, PROC=self.proc))

    def found(self, *entries):
        return [(crash.app.get_id(), crash.times) for crash in helper['crashes'](entries)]

    def test_app_names_from_units(self):
        for unit, expected in (
            ('app-gnome-org.a5os.Preview-4242.scope', 'org.a5os.Preview'),
            ('app-flatpak-org.chromium.Chromium-99.scope', 'org.chromium.Chromium'),
            ('app-org.a5os.Editor-7.scope', 'org.a5os.Editor'),
            ('app-gnome-my\\x2deditor-25.scope', 'my-editor'),
            ('app-gnome-org.a5os.Player@autostart.service', 'org.a5os.Player'),
            ('app-gnome-org.a5os.Player-9.scope/helpers', 'org.a5os.Player'),
        ):
            self.assertEqual(helper['desktop_id'](SCOPE + unit), expected + '.desktop')
        for unit in ('session-3.scope', 'dbus.service', 'app-1.scope', 'app.slice', ''):
            self.assertIsNone(helper['desktop_id'](SCOPE + unit))

    def test_only_visible_apps_are_reported(self):
        self.assertEqual(self.found(entry()), [('org.a5os.Preview.desktop', 1)])
        self.assertEqual(self.found(
            entry('app-gnome-hidden-1.scope'), entry('app-gnome-missing-1.scope'),
            entry('dbus.service', EXE='/usr/bin/a-command-line-tool'), entry('dbus.service', EXE=None)), [])

    def test_repeated_crashes_are_combined(self):
        self.assertEqual(self.found(entry(), entry('app-gnome-my\\x2deditor-1.scope'), entry()),
                         [('org.a5os.Preview.desktop', 2), ('my-editor.desktop', 1)])

    def test_a_crashed_helper_process_stays_quiet(self):
        scope = self.cgroups / (SCOPE + 'app-gnome-org.a5os.Preview-4242.scope').lstrip('/')
        scope.mkdir(parents=True)
        (scope / 'cgroup.procs').write_text('4300\n')
        self.assertEqual(self.found(entry()), [])
        (scope / 'cgroup.procs').write_text('')
        self.assertEqual(len(self.found(entry())), 1)

    def test_apps_started_by_the_session_bus(self):
        program = os.path.realpath('/usr/bin/env')
        crash = entry('dbus.service', EXE=program)
        self.assertEqual(self.found(crash), [('org.a5os.Preview.desktop', 1)])
        # The same program from a terminal is not the app, and an interpreter
        # does not tell which app crashed.
        self.assertEqual(self.found(entry('session-3.scope', EXE=program), entry('app-other.service', EXE=program),
                                    entry('dbus.service', EXE=os.path.realpath('/usr/bin/python3'))), [])
        for pid, expected in (('4242', 1), ('4300', 0)):  # The crashed process itself does not count.
            (self.proc / pid).mkdir()
            (self.proc / pid / 'exe').symlink_to(program)
            self.assertEqual(len(self.found(crash)), expected)

    def test_private_fields_are_never_requested(self):
        lines = [json.dumps({'COREDUMP_PID': '1', 'COREDUMP_EXE': '/usr/bin/env', 'MESSAGE': [1, 2], '__CURSOR': 'x'})]
        with patch('subprocess.run', return_value=SimpleNamespace(stdout='\n'.join(lines))) as run:
            self.assertEqual(helper['records'](), [{'PID': '1', 'EXE': '/usr/bin/env', '__CURSOR': 'x'}])
            command = ' '.join(run.call_args.args[0])
            self.assertIn('--since=-1min', command)
            self.assertIn(f'COREDUMP_UID={os.getuid()}', command)
            for private in ('ENVIRON', 'CMDLINE', 'OPEN_FDS', 'CWD'):
                self.assertNotIn(private, command)
            self.assertEqual(helper['CURSOR'].read_text(), 'x')
            run.return_value = SimpleNamespace(stdout='')
            self.assertEqual(helper['records'](), [])
            command = ' '.join(run.call_args.args[0])
            self.assertIn('--after-cursor=x', command)
            self.assertNotIn('--since', command)  # journalctl accepts only one start.
            self.assertEqual(helper['CURSOR'].read_text(), 'x')
            helper['CURSOR'].unlink()

    def test_details_are_readable(self):
        crash, = helper['crashes']([entry(PACKAGE_NAME='a5os-apps', PACKAGE_VERSION='0.19.0')])
        text = helper['details'](crash)
        for part in ('App: org.a5os.Preview', 'Program: /usr/bin/a5os-preview', 'Package: a5os-apps 0.19.0',
                     'Signal: SIGSEGV', 'core.fixture.zst', 'Stack trace'):
            self.assertIn(part, text)
        self.assertNotIn('None', helper['details'](crash._replace(entry={})))

    def test_the_app_outlives_this_helper(self):
        context = Mock()
        context.get_startup_notify_id.return_value = 'token'
        bus, editor = (crash.app for crash in helper['crashes'](
            [entry(), entry('app-gnome-my\\x2deditor-1.scope')]))
        with patch('subprocess.Popen') as run, patch.object(type(bus), 'launch') as launch:
            helper['reopen'](bus, context)
            launch.assert_called_once_with([], context)
            run.assert_not_called()
            helper['reopen'](editor, context)
            command = run.call_args.args[0]
            self.assertIn('--scope', command)
            unit, = (part.removeprefix('--unit=') for part in command if part.startswith('--unit='))
            self.assertEqual(helper['desktop_id'](SCOPE + unit), 'my-editor.desktop')
            self.assertEqual(command[-1], str(data / 'applications/my-editor.desktop'))
            self.assertEqual(run.call_args.kwargs['env']['XDG_ACTIVATION_TOKEN'], 'token')

    def test_nothing_to_show_opens_no_window(self):
        show = Mock()
        with patch.dict(helper['main'].__globals__, records=lambda: [], show=show), patch('time.sleep'):
            self.assertEqual(helper['main'](), 0)
        show.assert_not_called()


if __name__ == '__main__':
    unittest.main()
