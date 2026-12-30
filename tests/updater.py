#!/usr/bin/python3 -I
"""Fail if A5OS's automatic updater would keep one of its own packages back.

The updater never adds a package, so a new dependency or recommendation leaves
the old version in place, along with everything pinned to it. This runs the
updater's own command as an APT simulation on a system with the previous release.

With no arguments, only the fixture runs. Give an archive to check its Testing
candidate against the published Stable release before promoting it. That needs
Debian 14's APT indexes, so run it in a forky container or VM.
Nothing is installed and the archive is only read.
"""
import argparse
import os
from pathlib import Path
import re
import runpy
import subprocess
import sys
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[1]
client = runpy.run_path(str(ROOT / 'packages/a5os-desktop/usr/share/a5os/updates.py'))
release = runpy.run_path(str(ROOT / 'release.py'))
PACKAGES = tuple(name for name in release['PACKAGES'] if name != release['MODULE'])
DRIVER = ('nvidia-driver', 'nvidia-kernel-open-dkms', release['MODULE'])


class System:
    """A private APT and dpkg state. The host's own state is never consulted."""

    def __init__(self, directory):
        self.root = Path(directory)
        self.status = self.root / 'status'
        self.config = self.root / 'apt.conf'
        for name in ('lists/partial', 'cache/archives/partial', 'empty', 'sources'):
            (self.root / name).mkdir(parents=True)
        self.status.touch()
        self.config.write_text(f'''
Dir::Etc::parts "{self.root}/empty";
Dir::Etc::main "/dev/null";
Dir::Etc::sourcelist "/dev/null";
Dir::Etc::sourceparts "{self.root}/sources";
Dir::Etc::preferences "/dev/null";
Dir::Etc::preferencesparts "{self.root}/empty";
Dir::State::lists "{self.root}/lists";
Dir::State::status "{self.status}";
Dir::State::extended_states "{self.root}/extended_states";
Dir::Cache "{self.root}/cache";
Acquire::Languages "none";
Debug::NoLocking "true";
''')

    def run(self, *command):
        result = subprocess.run(command, env={**os.environ, 'APT_CONFIG': str(self.config), 'LC_ALL': 'C'},
                                capture_output=True, text=True)
        if result.returncode:
            raise RuntimeError(f'{" ".join(map(str, command))}\n{result.stdout[-3000:]}{result.stderr[-3000:]}')
        return result.stdout

    def install(self, *names, recommends=True):
        """Record what APT would install, without running dpkg."""
        plan = self.run('apt-get', '-s', '-o', f'APT::Install-Recommends={str(recommends).lower()}',
                        'install', *names)
        chosen = [f'{name}={version}' for name, version in
                  re.findall(r'^Inst (\S+) (?:\[\S+\] )?\((\S+)', plan, re.M)]
        records = self.run('apt-cache', 'show', *chosen)
        # These fields describe the archive. dpkg refuses them in its status file.
        records = re.sub(r'^(?:Filename|Size|MD5sum|SHA\d+|Description-md5):.*\n', '', records, flags=re.M)
        self.status.write_text(re.sub(r'^(Package: .*)$', r'\1\nStatus: install ok installed', records, flags=re.M))
        return len(chosen)

    def versions(self):
        output = self.run('dpkg-query', f'--admindir={self.status.parent}', '-W', '-f=${Package} ${Version}\\n')
        return dict(line.split() for line in output.splitlines())

    def offered(self, *names):
        """Everything a manual update of these packages would bring in."""
        return set(re.findall(r'^Inst (\S+)', self.run('apt-get', '-s', '--only-upgrade', 'install', *names), re.M))

    def update(self, source):
        """Run the updater's refresh and upgrade. Return what each package becomes."""
        self.run('apt-get', '--error-on=any', *client['apt_options'](source), 'update')
        command = client['upgrade_command'](source)
        plan = self.run(command[0], '-s', *command[1:])
        if removed := re.findall(r'^(?:Remv|Purg) (\S+)', plan, re.M):
            raise RuntimeError(f'The updater would remove {removed}')
        return dict(re.findall(r'^Inst (\S+) \[\S+\] \((\S+)', plan, re.M))


def check(system, source, target):
    """Compare the updater's plan with the versions in the new release."""
    before = system.versions()
    upgraded = system.update(source)
    behind = {name for name, version in target.items() if before.get(name, version) != version}
    kept = sorted(name for name in behind if upgraded.get(name) != target[name])
    added = sorted(set(upgraded) - set(before))
    if added:
        raise RuntimeError(f'The updater would install new packages {added}')
    return behind, kept


def archive(directory, name, packages):
    """Write an unsigned flat archive of empty packages for the fixture."""
    pool = directory / name
    pool.mkdir()
    for package, fields in packages.items():
        tree = directory / 'tree' / name / package
        (tree / 'DEBIAN').mkdir(parents=True)
        (tree / 'DEBIAN/control').write_text(
            f'Package: {package}\nArchitecture: all\nMaintainer: Test <test@a5os.invalid>\n' +
            ''.join(f'{key}: {value}\n' for key, value in fields.items()) + 'Description: Fixture\n')
        subprocess.run(['dpkg-deb', '--root-owner-group', '-Znone', '--build', tree, pool],
                       check=True, stdout=subprocess.DEVNULL)
    index = subprocess.run(['dpkg-scanpackages', '.'], cwd=pool, check=True, capture_output=True).stdout
    (pool / 'Packages').write_bytes(index)
    return f'deb [trusted=yes] file:{pool} ./\n'


def fixture():
    """Prove that the check sees each way a package can be kept back."""
    def suite(version, **changes):
        pins = f'a5os-greeter (= {version}), a5os-session (= {version})'
        packages = {
            'a5os-desktop': {'Version': version, 'Depends': f'a5os-session-base (= {version}), a5os-lumen, base-tool'},
            'a5os-session-base': {'Version': version, 'Depends': pins},
            'a5os-greeter': {'Version': version}, 'a5os-session': {'Version': version},
            'a5os-lumen': {'Version': version}}
        for name, fields in changes.items():
            packages['a5os-' + name] = {**packages['a5os-' + name], **fields}
        return packages

    pinned = ['a5os-desktop', 'a5os-greeter', 'a5os-session', 'a5os-session-base']
    cases = {
        'unchanged': ({}, []),
        'dependency': ({'desktop': {'Depends': 'a5os-session-base (= 2), a5os-lumen, base-tool, new-tool'}}, pinned),
        'recommendation': ({'desktop': {'Recommends': 'new-tool'}}, pinned),
        'suggestion': ({'desktop': {'Suggests': 'new-tool'}}, []),
        'conflict': ({'lumen': {'Conflicts': 'base-tool'}}, ['a5os-lumen']),
    }
    with TemporaryDirectory() as tmp:
        root = Path(tmp)
        debian = archive(root, 'debian', {'base-tool': {'Version': '1'}, 'new-tool': {'Version': '1'}})
        old = archive(root, 'old', suite('1'))
        for case, (changes, expected) in cases.items():
            system = System(root / case)
            (system.root / 'sources/base.list').write_text(debian + old)
            system.run('apt-get', '-qq', 'update')
            system.install('a5os-desktop')
            if (installed := len(system.versions())) != 6:
                raise RuntimeError(f'Fixture installed {installed} packages, expected 6')
            new = system.root / 'a5os.list'
            new.write_text(archive(root, 'new-' + case, suite('2', **changes)))
            behind, kept = check(system, new, dict.fromkeys(suite('2'), '2'))
            if len(behind) != 5 or kept != expected:
                raise RuntimeError(f'{case}: expected {expected} to be kept back, found {kept}')
            print(f'fixture {case}: kept back {", ".join(kept) or "nothing"}')


def candidate(root, signer):
    """Check the archive's Testing candidate against its Stable release."""
    key, _ = release['public_key']((root / release['PUBLIC']).read_bytes(), [signer])
    stable, testing = (release['read_channel'](root, channel, key) for channel in ('stable', 'testing'))
    if not testing:
        raise RuntimeError('Testing is empty. Publish a candidate first.')
    if not stable:
        print('No earlier Stable release for Debian. Only the fixture applies.')
        return []
    if stable[0] == testing[0]:
        print(f'Stable already has {testing[0]}. Nothing to compare.')
        return []
    before, target = (dict(re.findall(r'^Package: (\S+)\nVersion: (\S+)$', re.sub(
        r'\n(?!Package: |Version: |\n).*', '', channel[1].decode()), re.M)) for channel in (stable, testing))
    problems = []
    sources = [path for path in Path('/etc/apt/sources.list.d').glob('*') if path.suffix in ('.sources', '.list')
               and 'a5os' not in path.name]
    if not any('forky' in path.read_text() for path in sources):
        raise RuntimeError("Debian 14's APT sources are missing. Run this in a forky container or VM.")
    # Some recommendations are declined or removed by A5OS's own cleanup. A new
    # hard dependency on one of those keeps a package back on such a system only.
    # Computers with an NVIDIA card also have the driver and our module.
    cards = [()] if DRIVER[0] not in before else [(), DRIVER]
    for recommends, driver in ((recommends, driver) for driver in cards for recommends in (True, False)):
        with TemporaryDirectory() as tmp:
            system = System(Path(tmp) / 'system')

            def subscribe(channel, path):
                path.write_text(subprocess.check_output(
                    [ROOT / 'a5os', 'channel', channel, root.as_uri(), '--key', root / release['PUBLIC'],
                     '--fingerprint', signer], text=True))
                return path

            for path in sources:
                (system.root / 'sources' / path.name).write_text(path.read_text())
            subscribe('stable', system.root / 'sources/a5os.sources')
            system.run('apt-get', '-qq', '--error-on=any', 'update')
            count = system.install(*PACKAGES, *driver, recommends=recommends)
            behind, kept = check(system, subscribe('testing', Path(tmp) / 'a5os.sources'), target)
            # Settings may add packages after review. GDM must never be among them.
            subscribe('testing', system.root / 'sources/a5os.sources')
            system.run('apt-get', '-qq', '--error-on=any', 'update')
            if 'gdm3' in system.versions() or 'gdm3' in system.offered(*PACKAGES, *driver):
                raise RuntimeError('This update would install GDM. A5OS sign-in is the only display manager.')
            name = 'with' if recommends else 'without'
            print(f'{stable[0]} → {testing[0]} on {count} packages {name} recommendations'
                  f'{" and with the NVIDIA driver" if driver else ""}: '
                  f'{len(behind)} to update, kept back {", ".join(kept) or "nothing"}')
            problems += kept
    return problems


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--root', type=Path, help='Archive directory with a Testing candidate')
    parser.add_argument('--signer', type=release['fingerprint'], help='Full primary signing key fingerprint')
    args = parser.parse_args()
    if bool(args.root) != bool(args.signer):
        parser.error('Give both --root and --signer')
    release['apt_pkg'].init_system()
    fixture()
    if args.root and (problems := candidate(args.root.resolve(), args.signer)):
        sys.exit(f'The automatic updater would keep back {", ".join(sorted(set(problems)))}. '
                 'Remove the new dependency or raise it before release.')


if __name__ == '__main__':
    try:
        main()
    except (OSError, ValueError, RuntimeError, subprocess.CalledProcessError) as error:
        sys.exit(f'updater check: {error}')
