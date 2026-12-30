#!/usr/bin/env bash
# Install, update and break the NVIDIA driver in a disposable Debian root
# without a network. Run as root in a container that has the kernel, headers,
# dracut, dkms and apt-utils, with a fixture card mounted at /sys/bus/pci/devices.
# Usage: tests/nvidia-install.sh NVIDIA_PACKAGES A5OS_NVIDIA_DEB
set -euo pipefail
[[ -f /run/.containerenv && $EUID == 0 && $# == 2 ]] || { echo 'Run in a disposable container.' >&2; exit 2; }
packages=$(realpath "$1") ours=$(realpath "$2")
cd "$(dirname "$0")/.."
desktop=$PWD/packages/a5os-desktop
export DEBIAN_FRONTEND=noninteractive
fail() { echo "FAIL: $*" >&2; exit 1; }
kernel=$(basename /lib/modules/*)
driver=$(dpkg-deb --field "$ours" Version)
driver=${driver%%-*}
work=$(mktemp -d)
chmod 755 "$work"  # APT reads the packages as its own user.
mkdir "$work/repo"
cp "$packages"/*.deb "$ours" "$work/repo/"

# Stand in for the desktop package, which owns the helpers and both hooks.
stub=$work/a5os-desktop
mkdir -p "$stub"/{DEBIAN,usr/share/a5os,usr/lib/a5os}
cp -R "$desktop/etc" "$stub/"
cp "$desktop"/usr/share/a5os/{nvidia.py,nvidia-gpus} "$stub/usr/share/a5os/"
install -m755 "$desktop/usr/lib/a5os/nvidia-module" "$stub/usr/lib/a5os/"
printf '%s\n' 'Package: a5os-desktop' 'Version: 1' 'Architecture: all' \
    'Maintainer: A5OS <maintainers@a5os.invalid>' 'Description: Test stand-in' >"$stub/DEBIAN/control"
dpkg-deb --build "$stub" "$work/repo/" >/dev/null
index() { (cd "$work/repo" && apt-ftparchive packages . >Packages); apt-get -qq update; }
rm -f /etc/apt/sources.list.d/*
echo "deb [trusted=yes] file:$work/repo ./" >/etc/apt/sources.list.d/test.list
index
apt-get -qq --no-install-recommends install a5os-desktop >/dev/null

# The card decides, before any package is installed.
mapfile -t choice < <(/usr/bin/python3 -I /usr/share/a5os/nvidia.py plan)
[[ ${choice[*]} == a5os-nvidia ]] || fail "The fixture card selected '${choice[*]}'"

started=$SECONDS
apt-get --no-install-recommends --yes install "${choice[@]}" nvidia-driver-cuda nvidia-settings 2>&1 | while IFS= read -r line; do echo "$SECONDS $line"; done >"$work/install.log" || { tail -30 "$work/install.log"; fail install; }
echo "Installed in $((SECONDS - started)) seconds without a network."
if [[ -n ${TIMES-} ]]; then awk '{t=$1; if (NR>1 && t-last>2) print t-last "s before: " $0; last=t}' "$work/install.log"; fi
grep -Fq "Using the A5OS module of NVIDIA $driver for Linux $kernel." /var/lib/dkms/nvidia/"$driver"/"$kernel"/x86_64/log/make.log ||
    fail 'DKMS compiled the module instead of using the prebuilt one'
modules=/lib/modules/$kernel/updates/dkms
working() {
    local name
    for name in nvidia nvidia-modeset nvidia-drm nvidia-uvm nvidia-peermem; do
        [[ $(modinfo -k "$kernel" -F version "$name") == "$1" ]] || return 1
        [[ $(modinfo -k "$kernel" -F signer "$name") == 'DKMS module signing key' ]] || return 1
    done
}
working "$driver" || fail 'The signed modules are missing'
# The test machine has no GPU. Check the real tool payloads and shared libraries.
for tool in nvidia-smi nvidia-settings; do
    [[ -x /usr/bin/$tool ]] || fail "$tool is missing"
    libraries=$(ldd "/usr/bin/$tool")
    [[ $libraries != *'not found'* ]] || fail "$tool is missing a shared library"
done
[[ $(nvidia-settings --version) == *"$driver"* ]] || fail 'NVIDIA Settings has the wrong version'
grep -Fxq 'Exec=/usr/bin/nvidia-settings' /usr/share/applications/nvidia-settings.desktop ||
    fail 'NVIDIA Settings has no application launcher'
[[ -s /var/lib/dkms/mok.pub ]] || fail 'There is no key for Secure Boot'
[[ ! -e /var/lib/a5os/nvidia/$driver/$kernel ]] || [[ -s /var/lib/a5os/nvidia/$driver/$kernel/kernel ]]
while read -r sum _ _ _ url; do
    echo "$sum  $packages/${url##*/}" | sha256sum --quiet --check || fail "${url##*/} was modified"
done < <(grep '^[0-9a-f]' "$desktop/../nvidia/files")
grep -q 'permitted by this' /usr/share/doc/nvidia-driver/copyright || fail 'The license agreement is missing'
modprobe -S "$kernel" --show-config | grep -Fx 'blacklist nouveau' >/dev/null || fail 'nouveau is not held back'
# The container shares the host kernel. A dry run skips an already loaded module.
[[ $(modprobe -S "$kernel" --show-depends nouveau) == *nouveau.ko* ]] || fail 'The fallback cannot load nouveau'
apt-get check >/dev/null

# The splash and the passphrase need the driver early on this boot display.
cp "$desktop/usr/lib/dracut/dracut.conf.d/90-a5os-nvidia.conf" /usr/lib/dracut/dracut.conf.d/
mkdir "$work/bin"
ln -s /bin/false "$work/bin/systemd-detect-virt"  # Act as the installed computer.
PATH=$work/bin:$PATH dracut --quiet --force "$work/initrd" "$kernel" 2>"$work/dracut.log" || { cat "$work/dracut.log"; fail dracut; }
lsinitrd "$work/initrd" >"$work/files"
for file in nvidia-drm.ko nvidia-modeset.ko nvidia.ko "$driver/gsp_ga10x.bin" modprobe.d/nvidia.conf; do
    grep -F "$file" "$work/files" >/dev/null || fail "The initrd lacks $file"
done
echo "The initrd is $(($(stat -c %s "$work/initrd") / 1048576)) MiB with the driver."

# Another build of the same kernel must never receive the prebuilt module.
cd "$(mktemp -d)"
mkdir kernel-open
prebuilt=/usr/lib/a5os/nvidia/modules/$driver/$kernel/kernel
mv /var/lib/a5os/nvidia /var/lib/a5os/nvidia.off 2>/dev/null || true
cp "$prebuilt" "$work/kernel"
echo "$kernel 0-other" >"$prebuilt"
[[ $(/usr/lib/a5os/nvidia-module make "$driver" "$kernel" echo compiled) == compiled ]] || fail 'Used a module for another kernel build'
cp "$work/kernel" "$prebuilt"
/usr/lib/a5os/nvidia-module make "$driver" "$kernel" false | grep '^Using' >/dev/null || fail 'Refused the matching module'

# A driver update that does not build must leave the working one untouched.
before=$(sha256sum "$modules"/* | sha256sum)
dpkg-deb --raw-extract "$packages/nvidia-kernel-open-dkms_${driver}-1_amd64.deb" "$work/next"
sed -i "s/$driver/999.1.1/g" "$work/next/DEBIAN/"{control,postinst,prerm} "$work/next/usr/src/nvidia-$driver/dkms.conf"
sed -i 's/^Depends: .*/Depends: dkms/' "$work/next/DEBIAN/control"
mv "$work/next/usr/src/nvidia-$driver" "$work/next/usr/src/nvidia-999.1.1"
# shellcheck disable=SC2016
echo '$(error simulated incompatible kernel)' >"$work/next/usr/src/nvidia-999.1.1/Makefile"
dpkg-deb --build "$work/next" "$work/nvidia-kernel-open-dkms_999.1.1-1_amd64.deb" >/dev/null
if /usr/lib/a5os/nvidia-module trial <<<"$work/nvidia-kernel-open-dkms_999.1.1-1_amd64.deb" 2>"$work/trial.log"; then
    fail 'The trial accepted a driver that does not build'
fi
grep -q 'your current driver keeps working' "$work/trial.log"
# The same through APT, which removes nothing when the trial fails.
if apt-get --yes --allow-downgrades install "$work/nvidia-kernel-open-dkms_999.1.1-1_amd64.deb" nvidia-driver- a5os-nvidia- >"$work/apt.log" 2>&1; then
    fail 'APT installed a driver that does not build'
fi
grep -q 'does not build for Linux' "$work/apt.log" || { tail -20 "$work/apt.log"; fail 'APT did not run the trial'; }
[[ $(sha256sum "$modules"/* | sha256sum) == "$before" ]] || fail 'The working driver changed'
working "$driver" || fail 'The working driver is damaged'
[[ -z $(dpkg --audit) ]] || fail 'dpkg is in a partial state'
[[ $(dpkg-query -W -f='${db:Status-Status}' a5os-nvidia) == installed ]] || fail 'The driver package was removed'
echo "NVIDIA $driver installation, module match and failed update checks passed."
