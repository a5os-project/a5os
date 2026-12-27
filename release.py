"""Release management for A5OS on Ubuntu 26.10. Invoked by ./a5os."""
import argparse
from contextlib import nullcontext
from datetime import datetime, timedelta, timezone
from email.utils import format_datetime, parsedate_to_datetime
import fcntl
import hashlib
import lzma
import os
from pathlib import Path
import platform
import re
import subprocess
import sys
import tempfile
from urllib.parse import urlsplit

import apt_pkg

PROJECT = Path(__file__).resolve().parent
DIST = PROJECT / 'dist'
VERSION = PROJECT / 'VERSION'
ARCH = subprocess.check_output(['dpkg', '--print-architecture'], text=True).strip()
UPSTREAM = {'flow-torrent': PROJECT / 'packages/flow-torrent/VERSION',
            'a5os-sculta': PROJECT / 'packages/sculta/VERSION',
            'xdg-desktop-portal-gnome': PROJECT / 'packages/xdg-desktop-portal-gnome/VERSION'}
PACKAGES = {'a5os-desktop': 'all', 'a5os-harbor': ARCH, 'a5os-lumen': ARCH,
            'a5os-screen-capture': ARCH, 'a5os-apps': ARCH,
            'a5os-greeter': ARCH, 'a5os-session-base': ARCH, **dict.fromkeys(UPSTREAM, ARCH)}
CHANNELS = ('testing', 'stable')
INDEX = f'main/binary-{ARCH}/Packages'
PUBLIC = 'a5os-archive-keyring.gpg'
SOURCE = Path('/etc/apt/sources.list.d/a5os.sources')
MARKER = '# Managed by A5OS\n'


def require(condition, message):
    if not condition:
        raise ValueError(message)


def output(*args):
    return subprocess.check_output(args)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def package_digest(path, *, stage=None, published=None):
    """Hash and count the exact bytes copied or checked, one block at a time."""
    sha = hashlib.sha256()
    size = 0
    block_size = 256 * 1024
    with (path.open('rb') as source,
          stage.open('wb') if stage else nullcontext() as target,
          published.open('rb') if published else nullcontext() as existing):
        while True:
            block = source.read(block_size)
            # Compare through EOF so a longer published package also fails.
            if existing:
                require(existing.read(block_size) == block,
                        f'{path.name} is immutable. Advance VERSION and rebuild.')
            if not block:
                break
            sha.update(block)
            size += len(block)
            if target:
                target.write(block)
    return sha.hexdigest(), size


def validate_version(value):
    require(re.fullmatch(r'[0-9]+\.[0-9]+\.[0-9]+(?:~[a-z0-9.]+)?\+ubuntu26\.10\.[0-9]+(?:\.[0-9]+)*', value),
            'Expected an A5OS version such as 0.6.1+ubuntu26.10.1')
    return value


def atomic(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as handle:
        temp = Path(handle.name)
        try:
            handle.write(data)
            handle.flush()
            temp.chmod(0o644)
            temp.replace(path)
        finally:
            temp.unlink(missing_ok=True)


def version(new):
    current = validate_version(VERSION.read_text().strip())
    if new:
        validate_version(new)
        require(apt_pkg.version_compare(new, current) > 0, 'Version must increase in Debian ordering')
        atomic(VERSION, (new + '\n').encode())
        current = new
    print(current)


def fingerprint(value):
    if not re.fullmatch(r'[a-fA-F0-9]{40}|[a-fA-F0-9]{64}', value):
        raise argparse.ArgumentTypeError('Use the full primary OpenPGP fingerprint')
    return value.upper()


def public_key(data, expected, armor=False):
    # Check the exact certificate being embedded. Reject multi-key bundles.
    with tempfile.TemporaryDirectory() as home:
        gpg = ['gpg', '--no-options', '--homedir', home, '--batch', '--quiet', '--no-autostart']
        listing = subprocess.check_output([*gpg, '--with-colons', '--show-keys'], input=data).decode()
        records = [line.split(':') for line in listing.splitlines()]
        keys = [row for row in records if row[0] in ('pub', 'sec')]
        require(len(keys) == 1 and keys[0][0] == 'pub' and keys[0][1] not in ('e', 'r', 'd'),
                'Expected one active public certificate')
        primary = next((row[9] for row in records if row[0] == 'fpr'), '')
        require(primary == expected, 'Unexpected archive key fingerprint')
        return subprocess.check_output([*gpg, *(['--armor'] if armor else []),
                                        '--import-options', 'import-minimal,import-export', '--import'], input=data)


def package_files(value):
    versions = {name: path.read_text().strip() for name, path in UPSTREAM.items()}
    return {f'{name}_{versions.get(name, value)}_{arch}.deb': name
            for name, arch in PACKAGES.items()}


def stage_build(root):
    value = validate_version(VERSION.read_text().strip())
    expected = package_files(value)
    sums = {}
    for line in (DIST / 'SHA256SUMS').read_text().splitlines():
        sha, _, name = line.partition('  ./')
        require(name in expected and name not in sums and re.fullmatch('[a-f0-9]{64}', sha),
                'Unexpected package in SHA256SUMS. Run ./a5os build first.')
        sums[name] = sha
    require(sums.keys() == expected.keys(), 'Incomplete package set. Run ./a5os build first.')
    pool = root / 'pool' / value
    pool.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=pool.parent) as tmp:
        staged = Path(tmp) / value
        staged.mkdir()
        for filename, name in expected.items():
            deb = staged / filename
            sha, _ = package_digest(DIST / filename, stage=deb,
                                    published=pool / filename if pool.exists() else None)
            require(sha == sums[filename], f'Checksum mismatch for {filename}')
            control = apt_pkg.TagSection(output('dpkg-deb', '-f', deb).decode())
            require(control['Package'] == name and control['Architecture'] == PACKAGES[name] and
                    filename == f"{name}_{control['Version']}_{PACKAGES[name]}.deb",
                    f'Wrong package metadata in {filename}')
        if not pool.exists():
            staged.rename(pool)
    index = subprocess.check_output(['dpkg-scanpackages', '--hash', 'sha256', f'pool/{value}'], cwd=root)
    check_index(root, value, index)
    return value, index


def check_index(root, value, index):
    # Both suites must remain verifiable while an older stable release is live.
    expected = PACKAGES.copy()
    if apt_pkg.version_compare(value, '0.15.0+ubuntu26.10.1') < 0:
        del expected['xdg-desktop-portal-gnome']
    # The 0.14 desktop line was built separately from the 0.13 greeter branch.
    if (apt_pkg.version_compare(value, '0.13.0+ubuntu26.10.1') < 0 or
            value.startswith('0.14.')):
        del expected['a5os-greeter'], expected['a5os-session-base']
    if apt_pkg.version_compare(value, '0.10.0+ubuntu26.10.1') < 0:
        del expected['a5os-apps']
    if apt_pkg.version_compare(value, '0.8.0+ubuntu26.10.1') < 0:
        del expected['a5os-sculta']
        expected['a5os-workstation'] = 'all'
    if apt_pkg.version_compare(value, '0.7.0+ubuntu26.10.1') < 0:
        del expected['a5os-screen-capture']
    if apt_pkg.version_compare(value, '0.6.2+ubuntu26.10.1') < 0:
        del expected['flow-torrent']
    for paragraph in index.decode().strip().split('\n\n'):
        fields = apt_pkg.TagSection(paragraph + "\n")
        path = fields['Filename']
        name, version, arch = fields['Package'], fields['Version'], fields['Architecture']
        require(name in expected and arch == expected[name] and '/' not in version and
                path == f'pool/{value}/{name}_{version}_{arch}.deb' and
                (name in UPSTREAM or version == value), 'Unexpected package index entry')
        del expected[name]
        sha, size = package_digest(root / path)
        require(sha == fields['SHA256'] and size == int(fields['Size']),
                f'Package integrity check failed for {path}')
    require(not expected, 'Missing package in index')


def read_channel(root, channel, key, *, recover=False):
    suite = 'stonking-' + channel
    directory = root / 'dists' / suite
    if not directory.exists():
        return None
    with tempfile.TemporaryDirectory() as home:
        ring = Path(home) / PUBLIC
        ring.write_bytes(key)
        verify = ['gpgv', '--quiet', '--homedir', home, '--keyring', ring]
        signed = output(*verify, '--output', '-', directory / 'InRelease')
        if not recover:
            output(*verify, directory / 'Release.gpg', directory / 'Release')
            require(signed == (directory / 'Release').read_bytes(), 'Inconsistent release metadata')
    fields = apt_pkg.TagSection(signed.decode())
    require(fields['Suite'] == suite and fields['Origin'] == 'A5OS' and fields['Architectures'] == ARCH,
            f'Unexpected suite, origin or architecture for {channel}')
    value = validate_version(fields['X-A5OS-Version'])
    hashes = {path: (sha, int(size)) for sha, size, path in
              (line.split() for line in fields['SHA256'].splitlines())}
    indexes = {}
    for path in (INDEX, INDEX + '.xz'):
        sha, size = hashes[path]
        # A stopped publish can leave the conventional paths ahead of InRelease.
        # A refresh recovers only from the hashes in the verified signed copy.
        data = (directory / path).parent.joinpath('by-hash/SHA256', sha).read_bytes()
        require((digest(data), len(data)) == (sha, size), f'Invalid index {path}')
        if not recover:
            require((directory / path).read_bytes() == data, f'Inconsistent index for {path}')
        indexes[path] = data
    require(lzma.decompress(indexes[INDEX + '.xz']) == indexes[INDEX], 'Inconsistent indexes')
    check_index(root, value, indexes[INDEX])
    return value, indexes[INDEX], parsedate_to_datetime(fields['Valid-Until'])


def write_channel(root, channel, value, index, signer, key):
    suite = 'stonking-' + channel
    directory = root / 'dists' / suite
    now = datetime.now(timezone.utc)
    expiry = now + timedelta(days=14)
    indexes = {INDEX: index, INDEX + '.xz': lzma.compress(index)}
    lines = ['Origin: A5OS', 'Label: A5OS', f'Suite: {suite}', f'Codename: {suite}',
             f'Date: {format_datetime(now, usegmt=True)}', f'Valid-Until: {format_datetime(expiry, usegmt=True)}',
             f'Architectures: {ARCH}', 'Components: main', 'Acquire-By-Hash: yes',
             f'X-A5OS-Version: {value}', 'SHA256:']
    lines.extend(f' {digest(data)} {len(data)} {name}' for name, data in indexes.items())
    release = ('\n'.join(lines) + '\n').encode()
    with tempfile.TemporaryDirectory() as tmp:
        temp = Path(tmp)
        (temp / PUBLIC).write_bytes(key)
        (temp / 'Release').write_bytes(release)
        for action, name in [('--clearsign', 'InRelease'), ('--detach-sign', 'Release.gpg')]:
            subprocess.run(['gpg', '--batch', '--armor', '--local-user', signer, '--digest-algo', 'SHA256',
                            '--output', temp / name, action, temp / 'Release'], check=True)
            subprocess.run(['gpgv', '--quiet', '--homedir', tmp, '--keyring', temp / PUBLIC, temp / name,
                            *([temp / 'Release'] if action == '--detach-sign' else [])], check=True)

        # Existing APT clients can still fetch any index referenced by their
        # cached InRelease. Switch the signed entry point last.
        for path, data in indexes.items():
            atomic((directory / path).parent / 'by-hash/SHA256' / digest(data), data)
            atomic(directory / path, data)
        for name in ('Release', 'Release.gpg', 'InRelease'):
            atomic(directory / name, (temp / name).read_bytes())
    print(f'{suite}  {value}  valid through {expiry:%Y-%m-%d %H:%M UTC}')


def repository(args):
    root = args.root.resolve()
    editing = args.operation != 'status'
    if editing:
        root.mkdir(parents=True, exist_ok=True)
    # Lock the directory itself, without publishing a lock file or secret material.
    lock = os.open(root, os.O_DIRECTORY)
    try:
        fcntl.flock(lock, fcntl.LOCK_EX if editing else fcntl.LOCK_SH)
        keyfile = root / PUBLIC
        if keyfile.exists():
            key = public_key(keyfile.read_bytes(), args.signer)
        else:
            require(args.operation == 'publish' and not (root / 'dists').exists(), 'Missing archive key')
            key = public_key(output('gpg', '--batch', '--export', args.signer), args.signer)
        current = {name: read_channel(root, name, key,
                                      recover=args.operation == 'refresh' and name == args.channel)
                   for name in CHANNELS}
        if not editing:
            for name, entry in current.items():
                print(name, f'{entry[0]}  valid through {entry[2]:%Y-%m-%d %H:%M UTC}' if entry else 'empty')
            require(any(current.values()), 'No channels published')
            require(all(entry[2] > datetime.now(timezone.utc) for entry in current.values() if entry),
                    'Expired channel metadata. Refresh signatures.')
            return
        if args.operation == 'publish':
            channel = 'testing'
            value, index = stage_build(root)
        elif args.operation == 'promote':
            channel = 'stable'
            candidate = current['testing']
            require(candidate and candidate[0] == args.version, 'Version must match the testing channel')
            require(candidate[2] > datetime.now(timezone.utc), 'Testing metadata expired. Refresh first.')
            value, index, _ = candidate
        else:
            channel = args.channel
            require(current[channel], f'{channel} is empty')
            value, index, _ = current[channel]
        if current[channel] and args.operation != 'refresh':
            require(apt_pkg.version_compare(value, current[channel][0]) > 0,
                    f'{channel} requires a newer version. Use refresh to renew signatures.')
        if not keyfile.exists():
            atomic(keyfile, key)
        write_channel(root, channel, value, index, args.signer, key)
    finally:
        os.close(lock)


def check_target():
    system = platform.freedesktop_os_release()
    require(system.get('ID') == 'ubuntu' and system.get('VERSION_CODENAME') == 'stonking' and
            system.get('VERSION_ID') == '26.10', 'Requires an Ubuntu 26.10 target')


def channel(args):
    uri = args.uri
    parsed = urlsplit(uri)
    require(re.fullmatch(r'[A-Za-z0-9._~:/+%-]+', uri) and
            ((parsed.scheme == 'https' and parsed.hostname) or
             (parsed.scheme == 'file' and not parsed.netloc and parsed.path.startswith('/'))),
            'Use an HTTPS archive URL or an absolute file:/// path')
    key = public_key(args.key.read_bytes(), args.fingerprint, armor=True)
    lines = ['Types: deb', f'URIs: {uri}', f'Suites: stonking-{args.channel}', 'Components: main',
             f'Architectures: {ARCH}', 'Include: ' + ' '.join(PACKAGES), 'Signed-By:']
    lines.extend(' ' + (line or '.') for line in key.decode().splitlines())
    data = MARKER + '\n'.join(lines) + '\n'
    if not args.apply:
        print(data, end='')
        return
    check_target()
    require(os.geteuid() == 0, 'Use sudo for channel --apply')
    require(not SOURCE.is_symlink() and (not SOURCE.exists() or SOURCE.read_text().startswith(MARKER)),
            f'Refusing to overwrite an unmanaged {SOURCE}')
    # Validate just the proposed source before replacing the active channel.
    # Preserve the cached package lists belonging to Ubuntu and other sources.
    with tempfile.TemporaryDirectory() as tmp:
        proposal = Path(tmp) / 'a5os.sources'
        proposal.write_text(data)
        subprocess.run(['apt-get', '--error-on=any', '-o', f'Dir::Etc::sourcelist={proposal}',
                        '-o', 'Dir::Etc::sourceparts=-', '-o', 'APT::Get::List-Cleanup=false',
                        'update'], check=True)
    atomic(SOURCE, data.encode())
    print(f'Enabled A5OS {args.channel}. Run ./a5os updates to review upgrades.')


def updates():
    check_target()
    installed = output('dpkg-query', '-W', '-f=${Package} ${db:Status-Status}\\n').decode()
    names = [name for name, state in (line.split() for line in installed.splitlines())
             if name in PACKAGES and state == 'installed']
    require(set(names) - {'xdg-desktop-portal-gnome'}, 'No installed A5OS packages')
    subprocess.run(['apt-cache', 'policy', *names], check=True)
    subprocess.run(['apt-get', '-s', '--no-remove', '--only-upgrade', 'install', *names], check=True)


def main():
    apt_pkg.init_system()
    cli = argparse.ArgumentParser(prog='./a5os')
    actions = cli.add_subparsers(dest='action', required=True)
    actions.add_parser('version').add_argument('new', nargs='?', help='A newer Debian build version')
    actions.add_parser('updates')
    client = actions.add_parser('channel', description='Print a scoped APT source or enable it on Ubuntu 26.10.')
    client.add_argument('channel', choices=CHANNELS)
    client.add_argument('uri')
    client.add_argument('--key', type=Path, required=True, help='Local copy of the archive public key')
    client.add_argument('--fingerprint', type=fingerprint, required=True, help='Independently verified fingerprint')
    client.add_argument('--apply', action='store_true', help='Verify with APT and install the source as root')
    repo = actions.add_parser('repo', description='Manage a local signed APT archive for the build architecture.')
    operations = repo.add_subparsers(dest='operation', required=True)
    for name, description in [('publish', 'Publish the current build to testing'),
                              ('promote', 'Promote a tested version to stable without rebuilding'),
                              ('refresh', 'Renew signed metadata without changing packages'),
                              ('status', 'Check the signed indexes and package hashes')]:
        command = operations.add_parser(name, help=description, description=description)
        command.add_argument('--root', type=Path, default=DIST / 'apt', help='Repository directory (default dist/apt)')
        command.add_argument('--signer', type=fingerprint, required=True, help='Full primary signing key fingerprint')
        if name == 'promote':
            command.add_argument('version')
        if name == 'refresh':
            command.add_argument('channel', choices=CHANNELS)
    args = cli.parse_args()
    if args.action == 'version':
        version(args.new)
    elif args.action == 'channel':
        channel(args)
    elif args.action == 'updates':
        updates()
    else:
        repository(args)


if __name__ == '__main__':
    try:
        main()
    except (OSError, ValueError, KeyError, lzma.LZMAError, subprocess.CalledProcessError, apt_pkg.Error) as exc:
        sys.exit(f'a5os: {exc}')
