#!/usr/bin/python3 -I
"""Prove where everything in an image root came from. Fail on anything from Ubuntu.

Every installed package must be in the pinned Debian indexes or in the A5OS
candidate, with the exact version. Files of Debian packages must match their
checksums. All other files, including configuration, are searched for Ubuntu paths, compilers, signers
and archives, which also catches A5OS executables built on Ubuntu.
"""
import argparse
from concurrent.futures import ProcessPoolExecutor
from functools import lru_cache
import hashlib
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import sys

FORBIDDEN = re.compile(
    r'ubuntu-.*|.*-ubuntu(-.*)?|yaru-.*|fonts-ubuntu.*|snapd.*|gnome-software-plugin-snap|casper|subiquity.*'
    r'|update-manager.*|update-notifier.*|a5os-nvidia|nvidia-driver.*|nvidia-kernel.*|apport.*|landscape-.*|gdm3|gnome|gnome-core|task-gnome-desktop|a5os-standin')
# An installed system unlocks its disk with dracut and is never a live system.
DESKTOP_FORBIDDEN = re.compile(r'initramfs-tools.*|cryptsetup-initramfs|live-.*')
STANDIN = {'gdm3', 'gnome-core', 'a5os-standin'}
UBUNTU_PATH = re.compile(r'ubuntu|yaru|canonical|snapd|(^|/)casper(/|$)', re.I)
UBUNTU_BYTES = re.compile(
    rb'GCC: \([^)]*Ubuntu|Ubuntu clang version|"os":"ubuntu"'
    rb'|(?:archive|security|ports|esm|old-releases)\.ubuntu\.com|ppa\.launchpad')
# Canonical signs kernels, modules and boot loaders. Its name also appears in
# plain lists of hardware vendors, so look only where a signature can be.
SIGNED = re.compile(rb'Canonical Ltd\.')
# Debian's apparmor package writes this empty tunable on every system.
GENERATED = {'etc/apparmor.d/tunables/home.d/ubuntu': 'apparmor'}
# Checked in other ways: package database, signed indexes and package archives.
ELSEWHERE = ('var/lib/dpkg/', 'var/lib/apt/lists/', 'var/cache/apt/archives/')
# A5OS cannot offer the complete source of Flathub's apps and runtimes yet, so
# no image may contain one. Look for deployed files, for references and for the
# commits of any OSTree repository, wherever it is.
FLATPAK = re.compile(r'(^|/)flatpak/(app|runtime)/[^/]+/|(^|/)flatpak/repo/refs/(heads|remotes|mirrors)/.*[^/]$'
                     r'|(^|/)objects/[0-9a-f]{2}/[0-9a-f]{62}\.commit')


def records(text):
    for block in text.split('\n\n'):
        fields = dict(re.findall(r'^([A-Za-z0-9-]+): *(.*)$', block, re.M))
        if 'Package' in fields:
            yield fields


def digest(path):
    with open(path, 'rb') as data:
        return hashlib.file_digest(data, 'sha256').hexdigest()


def debian_index(lists):
    index = {}
    files = [p for p in lists.iterdir() if '_Packages' in p.name]
    if not files:
        sys.exit(f'No package indexes in {lists}')
    for path in files:
        text = subprocess.check_output(['/usr/lib/apt/apt-helper', 'cat-file', path], text=True)
        suite = path.name.split('_dists_')[1].split('_')[0]
        for item in records(text):
            index[item['Package'], item['Version'], item['Architecture']] = (suite, item['SHA256'])
    return index


def candidate(debs):
    index = {}
    for path in sorted(debs.glob('*.deb')):
        fields = next(records(subprocess.check_output(['dpkg-deb', '-f', path], text=True)))
        index[fields['Package'], fields['Version'], fields['Architecture']] = ('a5os', digest(path))
    return index


def diversions(root):
    """Map each diverted path to its new place and the package behind that."""
    path = root / 'var/lib/dpkg/diversions'
    lines = path.read_text().splitlines() if path.exists() else []
    return {old.lstrip('/'): (new.lstrip('/'), package)
            for old, new, package in zip(lines[::3], lines[1::3], lines[2::3])}


def check_package(root, info, moved):
    """Return the verified files of one package and any that differ."""
    good, bad = [], []
    # Another package can take over a file. Then only the list is updated.
    owned = {line.lstrip('/') for line in info.with_suffix('.list').read_text().splitlines()}
    for line in info.read_text().splitlines():
        expected, name = line.split(maxsplit=1)
        if name not in owned:
            continue
        place, package = moved.get(name, (name, None))
        if package == info.name.removesuffix('.md5sums').split(':')[0]:
            place = name
        path = root / place
        try:
            with open(path, 'rb') as data:
                actual = hashlib.file_digest(data, 'md5').hexdigest()
        except FileNotFoundError:
            bad.append(('missing', place))
            continue
        if actual == expected:
            good.append(place)
        else:
            bad.append(('changed', place))
    return good, bad


def suspicious(path):
    data = Path(path).read_bytes()
    found = UBUNTU_BYTES.search(data)
    if not found and (data.startswith(b'MZ') or b'~Module signature appended~' in data[-64:]):
        found = SIGNED.search(data)
    return found and found[0].decode(errors='replace')[:60]


def scan(root, names):
    return [(name, hit) for name in names if (hit := suspicious(root / name))]


def chunks(items, size):
    return [items[i:i + size] for i in range(0, len(items), size)]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('root', type=Path)
    parser.add_argument('--kind', choices=('console', 'desktop'), required=True)
    parser.add_argument('--lists', type=Path, required=True)
    parser.add_argument('--debs', type=Path)
    parser.add_argument('--output', type=Path, required=True, help='directory for the manifests')
    parser.add_argument('--foreign', type=Path, required=True, help='paths that may not exist')
    parser.add_argument('--exclude', type=Path, help='package names that may not be installed')
    parser.add_argument('--drivers', type=Path, help='offline driver repository on the medium')
    parser.add_argument('--pins', type=Path, help='list of pinned driver packages')
    parser.add_argument('--firmware', type=Path, help='package list whose licenses to collect')
    parser.add_argument('--pruned', action='append', default=[], help='path deliberately removed after installation')
    parser.add_argument('--test', action='store_true', help='allow the labelled stand-in desktop')
    parser.add_argument('--record', type=Path, help='with --test, write the problems here and continue')
    args = parser.parse_args()
    if args.record and not args.test:
        parser.error('Only a test image can continue with problems')
    root = args.root.resolve(strict=True)
    errors = []

    excluded = set() if args.test or not args.exclude else {
        s for s in args.exclude.read_text().split('\n') if s and not s.startswith('#')}
    known = debian_index(args.lists)
    a5os = candidate(args.debs) if args.debs else {}
    packages, debian = [], set()
    for item in records((root / 'var/lib/dpkg/status').read_text()):
        name, version = item['Package'], item.get('Version', '')
        state = item['Status'].split()[-1]
        if state != 'installed':
            errors.append(f'Package {name} is {state}')
            continue
        source = known.get((name, version, item['Architecture'])) or a5os.get((name, version, item['Architecture']))
        if source is None:
            errors.append(f'Package {name} {version} is in neither Debian nor the A5OS candidate')
            continue
        if source[0] != 'a5os':
            debian.add(name)
        allowed = args.test and name in STANDIN
        if ((FORBIDDEN.fullmatch(name) and not allowed) or name in excluded or 'ubuntu' in version.lower()
                or (args.kind == 'desktop' and DESKTOP_FORBIDDEN.fullmatch(name))):
            errors.append(f'Package {name} {version} may not be in the {args.kind}')
        packages.append((name, version, item['Architecture'], *source))

    for line in args.foreign.read_text().split():
        if os.path.lexists(root / line):
            errors.append(f'Forbidden path /{line}')
    moved = diversions(root)
    sums = [path for path in (root / 'var/lib/dpkg/info').glob('*.md5sums')
            if path.stem.split(':')[0] in debian]
    links = {line.lstrip('/') for path in (root / 'var/lib/dpkg/info').glob('*.list')
             if path.stem.split(':')[0] in debian for line in path.read_text().splitlines()}

    @lru_cache(maxsize=None)
    def real(folder):
        return os.path.relpath(os.path.realpath(root / folder), root)

    def canonical(name):
        """Resolve merged directories such as /lib, but not the file itself."""
        folder, _, leaf = name.rpartition('/')
        return os.path.normpath(os.path.join(real(folder), leaf))

    with ProcessPoolExecutor(min(8, os.cpu_count() or 1)) as pool:
        verified = set()
        for good, bad in pool.map(check_package, [root] * len(sums), sums, [moved] * len(sums), chunksize=8):
            verified.update(map(canonical, good))
            errors += [f'Debian file {state} /{name}' for state, name in bad
                       if not (state == 'missing' and any(f'/{p}' in f'/{name}/' for p in args.pruned))]
        packaged_links = {canonical(name) for name in links}
        others, unowned = [], []
        flatpaks = []
        for folder, folders, names in os.walk(root):
            for name in names + [d for d in folders if os.path.islink(os.path.join(folder, d))]:
                path = os.path.join(folder, name)
                relative = os.path.relpath(path, root)
                if FLATPAK.search(relative):
                    flatpaks.append(relative)
                if relative.startswith(ELSEWHERE) or relative in verified:
                    continue
                if name.endswith('.pyc') and os.path.basename(folder) == '__pycache__':
                    # Bytecode compiled during installation follows its source.
                    source = os.path.join(os.path.dirname(os.path.dirname(relative)), name.split('.')[0] + '.py')
                    if source in verified:
                        continue
                if stat.S_ISREG(os.lstat(path).st_mode):
                    others.append(relative)
                elif relative in packaged_links:
                    continue
                if relative not in packaged_links:
                    unowned.append(relative)
                    if UBUNTU_PATH.search(relative) and GENERATED.get(relative) not in debian:
                        errors.append(f'Ubuntu path /{relative}')
        if flatpaks:
            errors.append(f'Flatpak content without complete source: {len(flatpaks)} files such as /{min(flatpaks)}')
        for found in pool.map(scan, *zip(*((root, part) for part in chunks(others, 200)))):
            errors += [f'Ubuntu content in /{name}: {hit}' for name, hit in found]
    for path in (root / 'var/cache/apt/archives').glob('*.deb'):
        if digest(path) not in {value[1] for value in known.values()}:
            errors.append(f'Cached package {path.name} is not from the pinned Debian archive')

    if args.drivers:
        pins = {line.split()[0]: 'nvidia' for line in args.pins.read_text().splitlines() if line and line[0] != '#'}
        origin = {value[1]: value[0] for value in (*known.values(), *a5os.values())} | pins
        rows = []
        for path in sorted(args.drivers.glob('*.deb')):
            sha = digest(path)
            if sha not in origin:
                errors.append(f'Driver package {path.name} is neither pinned nor from Debian')
                continue
            # APT writes the colon of an epoch as %3a in file names.
            name, version, arch = path.stem.replace('%3a', ':').split('_')
            rows.append((name, version, arch, origin[sha], sha))
        missing = set(pins) - {row[4] for row in rows}
        if missing:
            errors.append(f'{len(missing)} pinned driver packages are missing')

    args.output.mkdir(parents=True, exist_ok=True)
    prefix = args.output / args.kind
    Path(f'{prefix}.packages.tsv').write_text(
        'package\tversion\tarchitecture\tarchive\tsha256\n' + ''.join('\t'.join(p) + '\n' for p in sorted(packages)))
    if args.drivers:
        (args.output / 'drivers.packages.tsv').write_text(
            'package\tversion\tarchitecture\tarchive\tsha256\n' + ''.join('\t'.join(row) + '\n' for row in rows))
    Path(f'{prefix}.generated.txt').write_text(''.join(f'/{p}\n' for p in sorted(unowned)))
    if args.firmware:
        licenses = args.output / 'licenses'
        shutil.rmtree(licenses, ignore_errors=True)
        licenses.mkdir()
        installed = {p[0]: p for p in packages}
        rows = []
        for name in (s for s in args.firmware.read_text().split('\n') if s and not s.startswith('#')):
            text = Path(os.path.realpath(root / 'usr/share/doc' / name / 'copyright'))
            if name not in installed:
                errors.append(f'Firmware package {name} is not installed')
            elif not text.is_file() or root not in text.parents or not text.stat().st_size:
                errors.append(f'Firmware package {name} has no license text')
            else:
                shutil.copyfile(text, licenses / f'{name}.txt')
                rows.append('\t'.join((*installed[name], digest(text))) + '\n')
        (licenses / 'firmware.tsv').write_text(
            'package\tversion\tarchitecture\tarchive\tsha256\tlicense_sha256\n' + ''.join(rows))

    if errors:
        print('\n'.join(errors[:60]), file=sys.stderr)
        if args.record:
            with args.record.open('a') as record:
                record.writelines(f'{args.kind}: {error}\n' for error in errors)
            print(f'{len(errors)} provenance problems recorded for this test image')
            return
        sys.exit(f'{len(errors)} provenance problems in the {args.kind}')
    print(f'{args.kind}: {len(debian)} Debian and {len(packages) - len(debian)} A5OS packages verified, '
          f'{len(verified)} Debian files match, {len(others)} other files searched, nothing from Ubuntu.')


if __name__ == '__main__':
    main()
