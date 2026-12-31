"""Expand Horizon's original vector paths into a standalone freedesktop theme."""
from functools import lru_cache
import json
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
    paths = (outline(stroke, float(width)) if stroke else '', fill)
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
        wifi = shape('M8 13h.05', width=2.4)
        if i == 0:
            wifi = f'<g opacity=".26">{wifi}</g>'
        bars = ''
        for j, arc in enumerate(('M5.75 10.5q2.25-2 4.5 0', 'M3.5 8q4.5-3.8 9 0',
                                 'M1.25 5.5q6.75-5.5 13.5 0'), 1):
            alpha = 1 if i > j else .26
            wifi += f'<g opacity="{alpha}">{shape(arc, width=1.5)}</g>'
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
    speaker = shape('', 'M1.75 5.5H4l3.25-3q.75-.5.75.5v10q0 1-.75.5L4 10.5H1.75Q1 10.5 1 9.75v-3.5q0-.75.75-.75Z')
    for level, waves in [('low', 'M10 6q1.5 2 0 4'), ('medium', 'M11 5q2.5 3 0 6'),
                         ('high', 'M10 6q2 2 0 4M12.5 3.5q4 4.5 0 9'),
                         ('overamplified', 'M10 6q2 2 0 4M14 3v6M14 12h.1'),
                         ('muted', 'M10.5 6l4 4m0-4-4 4')]:
        icons['audio-volume-'+level] = speaker + shape(waves, width=1.5)

    for level in range(0, 101, 10):
        body = shape('M3 3.5h8q2 0 2 2v5q0 2-2 2H3q-2 0-2-2v-5q0-2 2-2ZM15 7v2', width=1.35)
        if level:
            body += f'<rect fill="#2e3436" x="2.5" y="5" width="{level*.09:g}" height="6" rx=".5"/>'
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


def folders(root, icons, tab, front, mark_color):
    # The paper peeks through the notch between the tab and the front pocket.
    back = f'<path fill="{tab}" d="M1 12V4Q1 2 3 2H5.625Q6.375 2 6.875 2.5L8.5 4H11V12Z"/>'
    paper = '<rect x="2" y="4" width="11" height="6.25" rx="1.25" fill="#ffebce"/>'
    pocket = (f'<path fill="{front}" d="M1 7.5Q1 5.75 2.75 5.75H6.875Q7.625 5.75 8.25 5.125'
              'L9 4.375Q9.625 3.75 10.5 3.75H13Q15 3.75 15 5.75V12Q15 14 13 14H3Q1 14 1 12Z"/>')
    folder = back + paper + pocket
    opened = (back + '<rect x="2" y="4" width="11.5" height="8" rx="1.25" fill="#ffebce"/>'
              f'<path fill="{front}" d="M1 11.5 3 7.5Q3.5 6.5 4.75 6.5H14Q15.75 6.5 15 8.25'
              'L13 12.75Q12.45 14 11 14H3Q1 14 1 12Z"/>')
    for name in ('folder', 'inode-directory', 'system-file-manager'):
        write(root, name, folder, 64)
    for name in ('folder-open', 'folder-visiting'):
        write(root, name, opened, 64)

    # Some symbolic actions already include a folder. Use just the mark here.
    marks = {'folder-new': 'list-add', 'folder-saved-search': 'system-search',
             'folder-drag-accept': 'object-select'}
    for name in icons:
        if name in ('folder-open', 'folder-visiting'):
            continue
        if name.startswith('folder-') or name in ('user-home', 'user-desktop', 'user-bookmarks'):
            mark = icons[marks.get(name, name)].replace('#2e3436', mark_color)
            if name == 'folder-drag-accept':
                body = opened + group(mark, 'translate(5 7.5) scale(.36)')
            else:
                body = folder + group(mark, 'translate(4.8 6.5) scale(.4)')
            write(root, name, body, 64)


def places(root, icons):
    folders(root, icons, '#cd5536', '#ffa36c', '#80381f')
    for name in ('user-trash', 'user-trash-full'):
        lid = ('M2.5 4H13.5M6.5 2H9.5' if name == 'user-trash' else 'M2 4.5L13 2M5.5 2 8.5 1.3')
        bin_icon = ('<path fill="#99a5bc" d="M3 5.5H13L12.3 13Q12.1 15 10.3 15H5.7Q3.9 15 3.7 13Z"/>'
                    '<path stroke="#e9eef8" stroke-linecap="round" stroke-width="1.1" d="M6.5 8v4M9.5 8v4"/>'
                    f'<path stroke="#596680" stroke-linecap="round" stroke-width="1.5" d="{lid}"/>')
        write(root, name, bin_icon, 64)
    server = ('<rect x="1" y="2" width="14" height="5.5" rx="1.75" fill="#7288ad"/>'
              '<rect x="1" y="8.5" width="14" height="5.5" rx="1.75" fill="#445776"/>'
              '<circle cx="4" cy="4.75" r="1" fill="#b9ffdd"/>'
              '<circle cx="4" cy="11.25" r="1" fill="#b9ffdd"/>')
    write(root, 'network-server', server, 64)
    write(root, 'network-workgroup', icons['network-workgroup'].replace('#2e3436', '#6583b6'), 64)
    write(root, 'avatar-default', tile(icons['avatar-default'], '527fca'), 64)


def file_marks():
    # Draw file marks at their final positions on the 16 px sheet. Unlike
    # symbolic actions, these full-color SVGs can keep their smooth strokes.
    def line(d, width=1.1):
        return (f'<path fill="none" stroke="#2e3436" stroke-width="{width}" '
                f'stroke-linecap="round" stroke-linejoin="round" d="{d}"/>')

    def solid(d):
        return f'<path fill="#2e3436" d="{d}"/>'

    return {
        'blank': '',
        'text': line('M5 6.5h3M5 9h6M5 11.5h5'),
        'document': line('M5 5h2.5M5 8h6M5 10h6M5 12h4', .95),
        'code': line('M6.5 7 4.3 9.2 6.5 11.4M9.5 7l2.2 2.2-2.2 2.2'),
        'terminal': line('M5 6.6 7.6 9 5 11.4M8.5 11.4H11.5'),
        'pdf': line('M8.72 6.2C8.12 8.82 5.74 12.5 4.53 12.5'
                    'C3.17 12.5 3.81 10.82 6.64 9.95C9.2 9.15 12.32 8.8 12.32 10.35'
                    'C12.32 12.36 8.48 10.67 7.3 6.58C6.42 3.39 9.4 3.3 8.72 6.2Z', .88),
        'zip': (solid('M5.25 1H7V2.6H5.25ZM7 2.6H8.75V4.2H7Z'
                      'M5.25 4.2H7V5.8H5.25ZM7 5.8H8.75V7.4H7Z')
                + line('M6.5 8H7.5Q8.45 8 8.6 8.95L8.9 11.2Q9 12.15 8.05 12.15'
                       'H5.95Q5 12.15 5.1 11.2L5.4 8.95Q5.55 8 6.5 8Z')),
        'spreadsheet': solid('M4.5 6.5H7V9H4.5ZM8 6.5h3.5V9H8ZM4.5 10H7v2.5H4.5ZM8 10h3.5v2.5H8Z'),
        'presentation': solid('M7.5 6a3.5 3.5 0 1 0 3.5 3.5H7.5ZM8.5 5.5v3h3a3 3 0 0 0-3-3Z'),
    }


def accents(theme, icons):
    # GTK merges same-named themes in search order. Supply only the folders
    # and Files tile so all other lookups use the original indexed theme.
    palette = Path(__file__).parents[1] / 'usr/share/a5os/accents.json'
    tile = Path('apps/io.github.andershfranzen.Harbor.svg')
    source = (theme / 'scalable' / tile).read_text()
    for name, (day, dusk) in json.loads(palette.read_text()).items():
        if name == 'orange':
            continue  # Keep the original sunset artwork as the default.
        root = theme / 'accents' / name / theme.name / 'scalable'
        # Darken the mark for legibility on the pastel pocket at list sizes.
        mark = '#' + ''.join(f'{round(int(day[i:i+2], 16) * .75):02x}' for i in (1, 3, 5))
        folders(root / 'places', icons, day, dusk, mark)
        (root / tile).parent.mkdir(parents=True, exist_ok=True)
        (root / tile).write_text(source.replace('#cd5536', day).replace('#ffa36c', dusk)
                                 .replace('#983d23', mark))


def files(root, icons):
    places(root / 'places', icons)

    # This sits over the original file icon, even in compact list rows.
    link = ('<circle cx="8" cy="8" r="7" fill="#f3f6ff" stroke="#7186a9"/>'
            '<path fill="none" stroke="#344870" stroke-linecap="round" stroke-linejoin="round" '
            'stroke-width="1.8" d="M5 11 11 5M5 5H11V11"/>')
    write(root / 'mimetypes', 'emblem-symbolic-link', link, 64)

    # Cover every advertised default MIME type as well as GIO's generic aliases.
    types = [
        ('blank', '8895ad', 'application-x-zerosize application-x-generic application-octet-stream unknown'),
        ('text', '566885', 'text-x-generic text-x-generic-template text-x-preview text-plain text-x-log'),
        ('document-edit', '7452c4', 'text-markdown text-x-markdown'),
        ('code', '356ad1', 'text-x-script text-x-generic-script text-x-csrc text-x-chdr text-x-c++src text-x-c++hdr text-x-python text-rust text-x-rust text-x-go text-x-makefile text-css text-javascript application-javascript application-json application-toml application-yaml application-x-shellscript application-xml'),
        ('web-browser', '2a75bf', 'text-html application-xhtml+xml'),
        ('terminal', '42506a', 'application-x-executable application-x-sharedlib application-x-desktop'),
        ('image-x-generic', '138878', 'image-x-generic image-png image-jpeg image-gif image-svg+xml image-webp image-bmp image-tiff image-avif image-heic image-heif'),
        ('video-x-generic', 'd6562f', 'video-x-generic video-mp4 video-x-matroska video-webm video-quicktime video-x-msvideo video-vnd.avi video-mpeg video-ogg video-mp2t'),
        ('audio-x-generic', '8050cb', 'audio-x-generic audio-mpeg audio-mp4 audio-flac audio-ogg audio-opus audio-x-wav audio-vnd.wave audio-x-m4a audio-x-vorbis+ogg audio-x-opus+ogg audio-aac'),
        ('pdf', 'db2937', 'application-pdf'),
        ('folder-download', '2476c6', 'application-x-bittorrent'),
        ('zip', 'b46a11', 'application-x-archive application-zip application-x-7z-compressed application-vnd.rar application-x-rar application-x-tar application-x-compressed-tar application-gzip application-x-xz application-zstd application-x-bzip application-x-bzip2 application-x-bzip2-compressed-tar application-x-xz-compressed-tar application-x-zstd-compressed-tar application-x-lzip-compressed-tar application-x-lz4-compressed-tar application-x-lzma-compressed-tar application-x-tarz'),
        ('package-x-generic', 'ad6519', 'package-x-generic application-vnd.debian.binary-package application-x-deb application-vnd.flatpak application-vnd.flatpak.ref application-vnd.flatpak.repo'),
        ('document', '2c6ec7', 'x-office-document x-office-document-template application-msword application-vnd.oasis.opendocument.text application-vnd.openxmlformats-officedocument.wordprocessingml.document'),
        ('spreadsheet', '15835e', 'x-office-spreadsheet x-office-spreadsheet-template text-csv application-vnd.ms-excel application-vnd.oasis.opendocument.spreadsheet application-vnd.openxmlformats-officedocument.spreadsheetml.sheet'),
        ('presentation', 'd06722', 'x-office-presentation x-office-presentation-template application-vnd.ms-powerpoint application-vnd.oasis.opendocument.presentation application-vnd.openxmlformats-officedocument.presentationml.presentation'),
        ('mail-unread', '2f7fb8', 'message-rfc822'),
        ('font-x-generic', '7050b9', 'font-x-generic font-ttf font-otf'),
        ('security-high', '138369', 'application-certificate application-pgp-keys'),
        ('insert-link', '346baf', 'inode-symlink'),
        ('application-x-addon', '7060ac', 'application-x-addon'),
        ('application-x-firmware', '536584', 'application-x-firmware'),
        ('application-x-appliance', '536584', 'application-x-appliance'),
        ('application-rss+xml', 'cb601e', 'application-rss+xml'),
        ('x-office-calendar', 'c64a58', 'x-office-calendar text-calendar'),
        ('x-office-address-book', '2774aa', 'x-office-address-book x-office-addressbook text-vcard text-x-vcard vcard'),
        ('x-office-drawing', '7553bf', 'x-office-drawing application-vnd.oasis.opendocument.graphics'),
    ]
    sheet = ('M2 3Q2 1 4 1H9.4Q10 1 10.5 1.5L13.5 4.5Q14 5 14 5.6'
             'V13Q14 15 12 15H4Q2 15 2 13Z')
    fold = 'M9.6 1.02Q10.1 1.05 10.5 1.5L13.5 4.5Q13.96 4.93 13.98 5.4H11.1Q9.6 5.4 9.6 3.9Z'
    marks = file_marks()
    for glyph, ink, names in types:
        page = (f'<path fill="#e9edf5" stroke="#bdc7da" stroke-width=".2" d="{sheet}"/>'
                f'<path fill="#{ink}" opacity=".86" d="{fold}"/>')
        # Leave space for the fold above reused sidebar and action symbols.
        mark = marks.get(glyph)
        if mark is None:
            mark = group(icons[glyph], 'translate(4.16 5.55) scale(.48)')
        mark = mark.replace('#2e3436', '#' + ink)
        for name in names.split():
            write(root / 'mimetypes', name, page + mark, 64)


def app_aliases(apps):
    """Share one scalable icon across native packages and Flatpak exports."""
    for row in Path(__file__).with_name('app-aliases').read_text().splitlines():
        if not row or row.startswith('#'):
            continue
        name, *aliases = row.split()
        source = apps / (name + '.svg')
        if not source.is_file() or source.is_symlink():
            raise ValueError(f'Missing application artwork: {name}')
        for alias in aliases:
            link = apps / (alias + '.svg')
            if not link.is_symlink() or link.readlink() != Path(source.name):
                link.symlink_to(source.name)


def build(root):
    app_aliases(root / 'apps')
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
    accents(root.parent, icons)
    drive = ('<path fill="#b3c2db" d="M1 10 2.75 4Q3.1 2.5 4.75 2.5H11.25Q12.9 2.5 13.25 4L15 10Z"/>'
             '<rect x="1" y="8" width="14" height="5.5" rx="2" fill="#556786"/>'
             '<circle cx="12" cy="10.75" r="1" fill="#b9ffdd"/>')
    for name, icon in icons.items():
        if name.startswith('drive-harddisk'):
            write(root / 'devices', name, drive, 64)
        elif not any((root / section / (name+'.svg')).exists()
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
