"""Verify the dock defaults and existing preferences without any host schemas."""
from pathlib import Path
import sys
import tempfile

from gi.repository import Gio

source = Gio.SettingsSchemaSource.new_from_directory(sys.argv[1], None, False)
schema = source.lookup('org.a5os.dock', False)
assert schema is not None
assert schema.get_path() == '/org/gnome/shell/extensions/dash-to-dock/'

defaults = {
    'dock-position': 'LEFT',
    'dash-max-icon-size': 44,
    'background-opacity': 0.85,
    'dock-fixed': False,
    'autohide': True,
    'intellihide': True,
    'animation-time': 0.2,
    'hide-delay': 0.2,
    'show-icons-emblems': True,
    'show-icons-notifications-counter': True,
    'application-counter-overrides-notifications': True,
    'dance-urgent-applications': True,
}
with tempfile.TemporaryDirectory() as tmp:
    keyfile = Path(tmp) / 'settings'
    keyfile.write_text("""[org/gnome/shell/extensions/dash-to-dock]
dock-position='RIGHT'
dash-max-icon-size=56
background-opacity=0.815
dock-fixed=true
show-icons-notifications-counter=false
click-action='launch'
""")
    backend = Gio.keyfile_settings_backend_new(str(keyfile), '/', None)
    dock = Gio.Settings.new_full(schema, backend, None)
    for key, value in defaults.items():
        assert dock.get_default_value(key).unpack() == value, key
    assert dock['dock-position'] == 'RIGHT'
    assert dock['dash-max-icon-size'] == 56
    assert dock['background-opacity'] == 0.815
    assert dock['dock-fixed'] and not dock['show-icons-notifications-counter']
    dock['dock-position'] = 'TOP'
    Gio.Settings.sync()
    saved = keyfile.read_text()
    assert "dock-position='TOP'" in saved and "click-action='launch'" in saved
    dock.reset('dock-position')
    assert dock['dock-position'] == 'LEFT'
print('A5OS Dock defaults and existing preferences verified.')
