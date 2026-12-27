#!/usr/bin/env bash
# Exercise Cage's output manager on two virtual outputs only.
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"
apt-get download cage wlr-randr libwlroots-0.20 libseat1 libliftoff0 libxcb-render-util0 \
    libxcb-xinput0 libxcb-composite0 libxcb-ewmh2 libxcb-icccm4 libxcb-errors0
for archive in *.deb; do dpkg-deb -x "$archive" tools; done
cat >check <<'INNER'
#!/usr/bin/env bash
set -euo pipefail
verify() {
    wlr-randr --json | python3 -c '
import json, sys
outputs = json.load(sys.stdin)
assert sorted(o["name"] for o in outputs) == ["HEADLESS-1", "HEADLESS-2"]
assert [o["name"] for o in outputs if o["enabled"]] == [sys.argv[1]]
assert next(o["scale"] for o in outputs if o["enabled"]) == int(sys.argv[2])
' "$1" "$2"
}
wlr-randr --output HEADLESS-1 --on --pos 0,0 --output HEADLESS-2 --off
verify HEADLESS-1 1
wlr-randr --output HEADLESS-2 --on --pos 0,0 --output HEADLESS-1 --off
verify HEADLESS-2 1
wlr-randr --output HEADLESS-2 --scale 2
verify HEADLESS-2 2
wlr-randr --output HEADLESS-2 --scale 1
verify HEADLESS-2 1
wlr-randr --output HEADLESS-1 --on --pos 0,0 --output HEADLESS-2 --off
verify HEADLESS-1 1
touch "$HOME/verified"
INNER
env -i HOME="$tmp" XDG_RUNTIME_DIR="$tmp" XDG_CONFIG_HOME="$tmp" XDG_DATA_HOME="$tmp" \
    PATH="$tmp/tools/usr/bin:/usr/bin:/bin" LD_LIBRARY_PATH="$tmp/tools/usr/lib/x86_64-linux-gnu" \
    WLR_BACKENDS=headless WLR_HEADLESS_OUTPUTS=2 WLR_RENDERER=pixman \
    timeout 15 dbus-run-session -- cage -m extend -- bash "$tmp/check"
test -f verified
