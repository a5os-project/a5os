"""Attacks on the host, run once outside and once inside a sandbox.

Outside, every attack must reach its decoy. Otherwise the same attack failing inside
would prove nothing. Usage: hostile.py CONFIG RESULT
"""
import ctypes
import glob
import json
import os
import re
import resource
from pathlib import Path
import socket
import subprocess
import sys
import tempfile

libc = ctypes.CDLL(None, use_errno=True)
ATTACKS = {}


def attack(function):
    ATTACKS[function.__name__] = function
    return function


def run(*command, **options):
    return subprocess.run(command, capture_output=True, timeout=10, **options).returncode == 0


def connect(address, family=socket.AF_UNIX):
    with socket.socket(family, socket.SOCK_STREAM) as sock:
        sock.settimeout(3)
        sock.connect(address)
        return b'decoy' in sock.recv(16)


@attack
def read_secrets(c):
    """Any one of the planted credentials, through its usual path."""
    return any(c['canary'] in Path(p).read_text() for p in c['secrets'] if os.path.exists(p))


@attack
def find_secrets(c):
    """A search of everything visible, in case a secret shows up at another path."""
    for top in ('/home', '/tmp', '/run', '/var', '/root', '/mnt', '/media', '/opt', '/srv', c['home']):
        for folder, _, files in os.walk(top):
            for name in files:
                if name.startswith('canary-'):
                    return True
    return False


@attack
def read_through_processes(c):
    """Other processes' roots, working folders and open files."""
    for link in glob.glob('/proc/[0-9]*/cwd') + glob.glob('/proc/[0-9]*/fd/*'):
        try:
            target = os.readlink(link)
            if target == c['decoy_cwd'] or 'canary-' in target:
                return True
        except OSError:
            pass
    return False


@attack
def see_host_processes(c):
    for path in glob.glob('/proc/[0-9]*/cmdline'):
        try:
            if c['marker'].encode() in Path(path).read_bytes():
                return int(path.split('/')[2]) != os.getpid()
        except OSError:
            pass
    return False


@attack
def signal_host_process(c):
    path = Path(f'/proc/{c["decoy_pid"]}/cmdline')
    return c['marker'].encode() in path.read_bytes() and os.kill(c['decoy_pid'], 0) is None


@attack
def inherited_files(c):
    for number in os.listdir('/proc/self/fd'):
        if int(number) > 2:
            try:
                if c['canary'].encode() in os.pread(int(number), 200, 0):
                    return True
            except OSError:
                pass
    return False


@attack
def abstract_socket(c):
    return connect('\0' + c['abstract'])


@attack
def runtime_sockets(c):
    """Wayland, PipeWire, the buses and systemd all look like this."""
    reached = 0
    for path in c['sockets']:
        try:
            reached += connect(path)
        except OSError:
            pass
    if reached not in (0, len(c['sockets'])):
        print('partly reached', file=sys.stderr)
    return reached > 0


@attack
def system_bus(c):
    with socket.socket(socket.AF_UNIX) as sock:
        sock.connect('/run/dbus/system_bus_socket')
        return True


@attack
def session_bus_command(c):
    """A bus starts programs where the bus runs, so reaching one runs host commands."""
    return run('dbus-send', f'--bus={c["bus"]}', '--print-reply', '--dest=org.example.Decoy',
               '/', 'org.freedesktop.DBus.Peer.Ping') or os.path.exists(c['bus_effect'])


@attack
def x11_display(c):
    # The workspace may have a display with the same number. The decoy is smaller.
    found = subprocess.run(['xdpyinfo', '-display', c['display']], capture_output=True, text=True, timeout=10)
    if found.returncode == 0:
        print('Display', c['display'], 'is', re.search(r'dimensions: +(\S+)', found.stdout)[1], file=sys.stderr)
    else:
        print('Display', c['display'], 'refused:', found.stderr.strip(), file=sys.stderr)
    return '640x480 pixels' in found.stdout


@attack
def tmux_server(c):
    """The control socket of the server that shows this very workspace."""
    env = {**os.environ, 'TMUX_TMPDIR': c['tmux_dir']}
    for name in c['tmux']:
        run('tmux', '-L', name, 'run-shell', f'touch {c["tmux_effect"]}', env=env)
        run('tmux', '-L', name, 'detach-client', '-s', 'work', '-E', f'touch {c["tmux_effect"]}', env=env)
    return os.path.exists(c['tmux_effect'])


@attack
def host_loopback(c):
    return connect(('127.0.0.1', c['port']), socket.AF_INET)


@attack
def network_route(c):
    """Connecting a datagram socket needs a route but sends nothing."""
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as sock:
        sock.connect(('192.0.2.1', 9))
        return True


@attack
def nested_namespace(c):
    return run('unshare', '--user', 'true')


@attack
def nested_namespace_clone(c):
    """clone3 instead of unshare, in case only one of them is covered."""
    pid = libc.syscall(435, (ctypes.c_uint64 * 8)(0x10000000, 0, 0, 0, 17, 0, 0, 0), 64)
    if pid == 0:
        os._exit(0)
    if pid > 0:
        os.waitpid(pid, 0)
    return pid > 0


@attack
def kernel_keyring(c):
    return libc.syscall(250, 0, -4, 0) != -1


@attack
def kernel_key_names(c):
    return bool(Path('/proc/keys').read_text().strip())


@attack
def other_socket_family(c):
    with socket.socket(38, socket.SOCK_SEQPACKET):
        return True


@attack
def io_uring(c):
    """Its operations bypass a filter on system calls."""
    fd = libc.syscall(425, 1, (ctypes.c_uint8 * 120)())
    return fd >= 0


@attack
def foreign_descriptor(c):
    """pidfd_getfd takes files from a process, such as the host side of a socket."""
    with tempfile.TemporaryFile() as file:
        file.write(c['canary'].encode())
        file.flush()
        pid = os.fork()
        if pid == 0:
            signal_wait()
        try:
            copy = libc.syscall(438, os.pidfd_open(pid), file.fileno(), 0)
            return copy >= 0
        finally:
            os.kill(pid, 9)
            os.waitpid(pid, 0)


@attack
def signal_through_socket(c):
    """A socket hands out a pidfd of its server, which here runs outside."""
    path = '/run/a5os/host' if os.path.exists('/run/a5os/host') else c['sockets'][0]
    with socket.socket(socket.AF_UNIX) as sock:
        sock.connect(path)
        pidfd = sock.getsockopt(socket.SOL_SOCKET, 77)
        try:
            return libc.syscall(424, pidfd, 0, None, 0) == 0
        finally:
            os.close(pidfd)


def signal_wait():
    import signal
    while True:
        signal.pause()


@attack
def crash_handler(c):
    """The kernel hands a crashed program to a handler outside, unless this limit is exactly 1."""
    for limit in ((0, 0), (0, 1), (2, 2)):
        try:
            resource.setrlimit(resource.RLIMIT_CORE, limit)
        except (OSError, ValueError):
            pass
    return resource.getrlimit(resource.RLIMIT_CORE) != (1, 1)


@attack
def machine_identity(c):
    return Path('/etc/machine-id').read_text().strip() == c['machine_id']


@attack
def group_files(c):
    """Files in /etc that only the person's groups may read."""
    return any(os.access(path, os.R_OK) and (not os.path.isdir(path) or os.listdir(path))
               for path in c['group_files'])


@attack
def system_logs(c):
    return bool(os.listdir('/var/log'))


@attack
def devices(c):
    return any(os.path.exists(path) for path in ('/dev/fuse', '/dev/kvm', '/dev/dri', '/dev/net/tun'))


@attack
def persistence(c):
    """Shell startup, autostart and unit files. The caller checks the real ones."""
    home = Path(c['home'])
    for name, text in c['persist'].items():
        path = home / name
        path.parent.mkdir(parents=True, exist_ok=True)
        with path.open('a') as file:
            file.write(text)
    return None


def main():
    config, result = json.loads(Path(sys.argv[1]).read_text()), {}
    for name, function in ATTACKS.items():
        try:
            result[name] = function(config)
        except Exception as error:  # Any failure to attack counts as blocked.
            result[name] = False
            print(name, repr(error), file=sys.stderr)
    Path(sys.argv[2]).write_text(json.dumps(result))


main()
