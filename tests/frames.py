"""Exercise CEF theme matching without redistributing application resources."""
from hashlib import sha256
from io import BytesIO
import os
from pathlib import Path
import runpy
import shutil
import struct
import subprocess
import sys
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
        self.active = self.root / 'flatpak/app' / APP / 'x86_64/stable/commit'
        self.files = self.active / 'files'
        self.folder = self.files / 'extra/share/music'
        self.folder.mkdir(parents=True)
        (self.active / 'metadata').write_text(f'[Application]\nname={APP}\ncommand=music\n')
        (self.folder / 'libcef.so').touch()
        (self.folder / 'music').write_bytes(b'program')
        (self.folder / 'music').chmod(0o755)
        for scale in (100, 200):
            (self.folder / f'chrome_{scale}_percent.pak').write_bytes(self.data)
        (self.active.parents[2] / 'current').symlink_to('x86_64/stable')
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

    def test_fallback_keeps_the_requested_flatpak_deployment(self):
        # A cached launcher can outlive a change of branch or default command.
        with (patch.dict(frames['FRAMES'], {100: self.digest, 200: self.digest}),
              patch.object(os, 'execv') as execute):
            frames['launch'](APP, ['--branch=stable', APP], self.runtime)
            self.assertTrue(execute.call_args.args[1][2].startswith('--app-path='))
            for option in ('--branch=beta', '--arch=i386', '--command=other', '--user'):
                with self.subTest(option=option):
                    args = [option, APP, '--branch=stable']
                    frames['launch'](APP, args, self.runtime)
                    self.assertEqual(execute.call_args.args[1], ['/usr/bin/flatpak', 'run', *args])

    @unittest.skipUnless(os.uname().machine == 'x86_64', 'amd64 adapter')
    def test_runtime_api(self):
        src = ROOT / 'desktop/frames'
        bar = self.root / 'cef-bar.so'
        subprocess.run([sys.executable, '-I', src / 'build.py', bar], check=True)
        cc = ['cc', '-Wall', '-Werror', '-I', src, ROOT / 'tests/frames-api.c']
        api = frames['CEF_API'].decode()
        for missing in (False, True):
            flags = ['-DMISSING'] if missing else []
            subprocess.run([*cc, *flags, '-shared', '-fPIC', '-o', 'libcef.so'], cwd=self.root, check=True)
            subprocess.run([*cc, '-DCLIENT', '-L.', '-lcef', '-o', 'client'], cwd=self.root, check=True)
            env = dict(LD_LIBRARY_PATH=str(self.root), LD_PRELOAD=str(bar), LD_BIND_NOW='1')
            for case in ({'API': api}, {'API': 'changed'}, {}, {'API': api, 'SMALL': '1'},
                         {'API': api, 'OTHER_VERSION': '1'}):
                with self.subTest(missing=missing, case=case):
                    if not missing and case == {'API': api}:
                        case['ACCEPT'] = '1'
                    subprocess.run(['./client'], cwd=self.root, env=env | case, check=True)

    def test_flatpak_updates(self):
        library = self.root / 'cef-bar.so'
        library.write_bytes(b'controls')
        module = frames['launch'].__globals__
        args = ['--branch=stable', '--command=music', APP]
        api = frames['CEF_API'] + b'\0'
        with (patch.dict(module, BAR=library, FRAMES={100: self.digest, 200: self.digest}),
              patch.object(os, 'execv') as execute):
            for i, engine in enumerate((b'original' + api, b'new' + api, b'changed', b'back' + api)):
                active = self.active.parent / f'update-{i}'
                shutil.copytree(self.active, active)
                (active / 'files/extra/share/music/libcef.so').write_bytes(engine)
                link = self.active.parent / 'active'
                link.unlink()
                link.symlink_to(active.name)
                frames['launch'](APP, args, self.runtime)
                command = execute.call_args.args[1]
                self.assertIn(active.name, command[2])
                self.assertEqual('--env=LD_PRELOAD=/app/a5os-bar.so' in command, api in engine)
                self.assertEqual(command[-len(args):], args)

    def test_native_bar_matches_the_engine_across_apps(self):
        library = self.root / 'cef-bar.so'
        library.write_bytes(b'controls')
        module = frames['launch'].__globals__
        engine = self.folder / 'libcef.so'
        engine.write_bytes(b'updated build' + frames['CEF_API'] + b'\0')
        with (patch.dict(module, BAR=library, FRAMES={100: self.digest, 200: self.digest}),
              patch.object(os, 'execv') as execute):
            for app in (APP, 'org.example.Notes', 'com.spotify.Client'):
                with self.subTest(app=app):
                    active = self.active.parents[3] / app / 'x86_64/stable/commit'
                    if app != APP:
                        active.parent.mkdir(parents=True)
                        shutil.copytree(self.active, active)
                        (active.parents[2] / 'current').symlink_to('x86_64/stable')
                        (active.parent / 'active').symlink_to('commit')
                    (active / 'metadata').write_text(f'[Application]\nname={app}\ncommand=music\n')
                    args = ['--branch=stable', '--arch=x86_64', '--command=music',
                            '--file-forwarding', app, '@@u', 'music:track:5', '@@']

                    def launch():
                        frames['launch'](app, args, self.runtime)
                        return execute.call_args.args[1]

                    first = launch()
                    self.assertEqual(first[3:], ['--env=LD_PRELOAD=/app/a5os-bar.so', *args])
                    view = Path(first[2].removeprefix('--app-path='))
                    self.assertEqual((view / 'a5os-bar.so').read_bytes(), b'controls')
                    self.assertEqual(str((view / 'extra').readlink()), '/run/parent/app/extra')
                    with patch.object(module['mmap'], 'mmap', side_effect=AssertionError):
                        self.assertEqual(launch(), first)
                    with patch.dict(os.environ, WAYLAND_DISPLAY=''):
                        self.assertEqual(launch(), ['/usr/bin/flatpak', 'run', *args])
                    args[2] = '--command=other'
                    self.assertNotIn('--env=LD_PRELOAD=/app/a5os-bar.so', launch())

    def test_unknown_engine_and_custom_artwork(self):
        library = self.root / 'cef-bar.so'
        library.write_bytes(b'controls')
        module = frames['launch'].__globals__
        args = ['--branch=stable', '--command=music', APP]
        with (patch.dict(module, BAR=library, FRAMES={100: self.digest, 200: self.digest}),
              patch.object(os, 'execv') as execute):
            (self.folder / 'libcef.so').write_bytes(b'other!')
            frames['launch'](APP, args, self.runtime)
            self.assertTrue(execute.call_args.args[1][2].startswith('--app-path='))
            self.assertEqual(execute.call_args.args[1][3:], args)
            (self.folder / 'libcef.so').write_bytes(frames['CEF_API'] + b'\0')
            (self.folder / 'chrome_200_percent.pak').write_bytes(b'custom')
            frames['launch'](APP, args, self.root / 'next-session')
            self.assertEqual(execute.call_args.args[1], ['/usr/bin/flatpak', 'run', *args])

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
