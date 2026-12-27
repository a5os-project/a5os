#!/usr/bin/env bash
# Build a signed file:// fixture for an isolated APT test. No production trust.
set -euo pipefail
umask 022
[[ $# == 0 || ( $# == 1 && $1 == /* && ! -e $1 ) ]] || {
    echo 'Usage: tests/archive.sh [NEW_ABSOLUTE_VM_TAR_PATH]' >&2
    exit 2
}
cd "$(dirname "$(realpath "$0")")"/..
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
../a5os repo publish --root "$tmp/archive" --signer "$fingerprint"
../a5os repo status --root "$tmp/archive" --signer "$fingerprint"
# Only a public test certificate and local test archive leave the temporary tree.
if (( $# )); then
    (set -o noclobber; tar --owner=0 --group=0 -C "$tmp" -cf - archive >"$1")
    echo "Temporary VM certificate fingerprint $fingerprint"
fi
