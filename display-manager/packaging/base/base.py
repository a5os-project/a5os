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
            if re.search(r"\b(gdm3|ubuntu-desktop-minimal|nautilus)\b", entry):
                raise ValueError(f"review new desktop dependency {entry}")
            if field == "Recommends" and entry in {
                    "gnome-calculator", "gnome-disk-utility", "gnome-text-editor", "loupe", "papers",
                    "firefox", "ptyxis", "gnome-initial-setup", "sysprof", "ubuntu-docs", "ubuntu-insights"}:
                continue  # Do not bring back packages removed by the transformation.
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
    portal = (Path(__file__).resolve().parents[3] / "packages/xdg-desktop-portal-gnome/VERSION").read_text().strip()
    control = f"""Package: a5os-session-base
Architecture: amd64
Version: {version}
Section: metapackages
Priority: optional
Maintainer: A5OS <maintainers@a5os.invalid>
X-Ubuntu-Desktop-Version: {records[1]["Version"]}
X-Ubuntu-Desktop-Minimal-Version: {records[0]["Version"]}
Depends: a5os-greeter (= {version}), greetd (>= 0.10.3),
 xdg-desktop-portal-gnome (= {portal}), xdg-desktop-portal-gtk, {relationships(records, "Depends")}
Recommends: {relationships(records, "Recommends")}
Description: A5OS desktop base with greetd
 Retains Ubuntu Desktop package relationships without requiring GDM or Nautilus.
"""
    (Path(directory) / "DEBIAN/control").write_text(control)


if __name__ == "__main__":
    main()
