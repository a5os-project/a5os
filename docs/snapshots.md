# Snapshots and compressed swap

Before APT changes packages, A5OS takes a Btrfs snapshot of the system. If an update
breaks something, the computer can return to that state, from the boot menu too. The
[README](../README.md#go-back-to-the-system-before-an-update) explains how to use it.
This page is for maintainers.

`a5os-snapshot` is one Rust program in [`desktop/snapshot`](../desktop/snapshot). APT, a
terminal and the initramfs all start it. It needs no Python and no running service, so
it also works when an update broke those.

## Disk layout

The installer creates five subvolumes below the top level, which stays the default.

| Subvolume | Mounted at | Goes back |
| --- | --- | --- |
| `@` | `/` | Yes, with service data in `/var/lib` |
| `@home` | `/home` | No |
| `@log` | `/var/log` | No |
| `@flatpak` | `/var/lib/flatpak` | No |
| `@snapshots` | `/.snapshots`, root only | No |

Entries in `/etc/fstab` and `rootflags=subvol=@` name subvolumes, never their numbers.
Without this exact layout the program does nothing: on ext4, in containers, in a
chroot and in image builds.

## When a snapshot is taken

[`65a5os-snapshot`](../packages/a5os-desktop/etc/apt/apt.conf.d/65a5os-snapshot) hooks
into APT itself, so it covers `apt`, Settings through PackageKit, `unattended-upgrade`
and `updates.py`. One run of APT gets one snapshot, however often it starts dpkg. All
the small steps of one `unattended-upgrade` count as one run.

- **An update never waits for a snapshot.** If it fails or space is short, APT prints one line and continues.
- After an interrupted installation there is none. The snapshot from before it is the useful one.
- It runs after the trial build of an NVIDIA driver, so a refused driver takes none.
- `A5OS::Snapshots "false";` in a later APT configuration file turns them off.

## How many are kept

| Limit | Value | Reason |
| --- | --- | --- |
| Number | The last 3, and the first of each of the last 4 days that had one | Installing ten small tools must not push out the state before the morning's update |
| Age | 30 days | Going back further would undo a month of security fixes |
| Free space | A tenth of the disk, between 3 and 20 GiB, plus four times the size of the new packages | Btrfs gets slow and can fail when it is nearly full |
| Separate `/boot` | Two and a half times its largest file | Room for the next kernel and its initramfs |

The oldest go first. The newest one always stays, and so does each one that a person
made or marked with `keep`. If less than 2 GiB would remain, the update runs without a
snapshot. The daily check prunes too, because a disk also fills up without updates.

## Going back

The boot menu and `a5os-snapshot restore` start the same entry, with the kernel and
initramfs that belong to the snapshot. A [dracut module](../packages/a5os-desktop/usr/lib/dracut/modules.d/71a5os-snapshot/module-setup.sh)
does the work before the system is mounted.

1. Make a writable copy of the snapshot and put today's accounts into it.
2. Write `pending.cfg`, which makes the boot menu repeat this entry.
3. Exchange the copy and `@` with one `renameat2` call. Btrfs does that in one transaction.
4. Restore a separate `/boot`, and move nested subvolumes such as `/var/lib/machines`.
5. Remove `pending.cfg`.

**A power cut at any moment leaves a system that starts.** Before step 3 it is the old
one. After it, the entry from step 2 starts the matching kernel and does the rest. If
someone picks another entry, `a5os-snapshot.service` finishes or cancels before sign-in.
The system that was left becomes a snapshot, so going back can be undone.

`@snapshots`, or `/boot/a5os-snapshots` on an encrypted computer, holds the menu. An
older `grub.cfg` therefore still shows the current list. The loader on the EFI partition
is never replaced, because Secure Boot may have revoked an older one.

### Accounts

`/etc` is part of the snapshot, but **going back never brings back an old password, a
removed person or a lost group**. Rules in `/etc/sudoers.d` do go back, like all other
settings. [`accounts.rs`](../desktop/snapshot/src/accounts.rs) combines both systems.

| From today | From the snapshot |
| --- | --- |
| People, their passwords, groups and subordinate IDs | Services with their user and group numbers |
| The root password, fingerprints, root's SSH keys | The groups of services |
| Saved networks, paired Bluetooth devices, account pictures | Everything else in `/etc`, also sudo rules and SSH server settings |

A service that only the snapshot has returns without its password. If today's account
files are damaged, the snapshot's own are used and a notification says that its
passwords count again.

### Afterwards

- Automatic installation pauses for seven days. The same update would otherwise return the same night. Checks and notifications continue.
- `a5os-updates-resume.service` finds a clean dpkg, since no snapshot is taken of an interrupted one. After undoing, it completes what the power cut left.
- The NVIDIA module, its DKMS state and the choice of kernel in `nvidia-kernels` are all inside `@` and go back together.

## Security

`/.snapshots` belongs to root with mode 0700. It holds old password hashes and old
programs with their faults. The kernels and package counts on an encrypted computer's
`/boot` are readable without the passphrase, like the kernels there today.

Anyone who can use the boot menu can go back, as they can choose an older kernel. They
get no new way to sign in. On an encrypted computer they need the passphrase first.

## Compressed swap

Debian's `systemd-zram-generator` creates swap in memory with [our size](../packages/a5os-desktop/usr/share/a5os/zram.conf).
There is no swap file, swap partition or hibernation. The image includes the generator. An
older installation gets swap after `sudo apt install systemd-zram-generator` and a restart.

| Memory | Swap | Memory that it takes when full |
| --- | --- | --- |
| 4 GB | 4 GB | About 1.4 GB |
| 8 GB | 8 GB | About 2.7 GB |
| 16 GB | 8 GB | About 2.7 GB |
| 32 GB | 16 GB | About 5.4 GB |
| 64 GB | 32 GB | About 11 GB |

Small computers need it most, so they get the most for their size. `zstd` shrank a mix
of text, numbers and random bytes to 34%, and `lz4` to 43%. Reading a page back took 8 µs
instead of 4. This was one virtual machine with made-up program data, so expect other
numbers on real work.

The kernel keeps its own `vm.swappiness` and `vm.page-cluster`. With a disk as fast as a
SATA SSD, higher values made reading files no faster, and an idle program took
0.2 seconds longer to return.

Agents and containers may each move idle memory worth 15% of the computer's memory there.
systemd takes that share from the memory, not from the swap. At least a fifth of the
memory's size always stays free for the desktop.

`/etc/systemd/zram-generator.conf` is a link to that file unless it already exists.
Replace the link with your own file to change it, or with an empty one to turn it off.

## Existing installations

They keep ext4, which has no snapshots.

`a5os-desktop` only suggests `btrfs-progs`, because the automatic updater keeps back an
update that needs a new package. The image includes it. Without it, APT, the services
and the initramfs quietly do without snapshots, and `a5os-snapshot` names the package.

## Tests

```sh
tests/snapshot/run                  # everything, about 40 minutes
tests/snapshot/run back:encrypted   # one check with one layout
```

It needs KVM, QEMU, OVMF and rootless Podman. A small Debian guest starts through
Debian's signed GRUB with Secure Boot, with and without encryption. `loops` stops the
program at each of its system calls, and `power` cuts the power while a slow disk goes
back. `tests/snapshot/desktop.py` repeats the main path with an installed A5OS.
