"""Compare a built session base with the gnome-core package it derives from."""
from pathlib import Path
import runpy
import sys

import apt
import apt_pkg

control, version = sys.argv[1:]
base = runpy.run_path("packaging/base/base.py")
excluded = base["REPLACED"] | base["OPTIONAL"]
assert {"gdm3", "gnome-session", "nautilus", "gnome-software"} <= base["REPLACED"]
data = apt_pkg.TagSection(Path(control).read_text())
candidate = apt.Cache()["gnome-core"].candidate
assert data["X-GNOME-Core-Version"] == candidate.version
own = {f"a5os-greeter (= {version})", f"a5os-session (= {version})", "greetd (>= 0.10.3)"}
depends = set(map(str.strip, data["Depends"].split(",")))
assert own <= depends
assert any("gnome-calendar" in base["names"](entry) for entry in depends)
for field in ("Depends", "Recommends"):
    actual = set(map(str.strip, data[field].split(",")))
    assert not any(base["names"](entry) & excluded for entry in actual), field
    # Everything else that Debian's desktop asks for, with the same versions.
    for entry in map(str.strip, candidate.record[field].split(",")):
        assert entry in actual | depends or base["names"](entry) & excluded, entry
# A gnome-core that no longer lists something we leave out needs a review.
for field in ("Depends", "Recommends"):
    for name in ("gdm3", "firefox-esr", "gnome-tour", "gnome-software", "gnome-software-plugin-fwupd"):
        entries = [e for e in candidate.record[field].split(",") if name not in base["names"](e)]
        if len(entries) == len(candidate.record[field].split(",")):
            continue
        record = {"Depends": candidate.record["Depends"], "Recommends": candidate.record["Recommends"]}
        record[field] = ",".join(entries)
        try:
            base["review"](record)
        except SystemExit as error:
            assert name in str(error), error
        else:
            raise AssertionError(f"Accepted gnome-core without {name}")
