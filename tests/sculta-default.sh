#!/usr/bin/env bash
# The packaged engine must work with no display, shared libraries or network.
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
diff -u <(printf '%s\n' usr/bin/sculta usr/share/doc/a5os-sculta/copyright) \
        <(find . ! -type d -printf '%P\n' | LC_ALL=C sort)
grep -q 'GPL-3.0-or-later' usr/share/doc/a5os-sculta/copyright
mkdir -p etc dev proc sys tmp var/tmp run root work "$tmp/output"
sculta() {
  podman run --rm -i --network=none --read-only --userns=keep-id --user "$(id -u):$(id -g)" \
    --volume "$tmp/output:/work" --workdir /work --rootfs "$tmp/root" /usr/bin/sculta "$@"
}
[[ $(sculta --version) == "sculta ${version%%-*}" ]]
echo 'body = box(1, 2, 3)' | sculta eval --strict --out part.glb --render part.png
sculta inspect part.glb > "$tmp/inspection"
grep -q 'WT=ok .*vol=6\.000' "$tmp/inspection"
[[ $(identify -format %m "$tmp/output/part.png") == PNG ]]
echo "Sculta generated a watertight 3D model and PNG preview offline."
