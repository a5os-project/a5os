"""Style the legacy Chromium Embedded Framework window in Wayland Flatpaks."""
import configparser
import hashlib
from io import BytesIO
import mmap
import os
from pathlib import Path
import re
import shutil
import struct
import sys
import tempfile

# DataPack v5. IDs move between Chromium releases. Match the complete group
# of 47 original PNGs, including borders and caption buttons, at each scale.
FRAMES = {
    100: '20f660087af0d291d6f9dd12a51ae0c4dd5f66e6d9958ce17e6ec9f973e9597a',
    200: '08531e0483eb7f4ce14fb15f3de68beb97eacf2c68503b98f2f820ecc433e507',
}
FLATPAK = '/usr/bin/flatpak'
SCRIPT = '/usr/share/a5os/frames.py'
APP_ID = re.compile(r'[A-Za-z0-9_][A-Za-z0-9_.-]+')
SYSTEM = Path('/var/lib/flatpak')
# CEF embeds its supported platform API hashes as C strings. This is a
# prefilter for the image fallback. The adapter checks the active API.
CEF_API = b'95e5118d3fc65ae6c2645b6f381947d38586e669'
BAR = Path(__file__).with_name('cef-bar.so')
if not BAR.is_file():
    BAR = Path('/usr/lib/a5os/cef-bar.so')


def installations():
    home = Path(os.environ.get('XDG_DATA_HOME', Path.home() / '.local/share'))
    return home / 'flatpak', SYSTEM


def artwork(index, size):
    from PIL import Image, ImageDraw

    # CEF uses white caption text regardless of the GTK color scheme.
    if index in (11, 12):
        return Image.new('RGB', size, '#24242e' if index == 11 else '#30303a')
    image = Image.new('RGBA', (size[0] * 4, size[1] * 4))
    draw = ImageDraw.Draw(image)
    if 3 <= index <= 5 or 13 <= index <= 20:
        state = (index - (3 if index < 6 else 13)) % 3
        x, y = image.width // 2, 39
        if state:
            fill = ('#d94141', '#af2828') if index < 6 else ('#494953', '#5b5b67')
            draw.rounded_rectangle((x-39, 5, x+39, 71), 24, fill[state-1])
        ink = '#f7f7fa'
        if index < 6:
            for d in (-16, 16):
                draw.line((x-16, y-d, x+16, y+d), ink, 6)
        elif index < 16:
            draw.rounded_rectangle((x-16, y-16, x+16, y+16), 5, outline=ink, width=5)
        elif index < 19:
            draw.line((x-17, y+11, x+17, y+11), ink, 6)
        else:
            draw.rectangle((x-17, y-8, x+8, y+17), outline=ink, width=5)
            draw.line((x-8, y-13, x-8, y-17, x+17, y-17, x+17, y+9, x+13, y+9), ink, 5)
    return image.resize(size, Image.Resampling.LANCZOS)


def frame_group(data, scale):
    if len(data) < 12 or data[:4] != b'\x05\0\0\0':
        return None
    count, aliases = struct.unpack_from('<HH', data, 8)
    header = 12 + 6 * (count + 1) + 4 * aliases
    if header > len(data):
        return None
    offsets = [struct.unpack_from('<I', data, 14 + i*6)[0] for i in range(count+1)]
    if offsets[0] != header or offsets[-1] != len(data) or offsets != sorted(offsets):
        return None
    for start in range(count - 46):
        pos = offsets[start+11]
        if data[pos+16:pos+24] != struct.pack('>II', 64, 128):
            continue
        if offsets[start+47] - offsets[start] > 128 * 1024:
            continue
        chunk = data[offsets[start]:offsets[start+47]]
        if hashlib.sha256(chunk).hexdigest() != FRAMES[scale]:
            continue
        return start, offsets
    return None


def style(data, scale):
    group = frame_group(data, scale)
    if not group:
        return None
    start, offsets = group
    # Check the resource boundaries as well as the bytes of the group.
    output = bytearray(data[:offsets[start]])
    for i in range(start, start+47):
        struct.pack_into('<I', output, 14 + i*6, len(output))
        png = data[offsets[i]:offsets[i+1]]
        if not png.startswith(b'\x89PNG\r\n\x1a\n') or len(png) < 24:
            return None
        size = struct.unpack_from('>II', png, 16)
        if min(size) < 1 or max(size) > 256:
            return None
        styled = BytesIO()
        artwork(i-start, size).save(styled, 'PNG')
        output.extend(styled.getvalue())
    delta = len(output) - offsets[start+47]
    for i in range(start+47, len(offsets)):
        struct.pack_into('<I', output, 14 + i*6, offsets[i]+delta)
    output.extend(data[offsets[start+47]:])
    return output


def bundle(root):
    # Limit discovery to the usual /app/{extra/,}share/<name> and /app/<name>.
    for pattern in ('.', '*', 'share/*', 'extra/*', 'extra/share/*', 'lib/*', 'libexec/*', 'opt/*'):
        for folder in ([root] if pattern == '.' else root.glob(pattern)):
            if (folder / 'libcef.so').is_file() and folder.resolve() == folder:
                if all((folder / f'chrome_{n}_percent.pak').is_file() for n in FRAMES):
                    return folder
    return None


def resources(folder, *, render=False):
    packs = {}
    for scale in FRAMES:
        path = folder / f'chrome_{scale}_percent.pak'
        if path.is_symlink() or path.stat().st_size > 16 << 20:
            return None
        data = path.read_bytes()
        if render:
            packs[path] = style(data, scale)
            if packs[path] is None:
                return None
        elif frame_group(data, scale):
            packs[path] = data
        else:
            return None
    return packs


def overlay(root, folder, target):
    packs = resources(folder, render=True)
    if not packs:
        return False

    # Flatpak exposes the original deployment read-only at /run/parent/app.
    # CEF locates resources relative to /proc/self/exe, so the executable
    # itself must be in /app. Keep libraries and other data in the deployment.
    def populate(directory):
        dest = target / directory.relative_to(root)
        dest.mkdir(exist_ok=True)
        for path in directory.iterdir():
            out = dest / path.name
            if path.is_symlink():
                out.symlink_to(path.readlink())
            elif (path == folder or path in folder.parents or
                  (directory in folder.parents and path.name == 'bin' and path.is_dir())):
                populate(path)
            elif path in packs:
                out.write_bytes(packs[path])
            elif directory == folder and path.is_file() and os.access(path, os.X_OK) and '.so' not in path.name:
                if path.stat().st_size > 128 << 20:
                    raise ValueError('CEF executable exceeds the session copy limit')
                shutil.copy(path, out)
            else:
                out.symlink_to(Path('/run/parent/app') / path.relative_to(root))

    populate(root)
    return True


def deployment(app):
    for base in installations():
        active = base / 'app' / app / 'current/active'
        if active.is_dir():
            return active.resolve()
    return None


def primary_launch(app, active, args):
    # Only the exported primary command qualifies. Preserve arguments after
    # the app ID (including URI placeholders) and skip alternate commands.
    if app not in args:
        return False
    meta = configparser.ConfigParser(interpolation=None, strict=False)
    meta.read(active / 'metadata')
    command = meta.get('Application', 'command', fallback='')
    if (not command or meta.get('Application', 'name', fallback='') != app or
            meta.has_option('Environment', 'LD_PRELOAD')):
        return False
    options = args[:args.index(app)]
    branch = active.parent.name
    allowed = {'--arch=x86_64', f'--branch={branch}', f'--command={command}', '--file-forwarding'}
    return (len(options) == len(set(options)) and set(options) <= allowed and
            active.parent.parent.name == 'x86_64')


def native_bar(active, directory):
    # Never load an application library into the host Python process.
    data = BAR.read_bytes()
    target = directory / f'{active.name}-{hashlib.sha256(data).hexdigest()}'
    if not target.is_dir():
        folder = bundle(active / 'files')
        if not folder or not resources(folder):
            return None
        engine = folder / 'libcef.so'
        if engine.is_symlink() or not engine.stat().st_size:
            return None
        with engine.open('rb') as stream, mmap.mmap(stream.fileno(), 0, access=mmap.ACCESS_READ) as data_map:
            if data_map.find(CEF_API + b'\0') < 0:
                return None
        directory.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=directory) as tmp:
            view = Path(tmp)
            for path in (active / 'files').iterdir():
                (view / path.name).symlink_to(Path('/run/parent/app') / path.name)
            (view / 'a5os-bar.so').write_bytes(data)
            view.rename(target)
    return target


def launch(app, args, runtime):
    command = [FLATPAK, 'run']
    try:
        active = deployment(app)
        # Both paths replace /app. A stale launcher for a different branch
        # must never receive the current deployment's files, even from cache.
        if (active and os.environ.get('WAYLAND_DISPLAY') and primary_launch(app, active, args)
                and not os.statvfs(runtime.parent).f_flag & os.ST_NOEXEC):
            root = active / 'files'
            explicit = f'--branch={active.parent.name}' in args[:args.index(app)]
            native = native_bar(active, runtime / app) if explicit and BAR.is_file() else None
            target = native or runtime / app / active.name
            if not target.exists() and (folder := bundle(root)):
                target.parent.mkdir(parents=True, exist_ok=True)
                with tempfile.TemporaryDirectory(dir=target.parent) as tmp:
                    if overlay(root, folder, Path(tmp)):
                        Path(tmp).rename(target)
            if target.is_dir() and deployment(app) == active:
                command.append(f'--app-path={target}')
                if native:
                    command.append('--env=LD_PRELOAD=/app/a5os-bar.so')
    except (OSError, ValueError, ImportError, configparser.Error) as error:
        print(f'A5OS frame unavailable for {app}: {error}', file=sys.stderr)
    os.execv(FLATPAK, command + args)


def refresh(runtime):
    directory = runtime / 'applications'
    directory.mkdir(parents=True, exist_ok=True)
    stale = set(directory.glob('*.desktop'))
    for base in installations():
        for path in (base / 'exports/share/applications').glob('*.desktop'):
            app = path.stem
            if not APP_ID.fullmatch(app):
                continue
            try:
                active = deployment(app)
                if not active or path.resolve() != active / 'export/share/applications' / path.name:
                    continue
                if not bundle(active / 'files'):
                    continue
                original = path.read_text()
                updated = original.replace(f'\nExec={FLATPAK} run ',
                                           f'\nExec=/usr/bin/python3 -I {SCRIPT} run {app} ')
                if updated == original:
                    continue
                dest = directory / path.name
                if not dest.exists() or dest.read_text() != updated:
                    with tempfile.NamedTemporaryFile(mode='w', dir=directory, delete=False) as tmp:
                        tmp.write(updated)
                    os.replace(tmp.name, dest)
                stale.discard(dest)
            except (OSError, UnicodeError) as error:
                print(f'Skipping {app}: {error}', file=sys.stderr)
    for path in stale:
        path.unlink(missing_ok=True)


if __name__ == '__main__':
    runtime = Path(os.environ['XDG_RUNTIME_DIR']) / 'a5os-frames'
    if sys.argv[1:] == ['refresh']:
        refresh(runtime)
    elif len(sys.argv) > 3 and sys.argv[1] == 'run' and APP_ID.fullmatch(sys.argv[2]):
        launch(sys.argv[2], sys.argv[3:], runtime)
    else:
        sys.exit('Expected refresh or run APP FLATPAK_ARGUMENTS')
