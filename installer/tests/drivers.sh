#!/usr/bin/env bash
# Install the NVIDIA driver from a finished image build into a disposable copy
# of its desktop, without a network, as the installer does for a computer with
# a supported card. Then take it back, as the installer does after a failure.
# Usage: drivers.sh IMAGE_BUILD_OUTPUT
set -euo pipefail
here=$(dirname "$(realpath "$0")")
if [[ ${1:-} != --inside ]]; then
    build=$(realpath -e "${1:?Usage: drivers.sh IMAGE_BUILD_OUTPUT}")
    exec podman run --rm --init --network=none --memory=4g --cap-add=SYS_ADMIN --security-opt=seccomp=unconfined \
        --security-opt=unmask=ALL --security-opt=label=disable --security-opt=apparmor=unconfined \
        -v "$build/roots/desktop:/target:O" -v "$build/drivers:/drivers:ro" -v "$build/drivers.sha256:/drivers.sha256:ro" \
        -v "$here/..:/installer:ro" "$("$here/../image/build" --image-name)" bash /installer/tests/drivers.sh --inside
fi
fail() { echo "FAIL: $*" >&2; exit 1; }
run() { chroot /target "$@"; }
(cd /drivers && sha256sum --strict --quiet --check /drivers.sha256)
[[ $(find /drivers -type f | wc -l) == $(wc -l </drivers.sha256) ]] || fail 'Unlisted files in the repository'
mount -t proc proc /target/proc
mount --rbind /sys /target/sys
mount --rbind /dev /target/dev
mount -t tmpfs tmpfs /target/run
card() {
    umount /target/sys/bus/pci/devices 2>/dev/null || true
    rm -rf /tmp/pci
    mkdir -p /tmp/pci/0000:01:00.0
    echo 0x10de >/tmp/pci/0000:01:00.0/vendor
    echo 0x030000 >/tmp/pci/0000:01:00.0/class
    echo "$1" >/tmp/pci/0000:01:00.0/device
    mount --bind /tmp/pci /target/sys/bus/pci/devices
}
plan() { run /usr/bin/python3 -I /usr/share/a5os/nvidia.py plan 2>/tmp/reason; }
packages() { run dpkg-query -W -f '${Package}\n' | sort; }
packages >/tmp/before

# An old card stays on nouveau and is told why. An RTX 4070 gets the driver.
card 0x1b80
status=0; answer=$(plan) || status=$?
[[ -z $answer && $status == 3 && -s /tmp/reason ]] || fail "Unsupported card: '$answer' $status"
card 0x2786
[[ $(plan) == a5os-nvidia ]] || fail 'The supported card was not recognised'

mkdir -p /target/run/a5os-drivers /target/run/a5os-drivers-lists/partial
mount --bind /drivers /target/run/a5os-drivers
echo 'deb [trusted=yes] file:/run/a5os-drivers ./' >/target/run/a5os-drivers.list
options=(-oDir::Etc::sourcelist=/run/a5os-drivers.list -oDir::Etc::sourceparts=/dev/null
         -oDir::State::lists=/run/a5os-drivers-lists -oAPT::Sandbox::User=root -oDpkg::Options::=--force-unsafe-io)
export DEBIAN_FRONTEND=noninteractive
conf=/target/etc/initramfs-tools/update-initramfs.conf
mkdir -p "$(dirname "$conf")"
echo update_initramfs=no >"$conf"
start=$SECONDS
install=("${options[@]}" --yes --no-remove --no-install-recommends install)
{ run apt-get "${options[@]}" update && run apt-get "${install[@]}" linux-headers-amd64 dkms &&
    run apt-get "${install[@]}" a5os-nvidia nvidia-driver-cuda nvidia-settings
} >/tmp/install 2>&1 || { tail -40 /tmp/install; fail 'offline installation'; }
echo "Installed offline in $((SECONDS - start)) s, $(packages | comm -13 /tmp/before - | wc -l) packages added."
run apt-get check >/dev/null
kernel=$(basename /target/usr/lib/modules/*-amd64)
driver=$(run dpkg-query -W -f '${Version}' nvidia-driver); driver=${driver%-*}
grep -rFq "Using the A5OS module of NVIDIA $driver for Linux $kernel." /target/var/lib/dkms/nvidia/"$driver"/"$kernel" ||
    fail 'The module was compiled instead of using the tested one'
for module in nvidia nvidia-modeset nvidia-drm nvidia-uvm; do
    [[ $(run modinfo -k "$kernel" -F version "$module") == "$driver" ]] || fail "Missing module $module"
    [[ -n $(run modinfo -k "$kernel" -F signer "$module") ]] || fail "$module is not signed for Secure Boot"
done
[[ -s /target/var/lib/dkms/mok.pub ]] || fail 'No key for Secure Boot'

# What the licenses require has to be readable on the installed system.
license=/target/usr/share/doc/nvidia-driver/copyright
grep -qi 'license' "$license" && [[ $(wc -c <"$license") -gt 5000 ]] || fail 'The NVIDIA license agreement is missing'
source=/target/usr/src/nvidia-$driver
[[ -s $source/kernel-open/Makefile && $(find "$source" -name '*.c' | wc -l) -gt 500 ]] || fail 'The kernel module source is missing'
grep -q 'Source:.*nvidia-kernel-open-dkms' /target/usr/share/doc/a5os-nvidia/copyright || fail 'The source notice is missing'
[[ -s /target/usr/share/doc/nvidia-kernel-open-dkms/copyright ]] || fail 'The module license is missing'
echo "License agreement ($(wc -l <"$license") lines) and module source ($(find "$source" -name '*.c' | wc -l) C files) are on the system."

# After a failure the installer purges everything that this step added.
mapfile -t added < <(packages | comm -13 /tmp/before -)
run dpkg --purge --force-depends --force-unsafe-io "${added[@]}" >/tmp/purge 2>&1 || { tail -20 /tmp/purge; fail 'removal'; }
packages | cmp - /tmp/before || fail 'Packages remained after removal'
if run modprobe -S "$kernel" --show-config | grep -Fx 'blacklist nouveau'; then fail 'nouveau is still held back'; fi
run apt-get check >/dev/null
echo 'Offline driver installation, licenses, source and complete removal passed.'
