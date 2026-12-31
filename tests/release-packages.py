"""Check release payloads without an archive key or installed packages."""
import hashlib
from pathlib import Path
import re
import runpy
import subprocess
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import apt_pkg

release = runpy.run_path('release.py')
subscription = runpy.run_path('packages/apt-source.py')
package_digest = release['package_digest']
apt_pkg.init_system()


def cli(*args):
    return subprocess.check_output(['./a5os', *args], text=True).strip()


class Subscription(unittest.TestCase):
    source = (b'# Managed by A5OS\nTypes: deb\nURIs: https://apt.a5os.dev\n'
              b'Suites: forky-stable\nComponents: main\nArchitectures: amd64\nInclude: %s\n'
              b'Signed-By:\n -----BEGIN PGP PUBLIC KEY BLOCK-----\n .\n YWJj\n =AAAA\n'
              b' -----END PGP PUBLIC KEY BLOCK-----\n')
    current = ' '.join((*release['PACKAGES'], *release['DRIVER'])).encode()
    old = subscription['BUILD_3']

    def test_nvidia_tools_migration(self):
        # The exact filter distributed with Build 3.1 must still migrate.
        self.assertEqual(hashlib.sha256(self.old).hexdigest(),
                         'a51e977e2d2c9fd86ac45f16a4178317e954cfd272d047ad6622fc3fabd72baf')
        for package in ('nvidia-driver-cuda', 'nvidia-settings', 'libxnvctrl0'):
            self.assertNotIn(package.encode(), self.old.split())
            self.assertIn(package, release['DRIVER'])
            self.assertEqual(release['DRIVER'][package][2], release['DRIVER']['nvidia-driver'][2])
        self.assertNotIn('nvidia-smi', release['DRIVER'])  # Transitional package without an executable.

    def test_preview_before_and_after_subscription_migration(self):
        preview = release['updates']
        installed = b'a5os-desktop installed\na5os-lumen installed\n'
        with patch.dict(preview.__globals__, check_target=lambda: None, output=lambda *args: installed), \
                patch('subprocess.run') as run, patch('runpy.run_path', return_value=subscription), \
                patch.dict(subscription, pending=lambda path: path == subscription['SOURCE']):
            preview()
            run.assert_called_with(['apt-get', '-s', '--no-remove', '--only-upgrade', 'install',
                                    'a5os-lumen'], check=True)
            subscription['pending'] = lambda path: None
            preview()
            run.assert_called_with(['apt-get', '-s', '--no-remove', '--only-upgrade', 'install',
                                    'a5os-desktop', 'a5os-lumen'], check=True)

    def test_scoped_upgrade(self):
        self.assertEqual(subscription['CURRENT'], self.current)
        automatic = self.source.replace(b'Signed-By:', b'X-A5OS-Automatic: yes\nSigned-By:')
        for source in (self.source, automatic):
            for suite in (b'stable', b'testing'):
                data = source.replace(b'stable', suite)
                self.assertEqual(subscription['replacement'](data % self.old), data % self.current)
            self.assertIsNone(subscription['replacement'](source % self.current))

    def test_certificate_renewal(self):
        # Expire an invented certificate the way a real renewal will.
        old = self.source.partition(b'Signed-By:\n')[2]
        automatic = self.source.replace(b'Signed-By:', b'X-A5OS-Automatic: yes\nSigned-By:')
        new = subscription['CERTIFICATE']
        known = patch.dict(subscription['replacement'].__globals__,
                           RETIRED_CERTIFICATES=(hashlib.sha256(old).hexdigest(),))
        for source in (self.source, automatic):
            self.assertIsNone(subscription['replacement'](source % self.current))
            with known:
                # With the current list, the previous one and a locally shortened one.
                for packages, expected in ((self.current, self.current), (self.old, self.current),
                                           (b'a5os-lumen', b'a5os-lumen')):
                    updated = subscription['replacement'](source % packages)
                    self.assertEqual(updated, (source % expected).replace(old, new))
                    self.assertIsNone(subscription['replacement'](updated))
                # Another key, or our old one with a changed byte, is someone else's decision.
                for other in (old.replace(b'YWJj', b'YWJk'), old.replace(b' .\n', b' .\n YWJj\n')):
                    self.assertIsNone(subscription['replacement'](source.replace(old, other) % self.current))

    def test_packaged_certificate(self):
        source = Path('packages/a5os-desktop/usr/share/a5os/stable.sources').read_bytes()
        self.assertEqual(source.partition(b'Signed-By:\n')[2], subscription['CERTIFICATE'])
        self.assertEqual(subscription['MANAGED'].fullmatch(source)[2], subscription['CERTIFICATE'])
        self.assertNotIn(hashlib.sha256(subscription['CERTIFICATE']).hexdigest(), subscription['RETIRED_CERTIFICATES'])

    def test_lines_never_match_each_other(self):
        # Copied from the Ubuntu line's packages/apt-source.py at 0.18.0+ubuntu26.10.2.6.
        ubuntu = re.compile(
            rb'# Managed by A5OS\nTypes: deb\n'
            rb'URIs: (?:https://[A-Za-z0-9._~-]|file:///)[A-Za-z0-9._~:/+%\-]*\n'
            rb'Suites: stonking-(?:stable|testing)\nComponents: main\nArchitectures: amd64\n'
            rb'Include: ([a-z0-9 -]+)\nSigned-By:\n'
            rb' -----BEGIN PGP PUBLIC KEY BLOCK-----\n \.\n(?: [A-Za-z0-9+/=]+\n)+'
            rb' -----END PGP PUBLIC KEY BLOCK-----\n')
        for suite in (b'stable', b'testing'):
            debian = self.source.replace(b'stable', suite) % b'a5os-desktop a5os-lumen ghostty'
            other = debian.replace(b'forky-', b'stonking-')
            self.assertIsNotNone(ubuntu.fullmatch(other))
            self.assertIsNone(ubuntu.fullmatch(debian))
            self.assertIsNotNone(subscription['MANAGED'].fullmatch(debian))
            self.assertIsNone(subscription['MANAGED'].fullmatch(other))
            self.assertIsNone(subscription['replacement'](other))

    def test_preserve_local_choices(self):
        original = self.source % self.old
        for edited in (b'', original * 2, original + b'Enabled: no\n',
                       original.replace(b'# Managed by A5OS\n', b''),
                       original.replace(b'forky-stable', b'custom'),
                       original.replace(b'amd64', b'arm64'),
                       original.replace(b'https:', b'http:'),
                       original.replace(b'Signed-By:', b'Trusted: yes\nSigned-By:'),
                       original.replace(b' a5os-lumen ', b' '),
                       original.replace(self.old, b'a5os-*'),
                       original.replace(self.old, self.current + b' a5os-future')):
            self.assertIsNone(subscription['replacement'](edited))

    def test_preserve_source_on_failure(self):
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / 'a5os.sources'
            migrate = subscription['migrate']
            self.assertFalse(migrate(path))
            self.assertFalse(path.exists())
            path.write_bytes(self.source % self.old)
            link = path.with_suffix('.link')
            link.symlink_to(path)
            self.assertFalse(migrate(link))
            self.assertTrue(link.is_symlink())
            link.unlink()
            change = path.lstat(), self.source % self.current
            with patch.dict(migrate.__globals__, pending=lambda _: change):
                with patch.object(Path, 'replace', side_effect=OSError), self.assertRaises(OSError):
                    migrate(path)
                self.assertEqual(path.read_bytes(), self.source % self.old)
                path.rename(link)
                path.write_bytes(b'Enabled: no\n')
                self.assertFalse(migrate(path))
                self.assertEqual(path.read_bytes(), b'Enabled: no\n')
            self.assertEqual(set(Path(tmp).iterdir()), {path, link})


class ReleaseNames(unittest.TestCase):
    def test_public_build(self):
        public = release['public_version']
        self.assertEqual(public('0.19.0+debian14.5.1'), '0.19.0-5.1')
        self.assertEqual(public('0.19.0~rc1+debian14.2'), '0.19.0-rc1-2')
        for other in ('0.18.0+ubuntu26.10.2.6', '0.19.0+ubuntu26.10.1', '0.19.0+debian15.1', '0.19.0'):
            with self.subTest(other=other), self.assertRaises(ValueError):
                public(other)
        value = Path('VERSION').read_text().strip()
        self.assertEqual(cli('version'), value)
        self.assertEqual(cli('version', '--public'), public(value))
        stem = f'a5os-horizon-{public(value)}'
        self.assertEqual(cli('filename', 'source'), f'{stem}.tar.gz')
        self.assertEqual(cli('filename', 'iso'), f"{stem}-{release['ARCH']}.iso")
        packages = cli('filename').splitlines()
        self.assertEqual(len(set(packages)), 13 if release['DRIVER'] else 12)
        self.assertFalse(any('ubuntu' in name.lower() for name in packages))
        self.assertIn(f'a5os-desktop_{public(value)}_all.deb', packages)
        self.assertEqual(release['package_filename']('xdg-desktop-portal-gnome', '51.0-2+a5os1', 'amd64'),
                         'xdg-desktop-portal-gnome_51.0-2+a5os1_amd64.deb')

    def test_repacks_come_from_debian(self):
        check = release['upstream_version']
        for name, path in release['UPSTREAM'].items():
            with self.subTest(name=name):
                check(path.read_text().strip())
        for value in ('51.0-0ubuntu1+a5os1', '51.0-2', '51.0-2+a5os1\n', ''):
            with self.subTest(value=value), self.assertRaises(ValueError):
                check(value)

    def test_index_is_exact(self):
        value = '0.19.0+debian14.5.1'
        check = release['check_index']
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            entries = []
            driver = release['driver_files']()
            packages = [(name, revision, release['PACKAGES'][name],
                         f"pool/0.19.0-5.1/{release['package_filename'](name, revision, release['PACKAGES'][name])}")
                        for name, revision in release['package_versions'](value).items()]
            packages += [(name, revision, arch, f"pool/nvidia/{driver['nvidia-driver'][1]}/"
                          + release['original_filename'](name, revision, arch))
                         for name, (_, revision, arch) in driver.items()]
            for name, revision, arch, path in packages:
                file = root / path
                file.parent.mkdir(parents=True, exist_ok=True)
                file.write_bytes(name.encode())
                sha, size = package_digest(file)
                entries.append(f'Package: {name}\nVersion: {revision}\nArchitecture: {arch}\n'
                               f'Filename: {path}\nSHA256: {sha}\nSize: {size}')

            def index(*lines):
                return '\n\n'.join(lines).encode()

            check(root, value, index(*entries))
            # A point update reuses the complete signed index except for the
            # application paragraph. Never mix desktop or driver revisions.
            new = value + '.1'
            app = next(i for i, entry in enumerate(entries) if entry.startswith('Package: a5os-apps\n'))
            fresh = entries.copy()
            fresh[app] = entries[app].replace(value, new).replace('-5.1', '-5.1.1')
            path = root / apt_pkg.TagSection(fresh[app] + '\n')['Filename']
            path.parent.mkdir()
            path.write_bytes(b'a5os-apps')
            check(root, new, index(*fresh))
            for invalid in [entries, fresh[:app] + fresh[app + 1:],
                            [e.replace(value, new) if e.startswith('Package: a5os-lumen\n') else e for e in fresh],
                            [e.replace('pool/0.19.0-5.1.1/', 'pool/0.19.0-5.1/') for e in fresh]]:
                with self.assertRaises(ValueError):
                    check(root, new, index(*invalid))
            for invalid in [value, value + '.0', value + '.2.1', '0.19.0+debian14.6']:
                with self.assertRaises(ValueError):
                    release['point_revision'](value, invalid)
            first, rest = entries[0], entries[1:]
            portal = next(e for e in entries if 'Package: xdg-desktop-portal-gnome' in e)
            for lines, message in [
                    (rest, 'Missing package'), ([*entries, first], 'Unexpected package index entry'),
                    ([first.replace('pool/', 'pool/../pool/'), *rest], 'Unexpected package path'),
                    ([first.replace(value, '0.18.0+ubuntu26.10.2'), *rest], 'Unexpected package index entry'),
                    ([e.replace('51.0-2+a5os1', '51.0-0ubuntu1+a5os1') if e == portal else e for e in entries],
                     'built by A5OS for Debian'),
                    ([e for e in entries if 'Package: nvidia-kernel-open-dkms' not in e], 'must have the same version'),
                    ([e.replace('/nvidia/620', '/nvidia/619') for e in entries], 'Unexpected driver path')]:
                with self.subTest(message=message), self.assertRaisesRegex(ValueError, message):
                    if message == 'Unexpected driver path':
                        (root / 'pool/nvidia').joinpath(driver['nvidia-driver'][1].replace('620', '619', 1)).symlink_to(
                            driver['nvidia-driver'][1])
                    check(root, value, index(*lines))


class Driver(unittest.TestCase):
    """Stand-ins for NVIDIA's files. Nothing here comes from NVIDIA."""

    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.sources = runpy.run_path('packages/sources.py')
        self.release = self.sources['release']
        (self.root / 'VERSION').write_text('999.10-1+a5os1\n')
        self.pins = {name: self.package(name, '999.10-1') for name in ('nvidia-driver', 'nvidia-kernel-open-dkms')}
        self.pins['libnvidia-egl-gbm1'] = self.package('libnvidia-egl-gbm1', '1:1.1.4-2')
        globals_ = self.release['driver_files'].__globals__
        changes = patch.dict(globals_, NVIDIA=self.root / 'files', NVIDIA_CACHE=self.root,
                             UPSTREAM={**globals_['UPSTREAM'], 'a5os-nvidia': self.root / 'VERSION'})
        changes.start()
        self.addCleanup(changes.stop)
        self.release['NVIDIA_CACHE'] = self.root

    def package(self, name, version):
        tree = self.root / name
        (tree / 'DEBIAN').mkdir(parents=True)
        (tree / 'DEBIAN/control').write_text(f'Package: {name}\nVersion: {version}\nArchitecture: amd64\n'
                                             'Maintainer: Test <test@a5os.invalid>\nDescription: Stand-in\n')
        doc = tree / 'usr/share/doc' / name
        doc.mkdir(parents=True)
        (doc / 'copyright').write_text('Stand-in for the license agreement\n')
        file = self.root / f"{name}_{version.partition(':')[2] or version}_amd64.deb"
        subprocess.run(['dpkg-deb', '-Znone', '--root-owner-group', '--build', tree, file],
                       check=True, stdout=subprocess.DEVNULL)
        return [package_digest(file)[0], name, version, 'amd64', f'https://example.invalid/{file.name}']

    def read(self, *lines):
        lines = lines or self.pins.values()
        (self.root / 'files').write_text('# comment\n' + ''.join(' '.join(line) + '\n' for line in lines))
        driver = {line[1]: list(line) for line in lines}
        with patch.dict(self.release['driver_files'].__globals__, DRIVER=driver):
            return self.release['driver_files']()

    def test_exact_list(self):
        self.assertEqual(self.read()['libnvidia-egl-gbm1'][1:], ('1:1.1.4-2', 'amd64'))
        driver, dkms, library = self.pins.values()
        for lines in ([driver, library], [dkms, library], [driver, dkms, library, library],
                      [driver, dkms, ['0' * 63, *library[1:]]], [driver, dkms, [*library[:4], 'http' + library[4][5:]]],
                      [driver, dkms, [*library[:3], 'i386', library[4]]],
                      [driver, dkms, [*library[:4], 'https://example.invalid/other.deb']],
                      [driver, dkms, [library[0], 'a5os-desktop', *library[2:]]],
                      [driver, [*dkms[:2], '999.9-1', 'amd64', 'https://example.invalid/nvidia-kernel-open-dkms_999.9-1_amd64.deb']]):
            with self.subTest(lines=lines), self.assertRaises(ValueError):
                self.read(*lines)
        (self.root / 'VERSION').write_text('999.9-1+a5os1\n')
        with self.assertRaisesRegex(ValueError, 'must have the same version'):
            self.read()

    def test_agreement_and_module_source(self):
        pins = self.read()
        with patch.dict(self.release, driver_files=lambda: pins):
            self.sources['nvidia'](self.root / 'out')
            driver = self.root / 'out/999.10-1'
            self.assertEqual((driver / 'LICENSE.txt').read_text(), 'Stand-in for the license agreement\n')
            self.assertEqual({path.name for path in driver.iterdir()},
                             {'LICENSE.txt', 'nvidia-kernel-open-dkms_999.10-1_amd64.deb'})
            (self.root / 'nvidia-driver_999.10-1_amd64.deb').write_bytes(b'changed')
            with self.assertRaisesRegex(ValueError, 'does not match its pin'):
                self.sources['nvidia'](self.root / 'again')

    def test_client_list(self):
        # The packaged source and the migration both name the published set.
        names = ' '.join((*release['PACKAGES'], *release['DRIVER']))
        source = Path('packages/a5os-desktop/usr/share/a5os/stable.sources').read_text()
        self.assertIn(f'\nInclude: {names}\n', source)
        self.assertEqual(subscription['CURRENT'].decode(), names)


class PackageDigest(unittest.TestCase):
    def test_hash_size_and_staged_bytes(self):
        with TemporaryDirectory() as tmp:
            source, staged = Path(tmp) / 'source.deb', Path(tmp) / 'stage.deb'
            payload = bytes(range(256)) * 4096
            for data in (b'', payload, payload + b'x'):
                source.write_bytes(data)
                expected = hashlib.sha256(data).hexdigest(), len(data)
                self.assertEqual(package_digest(source, stage=staged), expected)
                self.assertEqual(staged.read_bytes(), data)
                self.assertEqual(package_digest(staged), expected)

    def test_immutable_through_eof(self):
        with TemporaryDirectory() as tmp:
            source, published = Path(tmp) / 'source.deb', Path(tmp) / 'pool.deb'
            staged = Path(tmp) / 'stage.deb'
            data = bytes(range(256)) * 4096
            source.write_bytes(data)
            published.write_bytes(data)
            self.assertEqual(package_digest(source, stage=staged, published=published),
                             package_digest(source))
            self.assertEqual(staged.read_bytes(), data)
            for changed in (data[:-1], data[:-1] + b'x', data + b'x'):
                published.write_bytes(changed)
                with self.assertRaisesRegex(ValueError, 'immutable'):
                    package_digest(source, stage=staged, published=published)
                self.assertEqual(published.read_bytes(), changed)


if __name__ == '__main__':
    unittest.main()
