#!/usr/bin/env bash
# Browser helpers with the real system Chromium Flatpak, a loopback page and a
# disposable home. Downloads Playwright from PyPI.
set -euo pipefail
cd "$(dirname "$0")/.."
bin=${A5OS_TEST_BIN:-$PWD/packages/a5os-desktop/usr/bin}
tmp=$(mktemp -d)
cleanup() {
  if [[ -n ${server:-} ]]; then kill "$server" 2>/dev/null || true; fi
  fusermount3 -uqz "$tmp/run/doc" 2>/dev/null || true
  rm -rf --one-file-system -- "$tmp"
}
trap cleanup EXIT
mkdir -m700 "$tmp"/{home,run,site}
export HOME=$tmp/home XDG_RUNTIME_DIR=$tmp/run
unset DISPLAY WAYLAND_DISPLAY XAUTHORITY DBUS_SESSION_BUS_ADDRESS A5OS_BROWSER_GROUP AGENT_WORKSPACE
# Stands in for the person's own Chromium profile.
personal=$HOME/.var/app/org.chromium.Chromium/config/chromium
mkdir -p "$personal"
echo canary > "$personal/canary.txt"
cat > "$tmp/site/index.html" <<'HTML'
<!doctype html><title>Fixture</title>
<body style="background:#123456"><button onclick="this.textContent='Done'">Save</button>
HTML
python3 -I - "$tmp/site" > "$tmp/port" <<'PY' &
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import sys
server = ThreadingHTTPServer(('127.0.0.1', 0), partial(SimpleHTTPRequestHandler, directory=sys.argv[1]))
print(server.server_port, flush=True)
server.serve_forever()
PY
server=$!
for ((i=0; i<50; i++)); do if [[ -s $tmp/port ]]; then break; fi; sleep .1; done
url=http://127.0.0.1:$(cat "$tmp/port")/

cat > "$tmp/check.py" <<PY
def test(page):
    page.goto("$url")
    page.get_by_role("button", name="Save").click()
    assert page.get_by_role("button", name="Done").count() == 1
    try:
        page.goto("file://$personal/canary.txt")
    except Exception as error:
        assert "ERR_FILE_NOT_FOUND" in str(error) or "ERR_ACCESS_DENIED" in str(error), error
    else:
        raise AssertionError("Chromium read the personal profile")
PY
# shellcheck disable=SC2016
timeout 100 dbus-run-session -- bash -eu -c '
  "$1/agent-browser" "$2" > "$3/shot"
  "$1/agent-playwright" "$3/check.py"
  # Later runs need no network.
  https_proxy=http://127.0.0.1:9 "$1/agent-playwright" "$3/check.py"
' browser "$bin" "$url" "$tmp" 2> "$tmp/log" || { tail -30 "$tmp/log" >&2; exit 1; }
shot=$(tail -1 "$tmp/shot")
[[ $shot == "$HOME/Agents/screenshots/"* && $(stat -c %a "$shot") == 600 ]]
test "$(magick identify -format '%wx%h' "$shot")" = 1600x900
test "$(magick "$shot" -format '%[hex:p{800,600}]' info: | cut -c1-6)" = 123456
# Nothing private is left behind, and the personal profile is untouched.
test -z "$(ls -A "$HOME/Agents/browsers")"
test "$(find "$HOME/.var/app" -type f)" = "$personal/canary.txt"
# One verified copy, and no trace in the shared pip or site directories.
library=$HOME/.local/share/a5os/agent-tools/playwright
test "$(find "$library" -mindepth 1 -maxdepth 1 | wc -l)" = 1
test ! -e "$HOME/.local/lib" && test ! -e "$HOME/.cache/pip"
# A file that does not match its hash is never used or kept.
cp -R "${bin%/bin}" "$tmp/usr"
sed -i 's/sha256:e7/sha256:00/' "$tmp/usr/share/a5os/playwright.txt"
if "$tmp/usr/bin/agent-playwright" "$tmp/check.py" 2> "$tmp/tampered"; then exit 1; fi
grep -q 'DO NOT MATCH THE HASHES' "$tmp/tampered"
grep -q 'Could not download Playwright' "$tmp/tampered"
test "$(find "$library" -mindepth 1 -maxdepth 1 | wc -l)" = 1
# The browser refuses to start without a private home.
if env -u A5OS_BROWSER_HOME "${bin%/bin}/lib/a5os/agent-chromium" --version 2>/dev/null; then exit 1; fi
echo 'Agent browser passed.'
