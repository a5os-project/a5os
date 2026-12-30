#!/usr/bin/env bash
# Install, upgrade and remove built packages in a disposable Debian root.
# Usage: tests/packages.sh [DIST [NEXT_DIST]]
# Without NEXT_DIST, repack DIST under a higher version to exercise upgrades.
set -euo pipefail
cd "$(dirname "$0")/.."
dist=$(realpath "${1:-dist}")
version=$(<VERSION)
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
mkdir "$tmp"/{dist,next,tests}
ln "$dist"/*.deb "$tmp/dist/" 2>/dev/null || cp "$dist"/*.deb "$tmp/dist/"
cp -R a5os release.py VERSION check-defaults.py packages "$tmp/"
cp -R tests/{debian,flatpak-fixture} "$tmp/tests/"
if [[ -n ${2-} ]]; then
    cp "$(realpath "$2")"/*.deb "$tmp/next/"
else
    for deb in "$tmp/dist/"*.deb; do
        [[ $(dpkg-deb -f "$deb" Version) == "$version" ]] || continue
        (
            tree=$(mktemp -d -p "$tmp")
            dpkg-deb --raw-extract "$deb" "$tree"
            sed -i "s/${version//./\\.}/$version.1/g" "$tree/DEBIAN/control"
            dpkg-deb --root-owner-group -Zxz -z0 --build "$tree" "$tmp/next/" >/dev/null
            rm -rf "$tree"
        ) &
    done
    wait
fi
# The driver module needs NVIDIA's pinned files, which Debian does not have.
# tests/nvidia-install.sh installs, updates and breaks that set.
rm -f -- "$tmp"/{dist,next}/a5os-nvidia_*.deb
chmod -R a+rX "$tmp"
image=$(tests/debian/target "$tmp/dist")
podman run --rm --network=none --memory="${A5OS_TEST_MEMORY:-8g}" --cpus="${A5OS_TEST_CPUS:-8}" \
    --volume "$tmp:/test:ro" --workdir /test "$image" bash /test/tests/debian/transaction
