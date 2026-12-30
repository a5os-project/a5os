"""Exercise CEF theme matching without redistributing application resources."""
from hashlib import sha256
from io import BytesIO
import os
from pathlib import Path
import runpy
import struct
import tempfile
import unittest
from unittest.mock import patch

from PIL import Image

ROOT = Path(__file__).resolve().parents[1]
frames = runpy.run_path(str(ROOT / 'packages/a5os-desktop/usr/share/a5os/frames.py'))
APP = 'org.example.Music'


def pack():
    images = []
    for i in range(47):
        stream = BytesIO()
        Image.new('RGB', (64, 128) if i in (11, 12) else (26, 18), 'blue').save(stream, 'PNG')
        images.append(stream.getvalue())
    resources = [b'before', *images, b'after']
    header = struct.pack('<IIHH', 5, 1, len(resources), 1)
    offset = len(header) + 6 * (len(resources) + 1) + 4
    for i, data in enumerate([*resources, b'']):
        header += struct.pack('<HI', 100 + i, offset)
        offset += len(data)
    return header + struct.pack('<HH', 200, 1) + b''.join(resources), sha256(b''.join(images)).hexdigest()


class Frames(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        env = patch.dict(os.environ, XDG_DATA_HOME=str(self.root), WAYLAND_DISPLAY='private')
        env.start()
        self.addCleanup(env.stop)
        self.data, self.digest = pack()
        system = patch.dict(frames['installations'].__globals__, SYSTEM=self.root / 'system')
        system.start()
        self.addCleanup(system.stop)
        self.runtime = self.root / 'session'
        self.active = self.root / 'flatpak/app' / APP / 'stable/commit'
        self.files = self.active / 'files'
        self.folder = self.files / 'extra/share/music'
        self.folder.mkdir(parents=True)
        (self.folder / 'libcef.so').touch()
        (self.folder / 'music').write_bytes(b'program')
        (self.folder / 'music').chmod(0o755)
        for scale in (100, 200):
            (self.folder / f'chrome_{scale}_percent.pak').write_bytes(self.data)
        (self.active.parents[1] / 'current').symlink_to('stable')
        (self.active.parent / 'active').symlink_to('commit')

    def test_resources(self):
        for bad in (b'', self.data, self.data[:-1], self.data[:14] + b'xxxx' + self.data[18:]):
            self.assertIsNone(frames['style'](bad, 100))
        with patch.dict(frames['FRAMES'], {100: self.digest}):
            output = frames['style'](self.data, 100)
        self.assertTrue(output.endswith(b'after'))
        self.assertEqual(self.data[:18], output[:18])
        self.assertEqual(self.data[312:322], output[312:322])  # alias and first resource
        pos = struct.unpack_from('<I', output, 14 + 12*6)[0]
        self.assertEqual(Image.open(BytesIO(output[pos:])).getpixel((0, 0)), (36, 36, 46))

    def test_launch(self):
        args = ['--file-forwarding', APP, '@@u', 'music:track:5', '@@']
        with patch.object(os, 'execv') as execute:
            frames['launch'](APP, args, self.runtime)
            self.assertEqual(execute.call_args.args[1], ['/usr/bin/flatpak', 'run', *args])
            with patch.dict(frames['FRAMES'], {100: self.digest, 200: self.digest}):
                frames['launch'](APP, args, self.runtime)
            command = execute.call_args.args[1]
            self.assertEqual(command[3:], args)
            view = Path(command[2].removeprefix('--app-path=')) / 'extra/share/music'
            self.assertEqual((view / 'music').read_bytes(), b'program')
            self.assertEqual(str((view / 'libcef.so').readlink()), '/run/parent/app/extra/share/music/libcef.so')
            self.assertEqual((self.folder / 'chrome_100_percent.pak').read_bytes(), self.data)
            (self.active.parent / 'active').unlink()
            frames['launch'](APP, args, self.runtime)
            self.assertEqual(execute.call_args.args[1], ['/usr/bin/flatpak', 'run', *args])

    def test_native_bar_is_limited_to_the_reviewed_wayland_client(self):
        app = 'com.spotify.Client'
        args = ['--branch=stable', '--arch=x86_64', '--command=spotify',
                '--file-forwarding', app, '@@u', 'spotify:track:5', '@@']
        library = self.root / 'spotify-bar.so'
        module = frames['launch'].__globals__
        with (patch.dict(module, SPOTIFY_BAR=library, SPOTIFY_BUILD='commit'),
              patch.dict(module, deployment=lambda name: self.active),
              patch.object(os, 'execv') as execute):
            def command():
                frames['launch'](app, args, self.runtime)
                return execute.call_args.args[1]

            original = ['/usr/bin/flatpak', 'run', *args]
            self.assertEqual(command(), original)
            library.write_bytes(b'fixture')
            first = command()
            self.assertEqual(first[3:], ['--env=LD_PRELOAD=/app/a5os-bar.so', *args])
            view = Path(first[2].removeprefix('--app-path='))
            self.assertEqual((view / 'a5os-bar.so').read_bytes(), b'fixture')
            self.assertEqual(str((view / 'extra').readlink()), '/run/parent/app/extra')
            self.assertEqual(command(), first)
            library.write_bytes(b'new')
            self.assertNotEqual(command()[2], first[2])
            with patch.dict(os.environ, WAYLAND_DISPLAY=''):
                self.assertEqual(command(), original)
            with patch.dict(module, SPOTIFY_BUILD='unreviewed'):
                self.assertEqual(command(), original)
            args[2] = '--command=other'
            self.assertEqual(command(), ['/usr/bin/flatpak', 'run', *args])

    def test_refresh_and_removal(self):
        name = APP + '.desktop'
        launcher = self.active / 'export/share/applications' / name
        launcher.parent.mkdir(parents=True)
        original = f'[Desktop Entry]\nExec=/usr/bin/flatpak run --file-forwarding {APP} @@u %U @@\n'
        launcher.write_text(original)
        export = self.root / 'flatpak/exports/share/applications' / name
        export.parent.mkdir(parents=True)
        export.symlink_to(launcher)
        target = self.runtime / 'applications' / name
        for _ in range(2):
            frames['refresh'](self.runtime)
            self.assertIn(f'frames.py run {APP} --file-forwarding {APP} @@u %U @@', target.read_text())
            self.assertEqual(launcher.read_text(), original)
        export.unlink()
        frames['refresh'](self.runtime)
        self.assertFalse(target.exists())


if __name__ == '__main__':
    unittest.main()
