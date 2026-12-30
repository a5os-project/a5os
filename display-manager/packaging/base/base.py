#!/usr/bin/python3 -I
"""Derive the A5OS session's package relationships from Debian's gnome-core."""
import re
import sys
import apt
from pathlib import Path

# gnome-core requires GDM, which a5os-greeter rules out. Keep its other
# relationships, with their versions, except for these.
REPLACED = {
    # The greeter, a5os-session and Files.
    "gdm3", "gnome-session", "nautilus", "gnome-sushi",
    # A5OS applications, Ghostty and the Chromium Flatpak.
    "gnome-calculator", "gnome-disk-utility", "gnome-text-editor", "loupe",
    "gnome-software",
    "papers", "ptyxis", "resources", "showtime", "firefox-esr",
}
OPTIONAL = {
    # Never part of the A5OS desktop. Available in Software.
    "gnome-connections", "gnome-contacts", "gnome-maps",
    "gnome-snapshot", "gnome-tour",
    # The codec helper recommends GNOME Software even without its plugins.
    "gstreamer1.0-packagekit", "gnome-software-plugin-deb", "gnome-software-plugin-fwupd",
    "gnome-user-docs", "gnome-weather", "locales-all", "simple-scan",
    # Share files over the network.
    "gnome-user-share", "rygel-localsearch", "rygel-playbin",
}
# Sign-in and locking rely on the first line. In Debian, GDM requires these.
DEPENDS = """
 accountsservice, dbus-user-session, libpam-systemd, polkitd,
 alsa-utils, ca-certificates, kbd, libnotify-bin, libsasl2-modules, locales,
 network-manager, xdg-user-dirs-gtk, xdg-utils
"""
# Hardware and desktop services that gnome-core leaves to the installer.
RECOMMENDS = """
 avahi-daemon, bolt, brltty, cups-bsd, cups-client, fonts-liberation,
 fonts-noto-cjk, fonts-noto-color-emoji, foomatic-db-compressed-ppds, fwupd,
 ibus-gtk3, iio-sensor-proxy, libnss-mdns, libspa-0.2-bluetooth,
 network-manager-openvpn-gnome, openprinting-ppds, power-profiles-daemon,
 seahorse, spice-vdagent, switcheroo-control, systemd-oomd, wsdd
"""


def names(entry):
    return {re.match(r"\s*([a-z0-9][a-z0-9.+-]*)", option)[1] for option in entry.split("|")}


def relationships(record, field, extra):
    kept = [entry for entry in map(str.strip, record[field].split(","))
            if not names(entry) & (REPLACED | OPTIONAL)]
    present = set().union(*map(names, kept))
    return kept + [entry for entry in map(str.strip, extra.split(",")) if entry not in present]


def review(record):
    # A renamed or dropped dependency would silently bring back what it replaced.
    listed = set().union(*(names(e) for f in ("Depends", "Recommends") for e in record[f].split(",")))
    if missing := (REPLACED | OPTIONAL) - listed:
        raise SystemExit("gnome-core has changed. Review the session base: " + ", ".join(sorted(missing)))


def main():
    directory, version = sys.argv[1:]
    cache = apt.Cache()
    candidate = cache["gnome-core"].candidate
    if not any(o.origin == "Debian" and o.codename == "forky" and o.trusted
               for o in candidate.origins):
        raise SystemExit("Expected a signed Debian 14 candidate for gnome-core")
    record = candidate.record
    review(record)
    depends = relationships(record, "Depends", DEPENDS)
    recommends = [entry for entry in relationships(record, "Recommends", RECOMMENDS)
                  if entry not in depends]
    if unknown := sorted(name for entry in depends + recommends for name in names(entry) if name not in cache):
        raise SystemExit("Missing from Debian 14: " + ", ".join(unknown))
    portal = (Path(__file__).resolve().parents[3] / "packages/xdg-desktop-portal-gnome/VERSION").read_text().strip()
    separator = ",\n "
    control = f"""Package: a5os-session-base
Architecture: amd64
Version: {version}
Section: metapackages
Priority: optional
Maintainer: A5OS <maintainers@a5os.invalid>
X-GNOME-Core-Version: {candidate.version}
Depends: a5os-greeter (= {version}), a5os-session (= {version}), greetd (>= 0.10.3),
 xdg-desktop-portal-gnome (= {portal}), xdg-desktop-portal-gtk,
 {separator.join(depends)}
Recommends: {separator.join(recommends)}
Description: A5OS desktop base with greetd
 Retains the relationships of Debian's GNOME desktop without requiring GDM or
 Nautilus.
"""
    (Path(directory) / "DEBIAN/control").write_text(control)


if __name__ == "__main__":
    main()
