# A5OS installer

A5OS boots to a five-step Rust console wizard. The live environment stays
offline and powers off when installation finishes. [One command](#build-the-image)
turns pinned Debian 14 (forky) packages and a directory of A5OS packages into
the live console, the desktop image and the installation media.

<p align="center">
  <a href="../artwork/previews/installer-disk.png"><img src="../artwork/previews/installer-disk.png" width="48%" alt="Disk selection with one fictional 512 GiB Preview SSD"></a>
  <a href="../artwork/previews/installer.png"><img src="../artwork/previews/installer.png" width="48%" alt="Region settings with US English, US keyboard and UTC selected"></a>
</p>

## Try the wizard safely

Run from this directory on Debian 14 or A5OS, in a terminal at least 60 × 18.
Use fictional details. Preview never scans physical disks, mounts media
or starts deployment.

```sh
agent-job cargo build --release --locked
./target/release/a5os-installer --preview
```

| Step | What to do |
| --- | --- |
| Disk | Choose with Up or Down and press Enter. Preview offers a fictional 512 GiB SSD. A disk with room beside another system then asks **Keep or erase?** See [use free space](#use-free-space). |
| Region | Press Enter for US English, US keyboard and UTC. Press **1** for language, **2** for keyboard or **3** for time zone. Type a name or code such as `Danish`, `dk` or `Copenhagen` and press Enter to choose a result. |
| Encrypt | Press Enter to continue without encryption. Press **Space** to turn it on, then enter a passphrase of at least 8 characters twice. Setup shows a [recovery key](#recovery-key). Write it down and type the two groups that setup asks for. See [disk encryption](#disk-encryption). |
| Account | Enter a login starting with a lowercase letter, then enter your password twice. The display name defaults to the login and the computer name to `a5os`. Use Tab to edit either. |
| Review | Check the device path, model, serial suffix and settings. Press **1**, **2** or **3** to return to Disk, Region or Account and **5** to change encryption. Press **4** to switch between daily Stable update checks and Off. Automatic installation starts off. F10 finishes the preview. On installation media **F10 erases the selected disk and installs A5OS**. Repeated Enter presses cannot start installation. |

<p align="center">
  <a href="../artwork/previews/installer-account.png"><img src="../artwork/previews/installer-account.png" width="48%" alt="Account page with a fictional name and empty password fields"></a>
  <a href="../artwork/previews/installer-review.png"><img src="../artwork/previews/installer-review.png" width="48%" alt="Review page with the fictional SSD and F10 to finish the preview"></a>
</p>

With the defaults, setup takes six Enter presses and F10. Setup starts on a US
keyboard and switches as soon as you choose another layout, so passwords match
the keys you use later. Layouts that cannot type every Latin letter and symbol,
such as Greek or Russian, stay on US keys. So does Burmese, which has Latin letters
behind AltGr where the startup prompt cannot reach them. The installed system then starts on
US and switches with Alt+Shift. Many layouts type `^`, `~` or a backtick with a
dead key followed by Space. Passwords and passphrases refuse those symbols on
such a layout, because the startup prompt and sign-in may combine them
differently. Fields accept up to 128 printable ASCII characters. After a refused
character a masked field clears itself and waits for Ctrl+U, so a secret is never
stored without a character that you typed. A password can be one character long. Both entries must match and contain a non-space character.
If they differ, repeat only the second entry or press Up to change the first.
Choose a strong, unique password for a real account.

Use Left, Right, Home, End and Delete to edit visible text. Backspace and
Ctrl+U work in masked fields too. Ctrl+U clears the field. Esc goes back.
Leaving Review to make changes clears both password entries, including
when you use a number key. Ctrl+C cancels before confirmation.

Setup asks for the full resolution of the screen and picks a font that takes the
same share of every display, from 800 × 600 to 8K. From 35 rows it shows the
A5OS logo, on smaller terminals a short mark. Below 60 × 18, setup pauses and
retains your answers until the terminal is enlarged. Ctrl+C still cancels. Once
disk writes start, resizing cannot interrupt installation.

When everything is written and unmounted, lightning engraves the logo in under
four seconds. The result is on screen from the start. Any key skips the rest.
Finish the preview with F10 to see it, in a terminal with at least 35 rows.

**Erase disk removes everything on the selected disk** and replaces all
partitions. [Use free space](#use-free-space) keeps it. Back up files first in
either case. The installer
excludes mounted disks, active swap, mapped volumes, USB, removable,
hot-pluggable and read-only devices. It requires an internal disk of at
least 32 GiB with a stable udev ID_SERIAL without wildcard characters.
Immediately before partitioning it rechecks the path, size, model, serial,
kernel disk sequence and active volumes. A change stops installation.

### Use free space

Install A5OS next to Ubuntu, Windows or another system on the same disk. Make
room first with that system's own tools. The installer never resizes anything.

It offers the choice for a GPT disk with a single unallocated region of at
least 64 GiB and one EFI partition with 200 MiB free. Otherwise setup says what
it found on the disk, what is in the way and what to do. It refuses to install
beside another system on a disk that already has `EFI/debian`.

### Erase a disk in use

Only an empty disk leads straight to the installation. It has no partitions and
no known signature, and setup reads nothing but zeros in samples from all over
it. For any other disk, **Keep everything** is
selected, and pressing Enter never leads to erasing. To erase it, choose that and
type the word `ERASE`. Going back to the disks takes the word back. F10 on Review
is still the last step. Right before the first write, setup looks again whether an
empty disk is still empty.

| | What happens |
| --- | --- |
| Kept | Every partition, its contents and its place in the table. All startup files and firmware entries |
| Created | One partition in the free region, or two with [disk encryption](#disk-encryption) |
| Shared | The EFI partition. Setup adds only the folder `EFI/debian` and never touches `EFI/BOOT` |
| Starts first | The system that does so now. Press **6** on Review to start A5OS first instead |

Review says **Nothing is erased** and **Install A5OS in the free space**. If it
mentions erasing, go back to Disk. F10 is still required.

Setup compares the whole partition table after adding its own entries. Before
each format it checks the device, start and size of the partition with the
kernel. It writes to the EFI partition only near the end and compares every
other file there. If something fails, it removes what it added. After a power
cut the other system still starts, but the unfinished partitions stay. Setup
recognizes them and says so. Remove them with the commands under
[Interrupted installation](../README.md#interrupted-installation). Until the
very last write, the file `EFI/debian/a5os-setup` marks an unfinished installation.

To start A5OS, open the PC's startup menu, often F12, and choose **A5OS**. If the
other system already uses that name, the new entry is called **A5OS 2**. Some
firmware refuses new entries. Setup then says so, and you can choose
`EFI/debian/shimx64.efi` on the disk by hand.

Package updates keep to the same rules. They never write `EFI/BOOT` and add no
firmware entry on such a computer.

### Start without a USB stick

A computer that runs Linux can start the installer from its own disk. The ISO is
copied to memory first, so the disk is free again before setup looks at it. You
need an ext4 filesystem, GRUB, **Secure Boot turned off** and 6 GB of free
memory, so a computer with at least 8 GB. With less, setup says so, changes
nothing and asks for a USB stick. Secure Boot rejects this path because the
other system's loader does not trust Debian's kernel. A USB stick works with
Secure Boot on.

On the system you have now, with this repository checked out:

```sh
sha256sum --check a5os-horizon-*-amd64.iso.sha256
sudo cp a5os-horizon-*-amd64.iso /boot/a5os.iso
installer/image/disk-entry "$(findmnt -no UUID -T /boot)" /boot/a5os.iso | sudo tee /boot/grub/custom.cfg
sudo grub-reboot 'Install A5OS'
sudo reboot
```

If `/boot` is a separate partition, pass `/a5os.iso` to `disk-entry` instead.
`grub-reboot` picks the entry for one start only, also when the menu is hidden.
After a cancelled or interrupted setup the old system starts again. An
[interrupted installation](../README.md#interrupted-installation) has to be
cleaned up before the next try. Restart
normally, because setup does not replay the journal of a disk that was cut off.
Afterwards delete `/boot/a5os.iso` and `/boot/grub/custom.cfg` from the old
system. The initramfs reads the filesystem with `ro,noload` and changes nothing
on it. Make the entry with the `disk-entry` of the same version as the ISO. A computer
that already runs A5OS from Btrfs needs a USB stick.

### Disk encryption

Recommended for laptops. The installer creates a LUKS2 container with
AES-256-XTS and Argon2id for the whole root filesystem. The computer asks for
the passphrase at startup, before sign-in, on the keyboard chosen in setup.
The kernel, initramfs and boot menu stay readable on a separate 2 GiB `/boot`.
Secure Boot checks the kernel but not the initramfs. Encryption protects a lost
or stolen computer, not one that someone tampers with and returns.

- The passphrase is separate from the account password. The [recovery
  key](#recovery-key) opens the disk if you forget it. **Without either one, your
  data is gone.**
- Someone who has the disk can try passphrases without limit. Setup refuses what
  is guessed first: common passwords, single words, names and dates, also with
  digits or symbols added, keyboard patterns, two common words, and your login,
  name and computer name. `Summer2026`, `password1!` and `correct horse` are
  refused. Three or more words with spaces normally pass, such as `my cat likes milk`. The estimate comes from
  [zxcvbn](https://github.com/shssoichiro/zxcvbn-rs), which knows English words
  and names. Of other languages setup recognizes only that something is a single
  word.
- Setup discards the whole disk before encrypting it, or only its own new
  partitions when it uses free space. Files from an earlier system normally
  disappear on an SSD. A hard disk **keeps its old data until something
  overwrites it**. Setup says so on the encryption page if it can tell, and
  waits for you to read it at the end if the attempt fails. Erase such a disk
  with the maker's tool first if it held anything private. A drive can also
  report success and keep old blocks internally.
- TRIM stays enabled so SSDs keep their speed. Someone holding the disk can see
  how much space is free, never what is stored.
- Suspending keeps the key in memory. Power off for full protection.
- Encryption cannot be added or removed without reinstalling.

### Recovery key

Setup makes a recovery key for every encrypted disk and shows it once, before
anything is written. Copy it to paper and keep it away from the computer. Setup
then hides it and asks for two of its eight groups. It never saves the key.
Going back makes a new key, and the earlier one opens nothing.

```text
abde-fghk-mnpr-stuz-abde-fghk-mnpr-stuz
```

At startup, type the key instead of the passphrase, with small letters and the
hyphens. It has 128 random bits and only 16 letters that are hard to confuse. They
sit on a key of their own in every keyboard layout that setup offers.
[`tests/layouts.py`](tests/layouts.py) checks this for the console and for the
startup prompt.

The passphrase and the recovery key have separate LUKS2 key slots, so changing one
keeps the other. On the installed system, find the partition first:

```sh
disk=$(sudo blkid -t TYPE=crypto_LUKS -o device); echo "$disk"
```

This should print exactly one partition. With several encrypted disks, set `disk`
to the right one yourself.

| To | Run |
| --- | --- |
| Change the passphrase | `sudo cryptsetup luksChangeKey "$disk"` |
| Set a new passphrase after you forgot it | `sudo systemd-cryptenroll --wipe-slot=password --password "$disk"`, and enter the recovery key when it asks for the current passphrase |
| Replace the recovery key | `sudo systemd-cryptenroll --wipe-slot=recovery --recovery-key "$disk"` |
| List both slots | `sudo systemd-cryptenroll "$disk"` |

The new recovery key from `systemd-cryptenroll` is longer, with 64 letters. Write it
down before you close the terminal. The old one stops working at once. Type the
new one at the next restart to be sure that your copy is right.

A change takes effect only in the disk's current header. Someone who copied the
start of the disk earlier can still use the old passphrase or key with that copy.

### File system

The system is on Btrfs, so that it can be restored to an earlier state. Every
installation has the same five subvolumes. They cannot be changed on an
installed computer, and tools for snapshots rely on the names.

| Subvolume | Mounted at | In a snapshot of the system |
| --- | --- | --- |
| `@` | `/` | Yes, with the kernels unless the disk is encrypted |
| `@home` | `/home` | No. Personal files stay as they are |
| `@log` | `/var/log` | No. The logs show what went wrong |
| `@flatpak` | `/var/lib/flatpak` | No |
| `@snapshots` | `/.snapshots` | No. Only root can open it |

- All five are directly under the top level, which stays the default subvolume.
  `/etc/fstab` and the kernel find them by name, for example
  `rootflags=subvol=@`. A restore replaces `@` by renaming. Never mount one by
  its number.
- New files are compressed with zstd at level 1. Access times are not recorded.
  SSDs receive discards in the background.
- An encrypted disk keeps `/boot` on its own ext4 partition. The EFI partition
  is at `/boot/efi` on every computer.
- There is no swap partition and no swap file.
- A subvolume inside `@` is empty in every snapshot. systemd would create some
  by itself. The image contains those as ordinary directories, and setup stops
  if it finds any other subvolume. `machinectl` and Docker's Btrfs driver can
  still create their own later.

Computers that were installed with ext4 keep it. Nothing converts them.

### Diskless UEFI preview

Run `agent-job bash tests/preview-iso.sh "$OUT"` after the `tools`, `wizard` and
`console` stages [below](#build-the-image) to build
`../dist/a5os-preview-amd64.iso`. Attach it as a CD to a disposable amd64
UEFI VM without disks. The guest runs only `--preview` and powers off two
seconds after completion or cancellation. The ISO contains no desktop
payload. Setup keeps the display mode of a virtual machine. Add
`-smbios type=1,manufacturer=PC,product=PC` to QEMU to see it choose the largest
mode as on a real computer. Do not distribute it as installation media. Test ordinary UEFI and
Secure Boot separately.

## Build the image

You need rootless Podman, about 40 GB of free disk space and a directory with
the A5OS packages and their `SHA256SUMS`. Nothing runs as root on the host.

```sh
agent-job image/build --debs /path/to/packages --output "$OUT"
```

| Stage | Result below `OUT` |
| --- | --- |
| `tools` | Builder container from a pinned Debian image and archive snapshot |
| `wizard` | `target/release/a5os-installer`, compiled against Debian's libraries |
| `console` | `roots/console`, the live system, and its initramfs in `boot/` |
| `desktop` | `roots/desktop`, the complete installed system |
| `pack` | `packed/`, the compressed desktop with a digest for every 8 MiB |
| `media` | `media/`, everything `make release` puts on the ISO |

Name stages at the end of the command to run only those. If `desktop` fails after
installing its packages, `finish` repeats just the remaining steps. `console` and
`desktop` can run side by side, each in up to 7 GB of memory. Set
`A5OS_IMAGE_MEMORY` and `A5OS_IMAGE_CPUS` to change the limits. Remove an old
root with `podman unshare rm -r` before you build it again. Downloads stay in
`~/.cache/a5os-image`.

### Pinned inputs

[`image/inputs.env`](image/inputs.env) pins the base container by digest, two
timestamps on snapshot.debian.org and the SHA-256 of the signed `InRelease`
file for forky, forky-updates and forky-security. Those files list the digest of
each package index, and the indexes list the digest of every package. A build
stops if APT accepts any other index. To move to newer packages, change the
timestamps, run the `tools` stage and compare the digests it reports with
[Debian's own](https://deb.debian.org/debian/dists/forky/InRelease).

Nothing comes from Flathub. The image only knows its address and signing key.
Flathub has no dated archive, and [the source of its runtimes is
incomplete](../docs/updates.md#source-and-notices).

### What goes in

| File | Contents |
| --- | --- |
| [`console.packages`](image/console.packages) | Tools for the wizard. No desktop, APT, network client or SSH |
| [`console.prune`](image/console.prune) | Kernel drivers removed from the console: network, Bluetooth, display, sound |
| [`desktop.packages`](image/desktop.packages) | Kernel, signed boot chain and dracut. The A5OS packages bring in the desktop |
| [`desktop.exclude`](image/desktop.exclude) | GDM, Nautilus and other recommendations that A5OS replaces |
| [`firmware.packages`](image/firmware.packages) | Firmware and microcode for desktops and laptops |

The medium carries the license of each firmware package in `a5os/licenses`,
with versions and digests in `firmware.tsv`. Debian allows redistribution of
everything in `non-free-firmware`. Review the texts again when the list changes.

[`provenance.py`](image/provenance.py) then checks both roots. The build fails
unless each installed package comes from the pinned indexes or the A5OS
directory, in that exact version. Files of Debian packages must match their
checksums. All other files are searched for Ubuntu paths, archives, signatures
and compilers, so an A5OS program built on Ubuntu is rejected too. A Flatpak app,
runtime or commit anywhere in a root also stops the build.

### Live environment

The console starts through Debian's signed shim, GRUB and kernel with
[live-boot](https://manpages.debian.org/live-boot). Three things differ from an
ordinary live system.

- live-boot normally mounts every filesystem it finds until one holds a live
  image. Mounting a disk that was not shut down cleanly replays its journal,
  even read-only. [`9995-a5os.sh`](image/live/9995-a5os.sh) mounts only the
  medium whose ID is stored in the initramfs. Setup writes nothing before F10.
- It compares the console with a digest in the same initramfs before starting
  anything from it. A damaged medium ends in a message, never in a shell.
- The console has no network, Bluetooth or radio drivers. The wizard also runs
  in its own empty network namespace.

The medium also starts from a [Ventoy](https://www.ventoy.net/) stick. Ventoy
unpacks the initramfs by itself and stops after the first compressed archive, so
[`build-media`](image/build-media) puts the ID and digest first, uncompressed.
Keep that order and run the [Ventoy test](#start-from-ventoy) after changing it.

Without native display drivers the console stays on the firmware's framebuffer
and needs no graphics firmware. Firmware often starts at 800 × 600, which a wide
monitor stretches. [`display.cfg`](image/display.cfg) therefore has the kernel
switch to the largest mode that the firmware lists for the screen, before Linux
takes over. Nothing can change the mode later. If a screen stays black, press **e**
in the boot menu of a [disk entry](#start-without-a-usb-stick) and remove
`$display`. live-boot supports only initramfs-tools, so the
console uses it. The installed system uses dracut.

The wizard requires UEFI, root privileges, the installer boot flags, an
ephemeral overlay, the ISO9660 medium at `/run/live/medium`, a RAM-backed
`/run`, the media marker and a single desktop source. It refuses boot options
that load a system from a network or another disk, keep changes, or use swap.
An `autoinstall` argument, an existing answer file or an earlier run's state
also blocks installation. Cancel before confirming to leave the disks
untouched. Reboot to start over.

[`stage.sh`](stage.sh) prepares the console root. It checks the language,
keyboard and time zone catalogs and the device mapper rules that cryptsetup
waits for, rejects Snap and Ubuntu files, builds a console map for each layout
and starts the wizard on tty1. [`fonts.py`](fonts.py) adds the shapes for the logo
and the progress bar to Debian's console fonts, which lack them.

### Desktop image

The desktop starts with the right packages, so nothing is removed afterwards.
[`desktop-hook`](image/desktop-hook) installs the A5OS packages on a minimal
Debian system and leaves a locked root account, no users and no machine
identifiers. It also

- adds the Flathub remote through the packaged `browser.py`, without a network. No
  Flatpak is preinstalled, so the installed system starts without a browser
- selects A5OS sign-in and prepares US English
- replaces the snapshot with `deb.debian.org` and `security.debian.org`, with
  `contrib`, `non-free` and `non-free-firmware` enabled
- caches the Chinese input packages, which a Chinese installation adds offline.
  For Simplified Chinese, setup adds Pinyin alongside the first account’s
  keyboard layout and keeps the sign-in layout first. Press **Super+Shift+Space**
  to switch input sources
- keeps initramfs-tools out with an [APT preference](image/a5os-initramfs.pref).
  It would ignore `rd.luks.name=` and leave an encrypted disk locked
- tells GRUB to keep the fallback loader current on package upgrades

Hardware-specific driver detection runs only on the installed system.

### Reuse of the boot image

The builder makes one generic dracut image with drivers for any computer.
`usr/share/a5os/generic-initramfs.sha256` records the kernel and initramfs
digests. The engine reuses that pair for US English with a US keyboard if it
finds exactly one kernel and both digests match. Other settings rebuild the
same generic image, since the keyboard at the unlock prompt comes from there.
Debian's dracut would otherwise tailor it to the live console, without the
encrypted root or display drivers. Test the pair with a
[full ISO](#time-a-full-iso) before release.

The first reference install runs the target's own `update-grub`. After
verifying the detached boot and login, the full ISO test provides
`run-1/grub.cfg.in` with the root UUID replaced by a placeholder. For **that
exact desktop payload only**, you can copy it into the console's
`usr/lib/a5os-installer/desktop/` directory, rebuild the media and repeat the
full test. The installer substitutes the fresh UUID and runs
`grub-script-check`. Other configurations regenerate the menu.

### Packing

[`pack-desktop.sh`](pack-desktop.sh) checks the root in an offline disposable
overlay. Then [`image/filesystem`](image/filesystem) makes a Btrfs image with
the [five subvolumes](#file-system), just large enough for the desktop, in the
pinned builder. `mkfs.btrfs` compresses the files with zstd at level 9, so setup
writes less than half of their size. The script checks the filesystem and all its
checksums, reads the kernel and initramfs back with GRUB's own code and compares
the entire decompressed archive with the original. It stops if the desktop no
longer fits the 32 GiB minimum disk. The
Rust packer produces independent checksummed Zstandard frames with a bounded
index. The console stores the complete digest, ordered SHA-256 digests for
every 8 MiB range, account databases and boot digests.

The image is **not fully reproducible**. Files, their order and times, and the
UUIDs of the filesystem and device repeat for the same root. The UUID and creation
time of each subvolume do not, because `mkfs.btrfs` 7.3 ignores
`SOURCE_DATE_EPOCH` and `DETERMINISTIC_SEED` for them.

Setup gives each computer a new filesystem UUID. The one from the image stays
inside as the metadata UUID, and the UUIDs of the device and the five subvolumes
are the same on every computer installed from one image. Linux tells such disks
apart by the filesystem UUID.

### Test images

Add `--test` to build `a5os-test.iso` as well. It carries a `TEST` marker that
`make release` refuses. Test builds also accept
[stand-in packages](tests/standin-debs), which put plain Debian GNOME with GDM
in place of A5OS. They exercise the pipeline and the installer. They prove
nothing about the A5OS desktop.

```sh
tests/standin-debs "$WORK/standin"
agent-job image/build --debs "$WORK/standin" --output "$OUT" --test
```

### Release inputs

`make release MEDIA="$OUT/media"` compares the image with the retained package
candidate and assembles the ISO. Layout of the medium:

| Path | Contents |
| --- | --- |
| `live/vmlinuz`, `live/initrd` | Debian's signed kernel and the console's initramfs |
| `live/filesystem.squashfs` | Console with the wizard and the desktop's digests |
| `a5os/a5os.btrfs.zst`, `.sha256` | Complete desktop image and its digest |
| `a5os/*.packages.tsv`, `a5os.manifest` | Every package with version, archive and SHA-256 |
| `a5os/packages.sha256`, `inputs.env`, `medium-id` | A5OS candidate, pinned inputs and the medium's ID |
| `a5os/licenses/` | Firmware licenses |
| `EFI/boot/` | Debian's signed shim, optical GRUB and MokManager. The boot partition also holds the menu that GRUB reads first. It opens only this medium |

The desktop image stays outside `live/`. live-boot would stack a filesystem
image from that directory onto the console. The builder writes the catalog,
marker, GRUB entry, FAT boot partition and checksums itself. Leave enough disk
space for a working copy and the final ISO. Test both boot paths and the
detached first boot before publishing.

### Deployment and account creation

The header shows how much of the read-only source has been checked.
If verification fails, setup stops even when the keyboard is idle. F10
waits for any remaining checks. Packed images also supply a list of users
and groups so the wizard can flag a login conflict before password entry.

For a packed image the installer requires the
expected full-file digest and verifies every byte in parallel against the
ordered range digests in the console. It validates the index, superblock,
capacity and account names before writing. For SquashFS it checks the
whole-file SHA-256, mounts the source read-only and estimates space from
its metadata, falling back to `du` when needed. Both paths recheck the
media files, boot environment and selected disk identity before writing.
Authenticate the entire ISO separately. On-media digests detect corruption
and cannot establish who built the image.

On a disk of its own the engine writes GPT with a 1 GiB FAT32 EFI System Partition and an
Btrfs root using the remaining disk. With encryption it adds a 2 GiB ext4
`/boot`, moves the kernel files there and puts the root filesystem inside LUKS2.
The recovery key goes into key slot 1 with a fast key derivation, which is enough
for 128 random bits. It then authorizes the passphrase in slot 0 with Argon2id, and
the passphrase opens the container. So both have worked before the first file is
written, and any failure stops the installation. A `systemd-recovery` token marks
slot 1. Both reach cryptsetup only through standard input. For a packed image, up to 12
workers decode and write aligned blocks to the exclusive root partition.
The installer flushes the image, assigns a new filesystem UUID, mounts the
subvolumes, grows the filesystem and checks the installed tree. Growing also
replaces the spare superblocks that an earlier Btrfs filesystem may have left
64 MiB and 256 GiB into the partition. The default US English setup
can reuse the offline package checks. Other settings run the full package
and locale configuration. For SquashFS it extracts with four workers, a
256 MiB cache budget and strict metadata checks. Both paths write UUID-based
mounts, set the region and hostname, and verify or select greetd.

The installer service has private mount and network namespaces. It installs
signed shim and GRUB in `EFI/debian`, where Debian's signed GRUB looks for its
menu, and in the removable boot path. It writes no firmware variables. On the
first start `fbx64.efi` adds the missing boot entry and calls it A5OS, as the
installer wrote in `EFI/debian/BOOTX64.CSV`. On a fresh target GRUB stages its
modules and translations in RAM and the installer copies them to disk before
generating the boot menu.
Existing GRUB directories with files use normal GRUB installation. The
engine enables `a5os-boot-label.service` for the first installed boot. The
service relabels only a matching active `debian` firmware entry.

The wizard creates a local administrator with a home directory and passes
a salted SHA512-crypt hash directly to `chpasswd --encrypted` on standard
input. The account stays locked until this last step succeeds. There is
no automatic login or password file. Installation diagnostics stay in
`/run/a5os-installer/install.log` on private live storage.

The progress bar measures the current operation in bytes. Verification
measures the compressed file and copying measures the restored image.
The elapsed timer starts at F10 and continues through the remaining
configuration, bootloader, account and disk flush steps.

Keep power connected. After partitioning starts, a failure can leave a
partially written disk. On success the wizard syncs and unmounts the target
and requests power off. Remove the installation medium before booting again.

## Check a build

Run from this directory.

```sh
cargo fmt --check
agent-job cargo clippy --locked --all-targets -- -D warnings
agent-job cargo test --release --locked
python3 -I tests/memory.py target/release/a5os-installer
shellcheck stage.sh pack-desktop.sh tests/*.sh
bash tests/pack-session.sh
bash tests/live-file.sh
python3 -I tests/provenance.py
python3 -I tests/layouts.py
agent-job bash tests/vm.sh "$OUT"
agent-job bash tests/vm.sh --encrypted "$OUT"
agent-job bash tests/vm.sh --no-discard "$OUT"
agent-job bash tests/vm.sh --packed "$OUT"
agent-job bash tests/vm.sh --packed --encrypted "$OUT"
agent-job bash tests/drivers.sh "$OUT"
agent-job python3 -I tests/media.py "$ISO" "$WORK/media"
agent-job python3 -I tests/beside.py "$ISO" "$WORK/beside" --build "$OUT" --neighbour "$OTHER"
agent-job python3 -I tests/installed.py "$ISO" "$WORK/laptop" --keyboard dk
agent-job python3 -I tests/recovery.py "$ISO" "$WORK/recovery" --encrypt --keyboard dk
```

`OUT` is the output directory of a finished [image build](#build-the-image) and
`ISO` an image made from it.

The unit and pseudo-terminal tests cover device replacement, boot guards,
password masking, mismatch recovery, shortcuts, F10 confirmation, region
search, progress, resizing and cancellation.
The rootless `vm.sh` needs Podman, QEMU with KVM, OVMF with Microsoft keys and
python3-pexpect. The guest consists of Debian's console, kernel, GRUB, shim and
account tools from the image build, with nothing from the workstation.
It verifies cancellation and rejection of corrupted media before any write,
deploys to one of two disposable disks, checks hard links, modes and account
creation, then starts the installed disk with Secure Boot through GRUB.
`--encrypted` also checks that discarding removes the files of an earlier
system, that the passphrase and the recovery key each open the disk, and that
neither shows up in the log, in a process list or on the disk. The recovery key also
has to be gone from memory before the desktop is copied. `--no-discard` checks setup
on a disk without that support. `--packed` restores a filesystem image, as a real
medium does, onto a 300 GiB disk with the superblocks of an older Btrfs. Without it
setup unpacks the desktop file by file. Every run compares the subvolumes, mounts and
boot entries.
The fixture substitutes for the desktop, locale generation, initramfs and
boot menu. It does not boot an installed desktop kernel.

`media.py` boots the real ISO with Secure Boot, live-boot, two disks and a
connected network card. It cancels on Review, then damages the console and the
desktop image in turn. Both disks must stay identical, including one whose
filesystem journal a normal live system would replay, and the guest may not
send a single packet.

`beside.py` replicates a 1 TB disk with another system and persistent firmware
variables. It compares every old byte, table entry, startup file and firmware
entry, starts both systems and cuts the power at seven points. After each cut it
opens setup again and presses nothing but Enter, which must never pass the disk
pages. `OTHER` holds
that system's signed `shimx64.efi`, `grubx64.efi`, `fbx64.efi`, `mmx64.efi`,
its `vmlinuz` and a `modules` directory. They are test inputs and
never enter the image. `--from-disk` starts the installer from that system's own
disk, `--open` turns Secure Boot off.

`drivers.sh` installs the NVIDIA driver from the medium's repository into a copy
of the finished desktop, offline and with a pretend card. It checks the license
agreement, the kernel module source and the complete removal after a failure. No
real card is involved.

`recovery.py` replaces the sign-in program with one that fails. A text sign-in has to
appear by itself. Then it chooses the recovery entry of the boot menu, signs in on
the text console, repairs the system with `sudo` and restarts to the desktop. Run it
without `--encrypt` as well.

`installed.py` encrypts a disk, signs in, compares the subvolumes and mounts, rebuilds
the initramfs, reinstalls the loader packages and changes the passphrase. It unlocks
with the recovery key, replaces that as well and checks that each old secret fails
while the other one still works.

`memory.py` runs the preview and searches its memory for the passphrase and the
recovery key while the closing page is on the screen.

`layouts.py` types a recovery key and every passphrase character on each layout,
through the console map and through libxkbcommon, which reads the startup prompt's
keys. It needs `console-setup` and `libxkbcommon0`.

### Time a full ISO

Use a **trusted** bootable ISO, a disk-backed output directory, KVM, QEMU,
Microsoft-enrolled OVMF, Tesseract, sfdisk, debugfs and the image builder's
container, which reads the installed Btrfs disk with GRUB's code.
The test requests elapsed microseconds and phase names over the guest
serial port. No account data or command output goes to that channel.

```sh
agent-job python3 -I tests/full-iso.py "$ISO" "$WORK/results" --repeats 5 --first-boot --budget 10
agent-job python3 -I tests/full-iso.py "$ISO" "$WORK/rapid" --delay 0.02 --repeats 3 --budget 10
agent-job python3 -I tests/full-iso.py "$ISO" "$WORK/dvd" --dvd --repeats 1 --first-boot
agent-job python3 -I tests/full-iso.py "$ISO" "$WORK/laptop" --encrypt --keyboard dk --repeats 1 --first-boot
```

Add `--standin` for an image with the stand-in desktop.

Each offline guest gets eight vCPUs, 4 GiB of RAM, fresh UEFI variables
and a new sparse 40 GiB raw virtio disk with direct I/O. By default the ISO
boots as a read-only hybrid disk. `--dvd` exercises the El Torito entry.
The test operates the actual wizard, checks for zero writes and discards
before F10, and records the guest and host times through sync and unmount.
The budget applies to every guest install after confirmation. The test
keeps setup, shutdown and first boot separate. It checks filesystem size,
clean shutdown, UUID uniqueness and boot menu references on the detached
disk. `--first-boot` signs in on the first disk and checks Welcome.
For a visual check, add `--capture-progress` to a separate run. This saves
`copy.png` when copying takes over a second. Capturing a screenshot can
briefly occupy QEMU's main thread. Save the generated JSON and screenshots
with the exact ISO checksum.
Report competing storage workloads and slow runs alongside the normal case.

### Start from Ventoy

Unpack a [Ventoy release](https://github.com/ventoy/Ventoy/releases) for Linux after
checking its SHA-256. The test copies its boot files into a disk image, adds the ISO on
an exFAT partition and chooses it in Ventoy's menu with keys. No Ventoy program runs on
the host. Secure Boot is off, since it needs Ventoy's key enrolled on the computer.

```sh
agent-job python3 -I tests/ventoy.py "$ISO" "$VENTOY" "$WORK/ventoy"
agent-job python3 -I tests/full-iso.py "$ISO" "$WORK/ventoy-install" --ventoy "$VENTOY" --repeats 1 --first-boot
```

The first stops at the disk page and takes a minute. The second installs, checks that
the stick is unchanged and signs in without it.

### Time a desktop candidate

Use an authenticated, complete desktop SquashFS with the adjacent
`.sha256` file. These tests also require enough
disk-backed temporary space for another copy of the image and a deployment.
They run the release installer offline on four virtual CPUs with 4 GiB RAM,
a read-only virtual ISO and a fresh 40 GiB sparse target using direct I/O.
The live console is the test initramfs. The guest uses a fictional account.

```sh
agent-job bash tests/vm.sh --benchmark /absolute/path/to/a5os.squashfs "$OUT"
agent-job bash tests/vm.sh --benchmark-typed /absolute/path/to/a5os.squashfs "$OUT"
```

The first run sends the defaults and account immediately. The second types
at four keys per second to measure overlap with image checks. Both report
setup time, time from F10 through filesystem sync and unmount, and their
sum. Per-stage timings reflect visible console transitions. Verification
reports only the work remaining after confirmation. A run taking
**10 seconds or longer after F10** fails the performance check after
deployment. The test never interrupts writes to meet the goal.
Repeat on the intended hardware and record the image size, CPU, storage,
media speed and cold and warm runs. A passing fixture is insufficient to
establish a desktop installation time. Neither timing includes boot or
first login.

Before distributing media, boot a complete ISO in a disposable UEFI guest.
Check tty1, disk replacement, checksum failure and cancellation before any
write. Install offline, detach the ISO and check login, Welcome, default apps,
the offer behind a link without a browser, the Chromium installation,
Software, firmware discovery, networking and updates. Validate Secure Boot on
its own and check that installer logs contain no credentials.