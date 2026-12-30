"""Initialize a new account's terminal and check that Ghostty is the default."""
import fcntl
import os
from pathlib import Path
import shlex
import subprocess
import sys
import tempfile

GHOSTTY = 'com.mitchellh.ghostty.desktop'


def profile():
    """Initialize each account once. Existing dotfiles remain user-owned."""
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
            # Change Debian's stock limit before Bash truncates the file.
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


def verify():
    with tempfile.TemporaryDirectory() as home:
        env = dict(HOME=home, PATH='/usr/bin:/bin', XDG_CURRENT_DESKTOP='A5OS:GNOME',
                   XDG_DATA_DIRS='/usr/share/a5os:/usr/share/gnome:/usr/local/share:/usr/share')
        subprocess.run(['/usr/bin/ghostty', '+version'], env=dict(os.environ, HOME=home), check=True, stdout=subprocess.DEVNULL)
        subprocess.run(['/usr/lib/a5os/starship', '--version'], env=env, check=True, stdout=subprocess.DEVNULL)
        selected = subprocess.check_output(['/usr/bin/xdg-terminal-exec', '--print-id'], env=env, text=True)
        if selected.strip() != GHOSTTY:
            sys.exit(f'Expected Ghostty as the A5OS terminal, found {selected.strip()}')
    options = subprocess.check_output(['/usr/bin/update-alternatives', '--list', 'x-terminal-emulator'],
                                      text=True)
    if '/usr/bin/a5os-ghostty' not in options.splitlines():
        sys.exit('Ghostty is missing from x-terminal-emulator alternatives.')
    print('Ghostty is the A5OS session default.')


if __name__ == '__main__':
    if sys.argv[1:] not in (['verify'], ['profile']):
        sys.exit('Usage: terminal.py verify | profile')
    try:
        if sys.argv[1] == 'verify':
            verify()
        elif os.geteuid() == 0:
            sys.exit('Run profile as the desktop user.')
        else:
            profile()
    except (OSError, subprocess.CalledProcessError) as error:
        sys.exit(f'Terminal setup failed. {error}')
