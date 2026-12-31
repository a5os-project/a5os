#!/usr/bin/python3 -I
"""Collect the corresponding source and the notices for a release.

Debian lets A5OS ship its binaries, but whoever distributes an ISO has to offer
the matching source themselves. A link to Debian is not enough, because testing
drops old versions within days. This gathers, for the exact release:

  a5os/      the A5OS commit and the crates compiled into its programs
  ghostty/   every archive the package is built from
  starship/  the pinned prompt source and its locked crates
  cli-tools/  GitHub CLI and Hyperfine sources and Hyperfine crates
  flow/ sculta/   the pinned upstream commit and its crates
  nvidia/    NVIDIA's license agreement and the source of the kernel modules
  debian/    the source package of every Debian binary that A5OS distributes
  NOTICES.txt     license terms of the statically linked Rust crates
  PACKAGES.sha256 the packages that all of this belongs to

Run it in a forky container or VM with git, cargo and dpkg-dev, as an ordinary
user. It writes only to a new output directory. Without --media it covers the APT
archive. Give the medium's records to cover an ISO as well. Publish the result
next to the files for as long as they are offered.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import runpy
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[1]
components = runpy.run_path(str(ROOT / 'packages/components.py'))
WORKSPACES = (*components['PROJECTS'].values(), 'desktop', 'display-manager', 'installer')
KEYRING = '/usr/share/keyrings/debian-archive-keyring.gpg'
notices = runpy.run_path(str(ROOT / 'packages/notices.py'))
release = runpy.run_path(str(ROOT / 'release.py'))


def run(*command, **options):
    return subprocess.run(command, check=True, **options)


def output(*command, **options):
    return run(*command, stdout=subprocess.PIPE, text=True, **options).stdout


def pinned(path, pattern):
    match = re.search(pattern, (ROOT / path).read_text(), re.M)
    if not match:
        raise ValueError(f'No upstream commit in {path}')
    return match[1]


def archive(source, commit, prefix, target, folders=(), paths=()):
    """Write a reproducible archive of one commit."""
    tar = target / f'{prefix}.tar'
    run('git', '-C', source, 'archive', f'--prefix={prefix}/', '-o', tar, commit, *paths)
    if folders:
        # git archive omits the verified component exports. Include them at
        # their build paths so the corresponding source also works offline.
        run('tar', '--append', '--file', tar, '--sort=name', '--owner=0', '--group=0',
            '--numeric-owner', '--mode=u+rwX,go+rX,go-w', '--mtime=@0', '--exclude=target',
            '--exclude=dist', '--exclude=__pycache__', f'--transform=s,^,{prefix}/,',
            '-C', source, *folders)
    run('gzip', '-n', tar)


def crates(manifest, name, target, found, programs=()):
    """Vendor a lockfile's crates. Cargo checks each one against the lockfile."""
    with TemporaryDirectory(dir=target) as tmp:
        vendor = Path(tmp) / f'{name}-crates'
        run('cargo', 'vendor', '--quiet', '--locked', '--versioned-dirs', '--manifest-path', manifest, vendor,
            stdout=subprocess.DEVNULL)
        run('tar', '--sort=name', '--owner=0', '--group=0', '--numeric-owner', '--mtime=@0', '-C', tmp,
            '-I', 'xz -T4', '-cf', target / f'{vendor.name}.tar.xz', vendor.name)
    # Render now. A temporary checkout is gone by the end.
    found[name] = notices['render'](notices['crates'](manifest, programs))


def starship(target, found):
    """Ship the same verified source crate and lockfile used by a5os-apps."""
    target.mkdir()
    source = output(ROOT / 'packages/starship/fetch', target).strip()
    with TemporaryDirectory() as tmp:
        run('tar', '-xzf', source, '-C', tmp, '--strip-components=1')
        crates(Path(tmp) / 'Cargo.toml', 'starship', target, found)
        found['starship'] = (Path(tmp) / 'LICENSE').read_text() + '\n' + found['starship']


def nvidia(target):
    """Offer what goes with the driver. The module package holds its full source.

    The kernel it is built for comes with the image's Debian sources, and our
    build script with the A5OS commit.
    """
    pins = release['driver_files']()
    if not pins:
        return
    target = target / pins['nvidia-driver'][1]
    target.mkdir(parents=True)
    for name in ('nvidia-driver', 'nvidia-kernel-open-dkms'):
        sha, version, arch = pins[name]
        deb = release['NVIDIA_CACHE'] / release['original_filename'](name, version, arch)
        if release['package_digest'](deb)[0] != sha:
            raise ValueError(f'{deb.name} does not match its pin. Run packages/nvidia/fetch.')
        if name == 'nvidia-driver':
            files = subprocess.run(['dpkg-deb', '--fsys-tarfile', deb], check=True, stdout=subprocess.PIPE).stdout
            text = subprocess.run(['tar', '-xO', './usr/share/doc/nvidia-driver/copyright'], input=files, check=True,
                                  stdout=subprocess.PIPE).stdout
            if b'LICENSE' not in text.upper():
                raise ValueError(f'No license agreement in {deb.name}')
            (target / 'LICENSE.txt').write_bytes(text)
        else:
            shutil.copy(deb, target)


def binaries(media):
    """Read the package records that the image build puts on the medium."""
    settings = dict(re.findall(r'^(A5OS_\w*SNAPSHOT)=(\d{8}T\d{6}Z)$', (media / 'inputs.env').read_text(), re.M))
    names = set()
    for kind in ('console', 'desktop'):
        header, *rows = (media / f'{kind}.packages.tsv').read_text().splitlines()
        if header.split('\t')[:4] != ['package', 'version', 'architecture', 'archive']:
            raise ValueError(f'Unexpected columns in {kind}.packages.tsv')
        names.update(tuple(row.split('\t')[:2]) for row in rows if row.split('\t')[3] != 'a5os'
                     and row.split('\t')[0] not in release['DRIVER'])
    if not names:
        raise ValueError('The records list no Debian packages')
    return names, settings['A5OS_SNAPSHOT'], settings['A5OS_SECURITY_SNAPSHOT']


def debian(media, target):
    """Download each binary's source package through Debian's signed indexes."""
    if media:
        names, snapshot, security = binaries(media)
    else:
        snapshot = security = pinned('packages/xdg-desktop-portal-gnome/build-deb',
                                     r'archive/debian/(\d{8}T\d{6}Z)/')
        names = set()
    # The portal package holds Debian's own program.
    portal = pinned('packages/xdg-desktop-portal-gnome/VERSION', r'^(.+)\+a5os\d+$')
    wanted = {('xdg-desktop-portal-gnome', portal)}
    with TemporaryDirectory() as tmp:
        root = Path(tmp)
        for name in ('lists/partial', 'cache/archives/partial', 'empty'):
            (root / name).mkdir(parents=True)
        (root / 'status').touch()
        host = 'https://snapshot.debian.org/archive'
        (root / 'sources.list').write_text(''.join(
            f'{kind} [check-valid-until=no signed-by={KEYRING}] {host}/{path} '
            'main contrib non-free non-free-firmware\n' for kind in ('deb', 'deb-src') for path in (
                f'debian/{snapshot}/ forky', f'debian/{snapshot}/ forky-updates',
                f'debian-security/{security}/ forky-security')))
        (root / 'apt.conf').write_text(f'''
Dir::Etc::parts "{root}/empty";
Dir::Etc::main "/dev/null";
Dir::Etc::sourcelist "{root}/sources.list";
Dir::Etc::sourceparts "{root}/empty";
Dir::State::lists "{root}/lists";
Dir::State::status "{root}/status";
Dir::Cache "{root}/cache";
Acquire::Languages "none";
Acquire::Retries "5";
''')
        env = {**os.environ, 'APT_CONFIG': str(root / 'apt.conf'), 'LC_ALL': 'C'}
        run('apt-get', '-qq', '--error-on=any', 'update', env=env)

        def records(*command):
            for block in output(*command, env=env).split('\n\n'):
                fields = dict(re.findall(r'^([\w-]+): (.*)$', block, re.M))
                if fields:
                    yield fields

        listed = [f'{name}={version}' for name, version in sorted(names)]
        for fields in records('apt-cache', 'show', *listed) if listed else ():
            key = fields['Package'], fields['Version']
            if key not in names:
                continue
            names.discard(key)
            source, version = re.fullmatch(r'(\S+)(?: \((\S+)\))?', fields.get('Source', key[0])).groups()
            wanted.add((source, version or key[1]))
            # Sources of code copied into this binary, such as the installer's.
            wanted.update(re.findall(r'(\S+) \(= ([^)]+)\)', fields.get('Built-Using', '')))
        if names:
            raise ValueError(f'{len(names)} packages are not in the {snapshot} snapshot, such as {sorted(names)[:5]}')
        known = {(fields['Package'], fields['Version'])
                 for fields in records('apt-cache', 'showsrc', *sorted({source for source, _ in wanted}))}
        if missing := sorted(wanted - known):
            raise ValueError(f'{len(missing)} sources are not in the {snapshot} snapshot, such as {missing[:5]}')
        target.mkdir()
        run('apt-get', '-qq', 'source', '--download-only', '--only-source',
            *(f'{source}={version}' for source, version in sorted(wanted)), cwd=target, env=env)
    return len(wanted)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('output', type=Path, help='New directory for the source release')
    release['point_options'](parser)
    parser.add_argument('--media', type=Path, help="The medium's a5os directory with its package records")
    parser.add_argument('--packages', type=Path, default=ROOT / 'dist/SHA256SUMS', help="The release's package manifest")
    parser.add_argument('--ghostty', type=Path, default=ROOT / 'dist/ghostty/sources', help='Verified Ghostty sources')
    args = parser.parse_args()
    if os.geteuid() == 0:
        parser.error('Run as an ordinary user')
    if args.target and args.media:
        parser.error('A point update cannot cover installation media')
    if output('git', '-C', ROOT, 'status', '--porcelain'):
        raise ValueError('Commit or remove local changes. The source has to match the build.')
    lumen = args.target == 'lumen'
    components['prepare'](json.loads(components['LOCK'].read_text()), only='lumen' if lumen else None)
    value = release['VERSION'].read_text().strip()
    wanted = {release['package_filename'](name, revision, release['PACKAGES'][name])
              for name, revision in release['package_versions'](value).items()}
    if args.target:
        wanted = {release['package_filename'](f'a5os-{args.target}', value, release['ARCH'])}
    if {line.partition('  ./')[2] for line in args.packages.read_text().splitlines()} != wanted:
        raise ValueError(f'{args.packages} is not the manifest of {value}')
    args.output.mkdir(parents=True)
    out = args.output.resolve()
    shutil.copy(args.packages, out / 'PACKAGES.sha256')
    # Fail on a wrong image record before the long downloads.
    count = 0 if args.target else debian(args.media and args.media.resolve(), out / 'debian')
    name = output(ROOT / 'a5os', 'filename', 'source').strip().removesuffix('.tar.gz')
    found = {}
    (out / 'a5os').mkdir()
    folders = ('lumen',) if lumen else components['PROJECTS'].values()
    # Include the builder and its version inputs without the desktop artwork.
    paths = ('LICENSE', 'VERSION', 'components.lock', 'a5os', 'release.py', 'packages/components.py',
             'packages/a5os-lumen', 'packages/apt-source.py', 'packages/notices.py', 'packages/nvidia/files',
             'packages/*/VERSION') if lumen else ()
    archive(ROOT, 'HEAD', name, out / 'a5os', folders, paths)
    workspaces = {'apps': ('apps', 'desktop'), 'lumen': ('lumen',)}
    for workspace in workspaces.get(args.target, WORKSPACES):
        crates(ROOT / workspace / 'Cargo.toml', workspace, out / 'a5os', found)
    if not args.target:
        for project, url, commit, programs in (
                ('flow', 'https://github.com/andershfranzen/flow-torrent',
                 pinned('packages/flow-torrent/build-deb', r'^commit=([0-9a-f]{40})$'), ()),
                ('sculta', 'https://github.com/wrong-nebula/sculta',
                 pinned('packages/sculta/copyright', r'^Source: .*/([0-9a-f]{40})$'), ('sculta-cli', 'sculta-mcp'))):
            target = out / project
            target.mkdir()
            with TemporaryDirectory(dir=out) as tmp:
                run('git', 'init', '-q', '--bare', tmp)
                run('git', '-C', tmp, 'fetch', '-q', '--depth=1', url, commit)
                run('git', '-C', tmp, 'worktree', 'add', '-q', '--detach', f'{tmp}/tree', commit)
                archive(tmp, commit, f'{project}-{commit}', target)
                crates(Path(tmp) / 'tree/Cargo.toml', project, target, found, programs)
    if not lumen:
        starship(out / 'starship', found)
        tools = out / 'cli-tools'
        run(ROOT / 'packages/cli-tools/fetch', tools)
        with TemporaryDirectory() as tmp:
            for source in sorted(tools.glob('*.tar.gz')):
                run('tar', '-xzf', source, '-C', tmp)
            found['gh'] = next(Path(tmp).glob('cli-*/LICENSE')).read_text()
            hyperfine = next(Path(tmp).glob('hyperfine-*'))
            crates(hyperfine / 'Cargo.toml', 'hyperfine', tools, found)
            found['hyperfine'] = (hyperfine / 'LICENSE-MIT').read_text() + '\n' + found['hyperfine']
    if not args.target:
        nvidia(out / 'nvidia')
        (out / 'ghostty').mkdir()
        for line in (ROOT / 'packages/ghostty/sources').read_text().splitlines():
            sha, _, url = line.split()
            source = args.ghostty / url.rsplit('/', 1)[1]
            if hashlib.sha256(source.read_bytes()).hexdigest() != sha:
                raise ValueError(f'{source} does not match its pin. Run packages/ghostty/fetch.')
            shutil.copy(source, out / 'ghostty')
    (out / 'NOTICES.txt').write_text('\n\n'.join(f'##### {title}\n\n{text}' for title, text in found.items()))
    with (out / 'SHA256SUMS').open('w') as sums:
        for path in sorted(path for path in out.rglob('*') if path.is_file() and path.name != 'SHA256SUMS'):
            with path.open('rb') as handle:
                sums.write(f'{hashlib.file_digest(handle, "sha256").hexdigest()}  ./{path.relative_to(out)}\n')
    print(f'{count} Debian source packages and {len(found)} sets of crates in {out}')
    if not args.media:
        print('This covers the listed APT packages. An ISO also needs --media.')


if __name__ == '__main__':
    try:
        main()
    except (OSError, ValueError, KeyError, subprocess.CalledProcessError) as error:
        sys.exit(f'A5OS sources: {error}')
