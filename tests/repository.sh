#!/usr/bin/env bash
# Called from the isolated copy created by check.sh, before the offline install.
set -euo pipefail
[[ -n ${A5OS_TEST_ROOT:-} && $PWD == "$A5OS_TEST_ROOT" && ! -e repo && ! -e next ]]
export GNUPGHOME="$PWD/fixture-key"
mkdir -m700 "$GNUPGHOME"
cleanup() {
  gpgconf --kill gpg-agent
  rm -rf -- "$GNUPGHOME"
}
trap cleanup EXIT
gpg --batch --pinentry-mode loopback --passphrase '' --quick-generate-key \
  'Temporary A5OS test <test@a5os.invalid>' ed25519 sign 1d
fingerprint=$(gpg --batch --with-colons --list-keys | awk -F: '$1=="fpr"{print $10; exit}')
echo "$fingerprint" > fingerprint
archive="$PWD/repo"
repo() { ./a5os repo "$@" --root "$archive" --signer "$fingerprint"; }
reject() {
  if "$@"; then echo "Unexpected success: $*" >&2; exit 1; fi
}
version=$(./a5os version)
reject ./a5os version "$version"
reject ./a5os version 0.1.0+ubuntu26.10.1
reject ./a5os version 1.0.0+ubuntu27.04.1
repo publish
reject repo promote "$version.1"
repo promote "$version"
echo 'simulated interrupted upload' > repo/dists/stonking-stable/Release
reject repo status
repo refresh stable
repo status
cmp repo/dists/stonking-{testing,stable}/main/binary-*/Packages
key="$archive/a5os-archive-keyring.gpg"
reject ./a5os channel stable file:///test/repo --key "$key" --fingerprint 0000000000000000000000000000000000000000
reject ./a5os channel testing http://example.invalid --key "$key" --fingerprint "$fingerprint"
reject ./a5os channel preview file:///test/repo --key "$key" --fingerprint "$fingerprint"

# A changed build cannot be republished under an existing version.
deb=$(echo dist/a5os-desktop_*_all.deb)
cp "$deb" backup.deb
printf 'changed' >> "$deb"
reject repo publish
(cd dist && sha256sum ./*.deb > SHA256SUMS)
reject repo publish
mv backup.deb "$deb"
cp first dist/SHA256SUMS
mkdir next
cp -R a5os release.py VERSION packages check-defaults.py next/
ln -s "$PWD/harbor" "$PWD/lumen" "$PWD/screen-capture" "$PWD/apps" "$PWD/display-manager" next/
(
  cd next
  ./a5os version "$version.1"
  sed -i 's/dash-max-icon-size=44/dash-max-icon-size=48/' \
    packages/a5os-desktop/usr/share/glib-2.0/schemas/90_a5os.gschema.override
  ./a5os build
  repo publish
  rm harbor lumen screen-capture apps display-manager
)
reject repo publish
reject repo promote "$version"
repo status
# APT must reject a modified signature and a package changed after signing.
mkdir -p fixture/{lists/partial,empty,downloads,cache}
cat > fixture/apt.conf <<EOF
Dir::Etc::parts "$PWD/fixture/empty";
Dir::Etc::main "/dev/null";
Dir::Etc::sourceparts "$PWD/fixture/empty";
Dir::Etc::sourcelist "$PWD/fixture/a5os.sources";
Dir::State::lists "$PWD/fixture/lists";
Dir::Cache "$PWD/fixture/cache";
Acquire::Languages "none";
EOF
export APT_CONFIG="$PWD/fixture/apt.conf"
./a5os channel testing "file://$archive" --key "$key" --fingerprint "$fingerprint" > fixture/a5os.sources
grep -Fx 'Include: a5os-desktop a5os-harbor a5os-lumen a5os-screen-capture a5os-apps a5os-greeter a5os-session-base flow-torrent a5os-sculta xdg-desktop-portal-gnome' fixture/a5os.sources
signed=repo/dists/stonking-testing/InRelease
cp "$signed" original
sed -i 's/^Label: A5OS/Label: Broken/' "$signed"
reject apt-get --error-on=any update
reject repo promote "$version.1"
mv original "$signed"
apt-get --error-on=any update
pkg="$archive/pool/$version.1/a5os-desktop_${version}.1_all.deb"
cp "$pkg" original
printf 'modified' >> "$pkg"
reject repo promote "$version.1"
(cd fixture/downloads && reject apt-get download a5os-desktop)
mv original "$pkg"
(cd fixture/downloads && apt-get download a5os-desktop)
cmp "$pkg" "fixture/downloads/${pkg##*/}"
repo status
