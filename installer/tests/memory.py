#!/usr/bin/python3 -I
# SPDX-License-Identifier: MIT
"""Look for the disk passphrase and the recovery key in the wizard's memory.

Runs the preview, which knows no real disk, and types made-up details at the pace
of fast fingers. The key has to be gone from the screen after its page, and no
text with either one may be in memory once the closing page appears. The terminal
library keeps recent key presses as events until the program ends. This does not
look for those.
"""
import fcntl
import os
from pathlib import Path
import pty
import re
import select
import signal
import struct
import sys
import termios
import time

PASSPHRASE = b'correct horse 7&'


class Preview:
    def __init__(self, program):
        self.pid, self.tty = pty.fork()
        if not self.pid:
            time.sleep(.2)  # The size comes first.
            os.environ['TERM'] = 'linux'
            os.execv(program, [program, '--preview'])
        # Large enough for the closing animation, which keeps the page up for a while.
        fcntl.ioctl(self.tty, termios.TIOCSWINSZ, struct.pack('4H', 40, 110, 0, 0))
        time.sleep(.6)

    def read(self, quiet=.4):
        out = b''
        while select.select([self.tty], [], [], quiet)[0]:
            try:
                out += os.read(self.tty, 65536)
            except OSError:
                break
        return out

    def type(self, text):
        for byte in text:
            os.write(self.tty, bytes([byte]))
            time.sleep(.012)
        return self.read()

    def copies(self, secret):
        """How often this is in memory that the wizard can write to."""
        os.kill(self.pid, signal.SIGSTOP)
        time.sleep(.05)
        found = 0
        with open(f'/proc/{self.pid}/maps') as areas, open(f'/proc/{self.pid}/mem', 'rb', 0) as memory:
            for area in areas:
                span, mode = area.split()[:2]
                start, end = (int(part, 16) for part in span.split('-'))
                if 'w' in mode:
                    memory.seek(start)
                    found += memory.read(end - start).count(secret)
        os.kill(self.pid, signal.SIGCONT)
        return found


def main():
    program = str(Path(sys.argv[1]).resolve(strict=True))
    preview = Preview(program)
    preview.read()
    preview.type(b'\r\r')
    page = preview.type(b' \r' + PASSPHRASE + b'\r' + PASSPHRASE + b'\r')
    key = re.search(rb'm([a-z]{4}(?:-[a-z]{4}){7})\x1b', page)[1]
    secrets = {'passphrase': PASSPHRASE, 'recovery key': key, 'first half': key[:19], 'second half': key[20:]}
    # The search itself has to work, or finding nothing would mean nothing.
    if not all(preview.copies(secret) for secret in secrets.values()):
        sys.exit('Cannot see the secrets while they are in use')
    later = preview.type(b'\r')
    gap = re.search(rb'm([*_]{4}(?:-[*_]{4}){7})\x1b', later)[1].index(b'_')
    if (left := preview.copies(key)) != 1:
        sys.exit(f'{left} copies of the recovery key after its page')
    later += preview.type(key[gap:gap + 9] + b'\r') + preview.type(b'mira\rx\rx\r')
    os.write(preview.tty, b'\x1b[21~')
    time.sleep(1.2)
    left = [name for name, secret in secrets.items() if preview.copies(secret)]
    later += preview.read(5)
    if left:
        sys.exit(f'Still in memory on the closing page: {", ".join(left)}')
    if b'Preview complete' not in later or key[:19] in later or key[20:] in later:
        sys.exit('The closing page is missing or shows the recovery key')
    print('The key left the screen with its page. No text with either secret remains on the closing page.')


if __name__ == '__main__':
    main()
