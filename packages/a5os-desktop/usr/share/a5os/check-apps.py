"""Check the new-account handlers independently of personal preferences."""
import os
import tempfile


def verify():
    from gi.repository import Gio, GioUnix
    for desktop, types in {
        "org.a5os.Software": ("x-scheme-handler/appstream", "x-scheme-handler/flatpak+https",
                              "application/vnd.flatpak", "application/vnd.flatpak.ref", "application/vnd.flatpak.repo"),
        "org.a5os.Mail": ("x-scheme-handler/mailto", "message/rfc822"),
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
    for name, old_name in (("Settings", "Settings"), ("Calculator", "Calculator"),
                           ("Disks", "DiskUtility"), ("Monitor", "Resources"), ("Software", "Software")):
        for desktop, visible in ((f"org.a5os.{name}", True), (f"org.gnome.{old_name}", False)):
            app = GioUnix.DesktopAppInfo.new(desktop + ".desktop")
            if not app or app.get_executable() != "a5os-" + name.lower() or app.should_show() != visible:
                raise SystemExit(f"Unexpected launcher or visibility for {desktop}")
    print("New profiles use Settings, Software, Mail, Editor, Preview, Player, Calculator, Disks, System Monitor and Files.")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as home:
        os.environ.update(HOME=home, XDG_CONFIG_HOME=home, XDG_DATA_HOME=home,
                          XDG_CONFIG_DIRS="/etc/xdg", XDG_CACHE_HOME=home,
                          XDG_DATA_DIRS="/usr/share/a5os:/usr/share/gnome:/usr/share",
                          XDG_CURRENT_DESKTOP="A5OS:GNOME", GSETTINGS_BACKEND="memory")
        verify()
