#!/usr/bin/env bash
# Only exercise the package checks. A Snap marker stops the packer before Podman.
set -euo pipefail
cd "$(dirname "$(realpath "$0")")"/..
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
root=$tmp/desktop
mkdir -p "$root"/{var/lib/dpkg,usr/share/a5os,usr/bin}
touch "$root/usr/bin/snap"
status=$root/var/lib/dpkg/status

record() {
    printf 'Package: %s\nStatus: %s\nArchitecture: all\nVersion: 1\nMaintainer: Test <test@example.invalid>\nDescription: fixture\n\n' "$1" "$2"
}
expect_rejection() {
    if ./pack-desktop.sh "$root" "$tmp/packed" 2>"$tmp/error"; then exit 1; fi
    grep -Fq "$1" "$tmp/error" || { cat "$tmp/error" >&2; exit 1; }
}

record ubuntu-session 'install ok installed' >"$status"
expect_rejection 'requires a configured a5os-session'
record a5os-session 'install ok unpacked' >"$status"
expect_rejection 'requires a configured a5os-session'
for old in ubuntu-session gnome-shell-ubuntu-extensions yaru-theme-icon snapd initramfs-tools; do
    for state in 'install ok installed' 'deinstall ok config-files'; do
        record a5os-session 'install ok installed' >"$status"
        record "$old" "$state" >>"$status"
        expect_rejection 'Remove these packages before packing'
    done
done
record a5os-session 'install ok installed' >"$status"
expect_rejection 'Unexpected desktop file: usr/bin/snap'
rm "$root/usr/bin/snap"
rm -rf "$tmp/packed"
mkdir "$root/usr/share/ubuntu"
expect_rejection 'Unexpected desktop file: usr/share/ubuntu'
echo 'Desktop packer requires A5OS Session and rejects Ubuntu packages, Ubuntu files and initramfs-tools.'
