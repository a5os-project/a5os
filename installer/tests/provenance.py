#!/usr/bin/python3 -I
"""Plant one violation at a time and require the provenance check to name it."""
import hashlib
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

IMAGE = Path(__file__).resolve().parents[1] / 'image'
UBUNTU_ELF = b'\x7fELF' + bytes(60) + b'GCC: (Ubuntu 15.2.0-16ubuntu1) 15.2.0\0'


def stanza(name, version, status=None, sha='0' * 64):
    lines = [f'Package: {name}', f'Version: {version}', 'Architecture: all', 'Description: fixture']
    lines.insert(1, f'Status: {status}' if status else f'SHA256: {sha}')
    return '\n'.join(lines) + '\n\n'


class Fixture:
    def __init__(self, base):
        self.root, self.lists, self.out = base / 'root', base / 'lists', base / 'out'
        self.debs = base / 'debs'
        info = self.root / 'var/lib/dpkg/info'
        info.mkdir(parents=True)
        self.lists.mkdir()
        self.debs.mkdir()
        self.status = self.root / 'var/lib/dpkg/status'
        self.index = self.lists / 'example_dists_forky_main_binary-amd64_Packages'
        self.write('usr/share/doc/tool/copyright', b'Free to redistribute\n')
        self.write('usr/lib/python3/tool.py', b'# archive.ubuntu.com in documentation\n')
        # Merged directories and compiled copies, as on a real system.
        (self.root / 'lib').symlink_to('usr/lib')
        self.write('usr/lib/python3/__pycache__/tool.cpython-314.pyc', b'archive.ubuntu.com')
        files = {'usr/share/doc/tool/copyright': 'usr/share/doc/tool/copyright', 'lib/python3/tool.py': 'usr/lib/python3/tool.py'}
        (info / 'tool.list').write_text('/.\n' + ''.join(f'/{name}\n' for name in files))
        (info / 'tool.md5sums').write_text('00000000000000000000000000000000  usr/bin/taken-over\n' + ''.join(
            f'{hashlib.md5((self.root / real).read_bytes()).hexdigest()}  {name}\n' for name, real in files.items()))
        self.status.write_text(stanza('tool', '1.0-1', 'install ok installed'))
        self.index.write_text(stanza('tool', '1.0-1') + stanza('gdm3', '51.2-1') + stanza('gnome-core', '1:51+2')
                              + stanza('gnome-software', '51.1-1') + stanza('nautilus', '51') + stanza('yaru-theme-icon', '26.04') + stanza('initramfs-tools', '0.151'))

    def write(self, name, data):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)

    def install(self, name, version, status='install ok installed'):
        with self.status.open('a') as data:
            data.write(stanza(name, version, status))

    def check(self, *extra, kind='desktop'):
        firmware = self.out.parent / 'firmware'
        firmware.write_text('# comment\ntool\n')
        return subprocess.run(
            [sys.executable, '-I', IMAGE / 'provenance.py', self.root, '--kind', kind, '--lists', self.lists,
             '--debs', self.debs, '--output', self.out, '--foreign', IMAGE.parent / 'foreign-paths',
             '--firmware', firmware, '--exclude', IMAGE / 'desktop.exclude', *extra],
            capture_output=True, text=True)


def cached_package(fixture):
    fixture.write('var/cache/apt/archives/other_1_all.deb', b'not from Debian')


COMMIT = '5e/' + 'a' * 62 + '.commit'
FLATHUB = 'Flatpak content without complete source: 1 files such as /'
CASES = {
    FLATHUB + 'var/lib/flatpak/repo/objects/': lambda f: f.write(f'var/lib/flatpak/repo/objects/{COMMIT}', b'x'),
    FLATHUB + 'var/lib/flatpak/repo/refs/': lambda f: f.write(
        'var/lib/flatpak/repo/refs/remotes/flathub/runtime/org.example.Platform/x86_64/1', b'x'),
    FLATHUB + 'var/lib/flatpak/app/': lambda f: f.write('var/lib/flatpak/app/org.example.App/x86_64/stable/x/metadata', b'x'),
    FLATHUB + 'var/lib/flatpak/runtime/': lambda f: f.write('var/lib/flatpak/runtime/org.example.Platform/current', b'x'),
    # Another installation or a personal one counts as well.
    FLATHUB + 'etc/skel/': lambda f: f.write('etc/skel/.local/share/flatpak/app/org.example.App/x', b'x'),
    FLATHUB + 'opt/extra/': lambda f: f.write(f'opt/extra/objects/{COMMIT}', b'x'),
    'Package mystery 1.0 is in neither': lambda f: f.install('mystery', '1.0'),
    'Package tool 1.0-1ubuntu1 is in neither': lambda f: f.status.write_text(
        stanza('tool', '1.0-1ubuntu1', 'install ok installed')),
    'Package tool is config-files': lambda f: f.status.write_text(stanza('tool', '1.0-1', 'deinstall ok config-files')),
    'Package yaru-theme-icon 26.04 may not': lambda f: f.install('yaru-theme-icon', '26.04'),
    'Package gdm3 51.2-1 may not': lambda f: f.install('gdm3', '51.2-1'),
    'Package gnome-core 1:51+2 may not': lambda f: f.install('gnome-core', '1:51+2'),
    'Package gnome-software 51.1-1 may not': lambda f: f.install('gnome-software', '51.1-1'),
    'Package nautilus 51 may not': lambda f: f.install('nautilus', '51'),
    'Package initramfs-tools 0.151 may not': lambda f: f.install('initramfs-tools', '0.151'),
    'Debian file changed /lib/python3/tool.py': lambda f: f.write('usr/lib/python3/tool.py', b'changed'),
    'Debian file missing /usr/share/doc/tool/copyright': lambda f: (f.root / 'usr/share/doc/tool/copyright').unlink(),
    'Ubuntu content in /usr/bin/built-elsewhere': lambda f: f.write('usr/bin/built-elsewhere', UBUNTU_ELF),
    'Ubuntu content in /usr/lib/loader.efi': lambda f: f.write('usr/lib/loader.efi', b'MZ' + bytes(200) + b'Canonical Ltd.'),
    'Ubuntu content in /etc/apt/sources.list.d/extra.sources': lambda f: f.write(
        'etc/apt/sources.list.d/extra.sources', b'URIs: http://archive.ubuntu.com/ubuntu\n'),
    # Bytecode without a verified source gets no exemption.
    'Ubuntu content in /usr/lib/python3/__pycache__/other.cpython-314.pyc': lambda f: f.write(
        'usr/lib/python3/__pycache__/other.cpython-314.pyc', b'archive.ubuntu.com'),
    'Ubuntu path /usr/share/pixmaps/ubuntu-logo.png': lambda f: f.write('usr/share/pixmaps/ubuntu-logo.png', b'x'),
    'Ubuntu path /etc/apparmor.d/tunables/home.d/ubuntu': lambda f: f.write('etc/apparmor.d/tunables/home.d/ubuntu', b''),
    'Forbidden path /usr/share/keyrings/ubuntu-archive-keyring.gpg': lambda f: f.write(
        'usr/share/keyrings/ubuntu-archive-keyring.gpg', b'x'),
    'Cached package other_1_all.deb is not from': cached_package,
    'Firmware package tool has no license text': lambda f: (f.root / 'usr/share/doc/tool/copyright').write_bytes(b''),
}


def main():
    with tempfile.TemporaryDirectory() as temp:
        def fresh(name):
            base = Path(temp) / name
            base.mkdir()
            return Fixture(base)

        clean = fresh('clean')
        # A vendor list may name Canonical. Only signed files may not.
        clean.write('usr/lib/udev/hwdb.bin', b'OUI Canonical Ltd.')
        # The prepared remote and the theme for later apps are not Flatpaks.
        clean.write('var/lib/flatpak/repo/config', b'[remote "flathub"]')
        clean.write('var/lib/flatpak/extension/org.gtk.Gtk3theme.A5OS/x86_64/3.22', b'x')
        (clean.root / 'var/lib/flatpak/repo/refs/remotes').mkdir(parents=True)
        result = clean.check()
        if result.returncode or 'nothing from Ubuntu' not in result.stdout:
            sys.exit('A clean root was rejected.\n' + result.stderr)
        manifest = (clean.out / 'desktop.packages.tsv').read_text()
        if 'tool\t1.0-1\tall\tforky\t' not in manifest or not (clean.out / 'licenses/tool.txt').stat().st_size:
            sys.exit('Incomplete records for a clean root')
        for number, (expected, plant) in enumerate(CASES.items()):
            fixture = fresh(str(number))
            plant(fixture)
            result = fixture.check()
            if not result.returncode or expected not in result.stderr:
                sys.exit(f'Expected {expected!r}, got {result.returncode}: {result.stderr}')
            shutil.rmtree(fixture.root)
        # The stand-in exception covers its own packages and nothing else.
        standin = fresh('standin')
        standin.install('gdm3', '51.2-1')
        if standin.check('--test').returncode:
            sys.exit('--test must allow the stand-in display manager')
        standin.install('yaru-theme-icon', '26.04')
        if not standin.check('--test').returncode:
            sys.exit('--test must still reject Ubuntu packages')
        # Only a test image can carry on, and it says what is wrong.
        record = standin.out.parent / 'problems'
        if standin.check('--test', '--record', str(record)).returncode or 'yaru-theme-icon' not in record.read_text():
            sys.exit('--record must list the problems of a test image')
        if standin.check('--record', str(record)).returncode != 2:
            sys.exit('--record without --test must be refused')
        console = fresh('console')
        console.install('initramfs-tools', '0.151')
        if console.check(kind='console').returncode:
            sys.exit('The live console needs initramfs-tools')
    print(f'Provenance check accepted 3 clean roots and named all {len(CASES) + 1} planted violations.')


if __name__ == '__main__':
    main()
