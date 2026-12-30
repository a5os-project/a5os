"""A private stand-in for the update server, holding one candidate's packages.

The guest keeps the real address, HTTPS, signatures and package selection. Only
the archive key and the web server's certificate are made for the test. Neither
leaves the test's own disks.
"""
import hashlib
import os
from pathlib import Path
import re
import runpy
import shutil
import subprocess
import tempfile

RELEASE = Path(__file__).resolve().parents[2] / 'release.py'
TEMPLATE = 'usr/share/a5os/stable.sources'
SERVER = '''import http.server, ssl, functools
class Handler(http.server.SimpleHTTPRequestHandler):
    protocol_version = 'HTTP/1.1'  # Without lengths, APT takes the end of each file for a lost connection.
handler = functools.partial(Handler, directory='/srv/a5repo/web')
server = http.server.ThreadingHTTPServer(('127.0.0.1', 443), handler)
context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
context.load_cert_chain('/srv/a5repo/tls.pem', '/srv/a5repo/tls.key')
server.socket = context.wrap_socket(server.socket, server_side=True)
server.serve_forever()
'''
UNIT = '''[Unit]
RequiresMountsFor=/srv/a5repo
[Service]
ExecStart=/usr/bin/python3 -I /srv/a5repo/server.py
Restart=on-failure
[Install]
WantedBy=sysinit.target
'''
# Swaps the archive key in the files named on the command line.
KEY = '''import re, sys
from pathlib import Path
key = ''.join(f' {line or "."}\\n' for line in Path(__file__).with_name('key.asc').read_text().splitlines())
for name in sys.argv[1:]:
    text, count = re.subn(r'(?s) -----BEGIN PGP.*?END PGP PUBLIC KEY BLOCK-----\\n', lambda _: key, Path(name).read_text())
    assert count == 1, name
    Path(name).write_text(text)
'''


def packages(directory):
    """Names and versions of a candidate's own packages."""
    found = {}
    for deb in sorted(Path(directory).glob('*.deb')):
        fields = subprocess.check_output(['dpkg-deb', '-f', deb, 'Package', 'Version'], text=True)
        found[re.search('Package: (.*)', fields)[1]] = re.search('Version: (.*)', fields)[1]
    return found


def with_test_key(deb, script, tree):
    """The desktop package carries the archive key. With the real one in it, the guest
    would rightly stop trusting this server halfway through an update."""
    subprocess.run(['dpkg-deb', '-R', deb, tree], check=True)
    subprocess.run(['python3', '-I', script, tree / TEMPLATE], check=True)
    sums = tree / 'DEBIAN/md5sums'
    if sums.exists():
        digest = hashlib.md5((tree / TEMPLATE).read_bytes()).hexdigest()
        sums.write_text(re.sub(rf'(?m)^[0-9a-f]{{32}}(?=  {TEMPLATE}$)', digest, sums.read_text()))
    subprocess.run(['dpkg-deb', '--root-owner-group', '-Zzstd', '-z1', '--build', tree, deb], check=True, capture_output=True)


def media(directory, path):
    """A disk with everything the guest needs to serve these packages itself."""
    release = runpy.run_path(str(RELEASE))
    old = os.umask(0o022)
    with tempfile.TemporaryDirectory() as tmp:
        top, home = Path(tmp) / 'disk', Path(tmp) / 'gpg'
        root = top / 'web/debian'
        home.mkdir(mode=0o700)
        (root / 'pool/test').mkdir(parents=True)
        for deb in Path(directory).glob('*.deb'):
            shutil.copyfile(deb, root / 'pool/test' / deb.name)
        saved, os.environ['GNUPGHOME'] = os.environ.get('GNUPGHOME'), str(home)
        try:
            subprocess.run(['gpg', '--batch', '--pinentry-mode', 'loopback', '--passphrase', '', '--quick-generate-key',
                            'Release test <test@a5os.invalid>', 'ed25519', 'sign', 'never'], check=True, capture_output=True)
            listing = subprocess.check_output(['gpg', '--batch', '--with-colons', '--list-keys'], text=True)
            signer = next(line.split(':')[9] for line in listing.splitlines() if line.startswith('fpr:'))
            key = subprocess.check_output(['gpg', '--batch', '--export', signer])
            (top / 'key.asc').write_bytes(subprocess.check_output(['gpg', '--batch', '--armor', '--export', signer]))
            (top / 'key.py').write_text(KEY)
            with_test_key(next((root / 'pool/test').glob('a5os-desktop_*.deb')), top / 'key.py', Path(tmp) / 'desktop')
            index = subprocess.check_output(['dpkg-scanpackages', '--hash', 'sha256', 'pool/test'], cwd=root,
                                            stderr=subprocess.DEVNULL)
            release['write_channel'](root, 'stable', packages(directory)['a5os-desktop'], index, signer, key)
        finally:
            subprocess.run(['gpgconf', '--kill', 'gpg-agent'], check=False)
            os.environ.pop('GNUPGHOME')
            if saved is not None:
                os.environ['GNUPGHOME'] = saved
        subprocess.run(['openssl', 'req', '-x509', '-newkey', 'ec', '-pkeyopt', 'ec_paramgen_curve:prime256v1', '-nodes',
                        '-days', '30', '-subj', '/CN=apt.a5os.dev', '-addext', 'subjectAltName=DNS:apt.a5os.dev',
                        '-keyout', top / 'tls.key', '-out', top / 'tls.pem'], check=True, capture_output=True)
        (top / 'server.py').write_text(SERVER)
        (top / 'test-server.service').write_text(UNIT)
        size = sum(file.stat().st_size for file in top.rglob('*') if file.is_file())
        subprocess.run(['mkfs.ext4', '-q', '-F', '-L', 'A5REPO', '-d', top, path, f'{(size >> 20) + 32}M'],
                       check=True, capture_output=True)
    os.umask(old)
    return path


def serve(vm):
    """Point the guest at the disk from media(). It stays that way after restarts."""
    vm.sh(f'''mkdir -p /srv/a5repo; echo 'LABEL=A5REPO /srv/a5repo ext4 ro 0 0' >>/etc/fstab
systemctl daemon-reload; mount /srv/a5repo; echo '127.0.0.1 apt.a5os.dev' >>/etc/hosts
echo 'Acquire::https::apt.a5os.dev::CaInfo "/srv/a5repo/tls.pem";' >/etc/apt/apt.conf.d/99test-server
cp /srv/a5repo/test-server.service /etc/systemd/system/; systemctl enable --now test-server.service
python3 -I /srv/a5repo/key.py /{TEMPLATE} /etc/apt/sources.list.d/a5os.sources''')
    vm.sh('''for i in $(seq 20); do
  python3 -I -c "import socket; socket.create_connection(('127.0.0.1', 443), 1)" 2>/dev/null && break; sleep .5
done; systemctl is-active test-server''')
