#!/usr/bin/env bash
# Boot the installed packages in a virtual machine with real systemd, logind
# and D-Bus. Start the desktop with the command that A5OS sign-in uses, then
# boot once more after removing a5os-desktop. Needs KVM and rootless Podman.
# Usage: tests/session-vm.sh [DIST] [SCREENSHOT_DIRECTORY]
set -euo pipefail
cd "$(dirname "$0")/.."
dist=$(realpath "${1:-dist}")
shots=${2-}
[[ -r /dev/kvm && -w /dev/kvm ]] || { echo 'This test needs access to /dev/kvm.' >&2; exit 1; }
base=$(tests/debian/target "$dist")
work=$(mktemp -d "${A5OS_TEST_VM:-${TMPDIR:-/tmp}}/a5os-vm.XXXXXX")
guest=a5os-vm-$$
cleanup() {
    podman rm --force "$guest" >/dev/null 2>&1 || true
    rm -rf -- "$work"
}
trap cleanup EXIT
podman run --name "$guest" --network=none --memory=6g --volume "$dist:/dist:ro" \
    --volume "$PWD/tests/debian:/tests:ro" "$base" bash /tests/guest-setup
boot() { # NAME
    podman unshare bash -euc '
        root=$(podman mount "$1")
        rm -f "$2/disk.raw"
        truncate -s 16G "$2/disk.raw"
        mke2fs -q -t ext4 -E lazy_itable_init=1 -d "$root" "$2/disk.raw"
        cp -L "$root"/boot/vmlinuz-* "$2/vmlinuz"
        cp -L "$root"/boot/initrd.img-* "$2/initrd"
        podman unmount "$1" >/dev/null' _ "$guest" "$work"
    # One virtual machine at a time, at most four minutes.
    exec 9>"${A5OS_VM_LOCK:-$work/lock}"
    flock 9
    # shellcheck disable=SC2054
    local options=(-machine q35,accel=kvm -cpu host -smp 4 -m 4096 -nic none -no-reboot -display none
        -device virtio-vga -device virtio-rng-pci -drive "if=virtio,format=raw,file=$work/disk.raw"
        -kernel "$work/vmlinuz" -initrd "$work/initrd" -serial "file:$work/console" -serial "file:$work/report"
        -append 'root=/dev/vda rw console=ttyS0 quiet splash systemd.show_status=no'
        -qmp "unix:$work/qmp,server=on,wait=off")
    timeout 240 qemu-system-x86_64 "${options[@]}" &
    local vm=$!
    while kill -0 "$vm" 2>/dev/null && ! grep -q 'READY FOR SCREENSHOT' "$work/report" 2>/dev/null; do sleep 1; done
    if [[ -n $shots ]]; then
        mkdir -p "$shots"
        /usr/bin/python3 -I tests/debian/screendump "$work/qmp" "$(realpath "$shots")/$1.png" || true
    fi
    wait "$vm" || true
    flock -u 9
    tr -d '\r' <"$work/report"
    if ! grep -q '^GUEST PASSED' "$work/report"; then
        tail -n 30 "$work/console" >&2
        echo "The $1 guest failed." >&2
        exit 1
    fi
    rm "$work/report" "$work/console"
}
boot desktop
podman commit --quiet "$guest" "localhost/$guest" >/dev/null
podman rm --force "$guest" >/dev/null
podman run --name "$guest" --network=none --memory=6g "localhost/$guest" bash -euc '
    echo removed > /etc/a5os-guest
    dpkg --remove a5os-desktop >/dev/null 2>&1'
podman rmi "localhost/$guest" >/dev/null 2>&1 || true
boot removed
echo 'The desktop session and the boot after removal passed.'
