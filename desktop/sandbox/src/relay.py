"""Runs in the browser's Flatpak, which has no network. Offers the supervisor's socket
as a local SOCKS proxy, then becomes Chromium with its DevTools pipe on 3 and 4."""
import os
import socket
import sys
import threading


def copy(source, target):
    try:
        while data := source.recv(65536):
            target.sendall(data)
    except OSError:
        pass
    try:
        target.shutdown(socket.SHUT_WR)
    except OSError:
        pass


def serve(client):
    outside = socket.socket(socket.AF_UNIX)
    outside.connect(os.path.join(os.path.dirname(__file__), 'proxy'))
    back = threading.Thread(target=copy, args=(outside, client), daemon=True)
    back.start()
    copy(client, outside)
    back.join()
    client.close()
    outside.close()


server = socket.create_server(('127.0.0.1', 1080))
if os.fork() == 0:
    # Holding the pipe here would hide that Chromium closed it.
    os.dup2(os.open('/dev/null', os.O_RDWR), 0)
    os.dup2(0, 1)
    while True:
        threading.Thread(target=serve, args=(server.accept()[0],), daemon=True).start()
os.dup2(0, 3)
os.dup2(1, 4)
os.dup2(os.open('/dev/null', os.O_RDWR), 0)
os.dup2(2, 1)
os.execv('/app/bin/chromium', ['chromium', *sys.argv[1:]])
