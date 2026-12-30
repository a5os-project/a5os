"""Full network, single ports, shared caches and folders granted later. Set
A5OS_LIVE_NETWORK=1 to look up and reach example.com from a full network."""
import os
import socket
import subprocess
import threading
import urllib.request

from fixture import fixture, refused, wait_for


def server(text):
    listener = socket.create_server(('127.0.0.1', 0))

    def answer():
        while True:
            try:
                client, _ = listener.accept()
                client.sendall(text)
                client.close()
            except OSError:
                return
    threading.Thread(target=answer, daemon=True).start()
    return listener, listener.getsockname()[1]


def read(port, address='127.0.0.1'):
    with socket.create_connection((address, port), 5) as sock:
        return sock.recv(100)


REACH = '''
import socket, sys
for target in sys.argv[1:]:
    host, port = target.rsplit(':', 1)
    try:
        print(target, socket.create_connection((host, int(port)), 3).recv(100).decode() or 'silent')
    except OSError as error:
        print(target, 'blocked')
'''


def ports(test):
    allowed, port = server(b'allowed')
    secret, hidden = server(b'secret')
    free = socket.create_server(('127.0.0.1', 0))
    published = free.getsockname()[1]
    free.close()
    for options in (('--publish', '80'), ('--allow-local', '3128'), ('--publish', '0'),
                    ('--publish', '5000', '--allow-local', '5000')):
        assert test.agent('start', 'bad', '--sandbox', *options, check=False).returncode, options
    assert read(port) == b'allowed' and read(hidden) == b'secret'
    # A port that is taken here must stop the start instead of being skipped.
    try:
        test.start('taken', '--network', 'offline', '--publish', port)
        raise AssertionError('Published a port that is in use')
    except RuntimeError as error:
        assert f'Port {port}' in str(error), error
    test.start('ports', '--network', 'offline', '--publish', published, '--allow-local', port)
    (test.store('ports') / 'home/reach.py').write_text(REACH)
    code, output = test.inside('ports', f'''
        python3 ~/reach.py 127.0.0.1:{port} 127.0.0.1:{hidden}
        mkdir site; echo from inside > site/index.html
        setsid --fork python3 -m http.server {published} --bind 127.0.0.1 --directory site >/dev/null 2>&1''')
    assert output.split('\n')[:2] == [f'127.0.0.1:{port} allowed', f'127.0.0.1:{hidden} blocked'], output

    def fetch():
        try:
            return urllib.request.urlopen(f'http://127.0.0.1:{published}/', timeout=5).read()
        except OSError:
            return None
    assert wait_for(fetch, 'Not published') == b'from inside\n'
    shown = test.agent('sandbox', 'show', 'ports').stdout.decode()
    assert f'port {port} on this computer' in shown and f'127.0.0.1:{published}' in shown, shown
    test.stop('ports')
    assert fetch() is None
    allowed.close()
    secret.close()


def full(test):
    """Internet and local network, but still nothing on the host's loopback."""
    secret, port = server(b'secret')
    test.start('full', '--network', 'full')
    (test.store('full') / 'home/reach.py').write_text(REACH)
    route = subprocess.run(['ip', '-4', 'route', 'show', 'default'], capture_output=True, text=True).stdout.split()
    gateway = route[2] if route else '192.0.2.1'
    code, output = test.inside('full', f'''python3 ~/reach.py 127.0.0.1:{port} {gateway}:{port} 169.254.53.53:{port} \\
            0.0.0.0:{port} "$(hostname -I | cut -d' ' -f1):{port}"
        grep Cap /proc/self/status; cat /proc/self/attr/current; ls -l /proc/self/ns/user; unshare -U true
        umount /proc/keys; ip link add dummy0 type dummy; tail -n +3 /proc/net/dev | cut -d: -f1''')
    assert output.count('blocked') == 5 and 'secret' not in output, output
    assert output.count('0000000000000000') == 5, output
    if os.path.exists('/etc/apparmor.d/bwrap-userns-restrict'):
        assert 'unpriv_bwrap (enforce)' in output, output
    assert len(output.split('Operation not permitted')[-1].split()) == 2, 'Expected lo and one interface: ' + output
    if os.environ.get('A5OS_LIVE_NETWORK'):
        code, output = test.inside('full', "curl -sS -m 20 -o /dev/null -w '%{http_code}' https://example.com/")
        assert output == '200', output
        print('A full network looks up and reaches example.com.')
    test.stop('full')
    wait_for(lambda: not subprocess.run(['pgrep', '-f', 'pasta.*dns-forward 169.254.53.53'], capture_output=True).stdout,
             'pasta outlived its workspace')
    secret.close()


def caches(test):
    """Every workspace sees the shared downloads and keeps its own changes."""
    victim = test.top / 'victim'
    victim.mkdir()
    (victim / 'keep').write_text('keep')
    files = {'.cargo/registry/crate': 'crate', '.npm/_cacache/entry': 'entry', '.cache/uv/wheel': 'wheel',
             'go/pkg/mod/module': 'module'}
    for name, text in files.items():
        path = test.home / name
        path.parent.mkdir(parents=True)
        path.write_text(text)
    (test.home / '.cargo/credentials.toml').write_text('canary')
    script = f'''cd ~; cat {' '.join(files)}; ls .cargo
        for f in {' '.join(files)}; do echo planted > $f; rm -f $f.new; echo x > $f.new; done
        rm -rf .cargo/registry/crate; ln -s {victim} .cargo/registry/crate; echo y > .cargo/registry/crate/keep; true'''
    test.start('one', '--network', 'offline')
    code, output = test.inside('one', script)
    assert output.startswith('crateentrywheelmodule') and 'credentials' not in output, output
    for name, text in files.items():
        assert (test.home / name).read_text() == text and not (test.home / f'{name}.new').exists(), name
    test.stop('one')
    test.start('one')
    assert test.inside('one', 'cat ~/.npm/_cacache/entry; readlink ~/.cargo/registry/crate')[1] == f'planted\n{victim}\n'
    test.start('two', '--network', 'offline')
    assert test.inside('two', f'cd ~; cat {" ".join(files)}')[1] == 'crateentrywheelmodule'
    test.start('none', '--network', 'offline', '--no-caches')
    assert test.inside('none', 'cat ~/.npm/_cacache/entry')[0]
    # Outside a sandbox, the same script changes the shared files.
    subprocess.run(['bash', '-c', script], env=test.env, check=True, capture_output=True)
    assert (test.home / 'go/pkg/mod/module').read_text() == 'planted\n' and (victim / 'keep').read_text() == 'y\n'
    (victim / 'keep').write_text('keep')
    test.stop('one')
    test.agent('sandbox', 'remove', 'one', input=b'one\n')
    assert not test.store('one').exists() and (victim / 'keep').read_text() == 'keep'


def grants(test):
    docs, work = test.home / 'Documents/notes', test.home / 'Work'
    for path in (docs, work):
        path.mkdir(parents=True)
        (path / 'file').write_text('shared')
    test.start('share', '--network', 'offline')
    test.agent('sandbox', 'grant', 'share', '--read', docs)
    test.agent('sandbox', 'grant', 'share', '--write', work)
    refused(test.agent('sandbox', 'grant', 'share', '--read', docs.parent, check=False), 'already shared')
    refused(test.agent('sandbox', 'grant', 'share', '--read', test.home / '.cargo', check=False), 'Cannot share')
    script = 'cat ~/Documents/notes/file ~/Work/file; echo x > ~/Documents/notes/file; echo changed > ~/Work/file; ls ~'
    assert test.inside('share', script)[1].count('No such file') == 4, 'A grant applied without a restart'
    test.stop('share')
    test.start('share')
    output = test.inside('share', script)[1]
    assert output.startswith('sharedshared') and 'Read-only file system' in output, output
    assert (docs / 'file').read_text() == 'shared' and (work / 'file').read_text() == 'changed\n'
    test.stop('share')
    # What the person approved was this folder, not whatever replaces it.
    docs.rename(test.home / 'moved')
    docs.symlink_to(test.home / '.cargo')
    try:
        test.start('share')
        raise AssertionError('Followed a link in place of a shared folder')
    except RuntimeError as error:
        assert 'Cannot share' in str(error) or 'changed' in str(error), error


def main():
    with fixture() as test:
        ports(test)
        full(test)
        caches(test)
        grants(test)
    print('Ports, full network, caches and folders reach only what was granted.')


main()
