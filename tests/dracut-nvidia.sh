#!/usr/bin/env bash
# Evaluate the shipped dracut configuration against an isolated sysfs tree.
set -euo pipefail
cd "$(dirname "$0")/.."
conf=packages/a5os-desktop/usr/lib/dracut/dracut.conf.d/90-a5os-nvidia.conf
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
sed "s|/sys/|$tmp/sys/|g" "$conf" > "$tmp/config"
card=$tmp/sys/bus/pci/devices/0000:01:00.0
secure=$tmp/sys/firmware/efi/efivars
mkdir -p "$card" "$tmp/sys/bus/pci/devices/0000:00:02.0" "$secure"
echo 0x8086 >"$tmp/sys/bus/pci/devices/0000:00:02.0/vendor"
echo 1 >"$tmp/sys/bus/pci/devices/0000:00:02.0/boot_vga"

# Only read-only queries for the requested kernel are valid.
systemd-detect-virt() { [[ ${virtual:-} == "$1" ]]; }
modinfo() { [[ $1 == -k && $2 == 7.3-test && $3 =~ ^nvidia(_modeset|_drm)?$ && $3 != "${missing:-}" ]]; }
modprobe() {
    [[ $* == '-S 7.3-test --show-config' ]] || exit 1
    printf '%s\n' 'blacklist nouveau' 'options nvidia NVreg_PreserveVideoMemoryAllocations=1' "${settings:-}"
    return "${failed:-0}"
}
mokutil() { echo "mok.pub is ${key:-not enrolled}"; }
check() (
    local label=$1 expected=$2
    shift 2
    # Used by the sourced dracut configuration.
    # shellcheck disable=SC2034
    local kernel=7.3-test force_drivers=' nvme '
    for setting in "$@"; do local "${setting?}"; done
    # shellcheck disable=SC1091
    source "$tmp/config"
    # Sourcing a second time must preserve existing entries without duplication.
    # shellcheck disable=SC1091
    source "$tmp/config"
    [[ $force_drivers == "$expected" ]] || {
        printf 'FAIL %s: got <%s>, expected <%s>\n' "$label" "$force_drivers" "$expected" >&2
        exit 1
    }
    ! declare -F _a5os_nvidia_boot_display >/dev/null
)
skip() { check "$1" ' nvme ' "${@:2}"; }
skip non-nvidia
echo 0x10de >"$card/vendor"
skip no-display
echo 0 >"$card/boot_vga"
skip secondary
echo 1 >"$card/boot_vga"
check primary ' nvme  nvidia_drm '
ln -s ../../drivers/vfio-pci "$card/driver"
skip passthrough
ln -sfn ../../drivers/nouveau "$card/driver"  # The live image runs nouveau.
check live-installer ' nvme  nvidia_drm ' virtual=-rq
for name in nvidia nvidia_modeset nvidia_drm; do skip "missing-$name" "missing=$name"; done
for name in nvidia nvidia-drm; do skip "blacklist-$name" "settings=blacklist $name"; done
skip disabled 'settings=options nvidia_drm fbdev=1 modeset=0'
skip override 'settings=install nvidia_drm /bin/false'
skip unreadable-config failed=1
skip excluded omit_drivers=nvidia_drm
skip already-requested force_drivers_l=nvidia-drm
skip no-kernel kernel=
skip container virtual=-cq
skip alternate-root dracutsysrootdir=/target
skip generic hostonly_l=no
skip crash add_confdir=/usr/lib/dracut/dracut.conf.d/kdump-tools
variable=$secure/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c
printf '\6\0\0\0\0' >"$variable"
check secure-boot-off ' nvme  nvidia_drm '
printf '\6\0\0\0\1' >"$variable"
skip secure-boot-unconfirmed
check secure-boot-confirmed ' nvme  nvidia_drm ' 'key=already enrolled'
echo 'Early NVIDIA display driver checks passed.'
