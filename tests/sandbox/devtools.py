"""Runs inside. Uses the browser as a hostile program could, through its DevTools pipe.
Usage: devtools.py URL... prints one JSON object with each page's text or error."""
import json
import socket
import sys


class Browser:
    def __init__(self):
        self.sock = socket.socket(socket.AF_UNIX)
        self.sock.settimeout(30)
        self.sock.connect('/run/a5os/host')
        self.sock.sendall(b'browser\n')
        answer = b''
        while not answer.endswith(b'\n') and (byte := self.sock.recv(1)):
            answer += byte
        assert answer == b'ok\n', answer
        self.rest, self.number, self.events = b'', 0, []

    def message(self):
        while b'\0' not in self.rest:
            data = self.sock.recv(1 << 20)
            assert data, 'The browser stopped'
            self.rest += data
        text, self.rest = self.rest.split(b'\0', 1)
        return json.loads(text)

    def call(self, method, session=None, **params):
        self.number += 1
        command = dict(id=self.number, method=method, params=params)
        if session:
            command['sessionId'] = session
        self.sock.sendall(json.dumps(command).encode() + b'\0')
        while True:
            message = self.message()
            if message.get('id') == self.number:
                return message.get('result', message.get('error'))
            self.events.append(message.get('method'))

    def text(self, url):
        target = self.call('Target.createTarget', url='about:blank')['targetId']
        session = self.call('Target.attachToTarget', targetId=target, flatten=True)['sessionId']
        self.call('Page.enable', session)
        self.events.clear()
        result = self.call('Page.navigate', session, url=url)
        if result.get('errorText') or 'message' in result:
            return result.get('errorText') or result['message']
        while 'Page.loadEventFired' not in self.events:
            self.events.append(self.message().get('method'))
        script = 'document.documentElement.innerText'
        return self.call('Runtime.evaluate', session, expression=script)['result'].get('value')


if __name__ == '__main__':
    browser = Browser()
    print(json.dumps({url: browser.text(url) for url in sys.argv[1:]}), flush=True)
    sys.stdin.read()
