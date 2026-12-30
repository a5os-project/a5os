#!/usr/bin/env bash
# Both executables must work with no display, shared libraries or network.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
version=$(<packages/sculta/VERSION)
pkg="dist/a5os-sculta_${version}_$(dpkg --print-architecture).deb"
# Reject unverified local inputs before extraction.
if LC_ALL=C A5OS_SCULTA_DEB="$pkg" packages/sculta/build-deb "$tmp" >"$tmp/rejection" 2>&1; then
  echo 'Accepted a repackaged deb as the upstream Sculta release' >&2
  exit 1
fi
grep -q 'FAILED' "$tmp/rejection"
[[ $(dpkg-deb -f "$pkg" Conflicts) == sculta ]]
dpkg-deb --extract "$pkg" "$tmp/root"
cd "$tmp/root"
diff -u <(printf '%s\n' usr/bin/sculta usr/bin/sculta-mcp usr/share/doc/a5os-sculta/{copyright,third-party-licenses.gz}) \
        <(find . ! -type d -printf '%P\n' | LC_ALL=C sort)
grep -q 'GPL-3.0-or-later' usr/share/doc/a5os-sculta/copyright
for program in sculta sculta-mcp; do
  if readelf -lW "usr/bin/$program" | grep -q INTERP; then echo "$program is not static" >&2; exit 1; fi
done
mkdir -p etc dev proc sys tmp var/tmp run root work "$tmp/output"
run_offline() {
  # The disposable test root has no Podman. The programs are static, as checked
  # above, so an empty environment without a network is the same test.
  if [[ -n ${A5OS_TEST_CONTAINER:-} ]]; then
    (cd "$tmp/output" && exec unshare --map-root-user --net env -i "$tmp/root$1" "${@:2}")
    return
  fi
  podman run --rm -i --network=none --read-only --userns=keep-id --user "$(id -u):$(id -g)" \
    --volume "$tmp/output:/work" --workdir /work --rootfs "$tmp/root" "$@"
}
[[ $(run_offline /usr/bin/sculta --version) == "sculta ${version%%-*}" ]]
echo 'body = box(1, 2, 3)' | run_offline /usr/bin/sculta eval --strict --out cli.glb --render cli.png
[[ $(identify -format %m "$tmp/output/cli.png") == PNG ]]

run_offline /usr/bin/sculta-mcp > "$tmp/responses" <<'EOF'
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"a5os-test","version":"1"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"eval","arguments":{"code":"body = box(1, 2, 3)","strict":true,"out":["mcp.glb"]}}}
EOF
/usr/bin/python3 -I - "$tmp/responses" "${version%%-*}" <<'PY'
import json
import sys

with open(sys.argv[1]) as responses:
    results = {r["id"]: r["result"] for r in map(json.loads, responses)}
assert results[1]["serverInfo"] == {"name": "sculta-mcp", "version": sys.argv[2]}
assert any(tool["name"] == "eval" for tool in results[2]["tools"])
assert not results[3]["isError"], results[3]
PY
for model in cli.glb mcp.glb; do
  run_offline /usr/bin/sculta inspect "$model" > "$tmp/inspection"
  grep -q 'WT=ok .*vol=6\.000' "$tmp/inspection"
done
echo "Sculta CLI and MCP server exported watertight models offline. PNG preview verified."
