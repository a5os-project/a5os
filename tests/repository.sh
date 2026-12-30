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
reject ./a5os version 0.1.0+debian14.1
reject ./a5os version 1.0.0+debian15.1
reject ./a5os version 1.0.0+ubuntu26.10.1
repo publish
public=$(./a5os version --public)
test "$public" != "$version"
if grep -Ei 'ubuntu|debian' dist/SHA256SUMS; then exit 1; fi
(cd "repo/pool/$public" && sha256sum --quiet --check ../../../dist/SHA256SUMS)
grep -Fx "Version: $version" repo/dists/forky-testing/main/binary-*/Packages
if grep -i '^Filename: .*ubuntu' repo/dists/forky-testing/main/binary-*/Packages; then exit 1; fi
reject repo promote "$version.1"
repo promote "$version"
echo 'simulated interrupted upload' > repo/dists/forky-stable/Release
reject repo status
repo refresh stable
repo status
cmp repo/dists/forky-{testing,stable}/main/binary-*/Packages
key="$archive/a5os-archive-keyring.gpg"
reject ./a5os channel stable file:///test/repo --key "$key" --fingerprint 0000000000000000000000000000000000000000
reject ./a5os channel testing http://example.invalid --key "$key" --fingerprint "$fingerprint"
reject ./a5os channel preview file:///test/repo --key "$key" --fingerprint "$fingerprint"

# Publish a single point update on a disposable copy. The next full build
# below must still see the original Testing and Stable suites.
(
  cp -a --reflink=auto repo apps-repo
  point_archive=$PWD/apps-repo
  point_repo() { ./a5os repo "$@" --root "$point_archive" --signer "$fingerprint"; }
  mkdir -p point/dist/apps-only
  cp -R a5os release.py VERSION packages point/
  cd point
  ./a5os version "$version.1"
  out=dist/apps-only
  mkdir -p payload/DEBIAN
  printf 'Package: a5os-apps\nVersion: %s.1\nArchitecture: amd64\nMaintainer: Test <test@a5os.invalid>\nDescription: Application point update\n' "$version" >payload/DEBIAN/control
  dpkg-deb --root-owner-group -b payload "$out/$(./a5os filename a5os-apps)"
  (cd "$out" && sha256sum ./*.deb >SHA256SUMS)
  reject point_repo publish
  point_repo publish --apps-only
  reject point_repo publish --apps-only
  point_repo status
  point_repo refresh testing
  diff -r ../repo/dists/forky-stable "$point_archive/dists/forky-stable"
  rest() { sed '/^Package: a5os-apps$/,/^$/d' "$1"/dists/forky-testing/main/binary-*/Packages; }
  cmp <(rest ../repo) <(rest "$point_archive")
  grep -Fx "Version: $version.1" "$point_archive"/dists/forky-testing/main/binary-*/Packages
)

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
cp -R a5os release.py VERSION components.lock LICENSE packages check-defaults.py tests next/
ln -s "$PWD/harbor" "$PWD/lumen" "$PWD/a5snap" "$PWD/a5os-ui" "$PWD/desktop" "$PWD/apps" "$PWD/display-manager" next/
(
  cd next
  ./a5os version "$version.1"
  sed -i 's/dash-max-icon-size=44/dash-max-icon-size=48/' \
    packages/a5os-desktop/usr/share/glib-2.0/schemas/90_a5os.gschema.override
  ./a5os build
  repo publish
  rm harbor lumen a5snap a5os-ui desktop apps display-manager
)
reject repo publish
reject repo promote "$version"
repo status
# The next build must reach a machine on this one through the automatic updater.
/usr/bin/python3 -I next/tests/updater.py --root "$archive" --signer "$fingerprint"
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
# The command writes the same package list as the installed source.
diff <(grep '^Include: ' packages/a5os-desktop/usr/share/a5os/stable.sources) <(grep '^Include: ' fixture/a5os.sources)
signed=repo/dists/forky-testing/InRelease
cp "$signed" original
sed -i 's/^Label: A5OS/Label: Broken/' "$signed"
reject apt-get --error-on=any update
reject repo promote "$version.1"
mv original "$signed"
apt-get --error-on=any update
pkg="$archive/pool/$(next/a5os version --public)/$(next/a5os filename a5os-desktop)"
cp "$pkg" original
printf 'modified' >> "$pkg"
reject repo promote "$version.1"
(cd fixture/downloads && reject apt-get download a5os-desktop)
mv original "$pkg"
(cd fixture/downloads && apt-get download a5os-desktop)
# apt-get names local downloads from the full Debian control fields.
cmp "$pkg" "fixture/downloads/a5os-desktop_${version}.1_all.deb"
repo status
