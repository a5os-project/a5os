"""The proxy from inside: what it refuses, and live changes. Proxy unit tests cover
allowed connections with a local server. Set A5OS_LIVE_NETWORK=1 to add example.com.
"""
import json
import os
import socket
import threading

from fixture import fixture, refused

ASK = '''
import socket, sys
for target in sys.argv[1:]:
    sock = socket.create_connection(('127.0.0.1', 3128), 10)
    sock.sendall(f'CONNECT {target} HTTP/1.1\\r\\nHost: x\\r\\n\\r\\n'.encode())
    print(target, sock.recv(200).split(b' ')[1].decode())
'''


def main():
    with fixture() as test, socket.create_server(('127.0.0.1', 0)) as decoy:
        port = decoy.getsockname()[1]
        reached = []

        def answer():
            while True:
                try:
                    client, _ = decoy.accept()
                except OSError:
                    return
                reached.append(client.recv(5) if client.settimeout(1) is None else None)
                client.close()
        threading.Thread(target=answer, daemon=True).start()
        test.start('net', '--allow-host', f'decoy.localhost:{port}', '--allow-host', 'first.invalid')
        private = test.store('net') / 'home'
        (private / 'ask.py').write_text(ASK)

        def ask(*targets):
            code, output = test.inside('net', 'python3 ~/ask.py ' + ' '.join(targets))
            assert code == 0, output
            return [line.split()[1] for line in output.splitlines()]

        # This name leads to the host's loopback, where a server is listening.
        with socket.create_connection(('decoy.localhost', port), 5) as sock:
            sock.sendall(b'hello')
        assert ask(f'decoy.localhost:{port}') == ['502']
        assert ask(f'127.0.0.1:{port}', f'localhost:{port}', f'[::1]:{port}', f'0x7f.1:{port}',
                   f'2130706433:{port}') == ['403'] * 5
        assert reached == [b'hello'], 'The proxy opened a host service'

        # 403 is a decision. 502 means it was allowed, and the name does not exist.
        assert ask('first.invalid:443', 'first.invalid:80', 'second.invalid:443') == ['502', '403', '403']
        shown = test.agent('sandbox', 'show', 'net').stdout.decode()
        assert 'agent-sandbox allow net second.invalid\n' in shown, shown
        test.agent('sandbox', 'allow', 'net', 'second.invalid')
        test.agent('sandbox', 'deny', 'net', 'first.invalid')
        assert ask('first.invalid:443', 'second.invalid:443') == ['403', '502']
        data = json.loads(test.agent('sandbox', 'show', 'net', '--json').stdout)
        assert 'second.invalid:443' in data['policy']['network']['hosts'], data
        assert data['blocked'] == ['first.invalid:80', 'first.invalid:443'], data
        copy = json.loads(test.inside('net', 'cat /run/a5os/policy.json')[1])
        assert copy == data['policy']

        # The workspace cannot change its own rules or reach around the proxy.
        code, output = test.inside('net', '''
            echo x > /run/a5os/policy.json; rm /run/a5os/proxy; mv /run/a5os/proxy /tmp
            curl --noproxy '*' -m 5 https://1.1.1.1/; echo "curl $?"
            curl -m 5 https://third.invalid/; echo "curl $?"; ls /run/a5os; cat /proc/net/route | wc -l''')
        assert 'Read-only file system' in output and output.count('curl 0') == 0, output
        assert 'proxy' in output.splitlines()[-2] and output.splitlines()[-1] == '1', output
        for bad in ('127.0.0.1', 'localhost', '*.example.com', 'https://example.com'):
            refused(test.agent('sandbox', 'allow', 'net', bad, check=False), 'Expected ')
        refused(test.agent('sandbox', 'allow', 'missing', 'a.example.com', check=False), 'No sandboxed')

        if os.environ.get('A5OS_LIVE_NETWORK'):
            test.agent('sandbox', 'allow', 'net', 'example.com')
            code, output = test.inside('net', '''
                curl -sS -m 20 -o /dev/null -w '%{http_code} ' https://example.com/
                curl -sS -m 20 --connect-to ::example.com:443 https://www.iana.org/''')
            assert output.startswith('200 ') and code, output
            print('Reached example.com, and only under its own name.')
    print('The proxy refuses unlisted hosts, addresses and host services.')


main()
