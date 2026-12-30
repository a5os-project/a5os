#!/usr/bin/python3 -I
"""Write the notices for the Rust crates compiled into a package.

Rust links its crates statically, so each package carries their license terms.
Writes the copyright file and the crates' terms to a documentation directory,
from the crates that Cargo unpacked for the build and in a fixed order.
"""
import argparse
import gzip
import json
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
NAMES = re.compile(r'(un)?licen[cs]e|copying|copyright|notice|ofl', re.I)


def crates(manifest, programs=()):
    """Return {(name, version): (license, url, directory)} for what gets linked in.

    Follows normal dependencies from the workspace, or only from the named
    programs. Development and build dependencies are not in the binary.
    """
    metadata = json.loads(subprocess.check_output(
        ['cargo', 'metadata', '--locked', '--format-version', '1',
         '--filter-platform', 'x86_64-unknown-linux-gnu', '--manifest-path', manifest]))
    packages = {package['id']: package for package in metadata['packages']}
    nodes = {node['id']: node for node in metadata['resolve']['nodes']}
    pending = [member for member in metadata['workspace_members']
               if not programs or packages[member]['name'] in programs]
    if programs and len(pending) != len(programs):
        raise ValueError(f'{manifest} does not contain all of {programs}')
    seen = set(pending)
    while pending:
        for dependency in nodes[pending.pop()]['deps']:
            if any(kind['kind'] is None for kind in dependency['dep_kinds']) and dependency['pkg'] not in seen:
                seen.add(dependency['pkg'])
                pending.append(dependency['pkg'])
    local = Path(metadata['workspace_root'])
    found = {}
    for package in (packages[identity] for identity in seen):
        directory = Path(package['manifest_path']).parent
        # Skip the project's own crates, but not third-party ones it vendors.
        if package['source'] or (directory.is_relative_to(local) and 'vendor' in directory.relative_to(local).parts):
            found[package['name'], package['version']] = (
                package['license'] or 'see the license file', package['repository'] or '', directory)
    return found


def render(found):
    """List every crate, then each distinct license text once."""
    lines, texts = [], {}
    for (name, version), (terms, url, directory) in sorted(found.items()):
        files = sorted(path for path in directory.iterdir() if path.is_file() and NAMES.match(path.name)
                       and path.suffix not in ('.rs', '.toml', '.json'))
        note = '' if files else '  (the crate has no license file)'
        lines.append(f'{name} {version}  {terms}  {url}{note}\n')
        for path in files:
            texts.setdefault(path.read_text(errors='replace').strip(), []).append(f'{name} {version}')
    blocks = [f'\n{"=" * 72}\n{", ".join(dict.fromkeys(users))}\n\n{text}\n' for text, users in texts.items()]
    return 'Rust crates compiled into this software\n\n' + ''.join(lines) + ''.join(blocks)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('manifest', type=Path, help="The build's Cargo.toml")
    parser.add_argument('directory', type=Path, help='usr/share/doc/PACKAGE in the staged package')
    parser.add_argument('programs', nargs='*', help='Workspace members in the package, all by default')
    parser.add_argument('--license', type=Path, default=ROOT / 'LICENSE', help="The program's own license")
    parser.add_argument('--also', type=Path, help='Additional workspace staged in the same package')
    args = parser.parse_args()
    found = crates(args.manifest, args.programs)
    if args.also:
        found.update(crates(args.also))
    text = render(found).encode()
    args.directory.mkdir(parents=True, exist_ok=True)
    (args.directory / 'copyright').write_bytes(args.license.read_bytes())
    with (args.directory / 'third-party-licenses.gz').open('wb') as raw, \
            gzip.GzipFile(filename='', mode='wb', fileobj=raw, mtime=0) as out:
        out.write(text)


if __name__ == '__main__':
    try:
        main()
    except (OSError, ValueError, KeyError, subprocess.CalledProcessError) as error:
        sys.exit(f'notices: {error}')
