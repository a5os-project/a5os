"""Client policy fixtures. No host configuration, network, authorization or login."""
import json
import os
from pathlib import Path
import runpy
import subprocess
from tempfile import TemporaryDirectory
import time
import unittest
from unittest.mock import Mock, patch

from gi.repository import GLib

HELPER = 'packages/a5os-desktop/usr/share/a5os/updates.py'
POLICY = 'packages/a5os-desktop/etc/apt/apt.conf.d/52a5os-updates'
FINGERPRINT = '70008C67B20C96DF473143043A516ABD59B839C7'


class Updates(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        self.source = root / 'apt/sources.list.d/a5os.sources'
        self.source.parent.mkdir(parents=True)
        self.state = root / 'system'
        self.user = root / 'user'
        self.client = runpy.run_path(HELPER)['status'].__globals__
        parts = root / 'apt/apt.conf.d'
        parts.mkdir()
        self.manual, self.periodic, self.reboot = parts / '53', parts / '54', root / 'reboot-required'
        self.client.update(SOURCE=self.source, STATE=self.state, LOCK=root / 'lock', MANUAL=self.manual,
                           PERIODIC=self.periodic, REBOOT=self.reboot, JOURNAL=root / 'journal', WENT_BACK=root / 'went-back', NOT_BACK=root / 'snapshot-failed',
                           FULL=root / 'snapshots-full')
        self.debian = Mock(return_value=([], [], True))
        self.client['debian_updates'] = self.debian
        self.client['send'] = self.send = Mock()
        self.client['available'] = self.available = Mock(return_value=[])
        self.user_dir = patch.object(GLib, 'get_user_state_dir', return_value=str(self.user))
        self.user_dir.start()
        self.addCleanup(self.user_dir.stop)
        self.configure = self.client['configure']
        self.status = self.client['status']
        self.official = self.client['official']
        self.change = self.client['change']
        self.notify = self.client['notify']
        self.daily = self.client['daily']
        self.remove = self.client['remove']

    def ours(self, run):
        """Commands that used the A5OS subscription. Debian's part always runs."""
        return [call.args[0] for call in run.call_args_list if f'Dir::Etc::sourcelist={self.source}' in call.args[0]]

    def run_daily(self, fail=(), automatic=True):
        """Run the daily check with fake commands. Return their short names in order."""
        names = []

        def run(command, **options):
            name = Path(command[0]).name
            if name == 'apt-get':
                ours = f'Dir::Etc::sourcelist={self.source}' in command
                name = f"{'a5os' if ours else 'debian'} {command[-1]}"
            if name == 'dpkg-query':
                return Mock(stdout='installed ok\nnot-installed ok\nconfig-files ok\n')
            if name == 'apt-config':
                return Mock(stdout='true\n' if automatic else 'false\n')
            names.append(name)
            if name == 'unattended-upgrade':
                self.assertEqual(Path(options['env']['APT_CONFIG']).name, 'unattended.conf')
            if name in fail:
                raise subprocess.CalledProcessError(100, command)
            return Mock(stdout='')

        with patch('subprocess.run', side_effect=run), patch('sys.stderr'):
            if fail:
                with self.assertRaises(RuntimeError):
                    self.daily()
            else:
                self.daily()
        self.assertTrue((self.state / 'checked').exists())
        (self.state / 'checked').unlink()
        return names

    def aged(self, name, days, failing=True):
        entry = {'success': int(time.time() - days * 86400)}
        if failing:
            entry['failing'] = int(time.time())
        data = self.client['checks']()
        (self.state / 'checks.json').write_text(json.dumps({**data, name: entry}))

    def test_debian_is_checked_and_security_fixes_install_by_default(self):
        # Also without an A5OS subscription, and with one that someone else manages.
        for text in (None, '# hand-written\n'):
            if text:
                self.source.write_text(text)
            self.assertEqual(self.run_daily(), ['debian update', 'unattended-upgrade'])
            self.assertEqual(self.run_daily(automatic=False), ['debian update'])
        self.source.unlink()
        self.configure(True, False)
        self.assertEqual(self.run_daily(), ['a5os update', 'debian update', 'unattended-upgrade'])
        self.source.write_text(self.official('stable', True))
        self.assertEqual(self.run_daily(), ['a5os update', 'a5os upgrade', 'debian update', 'unattended-upgrade'])

    def test_nothing_installs_itself_in_the_week_after_going_back(self):
        self.source.write_text(self.official('stable', True))
        mark = self.client['WENT_BACK']
        mark.write_text('token=abc\ndate=30 December 2026, 14:05\nundo=7\naccounts=\n')
        self.assertEqual(self.run_daily(), ['a5os update', 'debian update'])
        self.client['notify_went_back'](self.user)
        self.client['notify_went_back'](self.user)
        self.send.assert_called_once()
        body = self.send.call_args.args[1]
        self.assertEqual(body, '/srv, /opt, /root and /var are also from 30 December 2026, 14:05. '
                               'To undo: sudo a5os-snapshot restore 7. Updates wait 7 days.')
        self.assertLessEqual(len(body), 126)
        mark.write_text(mark.read_text().replace('abc', 'def').replace('accounts=', 'accounts=mira,olga') +
                        'stayed=/srv/data\t/srv/b c\n')
        self.client['notify_went_back'](self.user)
        self.assertIn('old password counts again for mira, olga.', self.send.call_args.args[1])
        self.assertIn('/srv/data, /srv/b c are only in snapshot 7', self.send.call_args.args[1])
        everything = ['a5os update', 'a5os upgrade', 'debian update', 'unattended-upgrade']
        # The clock was wrong by years while going back. The week starts with the first
        # check that works, and a wrong clock later does not end it early.
        mark.write_text(mark.read_text().split('since=')[0])
        for year in (0, 4e9):
            os.utime(mark, (year, year))
            self.assertTrue(self.client['went_back']())
        self.run_daily(fail=['a5os update', 'debian update'])
        self.assertNotIn('since=', mark.read_text())
        self.run_daily(fail=['a5os update'])
        since = int(mark.read_text().split('since=')[1])
        self.assertAlmostEqual(since, time.time(), delta=60)
        self.run_daily()
        self.assertEqual(int(mark.read_text().split('since=')[1]), since)
        printed = self.printed_status()
        self.assertIn('paused ' + time.strftime('%Y-%m-%d', time.localtime(since + 7 * 86400)), printed)
        for age, expected in ((-86400, 2), (6 * 86400, 2), (8 * 86400, 4)):
            mark.write_text(f"{mark.read_text().split('since=')[0]}since={int(time.time() - age)}\n")
            self.assertEqual(len(self.run_daily()), expected, age)
        self.assertEqual(self.run_daily(), everything)
        self.assertNotIn('paused', self.printed_status())
        self.send.reset_mock()
        self.client['notify_went_back'](self.user / 'new')
        self.send.assert_not_called()

    def printed_status(self):
        with patch('builtins.print') as out, patch('subprocess.run', return_value=Mock(stdout='true\n')):
            self.client['main'](['status'])
        return [' '.join(map(str, call.args)) for call in out.call_args_list]

    def test_a_wish_that_was_not_fulfilled_is_told_once(self):
        self.client['notify_not_back'](self.user)
        self.send.assert_not_called()
        self.client['NOT_BACK'].write_text('30 December 2026, 14:05: This image cannot go back.\n')
        self.client['notify_not_back'](self.user)
        self.client['notify_not_back'](self.user)
        self.send.assert_called_once()
        self.assertEqual(self.send.call_args.args[1], 'This image cannot go back.')

    def test_kept_snapshots_that_fill_the_disk_are_told_once_until_there_is_room(self):
        full, notify = self.client['FULL'], self.client['notify_full']
        notify(self.user)
        self.send.assert_not_called()
        for size in ('2.1', '2.2'):
            full.write_text(f'The disk is nearly full.\nOnly you can delete snapshot 2, which takes {size} GB: ...\n')
            notify(self.user)
        self.send.assert_called_once()
        self.assertEqual(self.send.call_args.args[0], 'The disk is nearly full')
        self.assertIn('sudo a5os-snapshot list', self.send.call_args.args[1])
        self.assertLessEqual(len(self.send.call_args.args[1]), 126)
        full.unlink()
        notify(self.user)
        full.write_text('/boot is nearly full.\n')
        notify(self.user)
        self.assertEqual(self.send.call_count, 2)
        self.assertEqual(self.send.call_args.args[0], '/boot is nearly full')

    def test_every_failure_is_recorded_and_the_rest_still_runs(self):
        self.source.write_text(self.official('stable', True))
        everything = ['a5os update', 'a5os upgrade', 'debian update', 'unattended-upgrade']
        # A failed check installs nothing from that source. Known security fixes still do.
        self.assertEqual(self.run_daily(fail=['a5os update']), ['a5os update', *everything[2:]])
        self.assertTrue(self.client['failing']('a5os'))
        self.assertFalse(self.client['failing']('debian'))
        self.assertEqual(self.run_daily(fail=['a5os upgrade', 'debian update']), everything)
        self.assertFalse(self.client['failing']('a5os'))
        self.assertTrue(self.client['failing']('a5os-install'))
        self.assertTrue(self.client['failing']('debian'))
        self.assertEqual(self.run_daily(fail=['unattended-upgrade']), everything)
        self.assertTrue(self.client['failing']('security-install'))
        # Python-apt raises its own errors. None may skip the record.
        self.available.side_effect = SystemError('broken cache')
        with patch('subprocess.run', return_value=Mock(stdout='true\n')), patch('sys.stderr'), \
                self.assertRaises(RuntimeError):
            self.daily()
        self.assertTrue(self.client['failing']('a5os-install'))
        self.assertTrue(self.client['failing']('interrupted'))  # The fake dpkg-query answers nonsense.
        self.available.side_effect = None
        self.run_daily()
        self.assertEqual({name: list(entry) for name, entry in self.client['checks']().items()},
                         dict.fromkeys(('a5os', 'interrupted', 'a5os-install', 'debian', 'security-install'), ['success']))
        for broken in ('', '[]', '{'):
            (self.state / 'checks.json').write_text(broken)
            self.assertEqual(self.client['checks'](), {})

    def test_an_interrupted_installation_is_completed_before_anything_else(self):
        self.source.write_text(self.official('stable', True))
        journal = self.client['JOURNAL']
        journal.mkdir()
        broken = 'installed ok\nhalf-installed reinstreq\n'
        # What repairs it: dpkg alone, our archive, every source, or nothing at all.
        for remedy, repairs in (('--configure', 1), ('ours', 2), ('all', 3), (None, 3)):
            state = {'packages': broken}
            (journal / '0001').touch()
            commands = []

            def run(command, state=state, commands=commands, remedy=remedy, **options):
                name = Path(command[0]).name
                if name == 'dpkg-query':
                    return Mock(stdout=state['packages'])
                if name == 'apt-config':
                    return Mock(stdout='true\n')
                commands.append(command)
                scope = 'ours' if f'Dir::Etc::sourcelist={self.source}' in command else 'all'
                if name == 'dpkg':
                    self.assertIn('--configure', command)
                    (journal / '0001').unlink()
                if name == 'dpkg' or '--fix-broken' in command:
                    self.assertEqual(options['env']['DEBIAN_FRONTEND'], 'noninteractive')
                    if remedy in command or remedy == scope and name != 'dpkg':
                        state['packages'] = 'installed ok\n'
                if '--fix-broken' in command:
                    self.assertIn('--no-remove', command)
                return Mock(stdout='')

            with patch('subprocess.run', side_effect=run), patch('sys.stderr'), patch('builtins.print'):
                if remedy:
                    self.daily()
                else:
                    with self.assertRaises(RuntimeError):
                        self.daily()
            names = [command[-1] if Path(command[0]).name != 'unattended-upgrade' else 'security' for command in commands]
            self.assertEqual(names, ['update', '-a', *['install'] * (repairs - 1), 'upgrade', 'update', 'security'], remedy)
            self.assertEqual(self.client['failing']('interrupted'), remedy is None)
        self.debian.return_value = (['libexample=2'], [], True)
        self.notify()
        self.assertIn('could not be installed', self.send.call_args.args[0])

    @patch('subprocess.run', return_value=Mock(stdout='true\n'))
    # Repeating the same failure must use the same last successful check,
    # even if the two notifications span a wall-clock second.
    @patch('time.time', return_value=1_800_000_000)
    def test_silence_ends_after_three_days_without_a_check(self, clock, run):
        self.configure(True, False)
        for days, failing, expected in ((2, True, None), (30, False, None), (4, True, 'a5os'), (4, True, None)):
            with self.subTest(days=days, failing=failing):
                self.send.reset_mock()
                self.aged('a5os', days, failing)
                self.notify()
                self.assertEqual(self.send.called, bool(expected))
        self.assertEqual(self.client['unchecked_since']('debian'), None)
        with patch('builtins.print') as output:
            self.client['main'](['status'])
        self.assertIn(('unchecked', 'a5os'), [call.args for call in output.call_args_list])
        # A second source failing changes the message, and it repeats after a week.
        self.aged('debian', 5)
        self.notify()
        title, body, name = self.send.call_args.args
        self.assertEqual((title, name), ('Updates have not been checked', 'updates-check'))
        self.assertIn('A5OS and Debian', body)
        self.send.reset_mock()
        self.aged('a5os', 11)
        self.notify()
        self.notify()
        self.send.assert_called_once()
        # Never having worked counts from the first failure.
        (self.state / 'checks.json').write_text(json.dumps({'debian': {'failing': int(time.time()) - 4 * 86400}}))
        self.assertTrue(self.client['unchecked_since']('debian'))
        # Success ends it, and a later failure starts over.
        (self.state / 'checks.json').write_text('{}')
        self.notify()
        self.assertFalse((self.user / 'a5os/update-check').exists())

    @patch('subprocess.run', return_value=Mock(stdout='true\n'))
    def test_release_announcement_preserves_security_and_review_warnings(self, run):
        self.configure(True, False)
        self.available.return_value = ['a5os-desktop=0.19.0+debian14.3.5', 'a5os-apps=0.19.0+debian14.3.5']
        self.debian.return_value = (['openssl=2'], [], False)
        self.notify()
        self.notify()
        self.send.assert_called_once()
        title, body = self.send.call_args.args
        self.assertEqual(title, 'A5OS Horizon · Build 3.5 available')
        self.assertIn('1 Debian security fix', body)
        self.client['kept_back'] = lambda: self.available.return_value
        self.notify()
        self.assertEqual(self.send.call_args.args[0], 'Updates need your review')

    @patch('subprocess.run', return_value=Mock(stdout='true\n'))
    def test_debian_updates_are_announced_with_ours(self, run):
        self.debian.return_value = (['openssl=2'], ['gnome-shell=2', 'linux-image-amd64=2'], True)
        self.notify()  # No A5OS subscription is needed.
        self.notify()
        self.send.assert_called_once()
        title, body = self.send.call_args.args
        self.assertEqual(title, 'Updates available')
        for text in ('1 Debian security fix is waiting.', '2 Debian updates.', 'still in testing', 'in Settings'):
            self.assertIn(text, body)
        self.configure(True, False)
        self.available.return_value = ['a5os-lumen=1']
        self.debian.return_value = (['openssl=2', 'curl=2'], ['gnome-shell=2'], False)
        self.notify()
        body = self.send.call_args.args[1]
        for text in ('2 Debian security fixes are waiting.', '1 A5OS update.', '1 Debian update.'):
            self.assertIn(text, body)
        self.assertNotIn('testing', body)
        # A failed installation is not a success, and says so even for known versions.
        self.run_daily(fail=['unattended-upgrade'])
        self.notify()
        self.assertEqual(self.send.call_args.args[0], 'Updates could not be installed')
        self.available.return_value = []
        self.debian.return_value = ([], [], False)
        self.send.reset_mock()
        self.notify()
        self.send.assert_not_called()

    @patch('subprocess.run', return_value=Mock(stdout='true\n'))
    def test_restart_is_suggested_once_and_never_done(self, run):
        self.reboot.touch()
        self.notify()
        self.notify()
        self.send.assert_called_once()
        self.assertEqual(self.send.call_args.args[2], 'updates-restart')
        self.assertNotRegex(Path(HELPER).read_text(), 'systemctl|shutdown|/reboot[^-]')
        policy = Path(POLICY).read_text()
        self.assertIn('Unattended-Upgrade::Automatic-Reboot "false";', policy)

    def test_security_switch(self):
        answer = ['true\n']
        with patch('subprocess.run', side_effect=lambda *a, **k: Mock(stdout=answer[0])):
            self.source.write_text('# hand-written\n')
            answer[0] = 'false\n'
            self.change('custom', 'security-manual')
            text = self.manual.read_text()
            # The choice also binds Debian's own jobs once the desktop is removed.
            self.assertIn('A5OS::Automatic-Security-Updates "false";', text)
            self.assertIn('APT::Periodic::Unattended-Upgrade "0";', text)
            # An administrator's later file wins, and the switch must not pretend.
            with self.assertRaisesRegex(ValueError, 'Another APT configuration file'):
                self.change('custom', 'security-automatic')
            answer[0] = 'true\n'
            self.change('custom', 'security-automatic')
            self.assertFalse(self.manual.exists())
            with self.assertRaises(ValueError):
                self.change('stable', 'security-manual')
            answer[0] = ''  # No policy file, so nothing would limit the tool.
            self.assertFalse(self.client['security_automatic']())

    def test_removal_hands_over_to_debian(self):
        main = self.client['main']
        with patch('os.geteuid', return_value=0), \
                patch('platform.freedesktop_os_release', return_value={'ID': 'a5os', 'VERSION_CODENAME': 'forky'}):
            main(['configure'])
            self.assertEqual(self.periodic.read_text(), Path(HELPER).with_name('periodic.conf').read_text())
            self.manual.write_text('// choice\n')
            main(['upgrade'])
            main(['remove'])
            self.assertFalse(self.periodic.is_symlink())
            self.assertTrue(self.manual.exists())
            self.assertFalse((self.state / 'checks.json').exists())
            # Never replace or remove an administrator's file of the same name.
            self.periodic.write_text('// local\n')
            main(['configure'])
            main(['remove'])
            self.assertEqual(self.periodic.read_text(), '// local\n')

    def test_scoped_template_is_exact_cli_output_with_known_publisher(self):
        text = self.official('stable')
        armor = text.split('Signed-By:\n')[1].replace(' .\n', '\n')
        key = self.state
        key.write_text('\n'.join(line.strip() for line in armor.splitlines()) + '\n')
        for channel in ('stable', 'testing'):
            generated = subprocess.check_output(
                ['./a5os', 'channel', channel, 'https://apt.a5os.dev/debian',
                 '--key', str(key), '--fingerprint', FINGERPRINT], text=True)
            self.assertEqual(self.official(channel), generated)

    @patch('subprocess.run')
    def test_offline_default_and_persistent_opt_out(self, run):
        self.configure(True, False)
        self.assertEqual(self.status(), 'stable')
        self.assertEqual(self.source.stat().st_mode & 0o777, 0o644)
        self.change('stable', 'off')
        self.configure(False, False)
        self.configure(True, False)
        self.notify()
        self.daily()
        self.assertEqual(self.status(), 'off')
        self.send.assert_not_called()
        self.assertEqual(self.ours(run), [])

    @patch('subprocess.run')
    def test_skip_at_install_and_upgrade(self, run):
        self.configure(True, True)
        self.configure(False, False)
        self.assertEqual(self.status(), 'off')
        self.notify()
        self.send.assert_not_called()
        run.assert_not_called()

    @patch('subprocess.run')
    def test_offer_once_without_silent_enrollment(self, run):
        self.configure(False, False)
        self.configure(False, False)
        self.assertEqual(self.status(), 'offer')
        self.notify()
        self.notify()
        self.send.assert_called_once()
        run.assert_not_called()
        self.change('offer', 'stable')
        run.assert_called_once()
        self.assertEqual(self.status(), 'stable')
        self.assertFalse((self.state / 'offer').exists())
        self.remove()
        self.assertFalse(self.source.exists())

    @patch('subprocess.run')
    def test_never_accept_the_ubuntu_line(self, run):
        # Same publisher, key and address. Only the suite tells the lines apart.
        for channel in ('stable', 'testing'):
            for automatic in (False, True):
                ubuntu = self.official(channel, automatic).replace('forky-', 'stonking-')
                self.assertIn(f'Suites: stonking-{channel}\n', ubuntu)
                self.source.write_text(ubuntu)
                self.configure(True, False)
                self.assertEqual(self.status(), 'custom')
                self.daily()
                for choice in ('stable', 'testing', 'automatic', 'manual', 'off'):
                    with self.assertRaises(ValueError):
                        self.change('custom', choice)
                self.remove()
                self.assertEqual(self.source.read_text(), ubuntu)
                # Nor does a second file next to a managed Debian source count.
                self.source.with_name('ubuntu.sources').write_text(ubuntu)
                self.source.write_text(self.official(channel, automatic))
                self.assertEqual(self.status(), 'custom')
                self.source.with_name('ubuntu.sources').unlink()
        self.assertNotIn('stonking', Path(HELPER).read_text())
        self.assertEqual(self.ours(run), [])

    @patch('subprocess.run')
    def test_preserve_cli_subscription_and_deleted_source(self, run):
        self.source.write_text(self.official('testing'))
        self.configure(True, False)
        self.remove()
        self.assertEqual(self.status(), 'testing')
        self.configure(False, False)
        self.source.unlink()
        self.configure(False, False)
        self.assertEqual(self.status(), 'off')
        run.assert_not_called()

    @patch('subprocess.run')
    def test_leave_custom_sources_alone(self, run):
        original = self.official('stable')
        for custom in ['# hand-written', original.replace('mDME', 'XXXX'),
                       original.replace('main', 'extra'), original + 'Enabled: no\n',
                       original.replace('a5os-lumen ', ''), original.replace('apt.a5os.dev', 'example.org')]:
            self.source.write_text(custom)
            self.configure(True, False)
            self.assertEqual(self.status(), 'custom')
            self.daily()
            self.notify()
            for choice in ['off', 'stable', 'automatic']:
                with self.assertRaises(ValueError):
                    self.change('custom', choice)
            self.remove()
            self.assertEqual(self.source.read_text(), custom)
        self.source.unlink()
        self.source.symlink_to('absent')
        self.configure(True, False)
        self.assertTrue(self.source.is_symlink())
        self.remove()
        self.source.unlink()
        self.source.with_name('another.sources').write_text(original)
        self.configure(True, False)
        self.assertFalse(self.source.exists())
        self.send.assert_not_called()
        self.assertEqual(self.ours(run), [])

    @patch('subprocess.run')
    def test_validation_failure_and_concurrent_changes(self, run):
        self.configure(True, False)
        run.side_effect = subprocess.CalledProcessError(100, 'apt-get')
        with self.assertRaises(subprocess.CalledProcessError):
            self.change('stable', 'testing')
        self.assertEqual(self.status(), 'stable')
        with self.assertRaises(ValueError):
            self.change('testing', 'off')
        run.side_effect = lambda *a, **k: self.source.write_text('# administrator change')
        with self.assertRaises(ValueError):
            self.change('stable', 'testing')
        self.assertEqual(self.source.read_text(), '# administrator change')

    @patch('subprocess.run')
    def test_scoped_daily_and_reset_consent_on_switch(self, run):
        self.configure(True, False)
        self.daily()
        self.assertEqual([command[-1] for command in self.ours(run)], ['update'])
        self.change('stable', 'automatic')
        self.configure(False, False)
        self.assertEqual(self.status(), 'stable-auto')
        self.daily()
        cmd = self.ours(run)[-1]
        self.assertEqual(cmd[-1], 'upgrade')
        for option in ('--no-remove', 'APT::Get::Upgrade-Allow-New=false',
                       f'Dir::Etc::sourcelist={self.source}', 'Dir::Etc::sourceparts=-'):
            self.assertIn(option, cmd)
        self.change('stable-auto', 'testing')
        self.assertEqual(self.status(), 'testing')
        self.change('testing', 'automatic')
        self.change('testing-auto', 'manual')
        self.assertEqual(self.status(), 'testing')

    def test_kept_back_packages_reach_the_status_and_the_notification(self):
        installed = 'installed a5os-desktop 1\ninstalled a5os-greeter 1\n'
        kept = ['a5os-desktop=2', 'a5os-greeter=2']

        def run(command, **options):
            if 'Eflag' in command[2]:
                return Mock(stdout='installed ok\n')
            return Mock(stdout=installed if command[0].endswith('dpkg-query') else '')

        with patch('subprocess.run', side_effect=run):
            self.configure(True, False)
            self.change('stable', 'automatic')
            self.daily()
            self.assertEqual(self.client['kept_back'](), [])
            self.available.return_value = kept
            self.daily()
            self.assertEqual(self.client['kept_back'](), kept)
            with patch('builtins.print') as output:
                self.client['main'](['status'])
            self.assertEqual([call.args for call in output.call_args_list],
                             [('stable-auto',), ('kept-back', 'a5os-desktop', 'a5os-greeter'), ('security', 'manual')])
            self.notify()
            self.notify()
            self.send.assert_called_once()
            title, body = self.send.call_args.args
            self.assertIn('need your review', title)
            self.assertIn('a5os-desktop, a5os-greeter', body)
            # A manual installation clears it without waiting for the next run.
            installed = 'installed a5os-desktop 2\ninstalled a5os-greeter 2\n'
            self.available.return_value = []
            self.assertEqual(self.client['kept_back'](), [])
            self.notify()
            self.send.assert_called_once()
            # Changing the preference forgets it.
            installed = 'installed a5os-desktop 1\ninstalled a5os-greeter 1\n'
            self.assertEqual(self.client['kept_back'](), kept)
            self.change('stable-auto', 'manual')
            self.assertFalse((self.state / 'kept-back').exists())

    @patch('gi.repository.Gio.bus_get_sync')
    def test_notification_activates_settings_updates(self, bus):
        runpy.run_path(HELPER)['send']('Updates', 'Review updates')
        call = bus.return_value.call_sync.call_args.args
        self.assertEqual(call[0], 'org.gtk.Notifications')
        self.assertEqual(call[3], 'AddNotification')
        app, key, fields = call[4].unpack()
        self.assertEqual((app, key), ('org.a5os.Settings', 'updates'))
        self.assertEqual(fields['default-action'], 'app.updates')

    def test_per_account_notifications_deduplicate_and_retry(self):
        self.configure(True, False)
        self.notify()
        self.send.assert_not_called()
        self.available.return_value = ['a5os-lumen=1']
        self.send.side_effect = RuntimeError('No session')
        with self.assertRaises(RuntimeError):
            self.notify()
        self.send.side_effect = None
        self.send.reset_mock()
        self.notify()
        self.notify()
        self.send.assert_called_once()
        self.available.return_value = ['a5os-lumen=2']
        self.notify()
        self.assertEqual(self.send.call_count, 2)
        self.available.return_value = []
        self.notify()
        self.assertFalse((self.user / 'a5os/update-versions').exists())


if __name__ == '__main__':
    unittest.main()
