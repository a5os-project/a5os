#!/usr/bin/env bash
# Run the real daily check and Debian's unattended-upgrade in a disposable root,
# against signed stand-ins for forky and forky-security. Installs only empty
# packages. Run as root through tests/debian/run --root.
set -euo pipefail
[[ -e /run/.containerenv && $EUID == 0 ]] || { echo 'Run in a disposable container.' >&2; exit 2; }
cd "$(dirname "$0")/../packages/a5os-desktop"
tmp=$(mktemp -d)
chmod 755 "$tmp"
export GNUPGHOME=$tmp/key
mkdir -m700 "$GNUPGHOME"
trap 'gpgconf --kill gpg-agent || true; rm -rf -- "$tmp"' EXIT
gpg --quiet --batch --passphrase '' --quick-generate-key 'Temporary A5OS test <test@a5os.invalid>' ed25519 sign 1d
gpg --batch --export >"$tmp/key.gpg"
arch=$(dpkg --print-architecture)
is() { [[ $2 == "$3" ]] || { echo "$1: expected '$3', found '$2'" >&2; exit 1; }; }
version() { dpkg-query -W -f='${db:Status-Status} ${Version}' "$1" 2>/dev/null || echo absent; }
package() { # DIRECTORY NAME VERSION [FIELD]
  local tree
  tree=$(mktemp -d -p "$tmp")
  mkdir "$tree/DEBIAN"
  printf '%s\n' "Package: $2" "Version: $3" "Architecture: $arch" 'Maintainer: Test <test@a5os.invalid>' \
    "${4:-Section: misc}" 'Description: Stand-in' >"$tree/DEBIAN/control"
  mkdir -p "$1"
  dpkg-deb --root-owner-group -Znone --build "$tree" "$1/$2_$3_$arch.deb" >/dev/null
}
suite() { # NAME SUITE LABEL. Sign an archive the way Debian describes its own.
  local dir=$tmp/$1/dists/$1/main/binary-$arch
  mkdir -p "$dir"
  (cd "$tmp/$1" && dpkg-scanpackages --multiversion pool 2>/dev/null) >"$dir/Packages"
  {
    printf '%s\n' 'Origin: Debian' "Label: $3" "Suite: $2" "Codename: $1" "Date: $(LC_ALL=C date -Ru)" \
      "Architectures: $arch" 'Components: main' SHA256:
    echo " $(sha256sum <"$dir/Packages" | cut -d' ' -f1) $(stat -c%s "$dir/Packages") main/binary-$arch/Packages"
  } >"$tmp/$1/dists/$1/Release"
  gpg --batch --yes --local-user test@a5os.invalid --clearsign --output "$tmp/$1/dists/$1/InRelease" "$tmp/$1/dists/$1/Release"
}
# Look like an installed A5OS, which changes what unattended-upgrade detects.
sed -e 's/^ID=.*/ID=a5os/' -e 's/^NAME=.*/NAME="A5OS"/' /usr/lib/os-release >"$tmp/os-release"
cp --remove-destination "$tmp/os-release" /etc/os-release
install -Dm755 usr/share/a5os/updates.py /usr/share/a5os/updates.py
install -m644 usr/share/a5os/{stable.sources,unattended.conf,periodic.conf} /usr/share/a5os/
install -m644 etc/apt/apt.conf.d/52a5os-updates /etc/apt/apt.conf.d/
rm -f /etc/apt/sources.list.d/* /etc/apt/sources.list /etc/apt/apt.conf.d/*nvidia*
for name in forky forky-security; do
  echo "deb [signed-by=$tmp/key.gpg] file:$tmp/$name $name main" >"/etc/apt/sources.list.d/$name.list"
done
A5OS_NO_UPDATES=1 /usr/share/a5os/updates.py configure
daily() { /usr/bin/python3 -I /usr/share/a5os/updates.py daily >"$tmp/log" 2>&1 || { [[ ${1:-} == fails ]] || { cat "$tmp/log" >&2; exit 1; }; }; }
status() { /usr/share/a5os/updates.py status; }

echo '== The policy alone'
is 'Allowed origins' "$(apt-config dump Unattended-Upgrade::Origins-Pattern | grep -c '"origin=')" 1
apt-config dump Unattended-Upgrade::Origins-Pattern | grep -Fq '"origin=Debian,codename=forky-security,label=Debian-Security"'
is 'Restart' "$(apt-config dump --format '%v%n' Unattended-Upgrade::Automatic-Reboot)" false
is "APT's own jobs" "$(apt-config dump --format '%v%n' APT::Periodic::Enable)" 0

echo '== Only security fixes install'
for name in stand-library stand-shell stand-config; do package "$tmp/old" "$name" 1; done
dpkg --install "$tmp"/old/*.deb >/dev/null
package "$tmp/forky/pool" stand-shell 2
package "$tmp/forky/pool" stand-library 1
suite forky testing Debian
package "$tmp/forky-security/pool" stand-library 2
suite forky-security testing-security Debian-Security
daily
is 'Security fix' "$(version stand-library)" 'installed 2'
is 'Ordinary testing update' "$(version stand-shell)" 'installed 1'
is 'Status' "$(status | tail -1)" 'security automatic'
/usr/bin/python3 -I - <<'PY'
import runpy
client = runpy.run_path('/usr/share/a5os/updates.py')
assert client['debian_updates']() == ([], ['stand-shell=2'], True), client['debian_updates']()
assert not any('failing' in entry for entry in client['checks']().values()), client['checks']()
PY

echo '== A security fix may bring a new package'
package "$tmp/forky-security/pool" stand-library 3 'Depends: stand-kernel-new'
package "$tmp/forky-security/pool" stand-kernel-new 1
suite forky-security testing-security Debian-Security
daily
is 'Security fix' "$(version stand-library)" 'installed 3'
is 'Its dependency' "$(version stand-kernel-new)" 'installed 1'

echo '== A failed trial changes nothing and is reported'
echo 'DPkg::Pre-Install-Pkgs { "/bin/false"; };' >/etc/apt/apt.conf.d/60a5os-test
package "$tmp/forky-security/pool" stand-library 4
suite forky-security testing-security Debian-Security
daily fails
is 'After a failed trial' "$(version stand-library)" 'installed 3'
/usr/bin/python3 -I - <<'PY'
import runpy
client = runpy.run_path('/usr/share/a5os/updates.py')
assert client['failing']('security-install') and not client['failing']('debian'), client['checks']()
assert client['debian_updates']()[0] == ['stand-library=4']
PY
rm /etc/apt/apt.conf.d/60a5os-test
daily
is 'After the trial passes' "$(version stand-library)" 'installed 4'

echo '== The switch and holds'
apt-mark hold stand-library >/dev/null
package "$tmp/forky-security/pool" stand-library 5
suite forky-security testing-security Debian-Security
daily
is 'Held package' "$(version stand-library)" 'installed 4'
apt-mark unhold stand-library >/dev/null
/usr/share/a5os/updates.py set off security-manual
daily
is 'Switched off' "$(version stand-library)" 'installed 4'
is 'Status' "$(status | tail -1)" 'security manual'
/usr/share/a5os/updates.py set off security-automatic

echo '== A damaged archive is reported'
sed -i 's/^Label: .*/Label: Changed/' "$tmp/forky/dists/forky/InRelease"
daily fails
/usr/bin/python3 -I - <<'PY'
import runpy
client = runpy.run_path('/usr/share/a5os/updates.py')
assert client['failing']('debian'), client['checks']()
PY
# The valid security archive was still used.
is 'Security fix' "$(version stand-library)" 'installed 5'
test ! -e /run/reboot-required -o -e /run/.containerenv

echo '== Removing the desktop hands over to Debian'
/usr/share/a5os/updates.py set off security-manual
/usr/share/a5os/updates.py remove
is "APT's own jobs" "$(apt-config dump --format '%v%n' APT::Periodic::Enable)" ''
is 'A choice against them' "$(apt-config dump --format '%v%n' APT::Periodic::Unattended-Upgrade)" 0
is 'Allowed origins' "$(apt-config dump Unattended-Upgrade::Origins-Pattern | grep -c '"origin=')" 1
echo "Debian's security fixes install alone, failures are recorded and nothing else changes."
