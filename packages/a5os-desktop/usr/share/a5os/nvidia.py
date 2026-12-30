"""Decide, install and check the NVIDIA graphics driver of this computer.

plan      Print a5os-nvidia when every NVIDIA card here is supported and no
          NVIDIA driver runs yet. The explanation goes to stderr. Exit code 3
          means that a card is unsupported and stays on nouveau.
verify    Fail when a supported card has no driver installed.
review    Explain the state and offer the installation, in a terminal.
enroll    Ask the firmware to trust the driver key. Prints a one-time code.
fallback  Start nouveau at boot when the NVIDIA driver does not start.
"""
import argparse
import os
from pathlib import Path
import secrets
import subprocess
import sys

PCI = Path('/sys/bus/pci/devices')
GPUS = Path(__file__).with_name('nvidia-gpus')
PACKAGE = 'a5os-nvidia'
SECURE_BOOT = Path('/sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c')
KEY = Path('/var/lib/dkms/mok.pub')
REASON = Path('/run/a5os-graphics/reason')
HELPER = Path(__file__).resolve()
ENROLL = f'sudo python3 -I {HELPER} enroll'


def say(text):
    print(text, file=sys.stderr)


def bound(device):
    # An unbound device has no driver link and keeps the name "driver".
    return (device / 'driver').resolve().name


def graphics_devices(pci):
    for device in sorted(pci.iterdir()):
        try:
            if ((device / 'vendor').read_text().strip() == '0x10de'
                    and (device / 'class').read_text().startswith('0x03')
                    and bound(device) != 'vfio-pci'):  # Reserved for a virtual machine.
                yield device
        except FileNotFoundError:
            continue  # Device unplugged during enumeration.


def describe(device):
    gpu = (device / 'device').read_text().strip().removeprefix('0x')
    query = subprocess.run(['/usr/bin/udevadm', 'info', '--query=property', '--value',
                            '--property=ID_MODEL_FROM_DATABASE', f'--path={device}'],
                           capture_output=True, text=True, check=False)
    name = query.stdout.strip() if query.returncode == 0 else ''
    return f'{name or "NVIDIA graphics card"} (10de:{gpu})'


def unsupported(devices):
    """Explain the first card that the driver does not cover, or return None.

    The NVIDIA packages stop nouveau from starting by itself, so one
    unsupported card keeps the whole computer on nouveau.
    """
    known = {int(value, 16) for line in GPUS.read_text().splitlines()
             if not line.startswith('#') for value in line.split()}
    for device in devices:
        gpu = int((device / 'device').read_text(), 16)
        if gpu < min(known):
            return (f'{describe(device)} is too old for the current NVIDIA driver. NVIDIA supports GeForce '
                    'GTX 16, RTX 20 and newer cards. A5OS uses the open source nouveau driver instead.')
        if gpu not in known:
            return (f'{describe(device)} is not on the list of cards that the NVIDIA driver in A5OS supports. '
                    'A5OS uses the open source nouveau driver instead. A later update can add the card.')
    return None


def installed(name=PACKAGE):
    query = subprocess.run(['/usr/bin/dpkg-query', '-W', '-f=${db:Status-Status}', name],
                           capture_output=True, text=True, check=False)
    return query.returncode == 0 and query.stdout == 'installed'


def plan(pci=PCI):
    """Return the packages to install and whether nouveau is the final choice."""
    devices = list(graphics_devices(pci))
    if not devices:
        return [], False
    if any(bound(device) == 'nvidia' for device in devices):
        say('The NVIDIA driver is active. Keeping it.')
        return [], False
    reason = unsupported(devices)
    if reason:
        say(reason)
        return [], True
    if installed():
        explain_inactive()
        return [], False
    names = ' and '.join(describe(device) for device in devices)
    say(f'Found {names}. A5OS uses the NVIDIA driver for it.')
    if enrollment():
        say('Secure Boot is on. The driver starts after you confirm its key once. Until then, A5OS uses '
            'the nouveau driver.')
    return [PACKAGE], False


def enrollment(key=None):
    """Return None when Secure Boot has nothing left to ask, else the key state."""
    key = key or KEY
    try:
        # efivarfs puts four attribute bytes before the value.
        if SECURE_BOOT.read_bytes()[4:] != b'\x01':
            return None
    except OSError:
        return None
    if not key.is_file():
        return 'missing'
    test = subprocess.run(['/usr/bin/mokutil', '--test-key', key], text=True, check=False,
                          stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env={'LC_ALL': 'C'})
    if 'already enrolled' in test.stdout:
        return None
    return 'pending' if 'enrollment request' in test.stdout else 'needed'


def explain_inactive():
    state = enrollment()
    if state == 'needed':
        say('The NVIDIA driver is installed, but Secure Boot does not trust it yet. '
            f'Run {ENROLL}')
    elif state == 'pending':
        say('Restart to finish. Choose Enroll MOK on the blue screen and enter your code. '
            f'For a new code, run {ENROLL}')
    elif state == 'missing':
        # DKMS builds unsigned modules when openssl is missing.
        say('The NVIDIA driver is installed but was not signed for Secure Boot. Run '
            'sudo apt install --reinstall openssl nvidia-kernel-open-dkms to build it again.')
    else:
        say('The NVIDIA driver is installed but not active. Restart the computer. If it stays inactive, '
            'run sudo dkms autoinstall and check its output.')


def enroll(key=None):
    """Request the enrollment and print a code for the firmware's own screen.

    That screen uses a US keyboard, so the code has digits only.
    """
    key = key or KEY
    state = enrollment(key)
    if state is None:
        say('Secure Boot needs no confirmation for the NVIDIA driver.')
        return 0
    if state == 'missing':
        explain_inactive()
        return 1
    if os.geteuid():
        sys.exit(f'Run {ENROLL}')
    code = f'{secrets.randbelow(10 ** 8):08d}'
    digest = subprocess.run(['/usr/bin/openssl', 'passwd', '-6', '-stdin'], input=code + '\n', text=True,
                            stdout=subprocess.PIPE, check=True).stdout
    hashed = Path('/run/a5os-enroll')
    hashed.touch(mode=0o600)
    try:
        hashed.write_text(digest)
        # A second request replaces the first, including its code.
        if subprocess.run(['/usr/bin/mokutil', '--import', key, '--hash-file', hashed], check=False,
                          stdout=sys.stderr).returncode:
            say('The key was not registered. A5OS keeps using the nouveau driver until you try again.')
            return 1
    finally:
        hashed.unlink()
    say('Secure Boot only starts drivers it trusts. The NVIDIA driver was signed with a key that exists '
        'only on this computer. Confirm that key once.\n\n'
        '1. Write down the code below.\n'
        '2. Restart. A blue screen appears before A5OS starts.\n'
        '3. Choose Enroll MOK, Continue and Yes, enter the code and choose Reboot.\n\n'
        'If you miss the blue screen, A5OS starts with the nouveau driver. Run this for a new code:\n'
        f'{ENROLL}\n')
    print(code)
    return 0


def confirm(question):
    return input(f'\n{question} [y/N] ').strip().lower() in ('y', 'yes')


def as_root(*command):
    return subprocess.run(['/usr/bin/sudo', *command], check=False).returncode


def review(pci=PCI):
    if not any(graphics_devices(pci)):
        say('This computer has no NVIDIA graphics. Intel and AMD graphics need no extra driver.')
        return 0
    packages, _ = plan(pci)
    if packages:
        say('NVIDIA’s license applies: https://www.nvidia.com/en-us/drivers/nvidia-license/linux/')
        if not confirm('Install the NVIDIA driver now?'):
            return 0
        # APT shows its own summary and questions. Never remove other software.
        if as_root('/usr/bin/apt-get', '--no-remove', 'install', *packages, 'nvidia-driver-cuda', 'nvidia-settings'):
            say('The driver was not installed. Your current graphics driver stays in use.')
            return 1
        if not enrollment():
            say('\nThe NVIDIA driver is installed. Restart the computer to use it.')
            return 0
    elif not installed() or enrollment() not in ('needed', 'pending'):
        return 0
    if not confirm('Get the Secure Boot code now?'):
        say(f'A5OS uses the nouveau driver until you do. You can run this later:\n{ENROLL}')
        return 0
    return as_root('/usr/bin/python3', '-I', HELPER, 'enroll')


def fallback(pci=PCI):
    """Give a card without a driver to nouveau. The NVIDIA packages blacklist it.

    A kernel that DKMS could not build for, or a key that Secure Boot does not
    trust, would otherwise leave the monitors on this card without a picture.
    The desktop could even start on another, unconnected GPU.
    """
    def idle():
        return [device for device in graphics_devices(pci) if bound(device) == 'driver']

    if not idle():
        return 0
    # The blacklist only stops automatic loading. Both names work here.
    for module in ('nvidia-drm', 'nouveau'):
        subprocess.run(['/usr/sbin/modprobe', '--quiet', module], check=False)
        if not idle():
            break
    else:
        say('A5OS: No driver starts this NVIDIA graphics card. Connect the monitor to another '
            'graphics output, or start an older kernel from Advanced options in the boot menu.')
        return 1
    if module == 'nouveau':
        built = subprocess.run(['/usr/sbin/modinfo', 'nvidia-drm'], stdout=subprocess.DEVNULL,
                               stderr=subprocess.DEVNULL, check=False).returncode == 0
        reason = 'missing' if not built else 'secure-boot' if enrollment() else 'failed'
        say('A5OS: The NVIDIA driver did not start. Using the nouveau driver instead.')
        if REASON.parent.is_dir():  # For the message after sign-in.
            REASON.write_text(reason + '\n')
    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('action', choices=('plan', 'verify', 'review', 'enroll', 'fallback'))
    parser.add_argument('--key', type=Path, help='driver key of a system that is not running, for enroll')
    options = parser.parse_args()
    if options.action == 'plan':
        packages, nouveau = plan()
        print(*packages, sep='\n', end='\n' if packages else '')
        return 3 if nouveau else 0
    if options.action == 'verify':
        packages, _ = plan()
        return f'Missing NVIDIA package: {packages[0]}' if packages else 0
    if options.action == 'review':
        if not sys.stdin.isatty():
            return 'Run the driver review in a terminal.'
        result = review()
        input('\nPress Enter to close. ')  # Welcome and Settings open this in its own window.
        return result
    if options.action == 'enroll':
        return enroll(options.key)
    return fallback()


if __name__ == '__main__':
    sys.exit(main())
