"""Render reviewed release notes identically in CI, Git archives and offline builds."""
import argparse
from html import escape
import json
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]
SECTIONS = ('highlights', 'fixes')


def validate(notes):
    if not isinstance(notes, dict) or set(notes) != set(SECTIONS):
        raise ValueError('Expected highlights and fixes lists')
    seen = set()
    for section in SECTIONS:
        lines = notes[section]
        if not isinstance(lines, list) or len(lines) > 6:
            raise ValueError(f'Expected at most six entries in {section}')
        for line in lines:
            if (not isinstance(line, str) or not line.isprintable() or not 1 <= len(line) <= 180
                    or line.strip() != line or line in seen):
                raise ValueError(f'Invalid or repeated {section} entry')
            seen.add(line)
    if not seen:
        raise ValueError('Empty release notes')
    return notes


def draft(subjects):
    """Editorial suggestions only. Never copy Git history into shipped packages."""
    notes = {section: [] for section in SECTIONS}
    for subject in subjects:
        line = ' '.join(subject.split())
        if not line or len(line) > 180 or not line.isprintable():
            continue
        if re.search(r'^(ci|docs|chore|build|merge|bump|pin|check|record)\b|\b(tests?|fixtures?|CI)\b', line, re.I):
            continue
        key = 'fixes' if re.match(r'^(fix(es)?|repair|prevent|avoid|restore|correct|stop)\b', line, re.I) else 'highlights'
        if len(notes[key]) < 6 and line not in notes[key]:
            notes[key].append(line)
    return notes


def summary(version, notes, before):
    print(f'## A5OS Horizon · Build {version.split("+debian14.")[-1]}')
    if notes:
        for section in SECTIONS:
            if notes[section]:
                print(f'\n### {section.title()}\n')
                for line in notes[section]:
                    print(f'- {escape(line)}')
    else:
        print(f'\nNo reviewed notes for `notes/{version}.json`. Settings will show package details.')
    if before:
        if not re.fullmatch('[0-9a-f]{40}', before):
            raise ValueError('Expected the previous push SHA')
        commits = 'HEAD' if before == '0' * 40 else f'{before}..HEAD'
        subjects = subprocess.check_output(
            ['git', 'log', '--no-merges', '--format=%s', '-n', '500', commits, '--'],
            encoding='utf-8', errors='replace').splitlines()
        suggestions = draft(subjects)
        print('\n### Draft from this push\n')
        if any(suggestions.values()):
            print(f'Review and combine with `notes/{version}.json` before shipping.\n')
            print('<pre>' + escape(json.dumps(validate(suggestions), ensure_ascii=False, indent=2)) + '</pre>')
        else:
            print('No feature or fix suggestions in this push.')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--stage', type=Path, help='desktop package staging directory')
    mode.add_argument('--before', help='generate a draft from the push since this commit')
    args = parser.parse_args()
    version = (ROOT / 'VERSION').read_text().strip()
    if not re.fullmatch(r'[0-9]+\.[0-9]+\.[0-9]+(?:~[a-z0-9.]+)?\+debian14\.[0-9]+(?:\.[0-9]+)*', version):
        raise ValueError('Invalid A5OS version')
    path = ROOT / 'notes' / f'{version}.json'
    notes = validate(json.loads(path.read_text())) if path.exists() else None
    if args.stage:
        if notes:
            data = json.dumps(dict(version=version, **notes), ensure_ascii=False, separators=(',', ':'))
            with (args.stage / 'DEBIAN/control').open('a') as control:
                control.write(f'X-A5OS-Notes: {data}\n')
            (args.stage / 'usr/share/a5os/whats-new.json').write_text(data + '\n')
    else:
        summary(version, notes, args.before)


if __name__ == '__main__':
    main()
