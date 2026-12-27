#!/usr/bin/env bash
# Run the unchanged parent suite on a fresh machine, even from an A5OS host.
# Requires a committed source snapshot. No host filesystems or ports are shared.
set -euo pipefail
umask 077
cd "$(dirname "$(realpath "$0")")"/../..
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
git archive --format=tar HEAD >"$tmp/source.tar"
cd "$tmp"
image=ubuntu-26.10-server-cloudimg-amd64.img
base=https://cloud-images.ubuntu.com/releases/stonking/release
for name in SHA256SUMS SHA256SUMS.gpg; do
    curl -fsSL --retry 3 "$base/$name" -o "$name"
done
gpgv --keyring /usr/share/keyrings/ubuntu-cloudimage-keyring.gpg SHA256SUMS.gpg SHA256SUMS
curl -fsSL --retry 3 "$base/$image" -o "$image"
awk -v img="*$image" '$2 == img' SHA256SUMS | sha256sum --check
qemu-img create -f qcow2 -F qcow2 -b "$tmp/$image" suite.qcow2 48G
apt-get download mtools
dpkg-deb -x mtools_*.deb tools
cat >meta-data <<'META'
instance-id: a5os-clean-suite
local-hostname: a5os-clean-suite
META
cat >user-data <<'CLOUD'
#cloud-config
users:
  - name: mira
    shell: /bin/bash
    lock_passwd: true
ssh_pwauth: false
write_files:
  - path: /opt/clean-suite
    permissions: '0755'
    content: |
      #!/bin/bash
      set -euo pipefail
      exec >/var/tmp/build.log 2>&1
      finish() {
          rc=$?
          if (( rc == 0 )); then
              echo A5OS_PARENT_SUITE_OK >/dev/ttyS0
          else
              tail -80 /var/tmp/build.log >/dev/ttyS0
              echo A5OS_PARENT_SUITE_FAILED >/dev/ttyS0
          fi
          systemctl poweroff --no-block
      }
      trap finish EXIT
      export DEBIAN_FRONTEND=noninteractive NEEDRESTART_MODE=l
      mkdir -p /home/mira/source
      cd /home/mira/source
      tar xf /dev/vdc
      chown -R mira:mira /home/mira/source
      apt-get -o Acquire::Retries=3 update
      tools=$(sed -n '/^ python3-apt,/,/^ podman,/p' packages/a5os-desktop/control.in |
          sed 's/a5os-session-base (= @VERSION@),//' | tr ',' ' ')
      test -n "$tools"
      apt-get --no-install-recommends -o Acquire::Retries=3 -y install ubuntu-desktop \
          libgtk-4-dev libadwaita-1-dev libpam0g-dev libegl-dev libgl-dev libarchive-dev libgnome-desktop-4-dev gvfs-backends \
          desktop-file-utils dpkg-dev dbus-x11 gnupg gpg-agent libglib2.0-bin x11-utils \
          gjs tesseract-ocr-eng $tools
      # The parent Podman transaction is offline and installs recommended helpers.
      apt-get -o Acquire::Retries=3 -y install gvfs-fuse xdg-utils libssl3t64
      loginctl enable-linger mira
      uid=$(id -u mira)
      systemctl start "user@$uid.service"
      runuser -u mira -- env XDG_RUNTIME_DIR="/run/user/$uid" \
          DBUS_SESSION_BUS_ADDRESS="unix:path=/run/user/$uid/bus" CARGO_BUILD_JOBS=4 \
          bash tests/check.sh
runcmd:
  - [systemd-run, --unit=clean-build, /opt/clean-suite]
CLOUD
truncate -s 4M seed.raw
tools/usr/bin/mformat -i seed.raw -v cidata ::
tools/usr/bin/mcopy -i seed.raw meta-data user-data ::
timeout 60m qemu-system-x86_64 -machine pc,accel=kvm -cpu host -smp 6 -m 10000 \
    -display none -nic user,model=virtio-net-pci -device virtio-rng-pci -no-reboot \
    -drive file=suite.qcow2,if=virtio,format=qcow2,discard=unmap \
    -drive file=seed.raw,if=virtio,format=raw,readonly=on \
    -drive file=source.tar,if=virtio,format=raw,readonly=on -serial file:console
if ! grep -aq 'A5OS_PARENT_SUITE_OK' console; then
    tail -90 console
    exit 1
fi
echo 'Clean Ubuntu Desktop parent checks passed.'
