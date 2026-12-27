"""Verify the system default without consulting a user's MIME preferences."""
import os
from pathlib import Path
import tempfile

with tempfile.TemporaryDirectory() as home:
    os.environ.update(HOME=home, XDG_CONFIG_HOME=home, XDG_DATA_HOME=home,
                      XDG_CONFIG_DIRS="/etc/xdg", XDG_CACHE_HOME=home,
                      XDG_DATA_DIRS="/usr/share/ubuntu:/usr/share/gnome:/usr/share",
                      XDG_CURRENT_DESKTOP="ubuntu:GNOME", GSETTINGS_BACKEND="memory")
    from gi.repository import Gio
    handler = Gio.AppInfo.get_default_for_type("inode/directory", False)
    if not handler or handler.get_id() != "io.github.andershfranzen.Harbor.desktop":
        raise SystemExit("Files is not the Ubuntu session default for folders")
    if not Path("/usr/share/gnome-shell/search-providers/io.github.andershfranzen.Harbor.search-provider.ini").is_file():
        raise SystemExit("The Files search provider is missing")
    print("Files is the default file manager for new Ubuntu profiles.")
