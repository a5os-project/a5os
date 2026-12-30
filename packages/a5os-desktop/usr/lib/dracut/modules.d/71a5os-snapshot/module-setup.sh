#!/bin/bash
# Go back to a snapshot before the system starts. Only the boot menu asks for that,
# with a5os.snapshot= on the kernel command line.
check() {
    require_binaries btrfs a5os-snapshot || return 1
    # An image for any computer always has it. Others only need it with this layout.
    [[ $hostonly ]] || return 0
    [[ $(findmnt -nro FSTYPE,FSROOT / 2>/dev/null) == 'btrfs /@' ]] && return 0
    return 255
}

depends() {
    echo btrfs systemd
}

installkernel() {
    # An encrypted computer keeps its kernels on a separate ext4 filesystem.
    hostonly='' instmods btrfs ext4
}

install() {
    inst_multiple a5os-snapshot btrfs cp systemctl
    # shellcheck disable=SC2154
    inst_simple "$moddir/a5os-snapshot-restore.service" "$systemdsystemunitdir/a5os-snapshot-restore.service"
    # shellcheck disable=SC2154
    $SYSTEMCTL -q --root "$initdir" add-wants initrd.target a5os-snapshot-restore.service
}
