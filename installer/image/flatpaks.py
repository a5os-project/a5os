#!/usr/bin/python3 -I
"""Record what the preinstalled Flatpaks are and where their source is.

Writes two tables. The first names each commit with its license and whether
Flathub offers its source as a bundle. The second lists every source that a
manifest inside the Flatpak names, with its checksum. This collects nothing.
It shows what a distributor still has to collect.
"""
from collections import Counter
import json
import os
from pathlib import Path
import subprocess
import sys
import xml.etree.ElementTree as ElementTree

HEADER = ('ref', 'commit', 'origin', 'version', 'license', 'license_texts', 'source', 'source_ref', 'source_commit',
          'named_sources', 'local_files')


def modules(entries):
    for entry in entries:
        if isinstance(entry, dict):
            yield entry
            yield from modules(entry.get('modules', []))


def sources(files):
    """Yield (module, type, address, checksum) for each source in a manifest."""
    for manifest in sorted(files.glob('manifest*.json')):
        for module in modules(json.loads(manifest.read_text()).get('modules', [])):
            for item in module.get('sources', []):
                if isinstance(item, dict):
                    checksum = next((f'{kind}:{item[kind]}' for kind in ('sha256', 'sha512', 'commit', 'md5')
                                     if item.get(kind)), '')
                    address = item.get('url') or item.get('path') or item.get('dest-filename') or ''
                    yield module.get('name', ''), item.get('type', ''), address, checksum


def description(files):
    licenses, versions = [], []
    for path in sorted([*files.glob('share/metainfo/*.xml'), *files.glob('share/appdata/*.xml')]):
        tree = ElementTree.parse(path)
        licenses += [item.text.strip() for item in tree.iter('project_license') if item.text]
        versions += [item.get('version', '') for item in tree.iter('release')][:1]
    return ' and '.join(dict.fromkeys(licenses)), next(iter(versions), '')


def bundle(ref, origin):
    """Ask Flathub for the source bundle of this ref. None if there is none."""
    name, arch, branch = ref.split('/')
    wanted = f'runtime/{name}.Sources/{arch}/{branch}'
    result = subprocess.run(['/usr/bin/flatpak', 'remote-info', '--system', '--show-commit', origin, wanted],
                            capture_output=True, text=True)
    return (wanted, result.stdout.strip()) if result.returncode == 0 else ('', '')


def main(output):
    base = Path('/var/lib/flatpak')
    listed = subprocess.check_output(['/usr/bin/flatpak', 'list', '--system', '--all', '--columns=ref,origin'], text=True)
    origins = dict(line.split('\t') for line in listed.splitlines())
    rows, named = [], []
    for active in sorted([*base.glob('app/*/*/*/active'), *base.glob('runtime/*/*/*/active')]):
        ref = '/'.join(active.parts[-4:-1])
        files = active / 'files'
        found = list(sources(files))
        named += [(ref, *item) for item in found]
        exact = [item for item in found if item[3] and '://' in item[2]]
        license_name, version = description(files)
        source_ref, source_commit = bundle(ref, origins[ref])
        # A local patch or build file lives only in the packager's repository.
        status = 'bundle' if source_ref else 'manifest' if exact else 'missing'
        texts = sum(path.is_file() for path in files.glob('share/licenses/**/*'))
        rows.append((ref, os.path.basename(os.readlink(active)), origins[ref], version, license_name or 'not stated',
                     str(texts), status, source_ref, source_commit, str(len(exact)), str(len(found) - len(exact))))
    output.mkdir(exist_ok=True)
    for name, header, table in (('flatpaks.tsv', HEADER, rows),
                                ('flatpak-sources.tsv', ('ref', 'module', 'type', 'address', 'checksum'), named)):
        with (output / name).open('w') as data:
            for row in (header, *table):
                data.write('\t'.join(' '.join(str(field).split()) for field in row) + '\n')
    print('Flatpak sources:', dict(Counter(row[6] for row in rows)))


if __name__ == '__main__':
    main(Path(sys.argv[1]))
