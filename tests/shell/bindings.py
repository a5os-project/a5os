"""Check the staged A5OS shortcuts without reading a user's preferences."""
import os
from collections import defaultdict

import gi
gi.require_version("Gtk", "4.0")
from gi.repository import Gio, Gtk

assert os.environ["GSETTINGS_BACKEND"] == "memory"
assert os.environ["XDG_CURRENT_DESKTOP"].startswith("A5OS:")
assert os.environ["GSETTINGS_SCHEMA_DIR"]

source = Gio.SettingsSchemaSource.get_default()
owners = defaultdict(list)
for schema_id in (
    "org.gnome.desktop.wm.keybindings", "org.gnome.shell.keybindings",
    "org.gnome.mutter.keybindings", "org.gnome.mutter.wayland.keybindings",
    "org.gnome.settings-daemon.plugins.media-keys", "org.a5os.terminal",
    "org.a5os.shortcuts", "org.a5os.overview", "org.a5os.power",
    "org.a5os.osd", "org.a5os.tiling", "org.a5os.controls",
):
    schema = source.lookup(schema_id, True)
    assert schema, schema_id
    prefs = Gio.Settings.new(schema_id)
    for key in schema.list_keys():
        if schema_id == "org.a5os.tiling" and key == "floating-apps":
            continue
        value = prefs.get_value(key)
        if value.get_type_string() != 'as':
            continue
        for binding in value.unpack():
            if not binding:
                continue
            # Mutter uses physical XKB positions for resize. Normalize them
            # to the matching symbols on the test session's US keyboard.
            us = binding.replace(">0x14", ">minus").replace(">0x15", ">equal")
            ok, sym, mods = Gtk.accelerator_parse(us)
            if not ok:
                assert not schema_id.startswith("org.a5os."), (key, binding)
                continue
            owners[Gtk.accelerator_name(sym, mods)].append(key)

for accel, names in owners.items():
    if any(n.startswith("a5os-") for n in names):
        assert len(names) == 1, (accel, names)

for binding, action in {
    "<Super><Control>l": "screensaver",
    "<Super>Escape": "a5os-open-power-menu",
    "<Control>F9": "a5os-open-clipboard",
    "<Super><Control>Escape": "restore-shortcuts",
    "<Super>space": "a5os-open-lumen",
    "<Super>Tab": "a5os-next-workspace",
    "<Super><Shift>Tab": "a5os-previous-workspace",
    "<Super><Control>Tab": "a5os-former-workspace",
    "<Alt>Tab": "switch-windows",
    "<Alt><Shift>Tab": "switch-windows-backward",
    "<Super>r": "a5os-resize-mode",
    "<Super>u": "a5os-undo",
    "<Super><Shift>l": "a5os-cycle-layout",
    "<Super>z": "a5os-zoom",
    "<Super><Shift>s": "a5os-scratchpad",
    "<Super><Control>s": "a5os-clear-scratchpad",
    "<Super><Control>Up": "shift-overview-up",
    **{f"<Super><Shift>{direction}": f"a5os-swap-{direction.lower()}"
       for direction in ("Left", "Right", "Up", "Down")},
    **{f"<Super><Control><Shift>{direction}": f"a5os-monitor-{direction.lower()}"
       for direction in ("Left", "Right", "Up", "Down")},
    "<Super>j": "a5os-split",
    "<Super>l": "a5os-layout",
    "<Super>t": "a5os-floating",
    "<Super>p": "a5os-pseudo",
    "<Super>o": "a5os-pop",
    "<Super><Shift>BackSpace": "a5os-gaps",
    "<Super>minus": "a5os-narrower",
    "<Super>equal": "a5os-wider",
    "<Super><Shift>minus": "a5os-shorter",
    "<Super><Shift>equal": "a5os-taller",
    "<Super><Control>t": "a5os-monitor",
    "XF86Calculator": "a5os-calculator",
    "<Super>k": "a5os-shortcuts",
    "<Super>w": "close",
    "<Super>f": "toggle-fullscreen",
    "<Super><Alt>f": "toggle-maximized",
    "<Super><Alt>Up": "a5os-workspace-overview",
    "<Alt>XF86AudioRaiseVolume": "volume-up-precise-static",
    "<Alt>XF86AudioLowerVolume": "volume-down-precise-static",
    **{f"<Super>{c}": f"switch-to-workspace-{n}" for n, c in enumerate("1234567890", 1)},
    **{f"<Super><Shift>{c}": f"move-to-workspace-{n}" for n, c in enumerate("1234567890", 1)},
}.items():
    ok, sym, mods = Gtk.accelerator_parse(binding)
    found = owners[Gtk.accelerator_name(sym, mods)]
    assert ok and found == [action], (binding, action, found)
print("A5OS shortcut defaults and conflicts checked.")
