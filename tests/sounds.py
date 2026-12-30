"""Decode the packaged event theme without a sound server or speakers."""
from array import array
import configparser
from pathlib import Path
import subprocess
import sys

share = Path('packages/a5os-desktop/usr/share')
theme = share / 'sounds/A5OS'
config = configparser.ConfigParser()
config.read([theme / 'index.theme', share / 'glib-2.0/schemas/90_a5os.gschema.override'])
assert config['org.gnome.desktop.sound:A5OS']['theme-name'] == "'A5OS'"
assert config['Sound Theme']['Directories'] == 'stereo'
assert config['Sound Theme']['Inherits'] == 'freedesktop'
assert config['stereo']['OutputProfile'] == 'stereo'

required = set("""
audio-volume-change bell battery-low battery-caution camera-shutter complete
desktop-login desktop-logoff device-added device-removed dialog-error
dialog-information dialog-question dialog-warning message message-new-email
message-new-instant network-connectivity-established network-connectivity-lost
power-plug power-unplug screen-capture system-ready trash-empty warty-startup
window-attention
""".split())
sounds = theme / 'stereo'
assert required <= {p.stem for p in sounds.glob('*.oga')}
assert (sounds / 'warty-startup.oga').samefile(sounds / 'desktop-login.oga')
for path in sorted(sounds.glob('*.oga')):
    assert path.resolve().is_relative_to(sounds.resolve()), path
    pcm = array('h', subprocess.check_output([
        'ffmpeg', '-v', 'error', '-xerror', '-i', str(path), '-f', 's16le',
        '-ac', '2', '-ar', '48000', 'pipe:1']))
    if sys.byteorder != 'little':
        pcm.byteswap()
    assert .05 < len(pcm) / 96000 < 2.1, path
    assert 1800 < max(map(abs, pcm)) < 16000, path
    assert max(map(abs, pcm[-480:])) < 32, path
print('A5OS sounds decoded with headroom and quiet tails.')
