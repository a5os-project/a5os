"""Release management for A5OS on Debian 14. Invoked by ./a5os."""
import argparse
import base64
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
import runpy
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
            'xdg-desktop-portal-gnome': PROJECT / 'packages/xdg-desktop-portal-gnome/VERSION',
            'ghostty': PROJECT / 'packages/ghostty/VERSION'}
# NVIDIA's own packages keep their name, version and bytes. The list also decides
# whether our prebuilt module for that driver is part of the release.
NVIDIA = PROJECT / 'packages/nvidia/files'
NVIDIA_CACHE = Path(os.environ.get('A5OS_NVIDIA_CACHE') or DIST / 'nvidia')
MODULE = 'a5os-nvidia'
DRIVER = {fields[1]: fields for fields in (line.split() for line in NVIDIA.read_text().splitlines()
                                           if line and not line.startswith('#'))}
if DRIVER:
    UPSTREAM[MODULE] = PROJECT / 'packages/nvidia/VERSION'
PACKAGES = {'a5os-desktop': 'all', 'a5os-harbor': ARCH, 'a5os-lumen': ARCH,
            'a5os-screen-capture': ARCH, 'a5os-apps': ARCH,
            'a5os-greeter': ARCH, 'a5os-session-base': ARCH, 'a5os-session': ARCH, **dict.fromkeys(UPSTREAM, ARCH)}
CHANNELS = ('testing', 'stable')
# The Ubuntu line has its own suites in its own archive directory.
SUITE = 'forky-'
INDEX = f'main/binary-{ARCH}/Packages'
PUBLIC = 'a5os-archive-keyring.gpg'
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
    require(re.fullmatch(r'[0-9]+\.[0-9]+\.[0-9]+(?:~[a-z0-9.]+)?\+debian14\.[0-9]+(?:\.[0-9]+)*', value),
            f'Expected an A5OS version for Debian 14 such as 0.19.0+debian14.1, found {value}')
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


def key_records(data, *command):
    with tempfile.TemporaryDirectory() as home:
        gpg = ['gpg', '--no-options', '--homedir', home, '--batch', '--quiet', '--no-autostart']
        return subprocess.check_output([*gpg, *command], input=data)


def armored(data):
    """Write one block, also for two certificates. GnuPG would write two, and a
    source accepts a single one."""
    crc = 0xB704CE
    for byte in data:
        crc ^= byte << 16
        for _ in range(8):
            crc = crc << 1 ^ (0x1864CFB if crc & 0x800000 else 0)
    body = base64.b64encode(data).decode()
    lines = [body[start:start + 64] for start in range(0, len(body), 64)]
    check = base64.b64encode(crc.to_bytes(3)).decode()
    return '\n'.join(('-----BEGIN PGP PUBLIC KEY BLOCK-----', '', *lines, f'={check}',
                      '-----END PGP PUBLIC KEY BLOCK-----', ''))


def public_key(data, expected):
    """Return exactly the expected certificates, minimized. Reject any other key."""
    listing = key_records(data, '--with-colons', '--show-keys').decode()
    records = [line.split(':') for line in listing.splitlines()]
    primaries = {}
    for index, row in enumerate(records):
        if row[0] in ('pub', 'sec'):
            require(row[0] == 'pub' and row[1] not in ('e', 'r', 'd'), 'Expected active public certificates')
            primaries[next(r[9] for r in records[index:] if r[0] == 'fpr')] = int(row[6]) if row[6] else None
    require(primaries and set(primaries) == set(expected), 'Unexpected archive key fingerprint')
    return key_records(data, '--import-options', 'import-minimal,import-export', '--import'), primaries


def trusted_key(keyfile, args):
    """The archive's certificates. Editing takes over renewed ones from the publisher."""
    expected = [args.signer, *args.trust]
    if args.operation == 'status':
        require(keyfile.exists(), 'Missing archive key')
        return public_key(keyfile.read_bytes(), expected)
    key = public_key(output('gpg', '--batch', '--export', *expected), expected)
    if keyfile.exists():
        # Replacing every key at once would cut off all clients. Overlap instead.
        listing = key_records(keyfile.read_bytes(), '--with-colons', '--show-keys').decode()
        published = {line.split(':')[9] for line in listing.splitlines() if line.startswith('fpr:')}
        require(published & set(expected), 'Unexpected archive key fingerprint')
    return key


def public_version(value):
    """Keep the build number (including point fixes) and make previews tag-safe."""
    return validate_version(value).replace('+debian14.', '-').replace('~', '-')


def package_filename(name, revision, arch):
    if name not in UPSTREAM:
        revision = public_version(revision)
    return f'{name}_{revision}_{arch}.deb'


def upstream_version(value):
    # A repack keeps its origin in the revision, e.g. 51.0-2+a5os1 from Debian.
    require(re.fullmatch(r'[0-9][0-9A-Za-z.+~-]*a5os[0-9]+', value) and 'ubuntu' not in value,
            f'Expected a package revision built by A5OS for Debian, found {value}')
    return value


def original_filename(name, version, arch):
    # Debian leaves an epoch out of filenames.
    return f'{name}_{version.partition(":")[2] or version}_{arch}.deb'


def driver_version(versions):
    """The driver, the module source and our prebuilt module name one version."""
    driver, module = versions.get('nvidia-driver'), versions.get(MODULE, '')
    require(driver and versions.get('nvidia-kernel-open-dkms') == driver and
            re.fullmatch(re.escape(driver) + r'\+a5os[0-9]+', module),
            'The NVIDIA driver, its kernel module source and a5os-nvidia must have the same version')
    return driver


def driver_files():
    """Return {name: (sha256, version, architecture)} for the pinned driver."""
    lines = [line for line in NVIDIA.read_text().splitlines() if line and not line.startswith('#')]
    require(len(DRIVER) == len(lines), 'A package appears twice in packages/nvidia/files')
    for fields in DRIVER.values():
        require(len(fields) == 5, f'Expected five fields for {fields[1]} in packages/nvidia/files')
        sha, name, version, arch, url = fields
        require(re.fullmatch('[a-f0-9]{64}', sha) and re.fullmatch(r'[a-z0-9][a-z0-9.+-]+', name) and
                re.fullmatch(r'[0-9][0-9A-Za-z.:+~-]*', version) and arch in (ARCH, 'all') and
                name not in PACKAGES and url.startswith('https://') and
                url.endswith('/' + original_filename(name, version, arch)),
                f'Invalid entry for {name} in packages/nvidia/files')
    if DRIVER:
        driver_version({**{name: fields[2] for name, fields in DRIVER.items()},
                        MODULE: UPSTREAM[MODULE].read_text().strip()})
    return {name: (fields[0], fields[2], fields[3]) for name, fields in DRIVER.items()}


def package_versions(value):
    return {name: upstream_version(UPSTREAM[name].read_text().strip()) if name in UPSTREAM else value
            for name in PACKAGES}


def filenames(artifact):
    value = VERSION.read_text().strip()
    public = public_version(value)
    if artifact == 'source':
        print(f'a5os-horizon-{public}.tar.gz')
    elif artifact == 'iso':
        print(f'a5os-horizon-{public}-{ARCH}.iso')
    else:
        for name, revision in package_versions(value).items():
            if artifact is None or artifact == name:
                print(package_filename(name, revision, PACKAGES[name]))


def stage_driver(root, work):
    """Verify the pinned driver in a private directory, then share it with all releases."""
    pins = driver_files()
    if not pins:
        return b'', pins
    directory = f"pool/nvidia/{pins['nvidia-driver'][1]}"
    pool = root / directory
    staged = {}
    for name, (pin, version, arch) in pins.items():
        filename = original_filename(name, version, arch)
        source, deb = NVIDIA_CACHE / filename, work / filename
        require(source.is_file(), f'Missing {filename}. Run packages/nvidia/fetch first.')
        published = pool / filename
        sha, _ = package_digest(source, stage=deb, published=published if published.exists() else None)
        require(sha == pin, f'{filename} does not match its pin')
        control = apt_pkg.TagSection(output('dpkg-deb', '-f', deb).decode())
        require((control['Package'], control['Version'], control['Architecture']) == (name, version, arch),
                f'Wrong package metadata in {filename}')
        staged[f'{directory}/{filename}'] = deb, published
    pool.mkdir(parents=True, exist_ok=True)
    for deb, published in staged.values():
        if not published.exists():
            deb.rename(published)
    index = subprocess.check_output(['dpkg-scanpackages', '--hash', 'sha256', directory], cwd=root).decode()
    # An earlier release may have shipped other files of the same driver.
    chosen = [block for block in index.strip().split('\n\n')
              if apt_pkg.TagSection(block + '\n')['Filename'] in staged]
    return '\n\n'.join(chosen).encode() + b'\n', pins


def desktop_version(index):
    entries = [apt_pkg.TagSection(block + '\n') for block in index.decode().strip().split('\n\n')]
    versions = [entry['Version'] for entry in entries if entry['Package'] == 'a5os-desktop']
    require(versions, 'Missing package in index')
    require(len(versions) == 1, 'Unexpected package index entry')
    return versions[0]


def point_revision(base, value):
    require(re.fullmatch(re.escape(base) + r'\.[1-9][0-9]*', value),
            'A single-package update needs the desktop version plus a positive point revision')


POINT_PACKAGES = ('apps', 'lumen')


def point_options(parser):
    group = parser.add_mutually_exclusive_group()
    for target in POINT_PACKAGES:
        group.add_argument(f'--{target}-only', dest='target', action='store_const', const=target,
                           help=f'Only update a5os-{target} on Testing')


def stage_build(root, previous=None, target=None):
    value = validate_version(VERSION.read_text().strip())
    if previous is None:
        driver_files()  # Stop on an inconsistent list before copying anything.
        versions = package_versions(value)
        dist = DIST
    else:
        point_revision(desktop_version(previous), value)
        versions = {f'a5os-{target}': value}
        dist = DIST / f'{target}-only'
    expected = {package_filename(name, revision, PACKAGES[name]): name
                for name, revision in versions.items()}
    sums = {}
    for line in (dist / 'SHA256SUMS').read_text().splitlines():
        sha, _, name = line.partition('  ./')
        require(name in expected and name not in sums and re.fullmatch('[a-f0-9]{64}', sha),
                'Unexpected package in SHA256SUMS. Run ./a5os build first.')
        sums[name] = sha
    require(sums.keys() == expected.keys(), 'Incomplete package set. Run ./a5os build first.')
    pool = root / 'pool' / public_version(value)
    pool.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=pool.parent) as tmp:
        staged = Path(tmp) / pool.name
        staged.mkdir()
        for filename, name in expected.items():
            deb = staged / filename
            sha, _ = package_digest(dist / filename, stage=deb,
                                    published=pool / filename if pool.exists() else None)
            require(sha == sums[filename], f'Checksum mismatch for {filename}')
            control = apt_pkg.TagSection(output('dpkg-deb', '-f', deb).decode())
            require(control['Package'] == name and control['Architecture'] == PACKAGES[name] and
                    control['Version'] == versions[name],
                    f'Wrong package metadata in {filename}')
            for field in ('Pre-Depends', 'Depends', 'Recommends', 'Suggests', 'Provides'):
                require(not re.search(r'(?<![\w.+-])gdm3(?![\w.+-])', control.get(field, '')),
                        f'{name} asks for GDM in {field}. A5OS sign-in is the only display manager.')
        driver, pins = b'', None
        if previous is None:
            (Path(tmp) / 'driver').mkdir()
            driver, pins = stage_driver(root, Path(tmp) / 'driver')
        if not pool.exists():
            staged.rename(pool)
    index = subprocess.check_output(['dpkg-scanpackages', '--hash', 'sha256', f'pool/{pool.name}'], cwd=root)
    if previous is not None:
        # Preserve every other signed paragraph, including old driver pins and pool paths.
        blocks = previous.split(b'\n\n')
        header = f'Package: a5os-{target}\n'.encode()
        matches = [i for i, block in enumerate(blocks) if block.startswith(header)]
        require(len(matches) == 1 and len(index.strip().split(b'\n\n')) == 1,
                'Expected exactly one application package')
        blocks[matches[0]] = index.rstrip(b'\n')
        index = b'\n\n'.join(blocks)
    if driver:
        index = index.rstrip(b'\n') + b'\n\n' + driver
    check_index(root, value, index, pins)
    return value, index


def check_index(root, value, index, pins=None):
    """Verify a complete release. Publishing also passes the pinned driver."""
    # Both suites must remain verifiable while an older stable release is live.
    # When the package set changes, list the versions that lack the new names here.
    # The driver follows its own versions, so its names come from the index. The
    # signature vouches for them after publishing compared them with the pins.
    expected = {name: arch for name, arch in PACKAGES.items() if name != MODULE}
    base = desktop_version(index)
    if base != value:
        require(value.startswith(base + '.'), 'Unexpected package index entry')
        point_revision(base, value)
    points = set()
    versions, driver = {}, {}
    for paragraph in index.decode().strip().split('\n\n'):
        fields = apt_pkg.TagSection(paragraph + "\n")
        path = fields['Filename']
        name, version, arch = fields['Package'], fields['Version'], fields['Architecture']
        require(name not in versions and '/' not in version, 'Unexpected package index entry')
        versions[name] = version
        if path.startswith('pool/nvidia/'):
            require(name not in PACKAGES and arch in (ARCH, 'all'), 'Unexpected driver package')
            driver[name] = fields['SHA256'], version, arch, path
        else:
            revision = base
            if name in {f'a5os-{target}' for target in POINT_PACKAGES} and version != base:
                point_revision(base, version)
                require(version not in points and apt_pkg.version_compare(version, value) <= 0,
                        'Unexpected package index entry')
                points.add(version)
                revision = version
            public = public_version(revision)
            require(arch == (ARCH if name == MODULE else expected.pop(name, None)) and
                    (upstream_version(version) if name in UPSTREAM or name == MODULE else version == revision),
                    'Unexpected package index entry')
            filename = original_filename if name == MODULE else package_filename
            require(path == f'pool/{public}/{filename(name, version, arch)}', 'Unexpected package path')
        sha, size = package_digest(root / path)
        require(sha == fields['SHA256'] and size == int(fields['Size']),
                f'Package integrity check failed for {path}')
    require(not expected, 'Missing package in index')
    require(base == value or value in points, 'Missing point update in index')
    if driver or MODULE in versions:
        directory = f'pool/nvidia/{driver_version(versions)}'
        for name, (_, version, arch, path) in driver.items():
            require(path == f'{directory}/{original_filename(name, version, arch)}', 'Unexpected driver path')
    if pins is not None:
        require({name: entry[:3] for name, entry in driver.items()} == pins,
                'The index does not hold exactly the pinned driver')


def read_channel(root, channel, key, *, recover=False):
    suite = SUITE + channel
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
    suite = SUITE + channel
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
        # The Ubuntu line's archive has its own directory, repository and web root.
        foreign = sorted(path.name for path in (root / 'dists').glob('*') if not path.name.startswith(SUITE))
        require(not foreign, f'{root} holds another archive with {", ".join(foreign)}. Use a separate directory.')
        keyfile = root / PUBLIC
        require(keyfile.exists() or (args.operation == 'publish' and not (root / 'dists').exists()),
                'Missing archive key')
        key, expiry = trusted_key(keyfile, args)
        current = {name: read_channel(root, name, key,
                                      recover=args.operation == 'refresh' and name == args.channel)
                   for name in CHANNELS}
        if not editing:
            for name, entry in current.items():
                print(name, f'{entry[0]}  valid through {entry[2]:%Y-%m-%d %H:%M UTC}' if entry else 'empty')
            for primary, until in expiry.items():
                print('key', primary, f'valid until {datetime.fromtimestamp(until, timezone.utc):%Y-%m-%d}'
                      if until else 'without expiry')
                if until and datetime.fromtimestamp(until, timezone.utc) - datetime.now(timezone.utc) < timedelta(days=365):
                    print('Renew this key now. Clients need an update that carries the renewed certificate.')
            require(any(current.values()), 'No channels published')
            require(all(entry[2] > datetime.now(timezone.utc) for entry in current.values() if entry),
                    'Expired channel metadata. Refresh signatures.')
            return
        if args.operation == 'publish':
            channel = 'testing'
            previous = None
            if args.target:
                entry = current[channel]
                require(entry and entry[2] > datetime.now(timezone.utc), 'Need an unexpired Testing release')
                require(apt_pkg.version_compare(VERSION.read_text().strip(), entry[0]) > 0,
                        'Testing requires a newer point version')
                previous = entry[1]
            value, index = stage_build(root, previous, args.target)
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
        if not keyfile.exists() or keyfile.read_bytes() != key:
            atomic(keyfile, key)
        write_channel(root, channel, value, index, args.signer, key)
    finally:
        os.close(lock)


def check_target():
    system = platform.freedesktop_os_release()
    require(system.get('ID') in ('debian', 'a5os') and system.get('VERSION_CODENAME') == 'forky',
            'Requires a Debian 14 (forky) target')


def channel(args):
    uri = args.uri
    parsed = urlsplit(uri)
    require(re.fullmatch(r'[A-Za-z0-9._~:/+%-]+', uri) and
            ((parsed.scheme == 'https' and parsed.hostname) or
             (parsed.scheme == 'file' and not parsed.netloc and parsed.path.startswith('/'))),
            'Use an HTTPS archive URL or an absolute file:/// path')
    key, _ = public_key(args.key.read_bytes(), args.fingerprint)
    lines = ['Types: deb', f'URIs: {uri}', f'Suites: {SUITE}{args.channel}', 'Components: main',
             f'Architectures: {ARCH}', 'Include: ' + ' '.join((*PACKAGES, *DRIVER)), 'Signed-By:']
    lines.extend(' ' + (line or '.') for line in armored(key).splitlines())
    data = MARKER + '\n'.join(lines) + '\n'
    if not args.apply:
        print(data, end='')
        return
    check_target()
    require(os.geteuid() == 0, 'Use sudo for channel --apply')
    client = runpy.run_path(str(PROJECT / 'packages/a5os-desktop/usr/share/a5os/updates.py'))
    with client['locked']():
        client['replace_source'](data)
    print(f'Enabled A5OS {args.channel}. Run ./a5os updates to review upgrades.')


def updates():
    check_target()
    installed = output('dpkg-query', '-W', '-f=${Package} ${db:Status-Status}\\n').decode()
    names = [name for name, state in (line.split() for line in installed.splitlines())
             if (name in PACKAGES or name in DRIVER) and state == 'installed']
    require(set(names) - {'xdg-desktop-portal-gnome'}, 'No installed A5OS packages')
    subprocess.run(['apt-cache', 'policy', *names], check=True)
    # Asking for the entire desktop explicitly fails while an older Include
    # hides one of its dependencies. Preview the independent first step.
    subscription = runpy.run_path(str(PROJECT / 'packages/apt-source.py'))
    if 'a5os-lumen' in names and subscription['pending'](subscription['SOURCE']):
        print('Older A5OS package list detected. Previewing the Lumen update first. '
              'Check for updates again after installation.', flush=True)
        names = ['a5os-lumen']
    subprocess.run(['apt-get', '-s', '--no-remove', '--only-upgrade', 'install', *names], check=True)


def main():
    apt_pkg.init_system()
    cli = argparse.ArgumentParser(prog='./a5os')
    actions = cli.add_subparsers(dest='action', required=True)
    version_args = actions.add_parser('version').add_mutually_exclusive_group()
    version_args.add_argument('new', nargs='?', help='A newer Debian build version')
    version_args.add_argument('--public', action='store_true', help='Print the version for release filenames and tags')
    names = actions.add_parser('filename', description='Print a download filename, or list all Debian filenames.')
    names.add_argument('artifact', nargs='?', choices=['source', 'iso', *PACKAGES])
    actions.add_parser('updates')
    client = actions.add_parser('channel', description='Print a scoped APT source or enable it on Debian 14.')
    client.add_argument('channel', choices=CHANNELS)
    client.add_argument('uri')
    client.add_argument('--key', type=Path, required=True, help='Local copy of the archive public key')
    client.add_argument('--fingerprint', type=fingerprint, required=True, action='append',
                        help='Independently verified fingerprint. Repeat during a change of keys')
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
        command.add_argument('--trust', type=fingerprint, action='append', default=[],
                             help='Another key that clients accept during a change of keys')
        if name == 'publish':
            point_options(command)
        if name == 'promote':
            command.add_argument('version')
        if name == 'refresh':
            command.add_argument('channel', choices=CHANNELS)
    args = cli.parse_args()
    if args.action == 'version':
        if args.public:
            print(public_version(VERSION.read_text().strip()))
        else:
            version(args.new)
    elif args.action == 'filename':
        filenames(args.artifact)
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
