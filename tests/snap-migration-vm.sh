#!/usr/bin/env bash
# Real snapd, synthetic app data and a Flatpak fixture in a disposable guest.
# No host package installation, snapd socket, user profiles or writable disks.
set -euo pipefail
umask 022
cd "$(dirname "$(realpath "$0")")"/..
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
mkdir "$tmp/seed" "$tmp/home"
cp packages/a5os-desktop/usr/share/a5os/{browser.py,snap_migration.py,flathub.flatpakrepo,no-snap.pref} \
    packages/a5os-desktop/usr/share/ubuntu/applications/ubuntu-mimeapps.list tests/flatpak-fixture "$tmp/seed/"
cd "$tmp"
image=stonking-server-cloudimg-amd64.img
base=https://cloud-images.ubuntu.com/stonking/current
for file in SHA256SUMS SHA256SUMS.gpg "$image"; do
    curl -fsSL --retry 2 --proto '=https' --proto-redir '=https' "$base/$file" -o "$file"
done
gpgv --keyring /usr/share/keyrings/ubuntu-cloudimage-keyring.gpg SHA256SUMS.gpg SHA256SUMS
grep -F " *$image" SHA256SUMS | sha256sum --check -
apt-get download genisoimage snapd
for deb in *.deb; do dpkg-deb -x "$deb" tools; done
mv snapd_*.deb seed/snapd.deb
env -i HOME="$tmp/home" PATH=/usr/bin:/bin LANG=C SNAP_REEXEC=0 \
    tools/usr/bin/snap download snapd --channel=stable --basename=snapd --target-directory=seed
printf 'instance-id: a5os-snap-test\nlocal-hostname: a5os-test\n' >seed/meta-data
cat >seed/network-config <<'NET'
version: 2
ethernets:
  private:
    match: {driver: virtio_net}
    dhcp4: true
    optional: true
NET
cat >seed/user-data <<'GUEST'
#!/bin/bash
set -euo pipefail
exec >/run/guest-test.log 2>&1
[[ $(systemd-detect-virt) == kvm && $(hostname) == a5os-test ]] || { echo failed-virt-check; exit 1; }
trap 'echo GUEST-END; cat /run/guest-test.log >/dev/ttyS0 || true; systemctl poweroff' EXIT
echo MIGRATION-BEGIN
mkdir /srv/fixture
mount -o ro "$(blkid -L cidata)" /srv/fixture
mkdir -p /usr/share/a5os /usr/share/ubuntu/applications
cp /srv/fixture/{browser.py,snap_migration.py,flathub.flatpakrepo,no-snap.pref} /usr/share/a5os/
cp /srv/fixture/ubuntu-mimeapps.list /usr/share/ubuntu/applications/
install -m755 /srv/fixture/flatpak-fixture /usr/bin/flatpak
/usr/bin/python3 -I /usr/share/a5os/browser.py apply
timeout 30 snap wait system seed.loaded
snap version
snap ack /srv/fixture/snapd.assert
timeout 45 snap install /srv/fixture/snapd.snap
snap list
mkdir -p /tmp/toy/meta
cd /tmp
cat >toy/meta/snap.yaml <<'YAML'
name: a5os-toy
version: '1'
summary: Throwaway fixture
description: Synthetic data only
base: none
confinement: strict
grade: stable
YAML
snap pack toy
timeout 40 snap install --dangerous /tmp/a5os-toy_1_all.snap
mkdir -p /var/snap/a5os-toy/common
echo test > /var/snap/a5os-toy/common/preserve
snap save --abs-time a5os-toy
echo current > /var/snap/a5os-toy/common/preserve
snap disable a5os-toy
snap list
snap saved --abs-time
/usr/bin/python3 -I /usr/share/a5os/snap_migration.py plan
/usr/bin/python3 -I /usr/share/a5os/snap_migration.py apply <<<'REMOVE SNAP'
/usr/bin/python3 -I /usr/share/a5os/snap_migration.py verify
test ! -e /usr/bin/snap
ls -l /var/backups/a5os-snap-*/
test -L /etc/apt/preferences.d/a5os-no-snap.pref
test ! -e /var/snap/a5os-toy/common/preserve
test ! -e /usr/lib/snapd/snapd
test "$(stat -c %a /var/backups/a5os-snap-*)" = 700
# Reinstall only in this throwaway guest to exercise the documented recovery path.
dpkg --install /srv/fixture/snapd.deb
timeout 30 snap wait system seed.loaded
snap ack /srv/fixture/snapd.assert
timeout 45 snap install /srv/fixture/snapd.snap
snap install --dangerous /tmp/a5os-toy_1_all.snap
for set in 1 2; do
    snap import-snapshot /var/backups/a5os-snap-*/"$set".tar
    number=$(snap saved --abs-time | awk '$2=="a5os-toy" {id=$1} END{print id}')
    snap restore "$number" a5os-toy
    expected=test
    if [[ $set = 2 ]]; then expected=current; fi
    grep -Fx "$expected" /var/snap/a5os-toy/common/preserve
done
echo A5OS_REAL_SNAP_OK
GUEST
tools/usr/bin/genisoimage -quiet -V cidata -J -R -o seed.iso seed
cp /usr/share/OVMF/OVMF_VARS_4M.fd vars.fd
# Restricted user networking provides DHCP for cloud-init without external access.
if ! timeout -k 3 240 qemu-system-x86_64 -machine q35,accel=kvm -cpu host -smp 2 -m 2200 \
    -no-reboot -display none -nic user,model=virtio-net-pci,restrict=on -serial stdio \
    -drive if=pflash,format=raw,unit=0,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
    -drive if=pflash,format=raw,unit=1,file=vars.fd \
    -drive if=virtio,format=qcow2,snapshot=on,file="$image" \
    -drive if=virtio,format=raw,readonly=on,file=seed.iso >guest.log 2>&1 ||
    ! grep -q A5OS_REAL_SNAP_OK guest.log; then
    sed -n '/MIGRATION-BEGIN/,/GUEST-END/p' guest.log
    exit 1
fi
echo 'Verified snapd removal and recovery of both prior and current data in a disposable VM.'
