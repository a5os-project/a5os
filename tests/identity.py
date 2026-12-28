"""Check session and console identity against isolated Ubuntu fixtures."""
import json
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
import unittest
import uuid

dock = Path(sys.argv.pop(1)).resolve()
helper = runpy.run_path(str(dock))
usr = dock.parents[2]


class Identity(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)

    def test_uefi_label_only(self):
        option = runpy.run_path(str(dock.with_name('boot-label.py')))['option']
        partition = uuid.uuid4()
        header = bytes.fromhex('07000000 01000000 6200')
        node = bytes.fromhex('04012a00 01000000 0008000000000000 0098210000000000')
        tail = (node + partition.bytes_le + bytes.fromhex('0202 04043400')
                + ('\\EFI\\ubuntu\\shimx64.efi\0').encode('utf-16-le')
                + bytes.fromhex('7fff0400'))
        stock = header + 'Ubuntu\0'.encode('utf-16-le') + tail
        branded = header + 'A5OS\0'.encode('utf-16-le') + tail
        self.assertEqual(option(stock, partition, 'Ubuntu', 'A5OS'), branded)
        self.assertEqual(option(branded, partition, 'A5OS', 'Ubuntu'), stock)
        self.assertIsNone(option(stock, uuid.uuid4(), 'Ubuntu', 'A5OS'))
        for data in (branded, stock[:-2], stock + b'extra', stock.replace(b's\0h', b'x\0x')):
            self.assertIsNone(option(data, partition, 'Ubuntu', 'A5OS'))

    def test_extensions(self):
        mode = self.root / 'ubuntu.json'
        mode.write_text(json.dumps({'enabledExtensions': [
            'web-search-provider@ubuntu.com', 'ubuntu-dock@ubuntu.com',
            'dash-to-dock@micxgx.gmail.com', 'snapd-search-provider@canonical.com',
            'snapd-prompting@canonical.com', 'dock@a5os', 'custom@local',
            'ding@rastersoft.com', 'tiling-assistant@ubuntu.com']}))
        updated = helper['session'](mode)
        self.assertIn('snapd-prompting@canonical.com', helper['session'](mode, prompting=True)['enabledExtensions'])
        self.assertEqual(updated['enabledExtensions'], [
            'dock@a5os', 'custom@local',
            'screen-capture@a5os', 'terminal@a5os',
            'panel@a5os', 'controls@a5os', 'calendar@a5os',
            'shortcuts@a5os', 'overview@a5os', 'tiling@a5os',
            'switcher@a5os', 'osd@a5os', 'power@a5os', 'system@a5os'])
        mode.write_text(json.dumps(updated))
        self.assertEqual(updated, helper['session'](mode))

    def test_components(self):
        for uuid in (*helper['SHELL_COMPONENTS'], 'lock@a5os'):
            directory = self.root / uuid
            directory.mkdir()
            (directory / 'extension.js').touch()
            (directory / 'metadata.json').write_text(json.dumps({
                'uuid': uuid, 'shell-version': ['51']}))
        helper['verify_components'](self.root)
        panel = self.root / 'panel@a5os'
        for data in ('{}', '{', '{"uuid":"panel@a5os","shell-version":["50"]}'):
            (panel / 'metadata.json').write_text(data)
            with self.assertRaisesRegex(SystemExit, 'panel@a5os'):
                helper['verify_components'](self.root)

    def test_login(self):
        source = self.root / 'ubuntu.desktop'
        command = 'Exec=/usr/bin/gnome-session --session=ubuntu\nDesktopNames=ubuntu;GNOME\n'
        source.write_text('[Desktop Entry]\nName=Ubuntu\nName[da]=Ubuntu\n'
                          'Comment=This session logs you into Ubuntu\n' + command)
        self.assertEqual(helper['login_entry'](source),
                         '[Desktop Entry]\nName=A5OS\nComment=Sign in to A5OS\n' + command)
        source.write_text('[Desktop Entry]\nName=Customized\n' + command)
        self.assertEqual(helper['login_entry'](source), source.read_text())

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
        issue.write_text('Ubuntu 26.10 \\n \\l\n\n')
        subprocess.run(['/bin/sh', '-c', generator, 'generator', out], check=True)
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
