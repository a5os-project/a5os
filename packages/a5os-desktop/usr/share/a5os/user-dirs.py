"""Disable only the default XDG Desktop, before xdg-user-dirs creates it."""
import gettext
import os
from pathlib import Path
import re
import tempfile


def defaults(config):
    # The folder may have been created under a different login language.
    locale = config / 'user-dirs.locale'
    languages = locale.read_text().strip().split('.')[:1] if locale.is_file() else None
    yield 'Desktop'
    for directory in ('/usr/share/locale', '/usr/share/locale-langpack'):
        catalog = gettext.translation('xdg-user-dirs', directory, languages, fallback=True)
        yield catalog.gettext('Desktop')


def configure(config):
    # Respect accounts and sites that have opted out of user-dirs updates.
    for directory in (Path('/etc/xdg'), config):
        policy = directory / 'user-dirs.conf'
        if policy.is_file() and re.search(rb'^\s*enabled\s*=\s*false\b', policy.read_bytes(), re.I | re.M):
            return
    path = config / 'user-dirs.dirs'
    if path.is_symlink() or (path.exists() and not path.is_file()):
        return
    if path.exists() and (path.stat().st_nlink != 1 or not os.access(path, os.W_OK)):
        return
    original = path.read_bytes() if path.exists() else b''
    entries = list(re.finditer(rb'^[ \t]*XDG_DESKTOP_DIR[ \t]*=.*$', original, re.M))
    disabled = b'XDG_DESKTOP_DIR="$HOME/"'
    if entries:
        # Preserve custom paths, ambiguous files and the normal disabled value.
        if entries[0].group() == disabled:
            return
        if len(entries) != 1 or entries[0].group() not in {
                b'XDG_DESKTOP_DIR="$HOME/' + os.fsencode(name) + b'"' for name in defaults(config)}:
            return
        updated = original[:entries[0].start()] + disabled + original[entries[0].end():]
    else:
        updated = original + (b'\n' if original and not original.endswith(b'\n') else b'') + disabled + b'\n'
    config.mkdir(mode=0o700, parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=config, delete_on_close=False) as tmp:
        tmp.write(updated)
        tmp.close()
        os.replace(tmp.name, path)


if __name__ == '__main__':
    configure(Path(os.environ.get('XDG_CONFIG_HOME') or Path.home() / '.config'))
