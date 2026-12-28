"""Exercise the local MCP bridge with two real temporary systemd workspaces."""
from contextlib import contextmanager
from pathlib import Path
import base64
import json
import os
import shutil
import subprocess
import tempfile
import time


@contextmanager
def client(binary):
    with subprocess.Popen([binary], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          text=True) as process:
        def request(method, **params):
            data = dict(jsonrpc='2.0', id=1, method=method, params=params)
            print(json.dumps(data), file=process.stdin, flush=True)
            result = json.loads(process.stdout.readline())['result']
            assert not result.get('isError'), result
            return result

        def tool(name, **args):
            return request('tools/call', name=name, arguments=args)['content'][0]

        try:
            assert 'tools' in request('initialize', protocolVersion='2025-06-18')['capabilities']
            assert any(t['name'] == 'screen_info' for t in request('tools/list')['tools'])
            yield tool
        finally:
            process.stdin.close()
            process.wait(timeout=15)


def main():
    root = Path(__file__).resolve().parents[1]
    target = Path(os.environ.get('CARGO_TARGET_DIR', root / 'apps/target'))
    with tempfile.TemporaryDirectory() as tmp:
        usr = Path(tmp) / 'usr'
        commands = usr / 'bin'
        commands.mkdir(parents=True)
        helper = usr / 'lib/a5os/agent-mcp'
        helper.parent.mkdir(parents=True)
        shutil.copy(target / 'release/a5os-agent-mcp', helper)
        shutil.copy(root / 'packages/a5os-desktop/usr/bin/a5os-agent', commands)
        for action in ('mcp', 'screen'):
            (commands / f'agent-{action}').symlink_to('a5os-agent')
        with client(commands / 'agent-mcp') as one, client(commands / 'agent-mcp') as two:
            first, second = [call('screen_info')['text'] for call in (one, two)]
            assert first.split()[3] != second.split()[3]
            name = first.split()[2]
            subprocess.run([commands / 'agent-screen', name, 'launch', 'xmessage',
                            '-title', 'MCP fixture', 'Private window'], check=True)
            for _ in range(50):
                if 'MCP fixture' in one('windows')['text']:
                    break
                time.sleep(0.1)
            assert 'MCP fixture' in one('windows')['text']
            assert 'MCP fixture' not in two('windows')['text']
            one('move', x=100, y=100)
            image = base64.b64decode(one('screenshot')['data'], validate=True)
            assert image.startswith(b'\x89PNG\r\n\x1a\n')
        for desktop in (first, second):
            result = subprocess.run([commands / 'agent-screen', desktop.split()[2], 'info'],
                                    capture_output=True)
            assert result.returncode != 0, 'Workspace survived MCP disconnect'
    print('MCP workspace isolation and shutdown passed.')


if __name__ == '__main__':
    main()
