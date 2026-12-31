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
| `@` | `/` | Yes, with all files in `/srv`, `/opt`, `/root` and `/var` |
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

- **An update waits at most 30 seconds.** The hook starts another process for the work and ends it when the time is over or APT is gone. If something fails, APT prints one line and continues.
- After an interrupted installation there is none. The snapshot from before it is the useful one.
- It runs after the trial build of an NVIDIA driver, so a refused driver takes none.
- `A5OS::Snapshots "false";` in a later APT configuration file turns them off. Without `a5os-desktop` there are none either, because nothing would offer them or clean up.

## How many are kept

| Limit | Value | Reason |
| --- | --- | --- |
| Number | The last 3, and the first of each of the last 4 days that had one | Installing ten small tools must not push out the state before the morning's update |
| Age | 30 days | Going back further would undo a month of security fixes |
| Free space | A tenth of the disk, between 3 and 20 GiB, plus four times the size of the new packages | Btrfs gets slow and can fail when it is nearly full |
| Separate `/boot` | Two and a half times its largest file | Room for the next kernel and its initramfs |

The oldest go first. If less than 2 GiB would remain, the update runs without a snapshot.
The daily check prunes too, because a disk also fills up without updates.

**These are never deleted automatically:** the newest one, those that a person made or marked
with `keep`, and every system that someone left by going back. The last can hold the only copy
of a file in `/srv`. When the disk is short, `list` and the daily check say how much they take.
Unless it is a single small one, a notification says so too, and again only after there was room.

**Their kernels must not fill a separate `/boot`,** because Debian's kernel package fails without
room. One kernel with its initramfs takes about 240 MB of the 2 GiB. When too little is left and
the others are gone, the kernels of kept systems move to `/.snapshots/NUMBER/boot` on the
encrypted disk, the oldest first. Such a system leaves the boot menu and stays in `list`.
`a5os-snapshot restore` brings its kernels back first, or says what to delete.

- This happens before APT continues, in the daily check and after going back. It never concerns the newest automatic snapshot or one that a plan or an unfinished return needs.
- The program copies, syncs and only then removes. The folder gets its name when it is complete, and that name alone decides where the kernels are.

The hook only counts. Age waits for the daily check, needs a clock that `systemd-timesyncd`
has set, and takes one snapshot a day at most. A clock that jumps by years costs no more
than that.

## Going back

The boot menu and `a5os-snapshot restore` start the same entry, with the kernel and
initramfs that belong to the snapshot. A [dracut module](../packages/a5os-desktop/usr/lib/dracut/modules.d/71a5os-snapshot/module-setup.sh)
does the work before the system is mounted.

1. Make a writable copy of the snapshot and put today's accounts into it.
2. Write `pending.cfg`, a boot menu that repeats this entry.
3. Exchange the copy and `@` with one `renameat2` call. Btrfs does that in one transaction.
4. Give a separate `/boot` the kernels that fit, and remove `pending.cfg`.
5. Move nested subvolumes such as `/var/lib/machines`, as far as possible.

**A power cut at any moment leaves a system that starts.** Before step 3 it is the old
one. After it, `pending.cfg` starts the matching kernel and continues. GRUB shows that menu
instead of the usual one, because other entries may not fit until step 4 is done.

**Only step 4 has to succeed.** A subvolume that cannot move stays in the system that was left,
for example when the snapshot has a folder with files in its place. `list` and the
notification name it. A read-only one becomes writable for the moment of the move.

- **A plan is not a promise.** `a5os-snapshot restore` writes `pending.cfg` too, and removes it when the restart is refused. It refuses while APT works. Deleting the snapshot drops the plan. If someone picks the present system in the boot menu, `a5os-snapshot.service` drops it before sign-in.
- **The startup image has to know how.** A snapshot is only taken with a kernel whose image has the dracut module. The package builds older images again once, and missing ones. If the boot menu asked for a snapshot and nothing happened, the same service says so.
- **Numbers in `GRUB_DEFAULT` keep their meaning.** `45_a5os-snapshots` comes after all other entries.
- After `systemctl kexec` nothing goes back, although the kernel command line repeats the wish.

`@snapshots`, or `/boot/a5os-snapshots` on an encrypted computer, holds the menus. An
older `grub.cfg` therefore still shows the current list. The loader on the EFI partition
is never replaced, because Secure Boot may have revoked an older one.

### Accounts

`/etc` is part of the snapshot, but **going back never brings back an old login password, a
removed person or a lost group**. [`accounts.rs`](../desktop/snapshot/src/accounts.rs) combines
both systems.

| From today | From the snapshot |
| --- | --- |
| People, their passwords, groups and subordinate IDs | Services with their user and group numbers |
| The root password, fingerprints, all SSH keys outside `/home` | The groups of services |
| Saved networks, paired Bluetooth devices, account pictures | Everything else in `/etc`, also sudo rules and SSH server settings |

- **Each line counts by itself.** A damaged line concerns one name. Only if today's files do not say what someone's password is does the old one count again, and a notification names that person.
- **A service that was removed since the snapshot returns locked**, without a password and without SSH keys.
- **A number that now belongs to someone's own group** does not put them into the old group with that number. Their group gets a new one.
- A shell that does not exist in the restored system becomes `/bin/bash`, and returns with a system that has it.
- Passwords that a service keeps itself, such as Samba or a database, go back with its files in `/var`.

### Afterwards

- Automatic installation pauses for seven days. The same update would otherwise return the same night. Checks and notifications continue. The days count from the first check that works, because APT refuses sources when the clock is wrong and the initramfs only knows the firmware clock. `updates.py status` prints `paused` with the last day.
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
Debian's signed GRUB with Secure Boot, with and without encryption. `loops` and `moves` stop the
program at each of its system calls, and `power` cuts the power while a slow disk goes
back. `make sources` has to run first. `tests/snapshot/desktop.py`
repeats the main path on an A5OS that its installer put on a virtual disk.
