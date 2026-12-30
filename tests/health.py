#!/usr/bin/python3 -I
"""Warn before a Debian update or an expired signature reaches A5OS users.

Reads public archives only. Installs nothing and needs no credentials.
"""
import argparse
from datetime import datetime, timezone
from email.utils import parsedate_to_datetime
import hashlib
import lzma
from pathlib import Path
import re
import socket
import ssl
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
DEBIAN = 'https://deb.debian.org/debian'
SECURITY = 'https://security.debian.org/debian-security'
# Newest first. A package normally reaches forky from sid after some days, so
# sid gives the most warning. The others can bring fixes without that delay.
SUITES = ((DEBIAN, 'sid'), (DEBIAN, 'forky-proposed-updates'), (DEBIAN, 'forky'),
          (DEBIAN, 'forky-updates'), (SECURITY, 'forky-security'))
DEBIAN_KEY = Path('/usr/share/keyrings/debian-archive-keyring.gpg')
A5OS = 'https://apt.a5os.dev/debian'
# The oldest metadata renews with a week left. Five days leaves time to act.
METADATA_DAYS = 5
CERTIFICATE_DAYS = 14
PUBLISHED = ('forky-stable', 'forky-testing')


def fetch(url):
    for attempt in range(3):
        try:
            with urllib.request.urlopen(url, timeout=30) as reply:
                return reply.read()
        except urllib.error.HTTPError as error:
            if error.code < 500 or attempt == 2:
                raise
        except (urllib.error.URLError, TimeoutError):
            if attempt == 2:
                raise
        time.sleep(5)


def signed(data, keyring, directory):
    source, output = directory / 'InRelease', directory / 'Release'
    source.write_bytes(data)
    output.unlink(missing_ok=True)
    # Debian signs with several keys and adds new ones before a release. One
    # valid signature from a known key is enough. A bad signature never is.
    result = subprocess.run(['gpgv', '--status-fd', '1', '--keyring', keyring, '--output', output, source],
                            capture_output=True, text=True)
    status = [line.split()[1] for line in result.stdout.splitlines() if line.startswith('[GNUPG:] ')]
    if 'VALIDSIG' not in status or 'BADSIG' in status:
        raise ValueError(f'Invalid archive signature: {result.stderr.strip()[-300:]}')
    return output.read_text()


def digest(release, algorithm, name):
    section = release.split(f'\n{algorithm}:\n', 1)[1]
    for line in section.splitlines():
        if not line.startswith(' '):
            break
        value, _, path = line.split()
        if path == name:
            return value
    raise ValueError(f'{name} is missing from the signed index')


def records(index):
    for block in index.split('\n\n'):
        fields = dict(re.findall(r'^([A-Za-z0-9-]+): (.*)$', block, re.M))
        if fields:
            yield fields


def newer(first, second):
    return subprocess.run(['dpkg', '--compare-versions', first, 'gt', second]).returncode == 0


def check_shell(archive, name, version, directory):
    root = directory / 'shell'
    subprocess.run(['dpkg-deb', '-x', archive, root], check=True)
    libraries = list(root.glob('usr/lib/**/libshell-*.so'))
    if len(libraries) != 1:
        return f'{name} {version} moved its library. Review the sign-in launcher.'
    result = subprocess.run(
        ['/usr/bin/python3', '-I', ROOT / 'display-manager/packaging/session', '--check', *libraries],
        capture_output=True, text=True)
    if result.returncode:
        reason = (result.stderr or result.stdout).strip().splitlines()[-1:]
        return f'{name} {version} is not reviewed. {" ".join(reason)}'
    return None


def shell():
    problems, checked = [], {}
    ours = (ROOT / 'packages/xdg-desktop-portal-gnome/VERSION').read_text().strip()
    for base, suite in SUITES:
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            release = signed(fetch(f'{base}/dists/{suite}/InRelease'), DEBIAN_KEY, directory)
            fields = dict(re.findall(r'^([A-Za-z0-9-]+): (.*)$', release, re.M))
            if 'Valid-Until' in fields and days(parsedate_to_datetime(fields['Valid-Until'])) < 0:
                problems.append(f'{suite} index has expired. Its mirror may be stale.')
            index = fetch(f'{base}/dists/{suite}/main/binary-amd64/Packages.xz')
            if hashlib.sha256(index).hexdigest() != digest(release, 'SHA256', 'main/binary-amd64/Packages.xz'):
                raise ValueError(f'{suite} package index does not match its signature')
            found = [p for p in records(lzma.decompress(index).decode())
                     if p['Package'] in ('gnome-shell', 'xdg-desktop-portal-gnome')]
            for package in found:
                name, version = package['Package'], package['Version']
                if name == 'xdg-desktop-portal-gnome':
                    if newer(version, ours):
                        problems.append(f'{suite} has {name} {version}. Rebuild the A5OS portal, now {ours}.')
                    continue
                if version not in checked:
                    archive = directory / 'gnome-shell.deb'
                    archive.write_bytes(fetch(f'{base}/{package["Filename"]}'))
                    if hashlib.sha256(archive.read_bytes()).hexdigest() != package['SHA256']:
                        raise ValueError(f'{suite} {name} does not match its signed checksum')
                    checked[version] = check_shell(archive, name, version, directory)
                if checked[version]:
                    problems.append(f'{suite}: {checked[version]}')
                else:
                    print(f'{suite} {name} {version} matches the reviewed lock screen.')
            if not found:
                print(f'{suite} has no update for GNOME Shell or the portal.')
    # The two suites that always carry the desktop. Silence would mean that
    # this check stopped looking at anything.
    if not checked:
        raise ValueError('No GNOME Shell package found in any suite')
    return problems


def publisher(directory):
    # Use the certificate that installed systems trust, not the hosted copy.
    source = (ROOT / 'packages/a5os-desktop/usr/share/a5os/stable.sources').read_text()
    block = source.split('Signed-By:', 1)[1].strip('\n').splitlines()
    armored = '\n'.join('' if line.strip() == '.' else line.strip() for line in block) + '\n'
    keyring = directory / 'publisher.gpg'
    subprocess.run(['gpg', '--batch', '--yes', '--dearmor', '--output', keyring],
                   input=armored, text=True, check=True)
    return keyring


def days(moment):
    return (moment - datetime.now(timezone.utc)).total_seconds() / 86400


def archive():
    problems = []
    with tempfile.TemporaryDirectory() as tmp:
        directory = Path(tmp)
        keyring = publisher(directory)
        for channel in PUBLISHED:
            suite = f'{A5OS}/dists/{channel}'
            data = fetch(f'{suite}/InRelease')
            release = signed(data, keyring, directory)
            fields = dict(re.findall(r'^([A-Za-z0-9-]+): (.*)$', release, re.M))
            if fields.get('Suite') != channel or fields.get('Codename') != channel:
                raise ValueError(f'Wrong signed suite for {channel}')
            left = days(parsedate_to_datetime(fields['Valid-Until']))
            index = fetch(f'{suite}/main/binary-amd64/Packages')
            if hashlib.sha256(index).hexdigest() != digest(release, 'SHA256', 'main/binary-amd64/Packages'):
                problems.append(f'{channel} serves a package index that does not match its signature.')
            print(f'{channel} {fields["X-A5OS-Version"]} stays valid for {left:.1f} days.')
            if left < METADATA_DAYS:
                problems.append(f'{channel} signatures expire in {left:.1f} days. Run the renewal job.')
    for host in ('apt.a5os.dev', 'downloads.a5os.dev', 'a5os.dev'):
        with socket.create_connection((host, 443), timeout=30) as raw, \
                ssl.create_default_context().wrap_socket(raw, server_hostname=host) as stream:
            expiry = ssl.cert_time_to_seconds(stream.getpeercert()['notAfter'])
        left = days(datetime.fromtimestamp(expiry, timezone.utc))
        print(f'{host} certificate stays valid for {left:.0f} days.')
        if left < CERTIFICATE_DAYS:
            problems.append(f'{host} certificate expires in {left:.0f} days.')
    return problems


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('check', choices=('shell', 'archive'))
    problems = globals()[parser.parse_args().check]()
    for problem in problems:
        # GitHub shows these on the run. They read normally in a terminal.
        print(f'::error::{problem}')
    if problems:
        sys.exit(1)


if __name__ == '__main__':
    main()
