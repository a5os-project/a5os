#!/usr/bin/env bash
# Take the archive key through its whole life with real APT and throwaway keys: an
# expired certificate, its renewal, an overlap with a second key and the retirement
# of the first. Creates keys only in a private directory.
set -euo pipefail
cd "$(dirname "$0")/.."
fixture=$PWD/tests/archive-fixture.sh
tmp=$(mktemp -d)
export GNUPGHOME="$tmp/key"
trap 'gpgconf --kill gpg-agent || true; rm -rf -- "$tmp"' EXIT
mkdir -m700 "$GNUPGHOME"
cp --parents a5os release.py VERSION packages/{flow-torrent,sculta,xdg-desktop-portal-gnome,ghostty}/VERSION \
  packages/nvidia/{files,VERSION} packages/apt-source.py packages/a5os-desktop/usr/share/a5os/{updates.py,stable.sources} "$tmp"
cd "$tmp"
# shellcheck source=tests/archive-fixture.sh
source "$fixture"
sed -i '/^[^#]/d' packages/nvidia/files
root=$tmp/archive
new_key() { # NAME [GPG OPTION...]. Print the fingerprint.
  gpg --quiet --batch --pinentry-mode loopback --passphrase '' "${@:2}" --quick-generate-key "$1 <$1@a5os.invalid>" ed25519 sign 1d
  gpg --batch --with-colons --list-keys "$1@a5os.invalid" 2>/dev/null | awk -F: '$1=="fpr"{print $10; exit}'
}
repo() { ./a5os repo "$@" --root "$root" >log 2>&1 || { cat log >&2; return 1; }; }
subscribe() { # NAME FINGERPRINT... Write the source a client with these keys has.
  local name=$1 options=()
  shift
  for key in "$@"; do options+=(--fingerprint "$key"); done
  gpg --batch --export "$@" >"$name.gpg"
  ./a5os channel stable "file://$root" --key "$name.gpg" "${options[@]}" >"$name.sources"
}
works() { rm -rf "$tmp/client-$1"; client "$tmp/client-$1" "$1.sources" 2>/dev/null; }
fails() { if works "$1"; then echo "$1 still works" >&2; exit 1; fi; }
migrate() { # OLD NEW. Lumen's migration with NEW as the packaged certificate.
  /usr/bin/python3 -I - "$1.sources" "$2.sources" <<'PY'
import hashlib
from pathlib import Path
import runpy
import sys
old, new = (Path(name).read_bytes() for name in sys.argv[1:])
block = lambda data: data.partition(b'Signed-By:\n')[2]
replacement = runpy.run_path('packages/apt-source.py')['replacement']
assert replacement(old) is None, 'An unknown certificate was replaced'
replacement.__globals__.update(CERTIFICATE=block(new), RETIRED_CERTIFICATES=(hashlib.sha256(block(old)).hexdigest(),))
assert replacement(old) == new, 'The migrated source differs from a new subscription'
Path(sys.argv[1]).write_bytes(replacement(old))
PY
}
version=$(<VERSION)
build_fixture "$version"

echo '== Renewal'
# Three days ago this key was valid for one day, like ours after 27 December 2028.
first=$(new_key first --faked-system-time "$(date -u -d '3 days ago' +%Y%m%dT%H%M%S)")
gpg --batch --export "$first" >expired.gpg
reject 'Expected active public certificates' ./a5os channel stable "file://$root" --key expired.gpg --fingerprint "$first"
reject 'Expected active public certificates' ./a5os repo publish --root "$root" --signer "$first"
gpg --quiet --batch --pinentry-mode loopback --passphrase '' --quick-set-expire "$first" 2d
repo publish --signer "$first"
repo promote "$version" --signer "$first"
subscribe renewed "$first"
# Write the old certificate the way an earlier release did.
{
  sed '/^Signed-By:/q' renewed.sources
  gpg --no-options --homedir "$(mktemp -d -p "$tmp")" --batch --quiet --no-autostart --armor \
    --import-options import-minimal,import-export --import <expired.gpg | sed -e 's/^$/./' -e 's/^/ /'
} >old.sources
fails old
works renewed
migrate old renewed
works old
# The archive hands out the renewed certificate after the next refresh.
gpg --quiet --batch --pinentry-mode loopback --passphrase '' --quick-set-expire "$first" 3d
before=$(sha256sum <"$root/a5os-archive-keyring.gpg")
repo refresh stable --signer "$first"
[[ $before != "$(sha256sum <"$root/a5os-archive-keyring.gpg")" ]]
repo status --signer "$first"
grep -Fq "key $first valid until" log
grep -Fq 'Renew this key now' log
works renewed

echo '== A second key'
second=$(new_key second)
subscribe one "$first"
subscribe both "$first" "$second"
subscribe two "$second"
# Nobody can replace every key at once, or slip one in.
reject 'Unexpected archive key fingerprint' ./a5os repo refresh stable --root "$root" --signer "$second"
gpg --batch --export "$first" "$second" >both.gpg
reject 'Unexpected archive key fingerprint' ./a5os channel stable "file://$root" --key both.gpg --fingerprint "$first"
reject 'Unexpected archive key fingerprint' ./a5os channel stable "file://$root" --key one.gpg --fingerprint "$first" --fingerprint "$second"
# First clients learn the second key, while the archive still uses the first.
cp one.sources updated.sources
migrate updated both
works updated
works both
fails two
# Then the archive changes over. Only clients that skipped the update are cut off.
for channel in testing stable; do repo refresh "$channel" --signer "$second" --trust "$first"; done
repo status --signer "$second" --trust "$first"
reject 'Unexpected archive key fingerprint' ./a5os repo status --root "$root" --signer "$second"
works updated
works two
fails one
# Finally the first key goes, from the archive and from clients.
for channel in testing stable; do repo refresh "$channel" --signer "$second"; done
repo status --signer "$second"
migrate updated two
works updated
fails one
# A stolen or retired first key can no longer publish anything.
reject 'Unexpected archive key fingerprint' ./a5os repo refresh stable --root "$root" --signer "$first"
echo 'The archive key can be renewed and replaced without cutting off updated clients.'
