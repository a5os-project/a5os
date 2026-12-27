#!/usr/bin/env bash
# Build a signed file:// fixture for an isolated APT test. No production trust.
set -euo pipefail
umask 022
[[ $# == 0 || ( $# == 1 && $1 == /* && ! -e $1 ) ]] || {
    echo 'Usage: tests/archive.sh [NEW_ABSOLUTE_VM_TAR_PATH]' >&2
    exit 2
}
cd "$(dirname "$(realpath "$0")")"/..
version="$(<../VERSION)+$(<packaging/testing/REVISION)"
src=$PWD/target/testing/$version
tmp=$(mktemp -d)
export GNUPGHOME=$tmp/key
mkdir -m700 "$GNUPGHOME"
cleanup() {
    gpgconf --kill gpg-agent
    rm -rf -- "$tmp"
}
trap cleanup EXIT
gpg --batch --pinentry-mode loopback --passphrase '' --quick-generate-key \
    'Disposable A5OS VM test <test@a5os.invalid>' ed25519 sign 1d
fingerprint=$(gpg --batch --with-colons --list-keys | awk -F: '$1=="fpr"{print $10; exit}')
mkdir -p "$tmp/archive/pool/$version"
cp "$src"/*.deb "$tmp/archive/pool/$version/"
(cd "$tmp/archive/pool/$version" && sha256sum --check "$src/SHA256SUMS")
/usr/bin/python3 -I - "$tmp/archive" "$version" "$fingerprint" <<'PY'
import importlib.util
from pathlib import Path
import subprocess
import sys
import apt_pkg

apt_pkg.init_system()
root, version, signer = Path(sys.argv[1]), *sys.argv[2:]
spec = importlib.util.spec_from_file_location("release", "../release.py")
release = importlib.util.module_from_spec(spec)
spec.loader.exec_module(release)
# Extend only the fixture's package list. The public channel is untouched.
release.PACKAGES.update({"a5os-session-base": "amd64", "a5os-greeter": "amd64"})
index = subprocess.check_output(["dpkg-scanpackages", "--hash", "sha256", f"pool/{version}"], cwd=root)
release.check_index(root, version, index)
key = release.public_key(release.output("gpg", "--batch", "--export", signer), signer)
(root / release.PUBLIC).write_bytes(key)
release.write_channel(root, "testing", version, index, signer, key)
PY
# Only a public test certificate and local test archive leave the temporary tree.
if (( $# )); then
    (set -o noclobber; tar --owner=0 --group=0 -C "$tmp" -cf - archive >"$1")
    echo "Temporary VM certificate fingerprint $fingerprint"
fi
