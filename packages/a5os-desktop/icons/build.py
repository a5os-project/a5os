"""Expand Horizon's original vector paths into a standalone freedesktop theme."""
from functools import lru_cache
from math import hypot
from pathlib import Path
import subprocess
import sys

import gi
gi.require_version('Gsk', '4.0')
from gi.repository import Gsk


@lru_cache(maxsize=None)
def outline(stroke, width):
    """Expand rounded strokes into a single nonzero fill for symbolic GTK icons.

    GTK 4.24 removes strokes during recoloring, even inside SVG masks. Let
    GSK flatten the original curves, then give each segment round ends.
    All subpaths wind the same way so overlaps form solid, rounded joins.
    """
    # Flatten at a larger size so curved icons stay round at 2x and above.
    scale = 16
    builder = Gsk.PathBuilder.new()
    op = Gsk.PathOperation
    draw = {op.MOVE: builder.move_to, op.LINE: builder.line_to, op.QUAD: builder.quad_to,
            op.CUBIC: builder.cubic_to, op.CONIC: builder.conic_to}

    def enlarge(kind, points, count, weight):
        if kind == op.CLOSE:
            builder.close()
        else:
            targets = points if kind == op.MOVE else points[1:]
            coords = [n * scale for point in targets for n in (point.x, point.y)]
            if kind == op.CONIC:
                coords.append(weight)
            draw[kind](*coords)
        return True

    segments = []
    radius = width / 2

    def append(op, points, count, weight):
        if op == Gsk.PathOperation.MOVE:
            return True
        (x, y), (u, v) = [(p.x / scale, p.y / scale) for p in points]
        dx, dy = u - x, v - y
        length = hypot(dx, dy)
        if length:
            nx, ny = dy * radius / length, -dx * radius / length
            arc = f'A{radius:g} {radius:g} 0 0 1 '
            segments.append(
                f'M{x+nx:.3f} {y+ny:.3f}L{u+nx:.3f} {v+ny:.3f}'
                f'{arc}{u-nx:.3f} {v-ny:.3f}L{x-nx:.3f} {y-ny:.3f}'
                f'{arc}{x+nx:.3f} {y+ny:.3f}Z')
        return True

    path = Gsk.Path.parse(stroke)
    flags = Gsk.PathForeachFlags
    if not path or not path.foreach(flags.QUAD | flags.CUBIC | flags.CONIC, enlarge):
        raise ValueError(f'Cannot parse {stroke}')
    if not builder.to_path().foreach(flags(0), append) or not segments:
        raise ValueError(f'Cannot outline {stroke}')
    return ''.join(segments)


def shape(stroke='', fill='', width=1.65):
    paths = (outline(stroke, width) if stroke else '', fill)
    return ''.join(f'<path fill="#2e3436" d="{path}"/>' for path in paths if path)


def group(icon, transform):
    return f'<g transform="{transform}">{icon}</g>'


def artwork():
    icons = {}
    for row in Path(__file__).with_name('paths').read_text().splitlines():
        if not row or row.startswith('#'):
            continue
        names, *paths = row.split('|')
        for name in names.split():
            if name in icons:
                raise ValueError(f'Duplicate icon {name}')
            icons[name] = shape(*paths)
    indicators(icons)
    expressions(icons)
    cloud = icons['weather-overcast']
    for suffix in ('', '-night'):
        light = group(icons['weather-clear' + suffix], 'translate(6 0) scale(.6)')
        icons['weather-few-clouds' + suffix] = light + group(cloud, 'translate(0 5) scale(.76)')
    for name, drops in [('showers', 'M4 11l-1 3M8 11l-1 3M12 11l-1 3'),
                        ('showers-scattered', 'M5 11l-1 2M11 12l-1 2'),
                        ('storm', 'M9 8l-3 4h4l-3 3'),
                        ('snow', 'M4 11h.1M8 14h.1M12 11h.1')]:
        icons['weather-' + name] = group(cloud, 'translate(1.6 -1.5) scale(.8)') + shape(drops)
    for row in Path(__file__).with_name('aliases').read_text().splitlines():
        if not row or row.startswith('#'):
            continue
        glyph, *aliases = row.split()
        for alias in aliases:
            if alias in icons:
                raise ValueError(f'Duplicate icon {alias}')
            icons[alias] = icons[glyph]
    return icons


def expressions(icons):
    ring = 'M14.5 8a6.5 6.5 0 1 1-13 0 6.5 6.5 0 1 1 13 0Z'
    eyes = 'M5.5 6.5h.1M10.5 6.5h.1'
    smile = 'M5 10q3 4 6 0'
    sad = 'M5 12q3-4 6 0'
    for name, mouth in {
        'smile': smile, 'smile-big': 'M4 9h8q-4 7-8 0Z', 'plain': 'M5 11h6',
        'smirk': 'M6 11q4 1 5-2', 'sad': sad, 'angry': 'M4 4l2 1M12 4l-2 1' + sad,
        'confused': 'M5 12l6-2M4 4h2', 'crying': sad + 'M12 8v2',
        'worried': sad + 'M4 5l2-1M12 5l-2-1', 'uncertain': 'M5 11q1-2 3 0t3 0',
        'shutmouth': 'M5 10h6M7 9v2M9 9v2', 'kiss': 'M7 9h2l-1 1 1 1H7',
        'devilish': smile + 'M1 1l4 2M15 1l-4 2', 'angel': smile + 'M4 1h8',
        'embarrassed': 'M4 9h1M11 9h1M7 11h2', 'monkey': smile + 'M1 6v3M15 6v3',
        'sick': 'M5 11q2-3 5 0l3 2', 'raspberry': 'M5 9h6M7 9v2a1.5 1.5 0 0 0 3 0V9',
        'surprise': 'M9.5 10.5a1.5 1.5 0 1 1-3 0 1.5 1.5 0 1 1 3 0Z',
    }.items():
        icons['face-' + name] = shape(ring + eyes + mouth, width=1.35)
    for name, features in {
        'wink': 'M5 6h.1M9 6h2' + smile, 'glasses': 'M4 5h3v3H4ZM9 5h3v3H9ZM7 6h2' + smile,
        'cool': 'M3 5h10M4 6h3M9 6h3M5 7h1M10 7h1' + smile, 'tired': 'M4 7h2M10 7h2' + sad,
        'yawn': 'M4 6h2M10 6h2M8 9v3', 'laugh': 'M4 6l1-1 1 1M10 6l1-1 1 1M4 9h8q-4 7-8 0Z',
    }.items():
        icons['face-' + name] = shape(ring + features, width=1.35)
    icons['emoji-people'] = icons['face-smile']


def indicators(icons):
    for i, level in enumerate(('none', 'weak', 'ok', 'good', 'excellent')):
        wifi = shape('M8 13h.05', width=2.3)
        if i == 0:
            wifi = f'<g opacity=".26">{wifi}</g>'
        bars = ''
        for j, arc in enumerate(('M6 11q2-2 4 0', 'M3.5 8.5q4.5-4.5 9 0',
                                 'M1 6q7-7 14 0'), 1):
            alpha = 1 if i > j else .26
            wifi += f'<g opacity="{alpha}">{shape(arc)}</g>'
        for j in range(4):
            alpha = 1 if i > j else .26
            bars += f'<path fill="#2e3436" opacity="{alpha}" d="M{1+3.7*j} 14v-{3+3*j}h2.5V14Z"/>'
        icons['network-wireless-signal-'+level] = wifi
        icons['network-cellular-signal-'+level] = bars

    for name in ('network-wireless', 'network-cellular', 'network-wired', 'network-vpn', 'bluetooth'):
        if name+'-signal-excellent' in icons:
            icons[name] = icons[name+'-signal-excellent']
        icons[name+'-connected'] = icons[name]
        icons[name+'-acquiring'] = f'<g opacity=".55">{icons[name]}</g>'
        icons[name+'-no-route'] = group(icons[name], 'scale(.72) translate(0 3)') + shape('M14 5v4M14 12h.1')
    lock = shape('M10 10h5v4h-5ZM11 10V8a1.5 1.5 0 1 1 3 0v2', width=1.3)
    for i, level in enumerate(('none', 'weak', 'ok', 'good', 'excellent')):
        name = f'nm-signal-{i*25:02}'
        icons[name] = icons['network-wireless-signal-'+level]
        icons[name+'-secure'] = group(icons[name], 'scale(.75)') + lock
    icons['network-wireless-encrypted'] = icons['nm-signal-100-secure']
    icons['nm-device-wired-secure'] = group(icons['network-wired'], 'scale(.75)') + lock
    for frame in range(1, 15):
        alpha = .3 + .1 * min(frame, 14 - frame)
        icons[f'nm-vpn-connecting{frame:02}'] = f'<g opacity="{alpha:.1f}">{icons["network-vpn"]}</g>'
    for name in ('airplane-mode', 'bluetooth', 'network-vpn', 'network-wireless', 'network-wired',
                 'network-cellular', 'night-light', 'camera', 'microphone', 'notifications'):
        base = {'camera': 'camera-web', 'microphone': 'audio-input-microphone',
                'notifications': 'preferences-system-notifications'}.get(name, name)
        muted = f'<g opacity=".56">{icons[base]}</g>' + shape('M2 2l12 12', width=2)
        for state in ('disabled', 'hardware-disabled', 'offline', 'disconnected'):
            icons[f'{name}-{state}'] = muted
    icons['network-offline'] = icons['network-wireless-disabled']
    icons['network-no-route'] = icons['network-wireless-no-route']
    icons['network-error'] = icons['network-no-route']
    icons['microphone-sensitivity-muted'] = icons['microphone-disabled']
    icons['microphone-sensitivity-low'] = shape('M6 4a2 2 0 1 1 4 0v3a2 2 0 1 1-4 0Z')
    icons['microphone-sensitivity-medium'] = icons['microphone-sensitivity-low'] + shape('M4 8q4 7 8 0')
    speaker = shape('', 'M1 5.5h3L8 2v12l-4-3.5H1Z')
    for level, waves in [('low', 'M10 6q1.5 2 0 4'), ('medium', 'M11 5q2.5 3 0 6'),
                         ('high', 'M10 6q2 2 0 4M12.5 3.5q4 4.5 0 9'),
                         ('overamplified', 'M10 6q2 2 0 4M14 3v6M14 12h.1'),
                         ('muted', 'M10.5 6l4 4m0-4-4 4')]:
        icons['audio-volume-'+level] = speaker + shape(waves)

    for level in range(0, 101, 10):
        body = shape('M2 3.5h10q1 0 1 1v7q0 1-1 1H2q-1 0-1-1v-7q0-1 1-1ZM15 7v2', width=1.4)
        if level:
            body += shape('', f'M2.5 5h{level*.09:g}v6H2.5Z')
        name = f'battery-level-{level}'
        icons[name] = body
        for suffix, mark in [('charging', 'M14 1l-3 6h4l-3 7'), ('plugged-in', 'M11 3v4h4V3m-2 4v6')]:
            icons[name+'-'+suffix] = group(body, 'translate(0 1.5) scale(.64 .8)') + shape(mark)
    icons['battery-level-100-charged'] = icons['battery-level-100-plugged-in']
    for state, level in [('empty', 0), ('caution', 10), ('low', 20), ('good', 60), ('full', 100)]:
        for extra in ('', '-charging'):
            icons['battery-'+state+extra] = icons[f'battery-level-{level}'+extra]
    icons['battery'] = icons['battery-good']
    icons['battery-full-charged'] = icons['battery-level-100-charged']
    icons['battery-missing'] = icons['battery-empty'] + shape('M5 6l4 4m0-4-4 4')
    icons['battery-action'] = icons['battery-empty'] + shape('M7 6v2M7 10h.1')


def write(directory, name, body, size=16):
    directory.mkdir(parents=True, exist_ok=True)
    (directory / (name+'.svg')).write_text(
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" '
        f'viewBox="0 0 16 16">\n  {body}\n</svg>\n')


def tile(icon, color):
    return (f'<rect x="1" y="1" width="14" height="14" rx="3.5" fill="#{color}"/>'
            + group(icon.replace('#2e3436', '#fff'), 'translate(2.6 2.6) scale(.675)'))


def files(root, icons):
    folder = ('<path fill="#356fd1" d="M1 12V4Q1 2 3 2H6L8 4H13Q15 4 15 6V12Z"/>'
              '<rect x="1" y="5" width="14" height="9" rx="1.6" fill="#66aeff"/>')
    places = root / 'places'
    plain = ('folder', 'folder-open', 'folder-drag-accept', 'folder-visiting', 'inode-directory')
    for name in plain:
        write(places, name, folder, 64)
    for name, icon in icons.items():
        if name.startswith('folder-') and name not in plain:
            badge = group(icon.replace('#2e3436', '#153c86'), 'translate(4.5 6) scale(.44)')
            write(places, name, folder + badge, 64)
    for name in ('user-home', 'user-trash', 'user-trash-full', 'user-desktop', 'user-bookmarks',
                 'network-server', 'network-workgroup', 'avatar-default'):
        write(places, name, tile(icons[name], '527fca' if 'trash' not in name else '717e99'), 64)

    # Cover every advertised default MIME type as well as GIO's generic aliases.
    types = [
        ('text-x-generic', '627492', 'text-x-generic text-x-generic-template text-x-preview text-plain text-x-log application-x-zerosize application-x-generic application-octet-stream unknown'),
        ('document-edit', '8d75e6', 'text-markdown text-x-markdown'),
        ('text-x-script', '43577c', 'text-x-script text-x-generic-script text-x-csrc text-x-chdr text-x-c++src text-x-c++hdr text-x-python text-rust text-x-rust text-x-go text-x-makefile text-css text-javascript application-javascript application-json application-toml application-yaml application-x-shellscript application-xml'),
        ('web-browser', '487ed1', 'text-html application-xhtml+xml'),
        ('application-x-executable', '535979', 'application-x-executable application-x-sharedlib application-x-desktop application-x-addon application-x-firmware'),
        ('image-x-generic', '1d9a8b', 'image-x-generic image-png image-jpeg image-gif image-svg+xml image-webp image-bmp image-tiff image-avif image-heic image-heif'),
        ('media-playback-start', 'ed604c', 'video-x-generic video-mp4 video-x-matroska video-webm video-quicktime video-x-msvideo video-vnd.avi video-mpeg video-ogg video-mp2t'),
        ('audio-x-generic', '8559d1', 'audio-x-generic audio-mpeg audio-mp4 audio-flac audio-ogg audio-opus audio-x-wav audio-vnd.wave audio-x-m4a audio-x-vorbis+ogg audio-x-opus+ogg audio-aac'),
        ('document-properties', 'e4494c', 'application-pdf'),
        ('folder-download', '3275d5', 'application-x-bittorrent'),
        ('package-x-generic', 'ce7934', 'package-x-generic application-x-archive application-zip application-x-7z-compressed application-vnd.rar application-x-rar application-x-tar application-x-compressed-tar application-gzip application-x-xz application-zstd application-x-bzip application-x-bzip2 application-x-bzip2-compressed-tar application-x-xz-compressed-tar application-x-zstd-compressed-tar application-x-lzip-compressed-tar application-x-lz4-compressed-tar application-x-lzma-compressed-tar application-x-tarz application-vnd.debian.binary-package application-x-deb application-vnd.flatpak application-vnd.flatpak.ref application-vnd.flatpak.repo'),
        ('x-office-document', '3678d4', 'x-office-document x-office-document-template application-msword application-vnd.oasis.opendocument.text application-vnd.openxmlformats-officedocument.wordprocessingml.document'),
        ('x-office-spreadsheet', '279575', 'x-office-spreadsheet x-office-spreadsheet-template text-csv application-vnd.ms-excel application-vnd.oasis.opendocument.spreadsheet application-vnd.openxmlformats-officedocument.spreadsheetml.sheet'),
        ('x-office-presentation', 'ea7046', 'x-office-presentation x-office-presentation-template application-vnd.ms-powerpoint application-vnd.oasis.opendocument.presentation application-vnd.openxmlformats-officedocument.presentationml.presentation'),
        ('font-x-generic', '7556bb', 'font-x-generic font-ttf font-otf'),
        ('security-high', '24967d', 'application-certificate application-pgp-keys'),
        ('insert-link', '4779b5', 'inode-symlink emblem-symbolic-link'),
    ]
    for glyph, color, names in types:
        page = (f'<path fill="#{color}" d="M2 3Q2 1 4 1H10L14 5V13Q14 15 12 15H4Q2 15 2 13Z"/>'
                '<path fill="#fff" opacity=".55" d="M10 1V5H14Z"/>')
        icon = group(icons[glyph].replace('#2e3436', '#fff'), 'translate(4 5.25) scale(.5)')
        for name in names.split():
            write(root / 'mimetypes', name, page + icon, 64)


def build(root):
    icons = artwork()
    actions = root / 'actions'
    for name, icon in icons.items():
        write(actions, name+'-symbolic', icon)
    for name in ('go-next go-previous go-first go-last go-jump edit-undo edit-redo edit-clear '
                 'application-exit document-revert pan-start pan-end sidebar-show sidebar-show-right '
                 'system-log-out system-switch-user media-seek-forward media-seek-backward '
                 'media-skip-forward media-skip-backward view-list view-list-bullet view-list-ordered '
                 'view-sort-ascending view-sort-descending view-wrapped view-paged '
                 'format-indent-less format-indent-more format-text-direction mail-forward mail-replied '
                 'mail-reply-all mail-reply-sender audio-speakers audio-volume-high audio-volume-low '
                 'audio-volume-medium audio-volume-muted audio-volume-overamplified network-receive '
                 'network-transmit network-cellular-acquiring network-cellular-disabled network-cellular-offline '
                 'network-cellular-hardware-disabled network-cellular-no-route network-cellular-signal-none '
                 'network-cellular-signal-weak network-cellular-signal-ok network-cellular-signal-good '
                 'network-cellular-signal-excellent orientation-portrait-left orientation-portrait-right '
                 'security-medium selection-end selection-start semi-starred '
                 'arrow-next adw-application-exit adw-sidebar shell-focus-dash shell-focus-desktop shell-focus-top-bar').split():
        mirrored = group(icons[name], 'translate(16 0) scale(-1 1)')
        write(actions, name+'-symbolic-rtl', mirrored)
        write(actions, name+'-rtl-symbolic', mirrored)
    files(root, icons)
    for name, icon in icons.items():
        if not any((root / section / (name+'.svg')).exists()
                   for section in ('places', 'mimetypes', 'apps')):
            color = '697b99'
            if name.startswith(('dialog-error', 'dialog-warning', 'software-update-urgent')):
                color = 'e35849'
            elif name.startswith(('network-', 'bluetooth', 'preferences-', 'system-')):
                color = '4e85d9'
            write(root / 'devices', name, tile(icon, color), 64)


if __name__ == '__main__':
    theme = Path(sys.argv[1])
    build(theme / 'scalable')
    # Index once in the package so GTK clients can mmap the name table.
    # Leave the SVGs on disk for scale and symbolic recoloring.
    subprocess.run(['/usr/bin/gtk4-update-icon-cache', '--force', '--index-only',
                    '--quiet', theme], check=True)
