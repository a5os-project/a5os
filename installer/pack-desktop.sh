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
    # The same generic image starts the Btrfs root.
    grep -q "/btrfs\.ko" /tmp/initramfs
    test -x /usr/bin/btrfs
    # A missing one would become a subvolume that snapshots leave out.
    systemd-tmpfiles --cat-config | awk "\$1 ~ /^[vqQ]/ { print \$2 }" >/tmp/directories
    printf "%s\n" /var/lib/machines /var/lib/portables >>/tmp/directories
    while read -r path; do test -d "$path"; done </tmp/directories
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
# Always use the pinned builder's filesystem tools, so that the result does
# not depend on the workstation.
image=${A5OS_PACK_TOOLS:-$("$here/image/build" --image-name)}
if [[ -z ${SOURCE_DATE_EPOCH:-} ]]; then
    SOURCE_DATE_EPOCH=$(sed -n 's/^SOURCE_DATE_EPOCH=//p' "$here/image/inputs.env")
fi
export SOURCE_DATE_EPOCH
tools=(podman run --rm --network=none --memory=7g --security-opt=label=disable --env SOURCE_DATE_EPOCH)
pack=$target/release/examples/pack
if [[ -n ${A5OS_PACK_TOOLS:-} ]]; then
    packer=("${tools[@]}" -v "$out:$out" -v "$target:$target:ro" -w "$out" "$image" "$pack")
else
    packer=("$pack")
    cargo build --target-dir "$target" --manifest-path "$here/Cargo.toml" --locked --release --example pack
fi
test -x "$pack"

# Bind mounts split the prepared root into the subvolumes without a copy. An
# empty directory with the same owner and mode covers each part that moves out
# of @. Only root may look into snapshots, which keep old files and modes.
layout=(-v "$root:/layout/@:ro" -v "$out/places/@snapshots:/layout/@snapshots:ro")
mkdir -p places/@snapshots
for part in @home:home @log:var/log @flatpak:var/lib/flatpak; do
    name=${part%%:*} path=$root/${part#*:}
    podman unshare test -d "$path"
    mkdir "places/$name"
    for copy in chown chmod touch; do podman unshare "$copy" --reference="$path" "places/$name"; done
    layout+=(-v "$path:/layout/$name:ro" -v "$out/places/$name:/layout/@/${part#*:}:ro")
done
"${tools[@]}" --env A5OS_PACK_LEVEL "${layout[@]}" -v "$here/image:/image:ro" -v "$out:$out" -w "$out" "$image" \
    /image/filesystem /layout root.btrfs
podman unshare rm -r places
size=$(($(stat -c %s root.btrfs) >> 20))
# A 32 GiB disk with encryption leaves about 26 GiB for the desktop.
(( size < 24576 )) || { echo "The desktop needs $size MiB. Raise the minimum disk size first." >&2; exit 1; }
# GRUB has to find the kernel and the initramfs inside @. Read them back with
# its own code, together with the files that the console gets a copy of.
mapfile -t files < <(cut -d' ' -f3 "$root/usr/share/a5os/generic-initramfs.sha256")
files+=(etc/passwd etc/group usr/share/a5os/generic-initramfs.sha256)
# shellcheck disable=SC2016 # The container's shell expands these.
"${tools[@]}" -v "$out:$out:ro" -v "$root:/desktop:ro" -w "$out" "$image" bash -euo pipefail -c '
    for file in "$@"; do
        grub-fstest "$PWD/root.btrfs" cat "(loop0)/@/$file" | cmp - "/desktop/$file"
    done' _ "${files[@]}"
for file in "${files[@]: -3}"; do cp "$root/$file" "desktop/$file"; done
"${packer[@]}" root.btrfs a5os.btrfs.zst
zstd -dc a5os.btrfs.zst | cmp root.btrfs -
rm root.btrfs
python3 -I "$here/image/digests.py" a5os.btrfs.zst desktop
