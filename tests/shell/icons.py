"""Check actual GTK 4 symbolic rendering inside the private desktop."""
import os
from pathlib import Path

import gi
gi.require_version('Gtk', '4.0')
gi.require_version('Gdk', '4.0')
gi.require_version('Gsk', '4.0')
gi.require_version('Graphene', '1.0')
from gi.repository import Gdk, Graphene, Gsk, Gtk

root = Path(os.environ['tmp']) / 'usr/share/icons/A5OS-Test'
display = Gdk.Display.get_default()
if display is None:
    raise SystemExit('GTK symbolic icon rendering requires a running test display')
theme = Gtk.IconTheme.get_for_display(display)
assert theme.get_theme_name() == root.name, theme.get_theme_name()
# GTK reparses the base theme on each change. The session test rejects
# failed CSS imports, including those that only surface on a second switch.
settings = Gtk.Settings.get_default()
assert settings.get_property('gtk-theme-name') == 'A5OS'
assert settings.get_property('gtk-cursor-theme-name') == root.name
assert (root / 'cursors/left_ptr').is_file()
for scheme in (Gtk.InterfaceColorScheme.LIGHT, Gtk.InterfaceColorScheme.DARK):
    settings.set_property('gtk-interface-color-scheme', scheme)
color = Gdk.RGBA()
color.parse('white')
bounds = Graphene.Rect().init(0, 0, 16, 16)
renderer = Gsk.CairoRenderer.new()
renderer.realize(None)
try:
    for name in ('window-close', 'window-minimize', 'window-maximize', 'edit-find',
                 'video-display', 'view-grid', 'preferences-desktop-appearance'):
        icon = theme.lookup_icon(name + '-symbolic', None, 16, 1, Gtk.TextDirection.LTR, 0)
        assert Path(icon.get_file().get_path()).is_relative_to(root), name
        snapshot = Gtk.Snapshot.new()
        icon.snapshot_symbolic(snapshot, 16, 16, [color] * 4)
        node = snapshot.to_node()
        assert node, name
        texture = renderer.render_texture(node, bounds)
        reader = Gdk.TextureDownloader.new(texture)
        reader.set_format(Gdk.MemoryFormat.R8G8B8A8)
        data, stride = reader.download_bytes()
        pixels = data.get_data()
        assert sum(pixels[y * stride + x * 4 + 3] for y in range(16) for x in range(16)) > 12 * 255, name
        if name == 'video-display':
            assert pixels[8 * stride + 8 * 4 + 3] == 0, name
finally:
    renderer.unrealize()
print('GTK 4 rendered the packaged window and toolbar symbols.')
