#!/usr/bin/python3 -I
"""Derive the A5OS session's package relationships from Ubuntu's desktop seeds."""
import re
import sys
import apt
from pathlib import Path


def relationships(records, field):
    result = []
    for record in (records if field == "Depends" else records[:1]):
        for entry in record[field].split(","):
            entry = entry.strip()
            if entry in ("ubuntu-desktop-minimal", "gdm3", "nautilus", "nautilus-sendto"):
                continue
            if entry != "snapd" and re.search(r"\b(gdm3|ubuntu-desktop-minimal|nautilus|snapd)\b", entry):
                raise ValueError(f"review new desktop dependency {entry}")
            # kdump reserves RAM at boot, even when no dump is being taken.
            # Offer it on demand without purging existing installations.
            if field == "Recommends" and entry == "kdump-tools":
                continue
            if field == "Recommends" and entry in {
                    "gnome-calculator", "gnome-disk-utility", "gnome-text-editor", "loupe", "papers",
                    "firefox", "snapd", "ptyxis", "gnome-initial-setup", "sysprof", "ubuntu-docs", "ubuntu-insights"}:
                continue  # Do not bring back packages removed by the transformation.
            if entry == "snapd":
                raise ValueError("review new required snapd dependency")
            if entry not in result:
                result.append(entry)
    return ",\n ".join(result)


def main():
    directory, version = sys.argv[1:]
    cache = apt.Cache()
    records = []
    for name in ("ubuntu-desktop-minimal", "ubuntu-desktop"):
        candidate = cache[name].candidate
        if not any(o.origin == "Ubuntu" and o.codename == "stonking" and o.trusted
                   for o in candidate.origins):
            raise SystemExit(f"Expected a signed Ubuntu 26.10 candidate for {name}")
        records.append(candidate.record)
    if not all({"gdm3", "nautilus"} <= set(r["Depends"].split(", ")) for r in records):
        raise SystemExit("Ubuntu desktop dependencies have changed. Review the session base.")
    # Ubuntu's desktop seeds satisfy the PackageKit installer recommendation
    # for the desktop session. Without this a clean resolver can select
    # ubuntu-budgie-desktop-minimal when GNOME Software is excluded.
    if not all("packagekit-installer" in r.get("Provides", "").split(", ") for r in records):
        raise SystemExit("Review the Ubuntu desktop PackageKit provider.")
    portal = (Path(__file__).resolve().parents[3] / "packages/xdg-desktop-portal-gnome/VERSION").read_text().strip()
    control = f"""Package: a5os-session-base
Architecture: amd64
Version: {version}
Section: metapackages
Priority: optional
Provides: packagekit-installer
Maintainer: A5OS <maintainers@a5os.invalid>
X-Ubuntu-Desktop-Version: {records[1]["Version"]}
X-Ubuntu-Desktop-Minimal-Version: {records[0]["Version"]}
Depends: a5os-greeter (= {version}), greetd (>= 0.10.3),
 xdg-desktop-portal-gnome (= {portal}), xdg-desktop-portal-gtk, {relationships(records, "Depends")}
Recommends: {relationships(records, "Recommends")}
Suggests: kdump-tools
Description: A5OS desktop base with greetd
 Retains Ubuntu Desktop package relationships without requiring GDM or Nautilus.
"""
    (Path(directory) / "DEBIAN/control").write_text(control)


if __name__ == "__main__":
    main()
