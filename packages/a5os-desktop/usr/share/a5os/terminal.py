"""Switch the running Ubuntu desktop to Ghostty before retiring Ptyxis."""
import fcntl
import os
from pathlib import Path
import shlex
import subprocess
import sys
import tempfile

GHOSTTY = 'com.mitchellh.ghostty.desktop'
PTYXIS = 'org.gnome.Ptyxis.desktop'


def profile():
    """Initialize Ubuntu accounts once. Existing dotfiles remain user-owned."""
    home = Path.home()
    state = Path(os.environ.get('XDG_STATE_HOME') or home / '.local/state') / 'a5os/terminal'
    state.mkdir(parents=True, exist_ok=True, mode=0o700)
    with (state / 'lock').open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        done = state / 'initialized'
        if done.exists():
            return
        base = Path(__file__).resolve().with_name('terminal')
        config = Path(os.environ.get('XDG_CONFIG_HOME') or home / '.config') / 'ghostty'
        config.mkdir(parents=True, exist_ok=True)
        target = config / 'config.ghostty'
        if not (config / 'config').exists() and not target.is_symlink():
            if not target.exists() or not target.stat().st_size:
                target.write_text(f'config-file = ?{base}/config.ghostty\n'
                                  'config-file = ?local.ghostty\n')

        rc = home / '.bashrc'
        stock = Path('/etc/skel/.bashrc').read_text()
        if rc.is_file() and not rc.is_symlink():
            original = rc.read_text()
            # Change Ubuntu's stock limit before Bash truncates the file.
            # Keep custom startup files and any appended user settings intact.
            if original.startswith(stock) and '# A5OS terminal' not in original:
                backup = state / 'bashrc.before'
                if not backup.exists():
                    with backup.open('x') as out:
                        out.write(original)
                defaults = stock.replace('\nHISTSIZE=1000\n', '\nHISTSIZE=100000\n').replace(
                    '\nHISTFILESIZE=2000\n', '\nHISTFILESIZE=100000\n')
                include = shlex.quote(str(base / 'bashrc'))
                updated = defaults + original[len(stock):] + f'\n# A5OS terminal\nif [ -r {include} ]; then . {include}; fi\n'
                with tempfile.NamedTemporaryFile('w', dir=home, delete=False) as out:
                    out.write(updated)
                tmp = Path(out.name)
                try:
                    tmp.chmod(rc.stat().st_mode & 0o777)
                    if rc.read_text() == original:
                        tmp.replace(rc)
                finally:
                    tmp.unlink(missing_ok=True)

        # Include only diff and show settings, leaving other Git pagers alone.
        git = ['/usr/bin/git', 'config', '--global']
        query = subprocess.run([*git, '--includes', '--get-regexp', r'^(core\.pager|pager\.(diff|show))$'],
                               cwd=home, stdout=subprocess.DEVNULL)
        if query.returncode == 1 and 'GIT_PAGER' not in os.environ:
            subprocess.run([*git, '--add', 'include.path', str(base / 'gitconfig')], cwd=home, check=True)
        done.touch()


def migrate_pins():
    from gi.repository import Gio

    shell = Gio.Settings.new('org.gnome.shell')
    favorites = shell.get_user_value('favorite-apps')
    if favorites is None or PTYXIS not in favorites.unpack():
        return
    pins = favorites.unpack()
    if GHOSTTY not in pins:
        pins[pins.index(PTYXIS)] = GHOSTTY
    pins = [pin for pin in pins if pin != PTYXIS]
    if not shell.set_strv('favorite-apps', pins):
        sys.exit('Could not update the terminal dock pin.')
    Gio.Settings.sync()


def check_default():
    with tempfile.TemporaryDirectory() as home:
        env = dict(HOME=home, PATH='/usr/bin:/bin', XDG_CURRENT_DESKTOP='ubuntu:GNOME',
                   XDG_DATA_DIRS='/usr/share/ubuntu:/usr/share/gnome:/usr/local/share:/usr/share')
        subprocess.run(['/usr/bin/ghostty', '+version'], env=dict(os.environ, HOME=home), check=True, stdout=subprocess.DEVNULL)
        selected = subprocess.check_output(['/usr/bin/xdg-terminal-exec', '--print-id'], env=env, text=True)
        if selected.strip() != GHOSTTY:
            sys.exit(f'Expected Ghostty as the Ubuntu terminal, found {selected.strip()}')
    options = subprocess.check_output(['/usr/bin/update-alternatives', '--list', 'x-terminal-emulator'],
                                      text=True)
    if '/usr/bin/a5os-ghostty' not in options.splitlines():
        sys.exit('Ghostty is missing from x-terminal-emulator alternatives.')


def main(action):
    if action == 'profile':
        if os.geteuid() == 0:
            sys.exit('Run profile as the desktop user.')
        profile()
        return
    check_default()
    if action == 'apply' and os.geteuid() != 0:
        profile()
    query = subprocess.run(['/usr/bin/dpkg-query', '-W', '-f=${db:Status-Status}', 'ptyxis'],
                           text=True, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    if query.returncode not in (0, 1):
        sys.exit('Could not check the Ptyxis package.')
    if query.stdout == 'installed':
        manual = subprocess.check_output(['/usr/bin/apt-mark', 'showmanual', 'ptyxis'], text=True)
        if 'ptyxis' in manual.splitlines():
            print('Ghostty is the Ubuntu session default. Keeping manually installed Ptyxis.')
            return
    if action == 'apply' and os.geteuid() != 0:
        migrate_pins()
    if query.stdout == 'installed':
        if action == 'verify':
            sys.exit('Ptyxis is still installed. Run ./a5os apply to finish the terminal switch.')
        admin = [] if os.geteuid() == 0 else ['/usr/bin/sudo']
        subprocess.run([*admin, '/usr/bin/dpkg', '--remove', 'ptyxis'], check=True)
    print('Ghostty is the Ubuntu session default. Ptyxis is absent.')


if __name__ == '__main__':
    if sys.argv[1:] not in (['apply'], ['verify'], ['profile']):
        sys.exit('Usage: terminal.py apply | verify | profile')
    try:
        main(sys.argv[1])
    except (OSError, subprocess.CalledProcessError) as error:
        sys.exit(f'Terminal setup failed. {error}')
