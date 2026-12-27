"""Check the new-account handlers independently of personal preferences."""
import os
import tempfile


def verify():
    from gi.repository import Gio, GioUnix
    for desktop, types in {
        "org.a5os.Editor": ("text/plain", "text/markdown", "application/json"),
        "org.a5os.Preview": ("application/pdf", "image/png", "image/jpeg", "image/webp"),
        "org.a5os.Player": ("video/mp4", "video/x-matroska", "audio/mpeg", "audio/flac"),
        "io.github.andershfranzen.Harbor": ("application/zip", "application/vnd.rar",
                                          "application/x-7z-compressed", "application/x-tar"),
    }.items():
        for mime in types:
            app = Gio.AppInfo.get_default_for_type(mime, False)
            if not app or app.get_id() != desktop + ".desktop":
                raise SystemExit(f"Expected {desktop} for {mime}, found {app and app.get_id()}")
    for desktop in ("org.a5os.Settings", "org.gnome.Settings"):
        app = GioUnix.DesktopAppInfo.new(desktop + ".desktop")
        if not app or app.get_executable() != "a5os-settings":
            raise SystemExit(f"Missing Settings integration for {desktop}")
    print("New Ubuntu profiles use Settings, Editor, Preview, Player and Files.")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as home:
        os.environ.update(HOME=home, XDG_CONFIG_HOME=home, XDG_DATA_HOME=home,
                          XDG_CONFIG_DIRS="/etc/xdg", XDG_CACHE_HOME=home,
                          XDG_DATA_DIRS="/usr/share/ubuntu:/usr/share/gnome:/usr/share",
                          XDG_CURRENT_DESKTOP="ubuntu:GNOME", GSETTINGS_BACKEND="memory")
        verify()
