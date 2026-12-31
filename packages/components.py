#!/usr/bin/python3 -I
"""Materialize the public application sources pinned by this A5OS checkout."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
LOCK = ROOT / 'components.lock'
PROJECTS = {'a5os-apps': 'apps', 'a5os-ui': 'a5os-ui', 'a5snap': 'a5snap',
            'harbor': 'harbor', 'lumen': 'lumen'}


def digest(directory):
    """Cover source paths, executable bits and contents, including hidden files."""
    total = hashlib.sha256()
    for folder, dirs, files in directory.walk():
        if folder == directory:
            dirs[:] = [name for name in dirs if name not in ('target', 'dist')]
        dirs[:] = sorted(name for name in dirs if name != '__pycache__')
        for name in sorted(files):
            path = folder / name
            if path.is_symlink() or not path.is_file():
                raise ValueError(f'Unexpected file type in {path}')
            total.update(str(path.relative_to(directory)).encode() + b'\0')
            total.update(b'x' if path.stat().st_mode & 0o100 else b'-')
            total.update(hashlib.sha256(path.read_bytes()).digest())
    return total.hexdigest()


def export(name, commit, tmp):
    if not re.fullmatch('[a-f0-9]{40}', commit):
        raise ValueError(f'Expected a full Git commit for {name}')
    url = f'https://github.com/a5os-project/{name}.git'
    repo = Path(tmp) / 'repo'
    subprocess.run(['git', 'init', '-q', '--bare', repo], check=True)
    subprocess.run(['git', '-C', repo, 'fetch', '-q', '--depth=1', '--no-tags', url, commit], check=True)
    archive = Path(tmp) / 'source.tar'
    subprocess.run(['git', '-C', repo, 'archive', '-o', archive, commit], check=True)
    source = Path(tmp) / 'source'
    source.mkdir()
    # Use extraction time for Cargo when switching between revisions.
    subprocess.run(['tar', '-mxf', archive, '-C', source], check=True)
    return source


def prepare(lock, root=ROOT, offline=False, only=None):
    if set(lock) != set(PROJECTS):
        raise ValueError('Expected exactly the five application repositories in components.lock')
    for name, folder in PROJECTS.items():
        if only and name != only:
            continue
        dest = root / folder
        pin = lock[name]
        if not re.fullmatch('[a-f0-9]{40}', pin['commit']):
            raise ValueError(f'Invalid commit for {name}')
        if not dest.exists() and not offline:
            with tempfile.TemporaryDirectory(dir=root) as tmp:
                source = export(name, pin['commit'], tmp)
                if digest(source) != pin['sha256']:
                    raise ValueError(f'Unexpected source digest for {name}')
                source.rename(dest)
        if not dest.is_dir() or digest(dest) != pin['sha256']:
            raise ValueError(f'{dest} is missing, modified or stale. Move it aside and run make sources.')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--offline', action='store_true', help='only check existing sources')
    mode.add_argument('--pin', choices=PROJECTS, help='record a published revision without replacing any checkout')
    parser.add_argument('--only', choices=PROJECTS, help='prepare a single build input')
    parser.add_argument('commit', nargs='?')
    args = parser.parse_args()
    if bool(args.pin) != bool(args.commit) or (args.only and args.pin):
        parser.error('Use --pin REPOSITORY COMMIT')
    lock = json.loads(LOCK.read_text())
    if args.pin:
        with tempfile.TemporaryDirectory() as tmp:
            source = export(args.pin, args.commit, tmp)
            lock[args.pin] = dict(commit=args.commit, sha256=digest(source))
        LOCK.write_text(json.dumps(lock, indent=2, sort_keys=True) + '\n')
    else:
        prepare(lock, offline=args.offline, only=args.only)


if __name__ == '__main__':
    try:
        main()
    except (OSError, ValueError, KeyError, TypeError, subprocess.CalledProcessError) as error:
        sys.exit(f'A5OS components: {error}')
