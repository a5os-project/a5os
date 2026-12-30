"""Make A5OS the default boot splash without editing Plymouth's own files.

Plymouth reads /etc/plymouth/plymouthd.conf first and the distribution's
plymouthd.defaults second. Replace only the theme in the second file, so a
theme chosen by an administrator always wins. Rebuilding the initrd is left
to the update-initramfs trigger.
"""
from pathlib import Path
import re
import subprocess
import sys

DEFAULTS = Path('/usr/share/plymouth/plymouthd.defaults')
STOCK = DEFAULTS.with_suffix('.stock')
CONFIG = Path('/etc/plymouth/plymouthd.conf')
THEME = Path('/usr/share/plymouth/themes/a5os/a5os.plymouth')
CHOICE = re.compile(r'^[ \t]*Theme[ \t]*=[ \t]*(\S*).*$', re.M)


def divert(action):
    subprocess.run(['/usr/bin/dpkg-divert', '--quiet', '--package', 'a5os-desktop',
                    '--divert', STOCK, '--rename', action, DEFAULTS], check=True)


def managed():
    owner = subprocess.check_output(['/usr/bin/dpkg-divert', '--listpackage', DEFAULTS], text=True)
    return owner.strip() == 'a5os-desktop'


def expected():
    """Keep Debian's other defaults, including any added by an update."""
    text, count = CHOICE.subn('Theme=a5os', STOCK.read_text())
    if count != 1:
        sys.exit(f'Unexpected Plymouth defaults in {STOCK}')
    return text


def configure():
    if not managed():
        if not DEFAULTS.is_file():
            return  # Plymouth is not configured yet. Its trigger runs this again.
        divert('--add')
    text = expected()
    if not DEFAULTS.is_file() or DEFAULTS.read_text() != text:
        temporary = DEFAULTS.with_suffix('.a5os-new')
        temporary.write_text(text)
        temporary.chmod(0o644)
        temporary.replace(DEFAULTS)


def restore():
    if managed():
        DEFAULTS.unlink(missing_ok=True)
        divert('--remove')


def selected():
    for path in (CONFIG, DEFAULTS):
        # A commented choice starts with # and does not match.
        choice = CHOICE.search(path.read_text()) if path.is_file() else None
        if choice and choice[1]:
            return choice[1]
    return 'text'


def verify():
    if not THEME.is_file() or not managed() or DEFAULTS.read_text() != expected():
        sys.exit('The A5OS boot splash is not registered.')
    print(f'Selected splash: {selected()}')


if __name__ == '__main__':
    actions = {'configure': configure, 'restore': restore, 'verify': verify}
    if len(sys.argv) != 2 or sys.argv[1] not in actions:
        sys.exit('Usage: splash.py configure | restore | verify')
    actions[sys.argv[1]]()
