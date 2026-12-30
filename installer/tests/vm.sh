#!/usr/bin/env bash
# Exercise real partitioning, image deployment and signed GRUB using only
# disposable guest disks. A small fixture stands in for the desktop payload.
# The console, kernel, loaders and account tools come from the Debian roots
# of a finished image build, never from this workstation.
set -euo pipefail
umask 022
usage() {
    echo "Usage: $0 [--packed] [--encrypted | --no-discard] IMAGE_BUILD_OUTPUT" >&2
    echo "       $0 --benchmark|--benchmark-typed SQUASHFS IMAGE_BUILD_OUTPUT" >&2
    exit 2
}
# Benchmark a trusted, complete candidate in the same isolated guest.
# The ordinary smoke test has no timing threshold and boots its GRUB fixture.
candidate=
encrypted=false
packed=false
discard=on
# Without --packed the desktop is unpacked file by file. With it setup restores
# a filesystem image, as it does from a real medium.
if [[ ${1:-} == --packed ]]; then packed=true; shift; fi
case ${1:-} in
    --encrypted) encrypted=true; shift ;;
    --no-discard) encrypted=true; discard=off; shift ;;
    --benchmark|--benchmark-typed)
        ! $packed || usage
        export A5OS_VM_MODE=$1
        candidate=$(realpath -e "${2:?}")
        test -f "$candidate" && test -f "$candidate.sha256"
        shift 2
        ;;
esac
(( $# == 1 )) || usage
build=$(realpath -e "$1")
for path in roots/console roots/desktop boot/vmlinuz target/release/{a5os-installer,examples/pack}; do
    test -e "$build/$path" || { echo "Run installer/image/build first. Missing $path" >&2; exit 1; }
done
cd "$(dirname "$(realpath "$0")")"/..
# Avoid a tmpfs target on hosts with a memory-backed /tmp.
tmp=$(mktemp -d "${TMPDIR:-/var/tmp}/a5os-vm.XXXXXXXX")
trap 'podman unshare rm -rf -- "$tmp"' EXIT
if [[ $(stat -f -c %T "$tmp") == tmpfs ]]; then
    echo 'Set TMPDIR to a disk-backed directory.' >&2
    exit 1
fi
builder=$(image/build --image-name)
mounts=(-v "$build:/work:ro" -v "$PWD/..:/source:ro" -v "$tmp:/out")
if [[ -n $candidate ]]; then
    mounts+=(-v "$candidate:/candidate/desktop:ro" -v "$candidate.sha256:/candidate/checksum:ro")
fi
podman run --rm --network=none --memory=4g --security-opt=label=disable "${mounts[@]}" \
    --env ENCRYPTED="$encrypted" --env PACKED="$packed" --env CANDIDATE="$candidate" \
    --env SOURCE_DATE_EPOCH="$(sed -n 's/^SOURCE_DATE_EPOCH=//p' image/inputs.env)" \
    "$builder" bash /source/installer/tests/vm-fixture.sh
if [[ -n $candidate ]]; then
    export A5OS_TEST_BUDGET=10
    cache=none
    cpu=4
    mem=4096
else
    unset A5OS_TEST_BUDGET A5OS_VM_MODE A5OS_VM_DISCARD A5OS_VM_USED
    if $encrypted; then export A5OS_VM_MODE=--encrypted A5OS_VM_DISCARD=$discard; fi
    cache=writeback
    cpu=2
    mem=2048
fi
# Machines that run one VM at a time can name a lock. Assembly is over here.
if [[ -n ${A5OS_VM_LOCK:-} ]]; then
    exec 9<"$A5OS_VM_LOCK"
    flock 9
fi
cp /usr/share/OVMF/OVMF_VARS_4M.fd "$tmp/vars.fd"
# Large enough for the last copy of the Btrfs superblock, 256 GiB in.
size=40
if $packed; then size=300; fi
truncate -s "${size}G" "$tmp/disk"
truncate -s 40G "$tmp/other"
export A5OS_VM_SIZE=$size
if $packed; then
    # The new root starts behind the EFI partition, and behind /boot as well on
    # an encrypted disk. Encryption then discards or hides the old copies.
    index=0
    for mib in 0 64 262144; do
        dd if="$tmp/older-superblocks" of="$tmp/disk" bs=4096 skip="$((index++))" count=1 \
            seek="$(((1025 + mib) * 256 + (mib ? 0 : 16)))" conv=notrunc status=none
    done
fi
if $encrypted; then
    # Leftovers from an earlier system, where the fixture writes nothing. The
    # first two sit in the new EFI partition and /boot, outside encryption.
    for mib in 700 2600 5120 12288 21504 38912; do
        head -c 1M < <(yes A5OS-OLD-PLAINTEXT-FILE) |
            dd of="$tmp/disk" bs=1M seek="$mib" conv=notrunc iflag=fullblock status=none
    done
fi
if $packed || $encrypted; then
    export A5OS_VM_USED=true
    # An old filesystem signature must not confuse the discard step.
    mkfs.ext4 -q -F -E nodiscard,lazy_itable_init=1,lazy_journal_init=1 "$tmp/disk" 100M
fi
# shellcheck disable=SC2054
vm=(qemu-system-x86_64 -machine q35,accel=kvm -cpu host -smp "$cpu" -m "$mem" -no-reboot -display none -nic none -serial stdio
    -drive if=pflash,format=raw,unit=0,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd
    -drive if=pflash,format=raw,unit=1,file="$tmp/vars.fd"
    -drive "if=none,id=os,cache=$cache,discard=unmap,format=raw,file=$tmp/disk"
    -device "virtio-blk-pci,drive=os,serial=TEST-0001,discard=$discard")
RECOVERY="$tmp/recovery" python3 - "${vm[@]}" -kernel "$tmp/vmlinuz" -initrd "$tmp/initrd" \
    -append 'console=ttyS0 quiet panic=-1 boot=live nopersistence a5os.install=1 systemd.unit=a5os-installer.target' \
    -drive if=virtio,readonly=on,format=raw,file="$tmp/bad.iso" \
    -drive if=virtio,readonly=on,format=raw,file="$tmp/live.iso" \
    -drive if=none,id=other,format=raw,file="$tmp/other" -device virtio-blk-pci,drive=other,serial=TEST-0002 <<'PY'
import os
import pexpect
import re
import sys
import time
import tty
with pexpect.spawn(sys.argv[1], sys.argv[2:], timeout=180, encoding='utf8', codec_errors='replace') as guest:
    tty.setraw(guest.child_fd)
    durations = []
    try:
        guest.expect('Install A5OS')
        guest.send('\r\x03')
        guest.expect('A5OS_CANCEL_OK')
        def prepare(typed=False):
            guest.expect('Install A5OS')
            opened = time.monotonic()
            guest.expect('Disk 1 of 2')
            guest.expect('(no partitions or files on this disk|It holds the file system ext4)')
            disks = re.findall(r'(/dev/vd[a-z]).*?Serial ending in EST-000([12])', guest.before, re.S)
            sizes = [f"{os.environ['A5OS_VM_SIZE']}.0 GiB", '40.0 GiB']
            assert all(guest.before.count(size) == sizes.count(size) for size in sizes)
            assert len(disks) == 2, guest.before[-1200:]
            if disks[0][1] == '2':
                guest.send('\x1b[B')
            target = next(path for path, number in disks if number == '1')
            encrypt = os.environ.get('A5OS_VM_MODE') == '--encrypted'
            vault = ' \rvault-fixture-pass\rvault-fixture-pass\r'
            if os.environ.get('A5OS_VM_USED'):
                # This disk has an old filesystem. Enter alone only goes back.
                for _ in range(3):
                    guest.send('\r')
                    guest.expect('Keep everything and go back')
                    guest.send('\r')
                    guest.expect('see why A5OS cannot')
                guest.send('\r')
                guest.expect('Keep everything and go back')
                guest.send('\x1b[B\r')
                guest.expect('type the word ERASE')
                guest.send('erase')
            keys = '\r\r\rmira\rtinykey\rtinykey\r'
            if encrypt:
                guest.send('\r\r' + vault)
                # Note the recovery key, then type the part that setup asks for.
                guest.expect(r'\x1b\[[0-9;]*m([a-z]{4}(?:-[a-z]{4}){7})\x1b')
                key = guest.match[1]
                guest.send('\r')
                guest.expect(r'm([*_]{4}(?:-[*_]{4}){7})\x1b')
                gap = guest.match[1].index('_')
                guest.send(key[gap:gap + 9] + '\r')
                with open(os.environ['RECOVERY'], 'w') as paper:
                    paper.write(key)
                keys = 'mira\rtinykey\rtinykey\r'
            if typed:
                # Model manual entry at four keys/s. No wait for verification.
                guest.delaybeforesend = 0.25
                for key in keys:
                    guest.send(key)
            else:
                guest.send(keys)
            if encrypt:
                guest.expect('Whole disk  /  Encrypted')
            guest.expect(f'Erase {target} and install A5OS')
            return opened
        # A corrupt image should fail while idle, before asking for a login.
        guest.expect('Media check failed')
        guest.expect('Desktop image checksum does not match')
        guest.expect('A5OS_CORRUPTION_OK')
        opened = prepare(typed=os.environ.get('A5OS_VM_MODE') == '--benchmark-typed')
        if 'A5OS_TEST_BUDGET' not in os.environ:
            guest.send('4')
            guest.expect('Off')
        guest.delaybeforesend = None
        start = time.monotonic()
        guest.send('\x1b[21~')
        guest.expect('Installing A5OS')
        guest.expect('Copy the desktop')
        # On this fixed-size console the wizard repaints each completed
        # row once. Time the visible transitions without instrumenting the
        # release binary or writing any profile data into the guest.
        previous = start
        for phase in ('Verify', 'Partition', 'Copy', 'Configure', 'Bootloader', 'Account'):
            guest.expect_exact('✓')
            now = time.monotonic()
            durations.append(f'{phase} {now - previous:.3f}')
            previous = now
        # The result must remain on the main console after the TUI exits.
        guest.expect_exact('\x1b[?1049l')
        if os.environ.get('A5OS_VM_DISCARD') == 'off':
            # Say so on screen, and wait until someone has read it.
            guest.expect('Old files may still be readable')
            guest.send('\r')
        guest.expect('Installation complete')
        finish = time.monotonic()
        guest.expect('Remove the installer after shutdown')
        elapsed = finish - start
        durations.append(f'Sync and unmount {finish - previous:.3f}')
        print('Seconds after confirmation by stage. ' + ', '.join(durations))
        print(f'Setup took {start - opened:.3f} s. F10 through sync and unmount took {elapsed:.3f} s. '
              f'Total {elapsed + start - opened:.3f} s.', flush=True)
        if os.environ.get('A5OS_VM_MODE') == '--encrypted':
            guest.expect('A5OS_NEEDS_RECOVERY')
            with open(os.environ['RECOVERY']) as paper:
                guest.send(paper.read() + '\n')
        guest.expect('A5OS_GUEST_OK')
        guest.expect(pexpect.EOF)
        if 'A5OS_TEST_BUDGET' in os.environ and elapsed >= int(os.environ['A5OS_TEST_BUDGET']):
            sys.exit('Installation exceeded the 10-second budget.')
    except (pexpect.TIMEOUT, pexpect.EOF):
        if durations:
            print('Finished before the guest stopped answering: ' + ', '.join(durations), file=sys.stderr)
        sys.exit(guest.before[-2400:])
PY
[[ $(stat -c %b "$tmp/other") == 0 ]]
if [[ -n "$candidate" ]]; then
    echo 'Candidate deployed. First boot and desktop login require separate checks.'
    exit 0
fi
# Detach both media and the second disk, use fresh Microsoft-enrolled
# firmware, and require GRUB to report that lockdown is active.
cp /usr/share/OVMF/OVMF_VARS_4M.ms.fd "$tmp/secure.fd"
timeout 40 qemu-system-x86_64 -machine q35,accel=kvm,smm=on -cpu host -m 2048 -no-reboot \
    -global driver=cfi.pflash01,property=secure,value=on -display none -nic none -serial stdio \
    -drive if=pflash,format=raw,unit=0,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.ms.fd \
    -drive if=pflash,format=raw,unit=1,file="$tmp/secure.fd" \
    -drive if=virtio,format=raw,file="$tmp/disk" >"$tmp/boot.log" || { tail -c 1000 "$tmp/boot.log"; exit 1; }
grep -q A5OS_GRUB_OK "$tmp/boot.log"
grep -q LOCKDOWN-y "$tmp/boot.log"
if $encrypted; then
    # Read everything that was ever written and skip the holes, which hold only
    # zeros. Keep enough overlap between two blocks for every marker.
    old=$(python3 -I - "$tmp/disk" "$tmp/recovery" <<'SCAN'
import errno
import os
import sys

with open(sys.argv[2], 'rb') as paper:
    recovery = paper.read()
secrets = (b'vault-fixture', b'\nmira:', recovery[:19], recovery[20:])
marker = b'A5OS-OLD-PLAINTEXT-FILE'
overlap = max(map(len, (*secrets, marker))) - 1
found, end, scanned = False, 0, 0
with open(sys.argv[1], 'rb', buffering=0) as disk:
    while True:
        try:
            start = os.lseek(disk.fileno(), end, os.SEEK_DATA)
        except OSError as error:
            if error.errno != errno.ENXIO:
                raise
            break
        end = os.lseek(disk.fileno(), start, os.SEEK_HOLE)
        disk.seek(start)
        tail = b'\n'
        while start < end:
            block = disk.read(min(4 * 1024 * 1024, end - start))
            start += len(block)
            scanned += len(block)
            data = tail + block
            if any(secret in data for secret in secrets):
                sys.exit('Plaintext on the encrypted disk')
            found = found or marker in data
            tail = data[-overlap:]
if scanned < 16 * 1024 * 1024:
    sys.exit('The disk image does not hold an installation')
print('present' if found else 'gone')
SCAN
    )
    if [[ $discard == on ]]; then
        [[ $old == gone ]] || { echo 'Files from the earlier system survived encryption' >&2; exit 1; }
        echo 'Verified that encryption discards the files of an earlier system.'
    else
        # Proves that the check above can fail, and that setup still completes.
        [[ $old == present ]] || { echo 'Expected old data on a disk without discard' >&2; exit 1; }
        echo 'Verified setup on a disk without discard support. Its old data remains, as documented.'
    fi
    echo 'Verified an encrypted root, wrong passphrase rejection and a separate /boot.'
    echo 'Verified that the passphrase and the recovery key each open the disk and leave no trace.'
    # A packed desktop is copied before the first unmount, which takes this look.
    if $packed; then when='setup ended'; else when='the desktop was copied'; fi
    echo "Verified that no text with the recovery key was in memory before $when."
fi
echo 'Verified cancellation, corrupt media rejection, two-disk UEFI deployment and Secure Boot to GRUB.'
