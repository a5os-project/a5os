#!/usr/bin/env bash
# Exercise how the live system finds its medium, with recorded fake tools.
# Nothing is mounted. The full ISO tests cover the real thing.
set -euo pipefail
cd "$(dirname "$(realpath "$0")")"/..
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
mkdir "$tmp"/{bin,run,conf,class,dev}
sed -e "s|/conf/|$tmp/conf/|g; s|/run/|$tmp/run/|g; s|/proc/cmdline|$tmp/cmdline|g; s|/proc/meminfo|$tmp/meminfo|g" \
    -e "s|/dev/console|$tmp/console|g; s|/sys/class/block|$tmp/class|g; s|\"/dev/\${a5os_path|\"$tmp/dev/\${a5os_path|g" \
    -e 's/\[ -b /[ -e /g' image/live/9995-a5os.sh >"$tmp/live.sh"
medium=2031-01-01-00-00-00-00
echo $medium >"$tmp/conf/a5os-medium"
printf x | sha256sum | cut -d' ' -f1 >"$tmp/conf/a5os-console.sha256"
for dev in sda sda1 vda2 vda3; do touch "$tmp/class/$dev" "$tmp/dev/$dev"; done
cat >"$tmp/bin/blkid" <<'TOOL'
#!/bin/sh
for last; do :; done
case "$*" in
    *UUID*sda1) echo "${ISO_ID:-none}" ;; *TYPE*sda1) echo iso9660 ;;
    *UUID*vda2) echo host-uuid ;; *TYPE*vda2) echo "${HOST_TYPE:-ext4}" ;;
    *UUID*vda3) echo other-uuid ;; *TYPE*vda3) echo ext4 ;;
    *UUID*.iso) echo "${FILE_ID:-2031-01-01-00-00-00-00}" ;;
    *) exit 2 ;;
esac
TOOL
cat >"$tmp/bin/mount" <<'TOOL'
#!/bin/sh
echo "mount $*" >>"$LOG"
case "$*" in
    *a5os-host) mkdir -p "$HOST/boot"; [ -n "${NO_FILE:-}" ] || printf x >"$HOST/boot/a5os.iso" ;;
    *sda1*) mkdir -p "$MEDIUM/.disk" "$MEDIUM/live"; echo A5OS >"$MEDIUM/.disk/a5os-installer"; printf x >"$MEDIUM/live/filesystem.squashfs" ;;
esac
TOOL
# shellcheck disable=SC2016 # Expanded by the generated umount stub.
printf '#!/bin/sh\necho "umount $*" >>"$LOG"\n' >"$tmp/bin/umount"
# shellcheck disable=SC2016 # Expanded by the generated losetup stub.
printf '#!/bin/sh\necho "losetup $*" >>"$LOG"; echo /dev/loop7\n' >"$tmp/bin/losetup"
printf '#!/bin/sh\n' >"$tmp/bin/modprobe"
chmod +x "$tmp"/bin/*

# find ARGUMENTS: run the search once. Results in $found, $log and $reason.
find_medium() {
    rm -rf "${tmp:?}"/run/* "$tmp/medium"
    : >"$tmp/log"
    echo "boot=live quiet $*" >"$tmp/cmdline"
    printf '%s\n' 'MemTotal:        4012345 kB' "MemAvailable:    ${MEMORY:-9000000} kB" >"$tmp/meminfo"
    found=$(HOST=$tmp/run/a5os-host MEDIUM=$tmp/medium LOG=$tmp/log PATH=$tmp/bin:$PATH mountpoint=$tmp/medium \
        sh -c ". '$tmp/live.sh'; find_livefs 0" || true)
    log=$(sed "s|$tmp||g" "$tmp/log")
    reason=$(cat "$tmp/run/a5os-problem" 2>/dev/null || true)
}
expect() { [[ $2 == "$3" ]] || { printf '%s\nExpected: %s\nFound:    %s\n' "$1" "$3" "$2" >&2; exit 1; }; }

ISO_ID=$medium find_medium
expect 'A stick is used' "$found" "$tmp/medium"
expect 'Only the medium is mounted' "$log" 'mount -t iso9660 -o ro,noatime,nosuid,nodev /dev/sda1 /medium'
ISO_ID=2031-01-01-00-00-00-99 find_medium
expect 'Another version is refused' "$found" ''
expect 'Without mounting anything' "$log" ''

find_medium a5os.file=host-uuid:/boot/a5os.iso
expect 'A file on the disk is used' "$found" "$tmp/medium"
expect 'The disk is released before setup starts' "$log" 'mount -t ext4 -o ro,noload,nosuid,nodev,noexec /dev/vda2 /run/a5os-host
mount -t tmpfs -o mode=700,size=1024k tmpfs /run/a5os-ram
umount /run/a5os-host
losetup --find --show --read-only /run/a5os-ram/a5os.iso
mount -t iso9660 -o ro,noatime,nosuid,nodev /dev/loop7 /medium'
expect 'No problem is reported' "$reason" ''

find_medium a5os.file=missing:/boot/a5os.iso
expect 'A disk that is not there yet is tried again' "$found" ''
for case in 'host-uuid:/boot/../a5os.iso|Invalid path' 'host-uuid:a5os.iso|Expected a5os.file'; do
    find_medium "a5os.file=${case%%|*}"
    expect "Nothing is mounted for ${case%%|*}" "$log" ''
    [[ -n $found && $reason == "${case#*|}"* ]] || expect 'Reason' "$reason" "${case#*|}"
done
stops() {
    find_medium a5os.file=host-uuid:/boot/a5os.iso
    [[ $reason == *"$1"* ]] || expect 'Reason' "$reason" "$1"
    if [[ $log == *a5os-host* ]]; then [[ $log == *'umount /run/a5os-host'* ]] || expect 'Released' "$log" umount; fi
    [[ $log != *losetup* ]] || expect 'Stopped before the medium' "$log" ''
}
FILE_ID=other stops 'another version'
NO_FILE=1 stops 'There is no /boot/a5os.iso'
MEMORY=1000000 stops 'of free memory'
HOST_TYPE=btrfs stops 'ext4'

# The advice has to fit the reason. Only a damaged medium needs a new download.
# shellcheck disable=SC2016 # The stub needs its own parent PID.
printf '#!/bin/sh\nkill "$PPID"\n' >"$tmp/bin/poweroff"
chmod +x "$tmp/bin/poweroff"
message() {
    PATH=$tmp/bin:$PATH sh -c ". '$tmp/live.sh'; tailpid=; panic 'The installation medium is damaged.'" 6>&1 7>&2 </dev/null || true
}
MEMORY=1000000 find_medium a5os.file=host-uuid:/boot/a5os.iso
text=$(message)
[[ $text == *'needs 2 GB of free memory'*'has 4 GB, and 0 GB of it is free'*'USB stick'* && $text == *'still starts as before'* && $text != *SHA-256* ]] || expect 'Advice' "$text" 'about memory'
rm "$tmp/run/a5os-problem"
text=$(message)
[[ $text == *damaged* && $text == *SHA-256* ]] || expect 'Advice' "$text" 'about the download'

# The menu entry must not be able to carry anything else into GRUB.
# shellcheck disable=SC2016 # A literal dollar sign must be rejected.
for bad in "x' /a.iso" 'abc relative.iso' 'abc /a;b.iso' 'abc /a$b.iso'; do
    read -r uuid file <<<"$bad"
    if image/disk-entry "$uuid" "$file" >/dev/null 2>&1; then echo "Accepted $bad" >&2; exit 1; fi
done
# Both ways of starting use the same options, apart from the file.
entry=$(image/disk-entry abc-1 /boot/a5os.iso | sed -n 's/^ *linux [^ ]* //p' | sed 's| a5os.file=[^ ]*||')
media=$(sed -n 's|^ *linux /live/vmlinuz ||p' release.py)
expect 'Startup options' "$entry" "$media"
echo 'The live system mounts only its own medium, or releases the disk that held it.'
