"""Check session, release and console identity against isolated fixtures."""
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

dock = Path(sys.argv.pop(1)).resolve()
usr = dock.parents[2]


class Identity(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)

    def test_login(self):
        package = usr.parents[1] / 'a5os-session'
        entry = (package / 'a5os.desktop').read_text().splitlines()
        for line in ('Name=A5OS', 'Exec=/usr/bin/gnome-session --session=a5os',
                     'DesktopNames=A5OS;GNOME'):
            self.assertIn(line, entry)
        self.assertFalse([line for line in entry if 'GDM' in line])
        self.assertIn('Requires=org.gnome.Shell@a5os.service', (package / '50-a5os.conf').read_text())
        self.assertIn('Name=A5OS', (package / 'a5os.session').read_text())

    def test_search_path(self):
        # Only the A5OS session sees its replacement launchers. Sourcing the
        # hook twice, as nested login shells do, must not repeat them.
        hook = usr.parents[1] / 'a5os-session/zz-a5os-session.sh'
        for desktop, before, after in (
            ('a5os', None, '/usr/share/a5os:/usr/local/share:/usr/share'),
            ('a5os', '/opt/share:/usr/share', '/usr/share/a5os:/opt/share:/usr/share'),
            ('gnome', '/usr/share', '/usr/share'),
            (None, None, ''),
        ):
            env = {'PATH': '/usr/bin:/bin'}
            if desktop:
                env['XDG_SESSION_DESKTOP'] = desktop
            if before:
                env['XDG_DATA_DIRS'] = before
            result = subprocess.check_output(
                ['/bin/sh', '-euc', f'. {hook}; . {hook}; printf %s "${{XDG_DATA_DIRS-}}"'], env=env, text=True)
            self.assertEqual(result, after)

    def test_runtime_launchers(self):
        hook = usr.parents[1] / 'a5os-session/zz-a5os-session.sh'
        env = {'XDG_SESSION_DESKTOP': 'a5os', 'XDG_RUNTIME_DIR': str(self.root)}
        result = subprocess.check_output(
            ['/bin/sh', '-euc', f'. {hook}; . {hook}; printf %s "$XDG_DATA_DIRS"'], env=env, text=True)
        self.assertEqual(result, f'/usr/share/a5os:{self.root}/a5os-frames:/usr/local/share:/usr/share')

    def test_release(self):
        lines = (usr / 'share/a5os/os-release.in').read_text().replace('@VERSION_ID@', '0.19').splitlines()
        release = dict(line.split('=', 1) for line in lines)
        self.assertEqual((release['NAME'], release['ID'], release['ID_LIKE'], release['VERSION_CODENAME']),
                         ('"A5OS"', 'a5os', 'debian', 'forky'))
        self.assertEqual(release['VERSION_ID'], '"0.19"')
        self.assertTrue((usr / f"share/icons/hicolor/scalable/apps/{release['LOGO']}.svg").is_file())

    def test_console(self):
        # Run the generator against a fixture tree, including administrator overrides.
        generator = (usr / 'lib/systemd/system-generators/a5os-issue').read_text()
        for directory in ('/etc/', '/run/', '/usr/'):
            generator = generator.replace(directory, str(self.root) + directory)
        out = self.root / 'generated'
        service = self.root / 'usr/lib/systemd/system/getty@.service'
        service.parent.mkdir(parents=True)
        service.write_text(f'ExecStart=-{self.root}/usr/sbin/agetty --noreset --noclear - '
                           '${TERM}\n')
        issue = self.root / 'etc/issue'
        issue.parent.mkdir()
        issue.write_text('Company login policy\n')
        subprocess.run(['/bin/sh', '-c', generator, 'generator', out], check=True)
        self.assertFalse(out.exists())
        for stock in ('Debian GNU/Linux forky/sid', 'Debian GNU/Linux 14'):
            issue.write_text(stock + ' \\n \\l\nAuthorized use only\n')
            subprocess.run(['/bin/sh', '-c', generator, 'generator', out], check=True)
            self.assertFalse(out.exists())
            issue.write_text(stock + ' \\n \\l\n\n')
            subprocess.run(['/bin/sh', '-c', generator, 'generator', out], check=True)
            self.assertTrue(out.exists())
            if '14' not in stock:
                shutil.rmtree(out)
        dropin = (out / 'getty@.service.d/05-a5os-issue.conf').read_text()
        self.assertIn(f'--issue-file {self.root}/usr/share/a5os/issue:', dropin)
        self.assertIn('/etc/issue.d:', dropin)
        self.assertIn(' - ${TERM}', dropin)
        self.assertTrue((usr / 'share/a5os/issue').read_text().startswith('A5OS Horizon '))
        service.write_text('ExecStart=/custom\n')
        subprocess.run(['/bin/sh', '-c', generator, 'generator', self.root / 'custom'], check=True)
        self.assertFalse((self.root / 'custom').exists())


if __name__ == '__main__':
    unittest.main()
