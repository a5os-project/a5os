#!/usr/bin/env bash
# Evaluate the shipped dracut configuration against an isolated sysfs tree.
set -euo pipefail
cd "$(dirname "$0")/.."
conf=packages/a5os-desktop/usr/lib/dracut/dracut.conf.d/90-a5os-nvidia.conf
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
sed "s|/sys/|$tmp/sys/|g" "$conf" > "$tmp/config"
kms=$tmp/sys/module/nvidia_drm/parameters
card=$tmp/sys/bus/pci/drivers/nvidia/0000:01:00.0
mkdir -p "$kms" "$card"

# Only read-only queries for the requested kernel are valid.
systemd-detect-virt() { [[ ${virtual:-} == "$1" ]]; }
modinfo() { [[ $1 == -k && $2 == 7.3-test && $3 != "${missing:-}" ]]; }
modprobe() {
    [[ $* == '-S 7.3-test --show-config' ]] || exit 1
    printf '%s\n' "${settings:-options nvidia_drm modeset=1}"
}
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
echo Y > "$kms/modeset"
skip unbound
echo 0 > "$card/boot_vga"
skip secondary
echo 1 > "$card/boot_vga"
check primary ' nvme  nvidia_drm '
for name in nvidia nvidia_modeset nvidia_drm; do skip "missing-$name" "missing=$name"; done
skip blacklist 'settings=blacklist nvidia'
skip disabled 'settings=options nvidia-drm modeset=0'
skip override 'settings=install nvidia_drm /bin/false'
skip excluded omit_drivers=nvidia_drm
skip already-requested force_drivers_l=nvidia-drm
skip no-kernel kernel=
skip chroot virtual=-rq
skip container virtual=-cq
skip alternate-root dracutsysrootdir=/target
skip generic hostonly_l=no
skip crash add_confdir=/usr/lib/dracut/dracut.conf.d/kdump-tools
echo N > "$kms/modeset"
skip kms-disabled
echo 'Early NVIDIA display driver checks passed.'
