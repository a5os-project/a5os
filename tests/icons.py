"""Resolve and render Horizon icons without using the installed A5OS theme."""
from pathlib import Path
import re
import shutil
import subprocess
from tempfile import TemporaryDirectory

import gi
gi.require_version('Gtk', '4.0')
gi.require_version('GdkPixbuf', '2.0')
from gi.repository import GdkPixbuf, Gtk

desktop = Path('packages/a5os-desktop')
share = desktop / 'usr/share'


def references():
    names = {'com.mitchellh.ghostty', 'flow', 'chromium_chromium', 'snap-store_snap-store',
             'firmware-updater_firmware-updater', 'desktop-security-center_desktop-security-center',
             'org.gnome.Calculator', 'org.gnome.DiskUtility', 'folder', 'folder-download',
             'user-home', 'battery-level-60-charging-symbolic', 'network-wireless-disabled-symbolic'}
    sources = [share / 'gnome-shell/extensions', share / 'a5os', Path('harbor/src'),
               Path('lumen/crates'), Path('screen-capture/src'), *Path('apps').glob('*/src')]
    for source in sources:
        for path in source.rglob('*'):
            if path.suffix in ('.rs', '.js', '.py', '.ui'):
                names.update(re.findall(r"""['"]([a-zA-Z0-9][\w.+-]*-symbolic)['"]""", path.read_text()))
    for line in (share / 'ubuntu/applications/ubuntu-mimeapps.list').read_text().splitlines():
        if '=' in line and not line.startswith('x-scheme-handler/'):
            names.add(line.split('=')[0].replace('/', '-'))
    # Compare names only. No desktop artwork is read by the package builder.
    for name in ('Calculator', 'Characters', 'DiskUtility', 'Logs', 'Nautilus', 'Settings',
                 'Shell.Extensions', 'Tecla', 'Yelp', 'baobab', 'clocks', 'font-viewer',
                 'seahorse.Application', 'TextEditor', 'Papers', 'Loupe', 'Ptyxis'):
        names.update(('org.gnome.' + name, 'org.gnome.' + name + '-symbolic'))
    for pattern in ('*.svg', '*.png'):
        names.update(path.stem for path in Path('/usr/share/icons/Adwaita').rglob(pattern))
    lib = Path('/usr/lib/x86_64-linux-gnu')
    resources = [Path('/usr/share/gnome-shell') / f'{mode}-icons.gresource'
                 for mode in ('gnome-shell', 'gdm')]
    resources.extend([lib / 'libgtk-4.so.1', lib / 'libadwaita-1.so.0'])
    for resource in resources:
        files = subprocess.check_output(['gresource', 'list', resource], text=True)
        names.update(Path(path).stem for path in files.splitlines()
                     if '/icons/' in path and path.endswith('.svg'))
    return names


def check_file_icons(theme, root):
    folders = ('folder', 'folder-open', 'folder-drag-accept', 'folder-new', 'folder-documents',
               'folder-download', 'folder-music', 'folder-pictures', 'folder-projects',
               'folder-videos', 'folder-publicshare', 'folder-templates', 'folder-remote',
               'folder-bookmarks', 'folder-saved-search', 'user-home', 'user-desktop')
    files = ('text-plain', 'text-x-script', 'application-pdf', 'application-zip',
             'package-x-generic', 'image-jpeg', 'audio-mpeg', 'video-mp4', 'emblem-symbolic-link')

    def pixels(name, size):
        icon = theme.lookup_icon(name, None, size, 1, Gtk.TextDirection.LTR, 0)
        path = Path(icon.get_file().get_path()).resolve()
        assert path.is_relative_to(root) and path.name == name + '.svg', (name, path)
        image = GdkPixbuf.Pixbuf.new_from_file_at_scale(str(path), size, size, True)
        return image.get_pixels()

    # Real sidebar, chooser, list and grid sizes. Catch accidental fallback
    # to the same unmarked folder and badges that disappear when scaled down.
    for size in (16, 20, 24, 32, 48, 80):
        for names in (folders, files):
            assert len({pixels(name, size) for name in names}) == len(names), (names, size)
        assert pixels('inode-directory', size) == pixels('folder', size)
        assert pixels('folder-visiting', size) == pixels('folder-open', size)
        assert pixels('user-trash', size) != pixels('user-trash-full', size)
    assert len({pixels(name + '-symbolic', 16) for name in folders}) == len(folders)


with TemporaryDirectory() as tmp:
    root = Path(tmp) / 'A5OS-Test'
    shutil.copytree(share / 'icons/A5OS', root, symlinks=True)
    subprocess.run(['/usr/bin/python3', '-I', desktop / 'icons/build.py', root], check=True)
    subprocess.run(['/usr/bin/gtk4-update-icon-cache', '--validate', root], check=True)
    theme = Gtk.IconTheme.new()
    assert 'Inherits=hicolor' in (root / 'index.theme').read_text().splitlines()
    theme.set_search_path([tmp, '/usr/share/icons'])
    theme.set_theme_name(root.name)
    check_file_icons(theme, root)
    required = references()
    for name in sorted(required):
        icon = theme.lookup_icon(name, None, 24, 1, Gtk.TextDirection.LTR, 0)
        file = icon.get_file()
        assert file and file.get_path(), name
        path = Path(file.get_path()).resolve()
        assert path.is_relative_to(root) and file.get_basename() == name + '.svg', (name, path)
    for name in ('org.gnome.Ptyxis', 'org.gnome.TextEditor', 'transmission-gtk', 'libreoffice-writer'):
        assert not (share / 'applications' / (name + '.desktop')).exists()
    actions = root / 'scalable/actions'
    # GTK recolors path fills. An outlined monitor must keep its center clear.
    if shutil.which('gtk-encode-symbolic-svg'):
        for name, solid in [('video-display', False), ('media-playback-start', True)]:
            subprocess.run(['gtk-encode-symbolic-svg', actions / (name + '-symbolic.svg'), '16x16'],
                           cwd=tmp, check=True)
            encoded = Path(tmp) / (name + '-symbolic.symbolic.png')
            pixbuf = GdkPixbuf.Pixbuf.new_from_file(str(encoded))
            alpha = pixbuf.get_pixels()[8 * pixbuf.get_rowstride() + 8 * 4 + 3]
            assert alpha == (255 if solid else 0), (name, alpha)
    for family in ('wireless', 'cellular'):
        levels = ('none', 'weak', 'ok', 'good', 'excellent')
        assert len({(actions / f'network-{family}-signal-{level}-symbolic.svg').read_bytes()
                    for level in levels}) == len(levels)
    paths = [*root.rglob('*.svg'), *Path('apps/data').glob('*.svg'),
             *(share / 'icons/hicolor').rglob('*.svg')]
    for path in paths:
        pixbuf = GdkPixbuf.Pixbuf.new_from_file_at_scale(str(path), 24, 24, True)
        assert pixbuf.get_has_alpha() and any(pixbuf.get_pixels()[3::4]), path
    print(f'Rendered {len(paths)} icons and resolved {len(required)} desktop icon names in GTK.')
