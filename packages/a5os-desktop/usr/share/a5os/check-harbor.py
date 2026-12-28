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
    for mime in ("application/zip", "application/x-7z-compressed", "application/x-tar"):
        archive = Gio.AppInfo.get_default_for_type(mime, False)
        if not archive or archive.get_id() != handler.get_id():
            raise SystemExit(f"Files is not the archive handler for {mime}")
    for executable in ("/usr/bin/harbor", "/usr/libexec/xdg-desktop-portal-gnome",
                       "/usr/libexec/xdg-desktop-portal-gtk"):
        if not os.access(executable, os.X_OK):
            raise SystemExit(f"Missing executable {executable}")
    service = Path("/usr/share/ubuntu/dbus-1/services/org.freedesktop.FileManager1.service")
    if "Exec=/usr/bin/harbor --file-manager --no-default-window" not in service.read_text().splitlines():
        raise SystemExit("Files must provide Show in Folder")
    portals = Path("/usr/share/xdg-desktop-portal/portals")
    chooser = "org.freedesktop.impl.portal.FileChooser"
    if (chooser in (portals / "gnome.portal").read_text()
            or chooser not in (portals / "gtk.portal").read_text()
            or chooser not in (portals / "harbor.portal").read_text()
            or "Exec=/usr/bin/harbor --portal" not in Path(
                "/usr/share/dbus-1/services/org.freedesktop.impl.portal.desktop.harbor.service"
            ).read_text().splitlines()
            or chooser + "=harbor;gtk;" not in (portals.parent / "ubuntu-portals.conf").read_text().splitlines()):
        raise SystemExit("Files must handle the file chooser portal with GTK available as fallback")
    print("Files is the default file manager for new Ubuntu profiles.")
