"""Check the Ubuntu session defaults without reading or writing user preferences."""

import configparser
import os
from pathlib import Path
import sys
from urllib.parse import urlparse

os.environ["GSETTINGS_BACKEND"] = "memory"
session = sys.argv[2]
os.environ["XDG_CURRENT_DESKTOP"] = session + ":GNOME"

from gi.repository import Gio, GLib


def check(override):
    config = configparser.ConfigParser(interpolation=None)
    config.read_string(override.read_text())
    source = Gio.SettingsSchemaSource.new_from_directory(
        "/usr/share/glib-2.0/schemas", None, False
    )
    for section in config.sections():
        schema_id, _, scope = section.partition(":")
        if (scope or "GNOME-Greeter") != session:
            continue
        schema = source.lookup(schema_id, True)
        if schema is None:
            sys.exit(f"Unavailable schema: {section}")
        settings = Gio.Settings.new_full(schema, None, None)
        for key, value in config[section].items():
            if not schema.has_key(key):
                sys.exit(f"Unknown key: {section} {key}")
            actual = settings.get_value(key)
            expected = GLib.Variant.parse(actual.get_type(), value, None, None)
            if not actual.equal(expected):
                sys.exit(f"{section} {key} expected {expected}, found {actual}")
            if key in ("picture-uri", "picture-uri-dark", "background-picture-uri", "logo"):
                path = Path(urlparse(actual.unpack()).path)
                if not path.is_file():
                    sys.exit(f"Missing artwork: {path}")
    print(f"{session} defaults verified. Personal preferences were ignored.")


if __name__ == "__main__":
    check(Path(sys.argv[1]))
