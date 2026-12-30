#!/usr/bin/env bash
# Build the packed desktop and the checksums destined for the console root.
# Only write regular files in a new private directory. No mounts on the host.
set -euo pipefail
umask 077
if (( $# < 2 || $# > 3 || EUID == 0 )); then
    echo 'Usage as a regular user: pack-desktop.sh PREPARED_ROOT NEW_OUTPUT_DIRECTORY [CARGO_TARGET_DIRECTORY]' >&2
    exit 2
fi
root=$(realpath -e "$1")
out=$(realpath -m "$2")
here=$(dirname "$(realpath "$0")")
target=$(realpath -m "${3:-$here/target}")
test "$root" != /
test -d "$root/var/lib/dpkg"
test -d "$root/usr/share/a5os"
[[ $out != "$root"/* ]]
# Check the target database before running any of its tools.
packages=$(dpkg-query --admindir="$root/var/lib/dpkg" -W -f='${db:Status-Status} ${Package}\n')
if ! grep -Fxq 'installed a5os-session' <<<"$packages"; then
    echo 'The desktop image requires a configured a5os-session.' >&2
    exit 1
fi
# The image builder checks all packages and files. Repeat the essentials here
# for a root that was prepared in another way.
if grep -v '^not-installed ' <<<"$packages" |
    grep -E ' (ubuntu-.*|gnome-shell-ubuntu-extensions|yaru-.*|snapd|initramfs-tools|cryptsetup-initramfs|live-boot)$' >&2; then
    echo 'Remove these packages before packing the desktop.' >&2
    exit 1
fi
mkdir "$out"
while IFS= read -r path; do
    if [[ -e $root/$path || -L $root/$path ]]; then
        echo "Unexpected desktop file: $path" >&2
        exit 1
    fi
done < "$here/foreign-paths"

# Exercise the exact offline defaults on an ephemeral overlay. The image
# must already be prepared.
podman run --rm --network=none --no-hosts --no-hostname --http-proxy=false \
    --security-opt=mask=/sys/firmware/efi --rootfs "$root:O" /bin/bash -euc '
    test -e /run/.containerenv
    test ! -s /etc/machine-id
    test ! -e /etc/brlapi.key
    test ! -L /etc/brlapi.key
    test ! -e /var/lib/systemd/random-seed
    test ! -e /var/lib/systemd/credential.secret
    test ! -e /etc/hostname
    test ! -e /boot/grub/grub.cfg
    test ! -e /usr/lib/a5os-installer
    test ! -e /usr/sbin/policy-rc.d
    test -e /usr/share/a5os/welcome/welcome.py
    # The first line is the channel. Security fixes have to be automatic.
    updates=$(/usr/share/a5os/updates.py status)
    test "$(head -n1 <<<"$updates")" = stable
    grep -Fxq "security automatic" <<<"$updates"
    test -e /usr/lib/systemd/user/gnome-session.target.wants/a5os-welcome.service
    test -z "$(ls -A /home)"
    test -z "$(ls -A /etc/ssl/private)"
    test -z "$(ls -A /etc/NetworkManager/system-connections)"
    test -z "$(find /etc/ssh -name "ssh_host_*" -print -quit)"
    awk -F: "\$3 >= 1000 && \$3 <= 60000 { exit 1 }" /etc/passwd
    passwd -S root | grep -q "^root L "
    test -s /usr/lib/shim/shimx64.efi.signed
    test -s /usr/lib/grub/x86_64-efi-signed/grubx64.efi.signed
    test -x /usr/bin/grub-script-check
    test -z "$(dpkg --audit)"
    locale -a | grep -Fxq en_US.utf8
    cd /
    sha256sum --strict -c usr/share/a5os/generic-initramfs.sha256
    # An encrypted installation reuses this image and its unlock prompt.
    test -x /usr/sbin/cryptsetup
    lsinitrd boot/initrd.img-*-amd64 >/tmp/initramfs
    grep -q "/systemd-cryptsetup-generator$" /tmp/initramfs
    grep -q "/dm-crypt\.ko" /tmp/initramfs
    before=$(sha256sum /var/lib/dpkg/status)
    grep -q forky-security /etc/apt/sources.list.d/debian.sources
    test ! -e /etc/apt/apt.conf.d/99mmdebstrap
    /usr/bin/python3 -I /usr/share/a5os/browser.py verify
    # The source of Flathub apps and runtimes is incomplete. Ship none.
    test -z "$(flatpak list --system --all --columns=ref)"
    /usr/bin/python3 -I /usr/share/a5os/check-harbor.py
    /usr/bin/python3 -I /usr/share/a5os/check-apps.py
    /usr/bin/python3 -I /usr/share/a5os/dock.py verify
    /usr/bin/python3 -I /usr/share/a5os/identity.py verify
    /usr/lib/a5os-greeter/select --verify
    apt-get check
    test "$before" = "$(sha256sum /var/lib/dpkg/status)"
'
cd "$out"
mkdir -p desktop/etc desktop/usr/share/a5os
# Use the pinned builder's filesystem tools when it provides them, so that
# the result does not depend on the workstation.
pack=$target/release/examples/pack
if [[ -n ${A5OS_PACK_TOOLS:-} ]]; then
    tools=(podman run --rm --network=none --memory=7g --security-opt=label=disable -v "$out:$out" -v "$root:$root:ro"
           -v "$target:$target:ro" -w "$out" --env SOURCE_DATE_EPOCH "$A5OS_PACK_TOOLS")
    make_fs=("${tools[@]}")
else
    tools=()
    make_fs=(podman unshare)
    cargo build --target-dir "$target" --manifest-path "$here/Cargo.toml" --locked --release --example pack
fi
test -x "$pack"
# Keep just enough spare space for the prepared tree and ext4 metadata.
# resize2fs expands this to the actual partition before the first mount.
# The packer works in whole blocks of 2 MiB.
used=$(podman unshare du -s --block-size=1M "$root" | cut -f1)
size=$(((used + used / 16 + 768 + 1) / 2 * 2))
# A 32 GiB disk with encryption leaves about 26 GiB for the desktop.
(( size < 24576 )) || { echo "The desktop needs $size MiB. Raise the minimum disk size first." >&2; exit 1; }
truncate -s "${size}M" root.ext4
"${make_fs[@]}" mkfs.ext4 -q -F -b 4096 -O metadata_csum_seed -d "$root" root.ext4
"${tools[@]}" e2fsck -fn root.ext4
for file in etc/passwd etc/group usr/share/a5os/generic-initramfs.sha256; do
    "${tools[@]}" debugfs -R "cat /$file" root.ext4 >"desktop/$file"
    cmp "$root/$file" "desktop/$file"
done
"${tools[@]}" "$pack" root.ext4 a5os.ext4.zst
zstd -dc a5os.ext4.zst | cmp root.ext4 -
rm root.ext4
python3 -I - <<'PY'
import hashlib
from pathlib import Path

digest = hashlib.sha256()
with open('a5os.ext4.zst', 'rb') as src, open('desktop/blocks.sha256', 'xb') as hashes:
    while data := src.read(8 * 1024 * 1024):
        digest.update(data)
        hashes.write(hashlib.sha256(data).digest())
for path in ('desktop/sha256', 'a5os.ext4.zst.sha256'):
    Path(path).write_text(digest.hexdigest() + '\n')
PY
