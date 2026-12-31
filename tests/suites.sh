#!/usr/bin/env bash
# Publish, serve and subscribe with real APT, a throwaway key and empty stand-in
# packages. Proves that the Debian and Ubuntu lines never see each other's builds
# and that clients get NVIDIA's pinned files unchanged and nothing else besides.
# Needs no build, network or root.
set -euo pipefail
cd "$(dirname "$0")/.."
fixture=$PWD/tests/archive-fixture.sh
tmp=$(mktemp -d)
export GNUPGHOME="$tmp/key"
cleanup() {
  gpgconf --kill gpg-agent || true
  rm -rf -- "$tmp"
}
trap cleanup EXIT
mkdir -m700 "$GNUPGHOME"
cp --parents a5os release.py VERSION builder/{serve,check-archive.py} packages/{flow-torrent,sculta,xdg-desktop-portal-gnome,ghostty}/VERSION \
  packages/nvidia/{files,VERSION} packages/apt-source.py packages/a5os-desktop/usr/share/a5os/{updates.py,stable.sources} "$tmp"
cd "$tmp"
gpg --quiet --batch --pinentry-mode loopback --passphrase '' --quick-generate-key \
  'Temporary A5OS test <test@a5os.invalid>' ed25519 sign 1d
signer=$(gpg --batch --with-colons --list-keys | awk -F: '$1=="fpr"{print $10; exit}')
# shellcheck source=tests/archive-fixture.sh
source "$fixture"
root=$tmp/archive
export A5OS_NVIDIA_CACHE="$tmp/nvidia"
# Start without the real driver. Stand-ins take its place below.
sed -i '/^[^#]/d' packages/nvidia/files
snapshot() { (cd "$1" && find . -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum); }
repo() { ./a5os repo "$@" --root "$root" --signer "$signer"; }

# Sign a small suite by hand, for archives that our publisher would never write.
sign_suite() { # ROOT SUITE VERSION POOL...
  local dir=$1/dists/$2 index=main/binary-$arch/Packages top=$1 suite=$2 version=$3 pool
  shift 3
  mkdir -p "$dir/main/binary-$arch"
  for pool in "$@"; do (cd "$top" && dpkg-scanpackages --hash sha256 "$pool" 2>/dev/null); done >"$dir/$index"
  {
    printf '%s\n' 'Origin: A5OS' 'Label: A5OS' "Suite: $suite" "Codename: $suite" "Date: $(LC_ALL=C date -Ru)" \
      "Valid-Until: $(LC_ALL=C date -Ru -d '+1 day')" "Architectures: $arch" 'Components: main' "X-A5OS-Version: $version" SHA256:
    echo " $(sha256sum <"$dir/$index" | cut -d' ' -f1) $(stat -c%s "$dir/$index") $index"
  } >"$dir/Release"
  gpg --batch --yes --armor --local-user "$signer" --clearsign --output "$dir/InRelease" "$dir/Release"
  gpg --batch --yes --armor --local-user "$signer" --detach-sign --output "$dir/Release.gpg" "$dir/Release"
}
# An archive as the Ubuntu line leaves it. Its version is higher than any Debian
# build here, so only the suite can keep the two apart.
ubuntu=99.0.0+ubuntu26.10.1
make_deb ubuntu/pool/99.0.0-1 a5os-desktop_99.0.0-1_all.deb a5os-desktop "$ubuntu" all
gpg --batch --export "$signer" >ubuntu/a5os-archive-keyring.gpg
sign_suite ubuntu stonking-stable "$ubuntu" pool/99.0.0-1
sign_suite ubuntu stonking-testing "$ubuntu" pool/99.0.0-1

echo '== Publisher'
debian=$(<VERSION)
stable_public=$(./a5os version --public)
build_fixture "$debian"
snapshot ubuntu >ubuntu.before
for operation in publish status 'refresh testing' "promote $debian"; do
  # shellcheck disable=SC2086
  reject 'holds another archive' ./a5os repo $operation --root ubuntu --signer "$signer"
done
snapshot ubuntu | diff ubuntu.before -
refuse_build() { # MESSAGE. Nothing may reach the archive.
  reject "$1" repo publish
  if [[ -n $(find "$root/pool" "$root/dists" -type f 2>/dev/null) ]]; then echo 'A refused build changed the archive' >&2; exit 1; fi
}
reject 'A5OS version for Debian 14' ./a5os version 99.0.0+ubuntu26.10.2
echo "$ubuntu" >VERSION
refuse_build 'A5OS version for Debian 14'
echo "$debian" >VERSION
build_fixture "$debian" a5os-harbor 0.18.0+ubuntu26.10.2
refuse_build 'Wrong package metadata'
revision=$(<packages/xdg-desktop-portal-gnome/VERSION)
echo 51.0-0ubuntu1+a5os1 >packages/xdg-desktop-portal-gnome/VERSION
refuse_build 'built by A5OS for Debian'
echo "$revision" >packages/xdg-desktop-portal-gnome/VERSION
# Nor a package that brings GDM back. Its library stays allowed.
build_fixture "$debian"
session=$(./a5os filename a5os-session)
make_deb dist "$session" a5os-session "$debian" "$arch" 'Recommends: libgdm1, gdm3 (>= 51)'
sums
refuse_build 'a5os-session asks for GDM in Recommends'

echo '== NVIDIA driver'
driver=999.10-1
pin() { # PACKAGE VERSION. Pin a stand-in the way packages/nvidia/files does.
  local file=$1_$2_$arch.deb
  make_deb nvidia "$file" "$1" "$2" "$arch"
  echo "$(sha256sum <"nvidia/$file" | cut -d' ' -f1) $1 $2 $arch https://example.invalid/$file" >>packages/nvidia/files
}
for name in nvidia-driver nvidia-kernel-open-dkms libnvidia-glcore; do pin "$name" "$driver"; done
pin libnvidia-egl-gbm1 1.1.4-2
# The module of another driver, or a missing module package, stops the release.
echo 998.5-1+a5os1 >packages/nvidia/VERSION
refuse_build 'must have the same version'
echo "$driver+a5os1" >packages/nvidia/VERSION
refuse_build 'Incomplete package set'
build_fixture "$debian"
make_deb dist "$session" a5os-session "$debian" "$arch" 'Depends: gir1.2-gdm-1.0, libgdm1'
sums
[[ -f dist/a5os-nvidia_$driver+a5os1_$arch.deb ]]
# Every byte has to match its pin, also when only the last file is wrong.
last=nvidia/libnvidia-egl-gbm1_1.1.4-2_$arch.deb
cp "$last" good.deb
printf x >>"$last"
refuse_build 'does not match its pin'
rm "$last"
refuse_build 'Run packages/nvidia/fetch first'
cp good.deb "$last"
cp packages/nvidia/files pins
sed -i "s/ libnvidia-glcore $driver / libnvidia-glcore 999.9-1 /; s/libnvidia-glcore_$driver/libnvidia-glcore_999.9-1/" packages/nvidia/files
cp "nvidia/libnvidia-glcore_${driver}_$arch.deb" "nvidia/libnvidia-glcore_999.9-1_$arch.deb"
refuse_build 'Wrong package metadata in libnvidia-glcore'
cp pins packages/nvidia/files

repo publish
repo promote "$debian"
repo status
reject 'Version must match the testing channel' repo promote "$ubuntu"
[[ $(ls "$root/dists") == $'forky-stable\nforky-testing' ]]
for file in nvidia/*"$driver"*.deb "$last"; do cmp "$file" "$root/pool/nvidia/$driver/${file##*/}"; done
[[ $(find "$root/pool/nvidia" -type f | wc -l) == 4 ]]
# The next release shares those files. Changed bytes under the same name fail.
echo "$debian.1" >VERSION
build_fixture "$debian.1"
repo publish
repo status
[[ $(find "$root/pool/nvidia" -type f | wc -l) == 4 && $(find "$root/pool" -name 'a5os-nvidia_*' | wc -l) == 2 ]]
make_deb nvidia "libnvidia-glcore_${driver}_$arch.deb" libnvidia-glcore "$driver" "$arch" 'Section: changed'
sed -i "/ libnvidia-glcore /s/^[0-9a-f]*/$(sha256sum <"nvidia/libnvidia-glcore_${driver}_$arch.deb" | cut -d' ' -f1)/" packages/nvidia/files
echo "$debian.2" >VERSION
build_fixture "$debian.2"
reject 'is immutable' repo publish
cp pins packages/nvidia/files
echo "$debian.1" >VERSION
# Older Stable metadata stays valid after the pinned list moves on.
grep -v ' libnvidia-egl-gbm1 ' pins >packages/nvidia/files
repo status
cp pins packages/nvidia/files

echo '== Clients'
key=$root/a5os-archive-keyring.gpg
offered() { APT_CONFIG="$1/apt.conf" apt-cache madison a5os-desktop | awk -F' *[|] *' '{print $2, $3}'; }
# Serve both lines from one place, where only the suites separate them, next to a
# signed package that nobody asked for.
cp -a "$root" both
cp -a ubuntu/dists/. both/dists/
cp -a ubuntu/pool/. both/pool/
make_deb both/pool/other bash_999_"$arch".deb bash 999 "$arch"
make_deb both/pool/other nvidia-extra_"${driver}_$arch".deb nvidia-extra "$driver" "$arch"
public=$(./a5os version --public)
sign_suite both forky-testing "$debian.1" "pool/$public" "pool/nvidia/$driver" pool/other
for channel in stable testing; do
  ./a5os channel "$channel" "file://$tmp/both" --key "$key" --fingerprint "$signer" >"debian-$channel.sources"
  # The Ubuntu line writes the same stanza for its own suites and package list.
  sed -e 's/^Suites: forky-/Suites: stonking-/' -e '/^Include:/s/ ghostty .*//' \
    "debian-$channel.sources" >"ubuntu-$channel.sources"
  grep -Fxq "Suites: stonking-$channel" "ubuntu-$channel.sources"
  client "$tmp/debian-$channel" "debian-$channel.sources"
  client "$tmp/ubuntu-$channel" "ubuntu-$channel.sources"
  expected=$debian
  if [[ $channel == testing ]]; then expected=$debian.1; fi
  seen=$(offered "$tmp/debian-$channel")
  [[ $seen == "$expected file:$tmp/both forky-$channel/main"* && $(wc -l <<<"$seen") == 1 ]] ||
    { echo "Debian client was offered: $seen" >&2; exit 1; }
  seen=$(offered "$tmp/ubuntu-$channel")
  [[ $seen == "$ubuntu file:$tmp/both stonking-$channel/main"* && $(wc -l <<<"$seen") == 1 ]] ||
    { echo "Ubuntu client was offered: $seen" >&2; exit 1; }
done
# The filter allows exactly our packages and the pinned driver.
export APT_CONFIG="$tmp/debian-testing/apt.conf"
grep -q '^Package: bash$' both/dists/forky-testing/main/binary-"$arch"/Packages
apt-cache pkgnames | LC_ALL=C sort >known
sed -n 's/^Include: //p' debian-testing.sources | tr ' ' '\n' | LC_ALL=C sort | diff - known
[[ $(wc -l <known) == 17 ]]
# APT delivers NVIDIA's name, version and bytes, and refuses anything else.
mkdir downloads
(cd downloads && apt-get -qq download nvidia-driver libnvidia-egl-gbm1)
cmp "nvidia/nvidia-driver_${driver}_$arch.deb" "downloads/nvidia-driver_${driver}_$arch.deb"
cmp "$last" "downloads/${last##*/}"
printf x >>"both/pool/nvidia/$driver/nvidia-driver_${driver}_$arch.deb"
(cd downloads && rm ./*.deb && reject 'nvidia-driver' apt-get download nvidia-driver)
unset APT_CONFIG

echo '== Web host'
host=$tmp/host
mkdir -p "$host"/{web,lib}
sed -e "s|/srv/a5os/debian|$host/web|" -e "s|/usr/local/lib/a5os-debian|$host/lib|" \
  -e "s/70008C67B20C96DF473143043A516ABD59B839C7/$signer/" builder/serve >"$host/run"
if grep -E '/(srv|usr/local)/' "$host/run"; then echo 'Unexpected system path' >&2; exit 1; fi
# Only release.py is installed there, without a checkout.
install -Dm644 release.py "$host/lib/release.py"
install -Dm644 packages/nvidia/files "$host/lib/packages/nvidia/files"
cp builder/check-archive.py "$host/lib/"
# Stand in for packages/sources.py, which collects the real thing.
offer_source() { # PUBLIC_VERSION
  local dir=$root/source/$1
  mkdir -p "$dir/a5os" "$dir/nvidia/$driver"
  echo source >"$dir/a5os/a5os-horizon-$1.tar.gz"
  echo agreement >"$dir/nvidia/$driver/LICENSE.txt"
  cp "$root/pool/nvidia/$driver/nvidia-kernel-open-dkms_${driver}_$arch.deb" "$dir/nvidia/$driver/"
  (cd "$root/pool/$1" && LC_ALL=C && sha256sum ./*.deb) >"$dir/PACKAGES.sha256"
  (cd "$dir" && find . -type f ! -name 'SHA256SUMS*' -print0 | LC_ALL=C sort -z | xargs -0 sha256sum >SHA256SUMS &&
    gpg --batch --yes --armor --local-user "$signer" --detach-sign --output SHA256SUMS.asc SHA256SUMS)
}
upload() { # [linked] Like rsync --link-dest, share unchanged files with the current copy.
  local file
  rm -rf "$host/web/incoming"
  cp -a "$root" "$host/web/incoming"
  if [[ -z ${1:-} ]]; then return; fi
  while IFS= read -r file; do
    if cmp -s "$host/web/current/$file" "$root/$file"; then ln -f "$host/web/current/$file" "$host/web/incoming/$file"; fi
  done < <(cd "$root" && find pool source -type f)
}
serve() { env -u GNUPGHOME -u A5OS_NVIDIA_CACHE bash "$host/run"; }
served() { readlink "$host/web/current"; }
upload
reject 'Every pool needs a signed source inventory' serve
test ! -e "$host/web/current"
offer_source "$stable_public"
upload
reject 'Every pool needs a signed source inventory' serve
offer_source "$public"
upload
serve
good=$(served)
refuse() { # MESSAGE WHAT
  reject "$1" serve
  [[ $(served) == "$good" ]] || { echo "Now serving: $2" >&2; exit 1; }
}
upload linked
cp -a ubuntu/dists/stonking-stable "$host/web/incoming/dists/"
refuse 'holds another archive' "the Ubuntu line's suite"
upload linked
rm -r "$host/web/incoming/dists/forky-testing"
cp -a ubuntu/dists/stonking-testing "$host/web/incoming/dists/forky-testing"
refuse 'Unexpected suite, origin or architecture' 'Ubuntu metadata in a Debian suite'
upload linked
rm -r "$host/web/incoming/dists/forky-stable"
refuse 'forky-stable/Release is missing' 'an archive without Stable'
upload linked
rm -r "$host/web/incoming/dists/forky-testing"
cp -a "$host/web/incoming/dists/forky-"{stable,testing}
refuse '' 'a mislabeled older suite'
upload linked
rm "$host/web/incoming/pool/$public/$(./a5os filename a5os-session)"
refuse '' 'a missing package'
for file in "a5os/a5os-horizon-$public.tar.gz" "nvidia/$driver/LICENSE.txt" SHA256SUMS; do
  upload linked
  cp "$host/web/incoming/source/$public/$file" changed
  echo changed >>changed
  mv changed "$host/web/incoming/source/$public/$file"
  refuse '' "changed $file"
done
upload linked
touch "$host/web/incoming/source/$public/extra"
refuse 'Unexpected file set' 'a file nobody signed for'
upload linked
ln -s /etc/passwd "$host/web/incoming/pool/link"
refuse 'Only ordinary files' 'a link'
repo promote "$debian.1"
upload linked
serve
[[ $(served) != "$good" && $(find "$host/web/snapshots" -mindepth 1 -maxdepth 1 | wc -l) == 2 ]]
echo 'Both lines stay apart and clients get exactly the pinned packages.'

echo '== Independent point updates'
index=main/binary-$arch/Packages
snapshot "$root/dists/forky-stable" >stable.before
reject 'not allowed' repo publish --apps-only --lumen-only
revision=0
for target in apps lumen apps; do
  revision=$((revision + 1))
  version=$debian.1.$revision
  ./a5os version "$version"
  out=dist/$target-only
  name=a5os-$target
  file=$(./a5os filename "$name")
  make_deb "$out" "$file" "$name" "$version" "$arch" 'Depends: gdm3'
  (cd "$out" && sha256sum "./$file" >SHA256SUMS)
  reject 'asks for GDM' repo publish "--$target-only"
  make_deb "$out" "$file" "$name" "$version" "$arch"
  (cd "$out" && sha256sum "./$file" >SHA256SUMS)
  cp "$root/dists/forky-testing/$index" before
  repo publish "--$target-only"
  reject 'newer point version' repo publish "--$target-only"
  repo refresh testing
  rest() { sed "/^Package: $name$/,/^$/d" "$1"; }
  cmp <(rest before) <(rest "$root/dists/forky-testing/$index")
  snapshot "$root/dists/forky-stable" | diff stable.before -
  offer_source "$(./a5os version --public)"
  upload linked
  serve
done
./a5os channel testing "file://$root" --key "$key" --fingerprint "$signer" >point.sources
client "$tmp/point" point.sources
candidate() { APT_CONFIG="$tmp/point/apt.conf" apt-cache madison "$1" | awk '{print $3}'; }
[[ $(candidate a5os-desktop) == "$debian.1" ]]
[[ $(candidate a5os-lumen) == "$debian.1.2" ]]
[[ $(candidate a5os-apps) == "$debian.1.3" ]]
repo promote "$debian.1.3"
cmp "$root/dists/forky-"{testing,stable}"/$index"
