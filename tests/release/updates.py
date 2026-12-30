"""Security fixes install themselves, ordinary updates wait, and silence is reported."""
import hashlib
import os
from pathlib import Path
import subprocess
import tempfile

TOOL = 'python3 -I /usr/share/a5os/updates.py'
USER = 'runuser -u mira -- env XDG_RUNTIME_DIR=/run/user/1000 DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus'
# The fields that Debian's own archives use. Only the first may install itself.
ARCHIVES = {'security': ('Debian-Security', 'testing-security', 'forky-security'),
            'ordinary': ('Debian', 'testing', 'forky')}


def media(path):
    """A disk with two package sources. The guest needs no network and no keys."""
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        os.umask(0o022)  # dpkg-deb and APT refuse folders that only their owner can read.
        for name, (label, suite, codename) in ARCHIVES.items():
            records = ''
            for version in ('1', '2'):
                build = root / 'build' / f'{name}-{version}'
                (build / 'DEBIAN').mkdir(parents=True)
                control = (f'Package: probe-{name}\nVersion: {version}\nArchitecture: all\n'
                           'Maintainer: Release test <test@a5os.invalid>\nDescription: Release test\n')
                (build / 'DEBIAN/control').write_text(control)
                folder = root / 'disk' / (name if version == '2' else 'installed')
                folder.mkdir(parents=True, exist_ok=True)
                deb = folder / f'probe-{name}_{version}_all.deb'
                subprocess.run(['dpkg-deb', '--root-owner-group', '--build', build, deb], check=True, capture_output=True)
                if version == '2':
                    records = (f'{control}Filename: ./{deb.name}\nSize: {deb.stat().st_size}\n'
                               f'SHA256: {hashlib.sha256(deb.read_bytes()).hexdigest()}\n')
            folder = root / 'disk' / name
            (folder / 'Packages').write_text(records)
            (folder / 'Release').write_text(
                f'Origin: Debian\nLabel: {label}\nSuite: {suite}\nCodename: {codename}\n'
                'Date: Thu, 01 Jan 2026 00:00:00 UTC\nArchitectures: all amd64\nSHA256:\n'
                f' {hashlib.sha256(records.encode()).hexdigest()} {len(records)} Packages\n')
        subprocess.run(['mkfs.ext4', '-q', '-F', '-L', 'PROBES', '-d', root / 'disk', path, '16M'],
                       check=True, capture_output=True)
    return path


def run(vm, check):
    def version(name):
        return vm.sh(f"dpkg-query -W -f='${{Version}}' probe-{name}", check=False)

    vm.sh('''mkdir -p /srv/probes /root/sources; mount -o ro /dev/disk/by-label/PROBES /srv/probes
mv /etc/apt/sources.list.d/* /root/sources/; rm -f /etc/apt/sources.list; dpkg -i /srv/probes/installed/*.deb
for name in security ordinary; do echo "deb [trusted=yes] file:/srv/probes/$name ./" >/etc/apt/sources.list.d/$name.list; done''')
    check('security updates are automatic by default', 'security automatic' in vm.sh(f'{TOOL} status'), vm.sh(f'{TOOL} status'))
    log = vm.sh(f'{TOOL} daily 2>&1; echo "exit $?"', timeout=180, check=False)
    check('a security fix installs itself', version('security') == '2', log[-600:])
    check('an ordinary update waits', version('ordinary') == '1', version('ordinary'))
    vm.sh('dpkg -i /srv/probes/installed/probe-security_1_all.deb')
    vm.sh(f'{TOOL} set "$({TOOL} status | head -1)" security-manual', check=False)
    vm.sh(f'{TOOL} daily', timeout=180, check=False)
    check('turning it off is respected', version('security') == '1', vm.sh(f'{TOOL} status'))

    state = vm.sh('''python3 -I -c "import runpy; print(runpy.run_path('/usr/share/a5os/updates.py')['STATE'])"''')

    def failing(hours):
        vm.sh(f'''python3 -I - <<'P'
import json, time
now = int(time.time())
open('{state}/checks.json', 'w').write(json.dumps({{'debian': {{'success': now - {hours} * 3600, 'failing': now - 3600}}}}))
P''')
        return vm.sh(f'{TOOL} status')

    check('two days without a check stay quiet', 'unchecked' not in (now := failing(48)), now)
    check('more than three days are reported', 'unchecked debian' in (now := failing(74)), now)
    vm.sh(f'rm -rf /home/mira/.local/state/a5os/update-*; {USER} python3 -I /usr/share/a5os/updates.py notify')
    # The banner can truncate the title next to the timestamp. Check the
    # visible message about Debian's last successful check instead.
    check('the person at the computer sees it',
          vm.wait(r'last successful check for Debian\s+updates was on', timeout=15, name='unchecked'))
